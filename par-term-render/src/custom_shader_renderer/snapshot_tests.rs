//! Headless, deterministic snapshot harness for every bundled shader in \`shaders/\`.
//!
//! Each shader goes through the production \`CustomShaderRenderer::new\` path (GLSL
//! preprocessing, wrapper template, naga transpile, control parsing, channel and cubemap
//! loading, bind group layout, pipeline), is driven with fixed inputs, and is written to
//! \`<PAR_TERM_SHADER_SNAPSHOT_DIR>/<stem>.png\`. With \`PAR_TERM_SHADER_SNAPSHOT_BASELINE\`
//! set, every PNG is compared against the same-named baseline and the table is printed
//! and written to \`diff.txt\`.
//!
//! Inputs are pinned; these environment variables move them:
//! \`PAR_TERM_SHADER_SNAPSHOT_TIME\` (iTime), \`PAR_TERM_SHADER_SNAPSHOT_CURSOR_STYLE\`
//! (block, bar or underline) and \`PAR_TERM_SHADER_SNAPSHOT_PREVIOUS_CURSOR_STYLE\`
//! (the previous cursor's style, for a style change),
//! \`PAR_TERM_SHADER_SNAPSHOT_CURSOR_CHANGE_AGE\` (seconds since the cursor last changed),
//! \`PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR\` (the
//! \`cursor_shader_color\` uniform as \`r,g,b\`), \`PAR_TERM_SHADER_SNAPSHOT_UNIFORMS\`
//! (control overrides as \`key=value,...\`), \`PAR_TERM_SHADER_SNAPSHOT_ONLY\` (render one
//! shader by stem) and \`PAR_TERM_SHADER_SNAPSHOT_BENCH\` (time \`<frames>\` frames at
//! 2560x1600 instead).
//!
//! \`\`\`text
//! PAR_TERM_SHADER_SNAPSHOT_DIR=/tmp/snap \\
//!   cargo test -p par-term-render shader_snapshot -- --ignored --nocapture
//! \`\`\`

use std::collections::BTreeMap;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use par_term_config::{
    Config, ShaderUniformValue, parse_cursor_shader_metadata, parse_shader_metadata,
    resolve_cursor_shader_config, resolve_shader_config,
};
use par_term_emu_core_rust::cursor::CursorStyle;

use super::types::CustomShaderControlUniforms;
use super::{CustomShaderRenderer, CustomShaderRendererConfig};

const WIDTH: u32 = 640;
const HEIGHT: u32 = 400;
/// Production picks the first non-sRGB surface format (Bgra8Unorm on macOS); this is the
/// same 8-bit unorm, non-sRGB class with RGBA channel order for a direct PNG readback.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

const I_TIME: f32 = 1.37;
const I_TIME_DELTA: f32 = 1.0 / 60.0;
const I_FRAME: u32 = 82;
const FRAME_RATE: f32 = 60.0;
/// \`calculate_date\` reads the wall clock, so iDate is pinned.
const I_DATE: [f32; 4] = [2026.0, 0.0, 1.0, 43_200.0];
const BRIGHTNESS: f32 = 1.0;
const WINDOW_OPACITY: f32 = 1.0;
const SCALE_FACTOR: f32 = 1.0;

/// `PAR_TERM_SHADER_SNAPSHOT_TIME` overrides iTime; the cursor, key and command event
/// stamps move by the same delta, so their ages relative to iTime stay fixed.
fn snapshot_time() -> f32 {
    std::env::var("PAR_TERM_SHADER_SNAPSHOT_TIME")
        .ok()
        .map(|s| {
            s.parse()
                .expect("PAR_TERM_SHADER_SNAPSHOT_TIME must be an f32")
        })
        .unwrap_or(I_TIME)
}

/// The cursor style named by `var`: `block` (default), `bar` or `underline`.
fn snapshot_cursor_style(var: &str) -> CursorStyle {
    let name = std::env::var(var).unwrap_or_else(|_| "block".to_string());
    match name.as_str() {
        "bar" => CursorStyle::SteadyBar,
        "underline" => CursorStyle::SteadyUnderline,
        "block" => CursorStyle::SteadyBlock,
        other => panic!("{var} must be block, bar or underline, got {other:?}"),
    }
}

/// `PAR_TERM_SHADER_SNAPSHOT_PREVIOUS_CURSOR_STYLE` overrides the previous cursor's
/// style so a style change between the two cursors can be rendered; it defaults to
/// `PAR_TERM_SHADER_SNAPSHOT_CURSOR_STYLE`.
fn snapshot_previous_cursor_style() -> CursorStyle {
    if std::env::var_os("PAR_TERM_SHADER_SNAPSHOT_PREVIOUS_CURSOR_STYLE").is_some() {
        snapshot_cursor_style("PAR_TERM_SHADER_SNAPSHOT_PREVIOUS_CURSOR_STYLE")
    } else {
        snapshot_cursor_style("PAR_TERM_SHADER_SNAPSHOT_CURSOR_STYLE")
    }
}

/// `PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR=r,g,b` (0-255) replaces the default
/// `cursor_shader_color` (white).
fn snapshot_cursor_shader_color(default: [u8; 3]) -> [u8; 3] {
    let Some(spec) = std::env::var("PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR").ok() else {
        return default;
    };
    spec.split(',')
        .map(|part| {
            part.trim()
                .parse()
                .expect("PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR components must be u8")
        })
        .collect::<Vec<u8>>()
        .try_into()
        .expect("PAR_TERM_SHADER_SNAPSHOT_CURSOR_SHADER_COLOR must have exactly 3 components")
}

/// `PAR_TERM_SHADER_SNAPSHOT_UNIFORMS=key=value,...` replaces resolved control defaults.
/// Each value is parsed as the type the shader already declares for that uniform.
fn apply_uniform_overrides(uniforms: &mut BTreeMap<String, ShaderUniformValue>) {
    let spec = std::env::var("PAR_TERM_SHADER_SNAPSHOT_UNIFORMS").unwrap_or_default();
    for assignment in spec.split(',').filter(|a| !a.is_empty()) {
        let (key, value) = assignment.split_once('=').unwrap_or_else(|| {
            panic!("PAR_TERM_SHADER_SNAPSHOT_UNIFORMS entries are key=value, got {assignment:?}")
        });
        let existing = uniforms.get_mut(key).unwrap_or_else(|| {
            panic!("PAR_TERM_SHADER_SNAPSHOT_UNIFORMS names no declared uniform: {key}")
        });
        *existing = match existing {
            ShaderUniformValue::Float(_) => {
                ShaderUniformValue::Float(value.parse().unwrap_or_else(|_| {
                    panic!("PAR_TERM_SHADER_SNAPSHOT_UNIFORMS: {key} must be an f32")
                }))
            }
            ShaderUniformValue::Int(_) => {
                ShaderUniformValue::Int(value.parse().unwrap_or_else(|_| {
                    panic!("PAR_TERM_SHADER_SNAPSHOT_UNIFORMS: {key} must be an i32")
                }))
            }
            ShaderUniformValue::Bool(_) => {
                ShaderUniformValue::Bool(value.parse().unwrap_or_else(|_| {
                    panic!("PAR_TERM_SHADER_SNAPSHOT_UNIFORMS: {key} must be a bool")
                }))
            }
            ShaderUniformValue::Color(_) | ShaderUniformValue::Vec2(_) => panic!(
                "PAR_TERM_SHADER_SNAPSHOT_UNIFORMS cannot override {key}: only float, int and bool controls are supported"
            ),
        };
    }
}

/// Mouse position in top-left window pixels, as production's \`set_mouse_position\` receives it.
const MOUSE_PX: [f32; 2] = [200.0, 120.0];

const CELL_WIDTH: f32 = 9.0;
const CELL_HEIGHT: f32 = 18.0;
const WINDOW_PADDING: f32 = 0.0;
const CURSOR_CURRENT: (usize, usize) = (20, 8);
const CURSOR_PREVIOUS: (usize, usize) = (12, 8);
const CURSOR_COLOR: [f32; 4] = [0.6, 1.0, 0.6, 1.0];
const CURSOR_CHANGE_AGE: f32 = 0.12;
const KEY_PRESS_TIME: f32 = I_TIME - 0.2;
const COMMAND_EVENT_TIME: f32 = I_TIME - 0.5;

/// `PAR_TERM_SHADER_SNAPSHOT_CURSOR_CHANGE_AGE` overrides the seconds since the cursor
/// last moved or changed style.
fn cursor_change_age() -> f32 {
    std::env::var("PAR_TERM_SHADER_SNAPSHOT_CURSOR_CHANGE_AGE")
        .ok()
        .map(|s| {
            s.parse()
                .expect("PAR_TERM_SHADER_SNAPSHOT_CURSOR_CHANGE_AGE must be an f32")
        })
        .unwrap_or(CURSOR_CHANGE_AGE)
}

/// Progress [state=normal, percent, isActive, activeCount].
const PROGRESS: [f32; 4] = [1.0, 0.5, 1.0, 1.0];
/// Command [state=running, exitCode, running].
const COMMAND: [f32; 3] = [1.0, 0.0, 1.0];
/// Focused pane = top half of the window, as a top-left-origin \`PaneViewport\` [x, y, w, h].
const FOCUSED_VIEWPORT: [f32; 4] = [0.0, 0.0, WIDTH as f32, HEIGHT as f32 / 2.0];

/// A pixel counts as changed when any channel differs by more than this.
const DIFF_THRESHOLD: u8 = 2;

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

fn repo_shaders_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../shaders")
}

/// Production resolves relative texture paths onto the user's installed shaders
/// directory; point them at the repository copy instead.
fn rebase_to_repo(path: &Path, repo_shaders: &Path) -> PathBuf {
    match path.strip_prefix(Config::shaders_dir()) {
        Ok(rel) => repo_shaders.join(rel),
        Err(_) => path.to_path_buf(),
    }
}

/// Mirror of \`Renderer::update_shader_focused_pane\` (renderer/shaders/shared.rs:101-110):
/// top-left viewport to bottom-left-origin pixels.
fn focused_pane_bottom_left(viewport: [f32; 4], window_height: f32) -> [f32; 4] {
    let [x, y, w, h] = viewport;
    [x, window_height - (y + h), w, h]
}

/// Synthetic, vertically asymmetric terminal content, row 0 = top of the screen
/// (the memory orientation of the terminal render target). Transparent background,
/// an opaque bright block in the top-left quadrant, and text-like stripes in the top
/// four cell rows on the right.
fn terminal_content_rgba(width: u32, height: u32) -> Vec<u8> {
    let mut pixels = vec![0u8; (width * height * 4) as usize];
    let mut fill = |x0: u32, y0: u32, x1: u32, y1: u32, rgba: [u8; 4]| {
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * width + x) * 4) as usize;
                pixels[i..i + 4].copy_from_slice(&rgba);
            }
        }
    };
    fill(40, 30, 280, 170, [255, 200, 40, 255]);
    for row in 0..4u32 {
        let y = row * CELL_HEIGHT as u32 + 6;
        let x_end = 600 - row * 60;
        fill(300, y, x_end, y + 6, [235, 235, 235, 255]);
    }
    pixels
}

/// Mirror of \`CustomShaderRenderer::create_intermediate_texture\` (textures.rs:334-357)
/// plus \`COPY_DST\`, which production lacks because it renders into the texture.
fn upload_terminal_content(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    width: u32,
    height: u32,
) -> (wgpu::Texture, wgpu::TextureView) {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Snapshot Terminal Content"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &terminal_content_rgba(width, height),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        size,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    (texture, view)
}

fn build_renderer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    shader_path: &Path,
    width: u32,
    height: u32,
) -> Result<CustomShaderRenderer, String> {
    let source = std::fs::read_to_string(shader_path).map_err(|e| format!("read: {e}"))?;
    let repo_shaders = repo_shaders_dir();
    let config = Config::default();
    let is_cursor = shader_path
        .file_stem()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.starts_with("cursor_"));

    let mut renderer = if is_cursor {
        // Mirrors renderer/shaders/cursor.rs init_cursor_shader: no channels, no
        // cubemap, no custom uniforms, full content always on.
        let resolved = resolve_cursor_shader_config(
            None,
            parse_cursor_shader_metadata(&source).as_ref(),
            &config,
        );
        let mut renderer = CustomShaderRenderer::new(
            device,
            queue,
            CustomShaderRendererConfig {
                surface_format: FORMAT,
                shader_path,
                width,
                height,
                animation_enabled: false,
                animation_speed: 1.0,
                window_opacity: WINDOW_OPACITY,
                full_content_mode: true,
                channel_paths: &[None, None, None, None],
                cubemap_path: None,
                custom_uniforms: &Default::default(),
                background_channel0_blend_mode: par_term_config::ShaderBackgroundBlendMode::Replace,
            },
        )
        .map_err(|e| format!("{e:#}"))?;
        renderer.update_cursor_shader_config(
            snapshot_cursor_shader_color(resolved.cursor_color),
            resolved.trail_duration,
            resolved.glow_radius * SCALE_FACTOR,
            resolved.glow_intensity,
        );
        renderer
    } else {
        let mut resolved =
            resolve_shader_config(None, parse_shader_metadata(&source).as_ref(), &config);
        apply_uniform_overrides(&mut resolved.custom_uniforms);
        let channel_paths = [
            &resolved.channel0,
            &resolved.channel1,
            &resolved.channel2,
            &resolved.channel3,
        ]
        .map(|p| p.as_deref().map(|p| rebase_to_repo(p, &repo_shaders)));
        let cubemap = resolved
            .cubemap_path()
            .map(|p| rebase_to_repo(p, &repo_shaders));
        let mut renderer = CustomShaderRenderer::new(
            device,
            queue,
            CustomShaderRendererConfig {
                surface_format: FORMAT,
                shader_path,
                width,
                height,
                animation_enabled: false,
                animation_speed: 1.0,
                window_opacity: WINDOW_OPACITY,
                full_content_mode: resolved.full_content,
                channel_paths: &channel_paths,
                cubemap_path: cubemap.as_deref(),
                custom_uniforms: &resolved.custom_uniforms,
                background_channel0_blend_mode: resolved.background_channel0_blend_mode,
            },
        )
        .map_err(|e| format!("{e:#}"))?;
        renderer.set_auto_dim_under_text(resolved.auto_dim_under_text, resolved.auto_dim_strength);
        let cursor = resolve_cursor_shader_config(None, None, &config);
        renderer.update_cursor_shader_config(
            cursor.cursor_color,
            cursor.trail_duration,
            cursor.glow_radius * SCALE_FACTOR,
            cursor.glow_intensity,
        );
        renderer
    };

    renderer.update_cell_dimensions(CELL_WIDTH, CELL_HEIGHT, WINDOW_PADDING);
    renderer.set_scale_factor(SCALE_FACTOR);
    renderer.set_mouse_position(MOUSE_PX[0], MOUSE_PX[1]);
    renderer.update_cursor(
        CURSOR_PREVIOUS.0,
        CURSOR_PREVIOUS.1,
        1.0,
        CURSOR_COLOR,
        snapshot_previous_cursor_style(),
    );
    renderer.update_cursor(
        CURSOR_CURRENT.0,
        CURSOR_CURRENT.1,
        1.0,
        CURSOR_COLOR,
        snapshot_cursor_style("PAR_TERM_SHADER_SNAPSHOT_CURSOR_STYLE"),
    );
    renderer.update_progress(PROGRESS[0], PROGRESS[1], PROGRESS[2], PROGRESS[3]);
    renderer.update_command_status(COMMAND[0], COMMAND[1], COMMAND[2]);
    let viewport = if (width, height) == (WIDTH, HEIGHT) {
        FOCUSED_VIEWPORT
    } else {
        [0.0, 0.0, width as f32, height as f32 / 2.0]
    };
    let pane = focused_pane_bottom_left(viewport, height as f32);
    renderer.update_focused_pane(pane[0], pane[1], pane[2], pane[3]);
    renderer.set_brightness(BRIGHTNESS);

    // Setters stamp event times from the wall clock (0.0 with animation off); pin them.
    let shift = snapshot_time() - I_TIME;
    renderer.cursor_change_time = snapshot_time() - cursor_change_age();
    renderer.key_press_time = KEY_PRESS_TIME + shift;
    renderer.command_data[2] = COMMAND_EVENT_TIME + shift;
    renderer.frame_count = I_FRAME;
    renderer.current_frame_rate = FRAME_RATE;

    let (texture, view) = upload_terminal_content(device, queue, width, height);
    renderer.intermediate_texture = texture;
    renderer.intermediate_texture_view = view;
    renderer.recreate_bind_group(device);
    Ok(renderer)
}

fn write_uniforms(queue: &wgpu::Queue, renderer: &CustomShaderRenderer) {
    let mut uniforms = renderer.build_uniforms(snapshot_time(), I_TIME_DELTA, true);
    uniforms.date = I_DATE;
    queue.write_buffer(
        &renderer.uniform_buffer,
        0,
        bytemuck::cast_slice(&[uniforms]),
    );
    let controls = CustomShaderControlUniforms::from_controls(
        &renderer.custom_controls,
        &renderer.custom_uniform_values,
    );
    queue.write_buffer(
        &renderer.custom_uniform_buffer,
        0,
        bytemuck::cast_slice(&[controls]),
    );
}

/// Mirror of the pass in CustomShaderRenderer::render_with_clear_color (mod.rs).
fn encode_pass(
    encoder: &mut wgpu::CommandEncoder,
    renderer: &CustomShaderRenderer,
    target_view: &wgpu::TextureView,
    timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("Snapshot Render Pass"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target_view,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
            depth_slice: None,
        })],
        depth_stencil_attachment: None,
        timestamp_writes,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(&renderer.pipeline);
    pass.set_bind_group(0, &renderer.bind_group, &[]);
    pass.draw(0..4, 0..1);
}

fn render_to_rgba(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &CustomShaderRenderer,
) -> Result<Vec<u8>, String> {
    write_uniforms(queue, renderer);

    let size = wgpu::Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Snapshot Target"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let bytes_per_row = WIDTH * 4;
    assert_eq!(bytes_per_row % wgpu::COPY_BYTES_PER_ROW_ALIGNMENT, 0);
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Snapshot Readback"),
        size: u64::from(bytes_per_row * HEIGHT),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("Snapshot Encoder"),
    });
    encode_pass(&mut encoder, renderer, &target_view, None);
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &target,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: Some(HEIGHT),
            },
        },
        size,
    );
    queue.submit(std::iter::once(encoder.finish()));

    let slice = readback.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    let timeout = std::time::Duration::from_secs(30);
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(timeout),
        })
        .map_err(|e| format!("GPU poll: {e:?}"))?;
    rx.recv_timeout(timeout)
        .map_err(|e| format!("map result: {e}"))?
        .map_err(|e| format!("map: {e:?}"))?;
    let data = slice
        .get_mapped_range()
        .map_err(|e| format!("mapped range: {e:?}"))?
        .to_vec();
    readback.unmap();
    Ok(data)
}

/// Renders one shader; every wgpu validation/internal error and panic becomes an \`Err\`.
fn snapshot_one(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    path: &Path,
) -> Result<Vec<u8>, String> {
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let renderer = build_renderer(device, queue, path, WIDTH, HEIGHT)?;
        render_to_rgba(device, queue, &renderer)
    }))
    .unwrap_or_else(|panic| {
        let msg = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown panic".to_string());
        Err(format!("panic: {msg}"))
    });
    let internal_err = block_on(internal.pop());
    let validation_err = block_on(validation.pop());
    match (validation_err.or(internal_err), result) {
        (Some(gpu_err), _) => Err(format!("wgpu: {gpu_err}")),
        (None, result) => result,
    }
}

fn diff_table(out_dir: &Path, baseline_dir: &Path, names: &[String]) -> String {
    let mut rows: Vec<String> = Vec::new();
    for name in names {
        let file = format!("{name}.png");
        let row = match (
            image::open(out_dir.join(&file)),
            image::open(baseline_dir.join(&file)),
        ) {
            (Ok(a), Ok(b)) => {
                let (a, b) = (a.to_rgba8(), b.to_rgba8());
                if a.dimensions() != b.dimensions() {
                    "SIZE-MISMATCH".to_string()
                } else {
                    let mut max = 0u8;
                    let mut changed = 0usize;
                    for (pa, pb) in a.pixels().zip(b.pixels()) {
                        let d = (0..4).map(|c| pa[c].abs_diff(pb[c])).max().unwrap_or(0);
                        max = max.max(d);
                        changed += usize::from(d > DIFF_THRESHOLD);
                    }
                    format!("{max:>8} {changed:>10}")
                }
            }
            (Err(_), _) => "NO-OUTPUT".to_string(),
            (_, Err(_)) => "NO-BASELINE".to_string(),
        };
        rows.push(format!("{name:<36} {row}"));
    }
    rows.sort();
    let mut table = format!(
        "{:<36} {:>8} {:>10}\n",
        "shader",
        "max_diff",
        format!("px>{DIFF_THRESHOLD}")
    );
    for row in rows {
        table.push_str(&row);
        table.push('\n');
    }
    table
}

const BENCH_WIDTH: u32 = 2560;
const BENCH_HEIGHT: u32 = 1600;
const BENCH_WARMUP_FRAMES: u32 = 10;

/// `PAR_TERM_SHADER_SNAPSHOT_BENCH=<frames>` switches the test to timing mode.
fn bench_frames() -> Option<u32> {
    std::env::var("PAR_TERM_SHADER_SNAPSHOT_BENCH")
        .ok()
        .map(|s| {
            let frames: u32 = s
                .parse()
                .expect("PAR_TERM_SHADER_SNAPSHOT_BENCH must be a frame count");
            assert!(frames > 0, "PAR_TERM_SHADER_SNAPSHOT_BENCH must be > 0");
            frames
        })
}

/// GPU timestamp query state; `None` means wall-clock fallback.
struct Timestamps {
    query_set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    period_ns: f64,
}

impl Timestamps {
    fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        let size = 2 * std::mem::size_of::<u64>() as u64;
        Self {
            query_set: device.create_query_set(&wgpu::QuerySetDescriptor {
                label: Some("Bench Timestamps"),
                ty: wgpu::QueryType::Timestamp,
                count: 2,
            }),
            resolve: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Bench Timestamp Resolve"),
                size,
                usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            readback: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Bench Timestamp Readback"),
                size,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }),
            period_ns: f64::from(queue.get_timestamp_period()),
        }
    }
}

fn wait_idle(device: &wgpu::Device) -> Result<(), String> {
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(std::time::Duration::from_secs(30)),
        })
        .map(|_| ())
        .map_err(|e| format!("GPU poll: {e:?}"))
}

/// Renders `frames` timed frames (after warm-up) at the bench size; returns per-frame
/// (GPU timestamp ms, wall-clock submit-to-idle ms).
fn bench_one(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    path: &Path,
    frames: u32,
    timestamps: Option<&Timestamps>,
) -> Result<Vec<(Option<f64>, f64)>, String> {
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let internal = device.push_error_scope(wgpu::ErrorFilter::Internal);
    let result = catch_unwind(AssertUnwindSafe(
        || -> Result<Vec<(Option<f64>, f64)>, String> {
            let renderer = build_renderer(device, queue, path, BENCH_WIDTH, BENCH_HEIGHT)?;
            write_uniforms(queue, &renderer);
            let target = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Bench Target"),
                size: wgpu::Extent3d {
                    width: BENCH_WIDTH,
                    height: BENCH_HEIGHT,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
            let mut samples = Vec::with_capacity(frames as usize);
            for frame in 0..BENCH_WARMUP_FRAMES + frames {
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("Bench Encoder"),
                });
                let writes = timestamps.map(|ts| wgpu::RenderPassTimestampWrites {
                    query_set: &ts.query_set,
                    beginning_of_pass_write_index: Some(0),
                    end_of_pass_write_index: Some(1),
                });
                encode_pass(&mut encoder, &renderer, &target_view, writes);
                if let Some(ts) = timestamps {
                    encoder.resolve_query_set(&ts.query_set, 0..2, &ts.resolve, 0);
                    encoder.copy_buffer_to_buffer(
                        &ts.resolve,
                        0,
                        &ts.readback,
                        0,
                        ts.resolve.size(),
                    );
                }
                let start = std::time::Instant::now();
                queue.submit(std::iter::once(encoder.finish()));
                let gpu_ms = if let Some(ts) = timestamps {
                    let slice = ts.readback.slice(..);
                    let (tx, rx) = std::sync::mpsc::channel();
                    slice.map_async(wgpu::MapMode::Read, move |result| {
                        let _ = tx.send(result);
                    });
                    wait_idle(device)?;
                    rx.recv_timeout(std::time::Duration::from_secs(30))
                        .map_err(|e| format!("map result: {e}"))?
                        .map_err(|e| format!("map: {e:?}"))?;
                    let ticks: [u64; 2] = {
                        let data = slice
                            .get_mapped_range()
                            .map_err(|e| format!("mapped range: {e:?}"))?;
                        let ticks: &[u64] = bytemuck::cast_slice(&data);
                        [ticks[0], ticks[1]]
                    };
                    ts.readback.unmap();
                    Some((ticks[1] as f64 - ticks[0] as f64) * ts.period_ns / 1.0e6)
                } else {
                    wait_idle(device)?;
                    None
                };
                let wall_ms = start.elapsed().as_secs_f64() * 1.0e3;
                if frame >= BENCH_WARMUP_FRAMES {
                    samples.push((gpu_ms, wall_ms));
                }
            }
            Ok(samples)
        },
    ))
    .unwrap_or_else(|panic| {
        let msg = panic
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_else(|| "unknown panic".to_string());
        Err(format!("panic: {msg}"))
    });
    let internal_err = block_on(internal.pop());
    let validation_err = block_on(validation.pop());
    match (validation_err.or(internal_err), result) {
        (Some(gpu_err), _) => Err(format!("wgpu: {gpu_err}")),
        (None, result) => result,
    }
}

/// Nearest-rank percentile of an ascending-sorted slice.
fn percentile(sorted: &[f64], p: f64) -> f64 {
    let rank = ((p / 100.0) * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn run_bench(adapter: &wgpu::Adapter, shaders: &[PathBuf], out_dir: &Path, frames: u32) {
    let timestamp_supported = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
    let required_features = if timestamp_supported {
        wgpu::Features::TIMESTAMP_QUERY
    } else {
        wgpu::Features::empty()
    };
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Shader Bench Device"),
        required_features,
        ..Default::default()
    }))
    .expect("headless wgpu device");
    let timestamps = timestamp_supported.then(|| Timestamps::new(&device, &queue));
    let method = if timestamps.is_some() {
        "gpu-timestamp"
    } else {
        "wall-clock"
    };

    let mut report = format!(
        "# {BENCH_WIDTH}x{BENCH_HEIGHT}, {frames} frames after {BENCH_WARMUP_FRAMES} warm-up, iTime={}, timestamps={method}, adapter={:?} ({:?})\n\
         # gpu_* = render-pass timestamp delta; wall_* = submit to device idle; ts_nonpos = frames whose timestamp delta was <= 0\n\
         {:<36} {:>10} {:>10} {:>10} {:>10} {:>8}\n",
        snapshot_time(),
        adapter.get_info().name,
        adapter.get_info().backend,
        "shader",
        "gpu_med",
        "gpu_p90",
        "wall_med",
        "wall_p90",
        "ts_nonpos"
    );
    for path in shaders {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        let row = match bench_one(&device, &queue, path, frames, timestamps.as_ref()) {
            Ok(samples) => {
                let mut wall: Vec<f64> = samples.iter().map(|s| s.1).collect();
                wall.sort_by(f64::total_cmp);
                let mut gpu: Vec<f64> = samples.iter().filter_map(|s| s.0).collect();
                gpu.sort_by(f64::total_cmp);
                let zeros = gpu.iter().filter(|&&ms| ms <= 0.0).count();
                let (gpu_med, gpu_p90) = if gpu.is_empty() {
                    ("-".to_string(), "-".to_string())
                } else {
                    (
                        format!("{:.3}", percentile(&gpu, 50.0)),
                        format!("{:.3}", percentile(&gpu, 90.0)),
                    )
                };
                format!(
                    "{name:<36} {gpu_med:>10} {gpu_p90:>10} {:>10.3} {:>10.3} {zeros:>8}",
                    percentile(&wall, 50.0),
                    percentile(&wall, 90.0)
                )
            }
            Err(reason) => format!("{name:<36} FAILED {}", reason.lines().next().unwrap_or("")),
        };
        println!("{row}");
        report.push_str(&row);
        report.push('\n');
    }
    print!("{report}");
    std::fs::write(out_dir.join("bench.txt"), &report).expect("write bench.txt");
}

#[test]
#[ignore = "renders every bundled shader on the GPU; set PAR_TERM_SHADER_SNAPSHOT_DIR"]
fn shader_snapshot_all_bundled_shaders() {
    let Some(out_dir) = std::env::var_os("PAR_TERM_SHADER_SNAPSHOT_DIR").map(PathBuf::from) else {
        println!("PAR_TERM_SHADER_SNAPSHOT_DIR is unset; skipping shader snapshots");
        return;
    };
    std::fs::create_dir_all(&out_dir).expect("create snapshot output dir");

    // `PAR_TERM_SHADER_SNAPSHOT_ONLY=<stem>` renders a single shader.
    let only = std::env::var_os("PAR_TERM_SHADER_SNAPSHOT_ONLY");
    let mut shaders: Vec<PathBuf> = std::fs::read_dir(repo_shaders_dir())
        .expect("read shaders dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|ext| ext == "glsl"))
        .filter(|p| {
            only.as_ref()
                .is_none_or(|name| p.file_stem() == Some(name.as_os_str()))
        })
        .collect();
    shaders.sort();

    let instance = wgpu::Instance::default();
    let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::default(),
        compatible_surface: None,
        force_fallback_adapter: false,
        apply_limit_buckets: false,
    }))
    .expect("headless wgpu adapter");
    if let Some(frames) = bench_frames() {
        run_bench(&adapter, &shaders, &out_dir, frames);
        return;
    }
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some("Shader Snapshot Device"),
        ..Default::default()
    }))
    .expect("headless wgpu device");
    println!(
        "adapter: {:?} ({:?})",
        adapter.get_info().name,
        adapter.get_info().backend
    );

    let mut rendered: Vec<String> = Vec::new();
    let mut failed: Vec<(String, String)> = Vec::new();
    for path in &shaders {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
            .to_string();
        match snapshot_one(&device, &queue, path).and_then(|rgba| {
            image::save_buffer(
                out_dir.join(format!("{name}.png")),
                &rgba,
                WIDTH,
                HEIGHT,
                image::ColorType::Rgba8,
            )
            .map_err(|e| format!("png: {e}"))
        }) {
            Ok(()) => rendered.push(name),
            Err(reason) => {
                println!("FAILED {name}: {reason}");
                failed.push((name, reason));
            }
        }
    }

    if let Some(baseline) = std::env::var_os("PAR_TERM_SHADER_SNAPSHOT_BASELINE") {
        let table = diff_table(&out_dir, Path::new(&baseline), &rendered);
        println!("{table}");
        std::fs::write(out_dir.join("diff.txt"), &table).expect("write diff.txt");
    }

    println!(
        "shader snapshots: {} found, {} rendered, {} failed -> {}",
        shaders.len(),
        rendered.len(),
        failed.len(),
        out_dir.display()
    );
    for (name, reason) in &failed {
        println!("  {name}: {}", reason.lines().next().unwrap_or(""));
    }
    assert!(!rendered.is_empty(), "no shader rendered");
}
