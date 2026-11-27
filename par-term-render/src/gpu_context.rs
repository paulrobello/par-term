//! Single source of truth for per-window wgpu context construction.
//!
//! ARC-102 (audit 2026-11-27): the terminal renderer and the settings window
//! each hand-rolled the instance → surface → adapter → device sequence, and
//! the copies had drifted: the settings window requested `Backends::all()` on
//! macOS while the terminal renderer uses `Instance::default()`. Both now
//! consume [`GpuContext::for_window`], so every par-term window on a machine
//! selects the same backends.

use std::sync::Arc;

use anyhow::Context;
use winit::window::Window;

use crate::cell_renderer::surface;

/// A window's wgpu context, built by [`GpuContext::for_window`] — the single
/// source of truth for backend selection across every par-term window.
pub struct GpuContext {
    /// The wgpu instance that created the surface. Call sites destructure and
    /// drop it at the end of their constructor, matching the pre-extraction
    /// behavior where the instance was a constructor-local.
    pub instance: wgpu::Instance,
    pub surface: wgpu::Surface<'static>,
    /// Kept so surface capabilities can be re-queried after a
    /// display-topology change.
    pub adapter: wgpu::Adapter,
    pub device: Arc<wgpu::Device>,
    pub queue: Arc<wgpu::Queue>,
}

impl GpuContext {
    /// Build the instance → surface → adapter → device chain for `window`.
    ///
    /// The only platform/backend selection policy in the workspace. Backend
    /// selection changes land here and nowhere else.
    pub async fn for_window(
        window: &Arc<Window>,
        power_preference: wgpu::PowerPreference,
    ) -> anyhow::Result<Self> {
        // Platform-specific backend selection for better VM compatibility.
        // Windows: Use DX12 (Vulkan may not work in VMs like Parallels)
        // macOS: Use Metal (native) via Instance::default()
        // Linux: Try Vulkan first, fall back to GL for VM compatibility
        #[cfg(target_os = "windows")]
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::DX12,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        #[cfg(target_os = "macos")]
        let instance = wgpu::Instance::default();
        #[cfg(target_os = "linux")]
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN | wgpu::Backends::GL,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });

        let surface = instance.create_surface(window.clone())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .context("Failed to find wgpu adapter")?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("device"),
                required_features: wgpu::Features::empty(),
                required_limits: surface::texture_limits(adapter.limits().max_texture_dimension_2d),
                memory_hints: wgpu::MemoryHints::default(),
                ..Default::default()
            })
            .await?;

        surface::install_nonfatal_error_handler(&device);

        Ok(Self {
            instance,
            surface,
            adapter,
            device: Arc::new(device),
            queue: Arc::new(queue),
        })
    }
}
