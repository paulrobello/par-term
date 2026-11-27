//! Texture upload / cache invalidation logic.
//!
//! Extracted from the graphics_renderer.rs root per ARC-009: the LRU texture
//! cache and the GPU upload path that populates it.

use crate::error::RenderError;
use std::collections::HashSet;
use std::sync::{Arc, Weak};
use std::time::Instant;
use wgpu::*;

/// Maximum number of textures to cache before evicting least-recently-used entries.
/// Secondary bound only — the byte budget below is the primary eviction trigger.
const MAX_TEXTURE_CACHE_SIZE: usize = 100;

/// Byte budget for cached texture pixel data (Rgba8Unorm, width*height*4 per entry).
/// A 5K screenshot is ~56MB RGBA; without a byte budget a handful of them fits the
/// 100-texture count cap yet costs hundreds of MB of GPU memory.
const MAX_TEXTURE_CACHE_BYTES: u64 = 256 * 1024 * 1024;

/// Pixel bytes held by one cached texture (Rgba8Unorm = 4 bytes per pixel).
pub(super) fn texture_bytes(info: &SixelTextureInfo) -> u64 {
    rgba_bytes(info.width, info.height)
}

/// Pixel bytes for an RGBA8 image of the given dimensions
/// (Rgba8Unorm = 4 bytes per pixel).
fn rgba_bytes(width: u32, height: u32) -> u64 {
    u64::from(width) * u64::from(height) * 4
}

/// Byte ledger for the texture cache: total cached pixel bytes. Kept in sync
/// at every mutation (insert, evict, remove, clear); releases saturate at
/// zero so a bookkeeping regression cannot wrap the eviction arithmetic.
#[derive(Default)]
pub(super) struct TextureByteLedger(u64);

impl TextureByteLedger {
    pub(super) fn charge(&mut self, bytes: u64) {
        self.0 += bytes;
    }

    pub(super) fn release(&mut self, bytes: u64) {
        self.0 = self.0.saturating_sub(bytes);
    }

    pub(super) fn clear(&mut self) {
        self.0 = 0;
    }

    pub(super) fn total(&self) -> u64 {
        self.0
    }
}

/// Compute which cache entries to evict (oldest `last_used` first) so that a new
/// texture of `incoming_bytes` fits both the byte budget and the count cap.
/// Returns ids to evict, empty when nothing needs eviction. Pure so the policy is
/// unit-testable without a wgpu device.
fn plan_lru_evictions(
    entries: &[(u64, Instant, u64)],
    incoming_bytes: u64,
    total_bytes: u64,
) -> Vec<u64> {
    let mut order: Vec<(Instant, u64, u64)> = entries
        .iter()
        .map(|(id, last_used, bytes)| (*last_used, *id, *bytes))
        .collect();
    order.sort_unstable_by_key(|(last_used, _, _)| *last_used);
    let mut evict = Vec::new();
    let mut bytes = total_bytes;
    let mut count = entries.len();
    let mut cursor = 0;
    while cursor < order.len()
        && (bytes + incoming_bytes > MAX_TEXTURE_CACHE_BYTES || count >= MAX_TEXTURE_CACHE_SIZE)
    {
        let (_, id, entry_bytes) = order[cursor];
        bytes -= entry_bytes;
        count -= 1;
        evict.push(id);
        cursor += 1;
    }
    evict
}

/// Metadata for a cached sixel texture
pub(super) struct SixelTextureInfo {
    pub(super) texture: Texture,
    #[allow(dead_code)] // GPU lifetime: must outlive the bind_group which references this view
    view: TextureView,
    pub(super) bind_group: BindGroup,
    pub(super) width: u32,
    pub(super) height: u32,
}

/// Cached texture wrapper with LRU tracking
pub(super) struct CachedTexture {
    pub(super) texture: SixelTextureInfo,
    /// Timestamp of last access for LRU eviction
    pub(super) last_used: Instant,
    /// Identity of the pixel buffer last uploaded: a `Weak` to the graphic's
    /// `Arc<Vec<u8>>` plus the upload dimensions. Animated graphics receive
    /// a fresh `Arc` per frame, so a live, pointer-identical match means the
    /// pixels are unchanged and the upload can be skipped. The Weak holds no
    /// payload memory, and the upgrade guard means a freed-then-reused
    /// allocation address can never produce a false match.
    uploaded_pixels: Weak<Vec<u8>>,
    uploaded_width: u32,
    uploaded_height: u32,
}

/// Whether a cached texture already holds `pixels`: the recorded `Weak`
/// still upgrades (proving the last-uploaded allocation is alive, so a
/// reused address cannot alias it) and points at the same allocation, and
/// the upload dimensions match. Pure so the allocation-replacement case is
/// unit-testable without a device.
fn uploaded_pixels_unchanged(
    last: &Weak<Vec<u8>>,
    last_width: u32,
    last_height: u32,
    pixels: &Arc<Vec<u8>>,
    width: u32,
    height: u32,
) -> bool {
    last.upgrade()
        .is_some_and(|live| Arc::ptr_eq(&live, pixels))
        && last_width == width
        && last_height == height
}

impl super::GraphicsRenderer {
    /// Create or get a cached texture for a sixel graphic
    ///
    /// # Arguments
    /// * `device` - WGPU device for creating textures
    /// * `queue` - WGPU queue for writing texture data
    /// * `id` - Unique identifier for this sixel graphic
    /// * `rgba_data` - RGBA pixel data (width * height * 4 bytes)
    /// * `width` - Image width in pixels
    /// * `height` - Image height in pixels
    pub fn get_or_create_texture(
        &mut self,
        device: &Device,
        queue: &Queue,
        id: u64,
        pixels: &Arc<Vec<u8>>,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        let rgba_data: &[u8] = pixels.as_slice();
        // Check if texture already exists in cache
        // For animations, we need to update the texture data even if it exists
        if let Some(cached) = self.texture_cache.get_mut(&id) {
            // Update LRU timestamp on cache hit
            cached.last_used = Instant::now();

            // Kitty TGP virtual placements (high-bit flag set on the cache id;
            // see par-term-render/src/renderer/graphics.rs) reuse the same
            // image data every frame — they're static placements anchored by
            // grid placeholder cells, not animations. Re-uploading the
            // pixels per frame here costs ~640 KB × 60 fps for a 400×400
            // image, saturating the GPU command queue and freezing the pane.
            // For these IDs, treat the cache hit as final.
            const VIRTUAL_PLACEMENT_ID_FLAG: u64 = 1u64 << 63;
            if id & VIRTUAL_PLACEMENT_ID_FLAG != 0 {
                return Ok(());
            }

            // Texture exists - update it if the data might have changed
            // Validate data size
            let expected_size = (width * height * 4) as usize;
            if rgba_data.len() != expected_size {
                return Err(RenderError::InvalidTextureData {
                    expected: expected_size,
                    actual: rgba_data.len(),
                });
            }

            // Skip the re-upload when the GPU already holds this exact pixel
            // buffer: static graphics hit this on every frame, while animated
            // graphics get a fresh `Arc` per frame and still take the upload.
            if uploaded_pixels_unchanged(
                &cached.uploaded_pixels,
                cached.uploaded_width,
                cached.uploaded_height,
                pixels,
                width,
                height,
            ) {
                return Ok(());
            }

            // Update existing texture with new pixel data (for animations)
            queue.write_texture(
                TexelCopyTextureInfo {
                    texture: &cached.texture.texture,
                    mip_level: 0,
                    origin: Origin3d::ZERO,
                    aspect: TextureAspect::All,
                },
                rgba_data,
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * width),
                    rows_per_image: Some(height),
                },
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );

            cached.uploaded_pixels = Arc::downgrade(pixels);
            cached.uploaded_width = width;
            cached.uploaded_height = height;

            return Ok(());
        }

        // Validate data size
        let expected_size = (width * height * 4) as usize;
        if rgba_data.len() != expected_size {
            return Err(RenderError::InvalidTextureData {
                expected: expected_size,
                actual: rgba_data.len(),
            });
        }

        // Evict least-recently-used textures until the incoming texture fits
        // both the byte budget and the count cap
        let incoming_bytes = expected_size as u64;
        let entries: Vec<(u64, Instant, u64)> = self
            .texture_cache
            .iter()
            .map(|(id, cached)| (*id, cached.last_used, texture_bytes(&cached.texture)))
            .collect();
        for lru_id in plan_lru_evictions(&entries, incoming_bytes, self.texture_cache_bytes.total())
        {
            if let Some(evicted) = self.texture_cache.remove(&lru_id) {
                self.texture_cache_bytes
                    .release(texture_bytes(&evicted.texture));
                log::debug!(
                    "[GRAPHICS] Evicting LRU texture: id={}, freed={} bytes, cache_bytes={}",
                    lru_id,
                    texture_bytes(&evicted.texture),
                    self.texture_cache_bytes.total()
                );
            }
        }

        // Create texture
        let texture = device.create_texture(&TextureDescriptor {
            label: Some(&format!("Sixel Texture {}", id)),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });

        // Write RGBA data to texture
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            rgba_data,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * width),
                rows_per_image: Some(height),
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let view = texture.create_view(&TextureViewDescriptor::default());

        // Create bind group for this texture
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some(&format!("Sixel Bind Group {}", id)),
            layout: &self.bind_group_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        // Cache texture info with current timestamp
        self.texture_cache.insert(
            id,
            CachedTexture {
                texture: SixelTextureInfo {
                    texture,
                    view,
                    bind_group,
                    width,
                    height,
                },
                last_used: Instant::now(),
                uploaded_pixels: Arc::downgrade(pixels),
                uploaded_width: width,
                uploaded_height: height,
            },
        );

        // Charge the byte ledger for the inserted texture so the byte budget
        // in plan_lru_evictions is real (SEC-003: it was never incremented).
        self.texture_cache_bytes.charge(incoming_bytes);

        log::debug!(
            "[GRAPHICS] Created sixel texture: id={}, size={}x{}, cache_size={}/{}",
            id,
            width,
            height,
            self.texture_cache.len(),
            MAX_TEXTURE_CACHE_SIZE
        );

        Ok(())
    }

    /// Drop cached textures whose ids the core no longer reports (free-on-clear).
    ///
    /// `live_ids` is the union of graphic ids across every pane gathered this
    /// frame (`Renderer::retain_pane_graphics`). The core drops graphics on
    /// ESC[3J / clear / scroll-out / kitty delete and the snapshot lists simply
    /// stop carrying those ids — there is no removal event — so the texture
    /// cache would otherwise hold GPU memory until LRU pressure. Returns the
    /// number of textures released and the bytes their pixel data occupied.
    pub fn retain_only(&mut self, live_ids: &HashSet<u64>) -> (usize, u64) {
        let stale: Vec<u64> = self
            .texture_cache
            .keys()
            .filter(|id| !live_ids.contains(id))
            .copied()
            .collect();
        let mut freed_bytes = 0u64;
        for id in &stale {
            if let Some(removed) = self.texture_cache.remove(id) {
                let bytes = texture_bytes(&removed.texture);
                self.texture_cache_bytes.release(bytes);
                freed_bytes += bytes;
            }
        }
        if !stale.is_empty() {
            log::debug!(
                "[GRAPHICS] Free-on-clear: released {} stale texture(s), {} bytes, cache_bytes={}",
                stale.len(),
                freed_bytes,
                self.texture_cache_bytes.total()
            );
        }
        (stale.len(), freed_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn mb(n: u64) -> u64 {
        n * 1024 * 1024
    }

    fn entry(id: u64, age_secs: u64, w: u32, h: u32) -> (u64, Instant, u64) {
        (
            id,
            Instant::now() - Duration::from_secs(age_secs),
            u64::from(w) * u64::from(h) * 4,
        )
    }

    #[test]
    fn evicts_oldest_until_byte_budget_fits() {
        // 3 x 100MB entries (300MB total), 256MB budget, 100MB incoming:
        // evict the two oldest so 100 + 100 fits under 256MB
        let entries = vec![
            entry(1, 30, 5120, 5120),
            entry(2, 20, 5120, 5120),
            entry(3, 10, 5120, 5120),
        ];
        assert_eq!(plan_lru_evictions(&entries, mb(100), mb(300)), vec![1, 2]);
    }

    #[test]
    fn evicts_exactly_one_for_count_cap() {
        // 100 tiny entries at the count cap: one eviction frees a slot,
        // the byte budget is not binding
        let entries: Vec<_> = (1..=100u64).map(|i| entry(i, 100 - i, 16, 16)).collect();
        assert_eq!(
            plan_lru_evictions(&entries, 16 * 16 * 4, 100 * 16 * 16 * 4),
            vec![1]
        );
    }

    #[test]
    fn oversized_incoming_on_empty_cache_proceeds_unbudgeted() {
        // Nothing to evict: an oversized texture proceeds (same behavior class
        // as the old count-only cap on an empty cache)
        assert!(plan_lru_evictions(&[], mb(300), 0).is_empty());
    }

    #[test]
    fn no_eviction_when_within_budget() {
        let entries = vec![entry(1, 5, 100, 100), entry(2, 3, 100, 100)];
        assert!(plan_lru_evictions(&entries, 100 * 100 * 4, 2 * 100 * 100 * 4).is_empty());
    }

    #[test]
    fn unchanged_pixels_skip_requires_a_live_matching_allocation() {
        let a = Arc::new(vec![7u8; 64]);
        let weak_a = Arc::downgrade(&a);
        let b = Arc::new(vec![9u8; 4 * 4 * 4]);
        assert!(
            uploaded_pixels_unchanged(&weak_a, 4, 4, &a, 4, 4),
            "same live buffer and dims: skip"
        );
        assert!(
            !uploaded_pixels_unchanged(&weak_a, 4, 4, &b, 4, 4),
            "a different live buffer must re-upload"
        );
        assert!(
            !uploaded_pixels_unchanged(&weak_a, 4, 4, &b, 8, 2),
            "same length under different dims must re-upload"
        );
        drop(a);
        // The recorded buffer is gone: the Weak cannot upgrade, so even a
        // new Arc the allocator places at the recycled address never
        // produces a false skip.
        assert!(!uploaded_pixels_unchanged(&weak_a, 4, 4, &b, 4, 4));
    }

    #[test]
    fn ledger_equals_summed_texture_bytes_after_insert_evict_and_remove() {
        // Drives the same charge/release/clear mutations get_or_create_texture,
        // the LRU eviction loop, remove_texture and clear_cache make.
        let mut ledger = TextureByteLedger::default();
        let image_bytes = rgba_bytes(800, 600);

        // Insert two textures (the insert path charges the ledger)
        ledger.charge(image_bytes);
        ledger.charge(image_bytes);
        assert_eq!(ledger.total(), 2 * image_bytes);

        // LRU eviction (the eviction loop releases the evicted bytes)
        ledger.release(image_bytes);
        assert_eq!(ledger.total(), image_bytes);

        // Explicit removal (remove_texture releases the removed bytes)
        ledger.release(image_bytes);
        assert_eq!(ledger.total(), 0);

        // Release saturates instead of underflowing (SEC-003: the old
        // subtraction wrapped in release builds after the 101st texture)
        ledger.release(image_bytes);
        assert_eq!(ledger.total(), 0);

        // Clear resets regardless of the balance
        ledger.charge(image_bytes);
        ledger.clear();
        assert_eq!(ledger.total(), 0);
    }

    /// Headless adapter/device for the release test. Returns `None` on hosts
    /// (or CI runners) with no wgpu adapter at all; the release test then skips
    /// rather than failing a machine that cannot run any GPU work.
    #[cfg(test)]
    fn headless_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        fn block_on<F: Future>(fut: F) -> F::Output {
            let mut fut = std::pin::pin!(fut);
            let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
            loop {
                if let std::task::Poll::Ready(value) = fut.as_mut().poll(&mut cx) {
                    return value;
                }
                std::thread::yield_now();
            }
        }

        let instance = wgpu::Instance::default();
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .ok()?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("graphics-retain-test"),
            required_features: wgpu::Features::empty(),
            required_limits: Default::default(),
            memory_hints: wgpu::MemoryHints::default(),
            ..Default::default()
        }))
        .ok()?;
        Some((device, queue))
    }

    /// Free-on-clear (card 01a21eed): a texture the core no longer reports is
    /// released the frame it disappears from the live-id set — texture count
    /// and ledger bytes drop — while ids still present survive.
    #[test]
    fn retain_only_releases_textures_the_core_no_longer_reports() {
        let Some((device, queue)) = headless_device() else {
            eprintln!("skipping: no wgpu adapter available");
            return;
        };
        let mut renderer = super::super::GraphicsRenderer::new(
            &device,
            wgpu::TextureFormat::Bgra8Unorm,
            8.0,
            16.0,
            0.0,
            par_term_config::ImageScalingMode::Nearest,
            false,
        )
        .expect("graphics renderer");

        let pixels = Arc::new(vec![0xA5u8; 16 * 16 * 4]);
        renderer
            .get_or_create_texture(&device, &queue, 1, &pixels, 16, 16)
            .expect("upload id 1");
        renderer
            .get_or_create_texture(&device, &queue, 2, &pixels, 16, 16)
            .expect("upload id 2");
        assert_eq!(renderer.cache_size(), 2);
        assert_eq!(renderer.texture_cache_bytes.total(), 2 * 16 * 16 * 4);

        // The core still reports id 1: id 2 has vanished (clear/purge) and is
        // released; the ledger drops by exactly its pixel bytes.
        let live: HashSet<u64> = [1u64].into_iter().collect();
        let (released, freed) = renderer.retain_only(&live);
        assert_eq!((released, freed), (1, 16 * 16 * 4));
        assert_eq!(renderer.cache_size(), 1);
        assert_eq!(renderer.texture_cache_bytes.total(), 16 * 16 * 4);

        // A full purge (empty live set) empties the cache entirely.
        let (released, freed) = renderer.retain_only(&HashSet::new());
        assert_eq!((released, freed), (1, 16 * 16 * 4));
        assert_eq!(renderer.cache_size(), 0);
        assert_eq!(renderer.texture_cache_bytes.total(), 0);
    }
}
