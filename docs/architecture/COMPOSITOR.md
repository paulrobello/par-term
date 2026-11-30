# Compositor and Custom Shader System

This document describes how par-term's GPU compositor handles rendering layers, transparency, and custom shader effects. It provides guidance for writing custom GLSL shaders that integrate with the terminal's rendering pipeline.

## Table of Contents

- [Overview](#overview)
- [Compositor Architecture](#compositor-architecture)
  - [Render Layer Stack](#render-layer-stack)
  - [Render Order](#render-order)
- [Transparency and Alpha Compositing](#transparency-and-alpha-compositing)
  - [macOS Metal Layer Configuration](#macos-metal-layer-configuration)
  - [Alpha Flow Through Pipeline](#alpha-flow-through-pipeline)
- [Custom Shader System](#custom-shader-system)
  - [Shader Location](#shader-location)
  - [Shader Format](#shader-format)
  - [Available Uniforms](#available-uniforms)
  - [Shader Modes](#shader-modes)
- [Writing Custom Shaders](#writing-custom-shaders)
  - [Basic Structure](#basic-structure)
  - [Background-Only Mode](#background-only-mode)
  - [Full Content Mode](#full-content-mode)
- [Example Shaders](#example-shaders)
  - [Static Gradient Background](#static-gradient-background)
  - [Animated Water Distortion](#animated-water-distortion)
  - [CRT Retro Effect](#crt-retro-effect)
  - [Bloom/Glow Effect](#bloomglow-effect)
  - [Negative Color Inversion](#negative-color-inversion)
- [Configuration](#configuration)
- [Troubleshooting](#troubleshooting)
- [Related Documentation](#related-documentation)

## Overview

Par-term uses a GPU-accelerated compositor built on wgpu (Vulkan/Metal/DirectX 12) that manages multiple render layers. The compositor supports:

- **Background images** with various display modes (fit, fill, stretch, tile, center)
- **Background shaders** for animated backgrounds and post-processing effects
- **Cursor shaders** for cursor-specific effects (trails, glows, ripples)
- **Per-pixel transparency** for window transparency effects
- **Sixel/iTerm2/Kitty graphics** inline image rendering
- **Settings UI overlay** via egui

The custom shader system is compatible with Ghostty/Shadertoy-style GLSL shaders, making it easy to adapt existing shader code. Both background and cursor shaders share the same uniform interface and can be enabled independently.

## Compositor Architecture

### Render Layer Stack

The compositor renders content in a specific order from bottom to top:

```mermaid
graph TB
    subgraph "Compositor Layer Stack"
        L0[Background Image Layer<br/>Optional background image]
        L1[Terminal Content Layer<br/>Cell Backgrounds + Text + Cursor]
        L2[Inline Graphics Layer<br/>Sixel/iTerm2/Kitty Images]
        L3[Overlay Layer<br/>Dividers + Pane Titles + Visual Bell + Focus]
        L4[Background Shader Layer<br/>Post-processing Effects]
        L5[Cursor Shader Layer<br/>Cursor Trails + Glows]
        L6[UI Layer<br/>egui Settings Panel]
    end

    L0 --> L1
    L1 --> L2
    L2 --> L3
    L3 --> L4
    L4 --> L5
    L5 --> L6


    classDef database fill:#1a237e,stroke:#3f51b5,stroke-width:2px,color:#ffffff
    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef external fill:#4a148c,stroke:#9c27b0,stroke-width:2px,color:#ffffff
    classDef neutral fill:#37474f,stroke:#78909c,stroke-width:2px,color:#ffffff
    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:3px,color:#ffffff
    classDef warning fill:#ff6f00,stroke:#ffa726,stroke-width:2px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff

    class L0 database
    class L1 data
    class L2 external
    class L3 neutral
    class L4 primary
    class L5 warning
    class L6 active
```

> **Note:** Par-term supports two independent custom shaders: a **background shader** for post-processing effects and a **cursor shader** for cursor-specific effects (trails, glows). In background-only mode (the default), the background shader generates a background effect and terminal content is composited cleanly on top of it. In full-content mode, or whenever the cursor shader is active, terminal content (cells, inline graphics, overlays) is first rendered to an intermediate texture, then processed by the background shader (if enabled), then by the cursor shader (if enabled), so the shader effect applies to the complete terminal content. The egui UI layer is always rendered after all shaders to remain unaffected.
>
> **Scrollbars** are rendered within the terminal content phase — in the same render pass as their pane's cells, at the end of `draw_prepared_panes` — not as a separate overlay pass. Each pane owns a scrollbar slot, updated by `Renderer::update_pane_scrollbar` before that pane is prepared.

### Render Order

The rendering pipeline executes in this sequence. All content first renders to a target (surface or intermediate texture), then shaders process it, and finally egui overlays the UI:

Rendering a frame's panes is two-phase (ARC-004). `Renderer::prepare_and_draw_panes` first sizes the shared instance buffers for the whole frame (`begin_pane_batch`), then calls `CellRenderer::prepare_pane` once per pane — the `&mut self` work: building that pane's slice of the instance buffers, updating its scrollbar slot, and preparing its background-image bind group — and finally calls `CellRenderer::draw_prepared_panes` once. That draw phase is `&self`: it opens **one** command encoder, runs one render pass per pane so each keeps its own scissor rect, and ends in a **single `queue.submit` for the whole frame**. Pane submits per frame therefore went from N to 1.

The steps below name the two phases rather than `render_pane_to_view`. That function still exists as a convenience wrapper over the same pair for callers that render a single pane on its own; multi-pane frames drive the phases directly so they can share one encoder.

```mermaid
sequenceDiagram
    participant Renderer as Renderer
    participant CR as CellRenderer
    participant BSR as Background Shader
    participant CSR as Cursor Shader
    participant GR as GraphicsRenderer
    participant Egui as egui Renderer
    participant Surface as Surface Texture

    Renderer->>Renderer: Check shader configuration

    alt Full Content Mode (Background Shader)
        Note over Renderer: Terminal content rendered to shader's intermediate texture first
        Renderer->>CR: prepare_pane(i) for each pane
        Renderer->>CR: draw_prepared_panes(shader_intermediate)
        CR->>CR: One pass per pane, 3-phase: bgs -> text -> cursor overlays; one submit
        Renderer->>GR: render_pane_sixel_graphics(shader_intermediate)
        GR->>CR: Overlay graphics (LoadOp::Load)
        Renderer->>BSR: render_with_clear_color(content_view)
        BSR->>BSR: Process terminal content via iChannel4
    else Background Shader Only (Background Mode)
        Note over Renderer: Shader generates background, content composited on top
        Note over Renderer,CR: With auto_dim_under_text the panes are drawn twice — once into<br/>the shader intermediate as a content mask, then again below. That is<br/>the one configuration costing two pane submits per frame, not one.
        Renderer->>BSR: render_with_clear_color(content_view)
        BSR->>BSR: Generate background effect to content_view
        Renderer->>CR: prepare_pane(i) for each pane
        Renderer->>CR: draw_prepared_panes(content_view)
        CR->>CR: One pass per pane, 3-phase: bgs -> text -> cursor overlays (LoadOp::Load); one submit
        Renderer->>GR: render_pane_sixel_graphics(content_view)
        GR->>CR: Overlay graphics (LoadOp::Load)
    else Cursor Shader Only
        Note over Renderer: Content to cursor intermediate, then cursor shader to surface
        Renderer->>Renderer: Clear cursor intermediate with full-opacity background
        Renderer->>CR: prepare_pane(i) for each pane
        Renderer->>CR: draw_prepared_panes(cursor_intermediate)
        CR->>CR: One pass per pane, 3-phase: bgs -> text -> cursor overlays; one submit
        Renderer->>GR: render_pane_sixel_graphics(cursor_intermediate)
        GR->>CR: Overlay graphics (LoadOp::Load)
        Note over Renderer: Dividers, pane titles, visual bell, focus indicator to cursor intermediate
        Renderer->>CSR: render(surface_view, apply_opacity=true)
        CSR->>Surface: Apply cursor shader effect with final opacity
    else Both Shaders Enabled
        Note over Renderer: Background shader to cursor intermediate, cursor shader to surface
        Renderer->>BSR: render_with_clear_color(cursor_intermediate, apply_opacity=false)
        BSR->>BSR: Apply background shader (chain mode, no opacity)
        Renderer->>CR: prepare_pane(i) for each pane
        Renderer->>CR: draw_prepared_panes(cursor_intermediate)
        CR->>CR: One pass per pane, 3-phase: bgs -> text -> cursor overlays (LoadOp::Load); one submit
        Renderer->>GR: render_pane_sixel_graphics(cursor_intermediate)
        GR->>CR: Overlay graphics (LoadOp::Load)
        Note over Renderer: Dividers, pane titles, visual bell, focus indicator to cursor intermediate
        Renderer->>CSR: render(surface_view, apply_opacity=true)
        CSR->>Surface: Apply cursor shader effect with final opacity
    else No Shaders
        Note over Renderer: Direct rendering to surface
        Renderer->>CR: prepare_pane(i) for each pane
        Renderer->>CR: draw_prepared_panes(surface)
        CR->>Surface: One pass per pane, 3-phase: bgs -> text -> cursor overlays; one submit
        Renderer->>GR: render_pane_sixel_graphics(surface)
        GR->>Surface: Overlay graphics (LoadOp::Load)
    end

    Note over Renderer: Dividers, pane titles, visual bell, focus indicator

    opt Settings UI Open
        Renderer->>Egui: render(surface, egui_output)
        Egui->>Surface: Overlay UI (LoadOp::Load)
    end

    Renderer->>CR: render_opaque_alpha(surface)
    Renderer->>Surface: present()
```

The 3-phase draw ordering (`emit_three_phase_draw_calls`) ensures cursor overlays render on top of text:

1. **Phase 1**: Cell backgrounds (up to cursor_overlay_start)
2. **Phase 1b**: Separator/gutter overlays (if present)
3. **Phase 1c**: Cell-border outside fills ([CELL_BORDERS.md](../features/CELL_BORDERS.md))
4. **Phase 1d**: Cell-border strokes below text
5. **Phase 2**: Text glyphs (all text instances)
6. **Phase 2b**: Cell-border strokes above text (solid-pixel text quads)
7. **Phase 3**: Cursor overlays (beam/underline bars, hollow outlines)

## Transparency and Alpha Compositing

### macOS Metal Layer Configuration

On macOS, wgpu owns the CAMetalLayer: every `Surface::configure` rewrites the layer's opacity, display sync, and colorspace from the `SurfaceConfiguration`. par-term therefore sets these through the renderer, never by poking the layer directly (`par-term-render/src/cell_renderer/surface.rs`, `src/macos_metal.rs`):

- **Alpha mode**: `select_alpha_mode` picks `Opaque` when `window_opacity` is 1.0 (wgpu then sets `CAMetalLayer.opaque = true`). Otherwise it prefers `PreMultiplied`, then `PostMultiplied`, then `Auto`. `sync_alpha_mode_to_opacity` reconfigures the surface when opacity crosses 1.0.
- **Display sync**: follows the configured `VsyncMode` (`Immediate`, `Mailbox`, or `Fifo`, default `Fifo`), mapped to `wgpu::PresentMode`. Frame rates exceed the display refresh rate only with `Immediate`.
- **Colorspace**: `configure_surface` is the single entry point for `Surface::configure`. It re-tags the layer as sRGB after each configure, because wgpu resets the colorspace to nil.
- **Titlebar**: `set_window_background_for_translucency` in `src/macos_metal.rs` keeps the NSWindow background clear while translucent and installs an opaque backing bar under the titlebar, so the content area stays see-through.

This configuration ensures:
- Alpha values written by shaders control window transparency
- The desktop shows through transparent pixels
- An opaque window is drawn directly by macOS, without blending against what sits behind it

### Alpha Flow Through Pipeline

The alpha channel flows through the compositor as follows:

```mermaid
graph LR
    subgraph "Alpha Pipeline"
        Shader[Shader Output<br/>fragColor.a]
        Wrapper[Wrapper Code<br/>iOpacity / iTextOpacity]
        Blend[Premultiplied Alpha<br/>Blending]
        Surface[Surface Texture]
        Compositor[OS Compositor]
    end

    Shader --> Wrapper
    Wrapper --> Blend
    Blend --> Surface
    Surface --> Compositor


    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:2px,color:#ffffff
    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef external fill:#4a148c,stroke:#9c27b0,stroke-width:2px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff
    classDef neutral fill:#37474f,stroke:#78909c,stroke-width:2px,color:#ffffff

    class Shader primary
    class Wrapper data
    class Blend external
    class Surface active
    class Compositor neutral
```

**Key points:**

- **`iOpacity`**: Window opacity applied to background pixels
- **`iTextOpacity`**: Text opacity applied to text pixels
- **Premultiplied alpha blending**: Used throughout the pipeline
- **Final alpha determines transparency**: `alpha = 1.0` is opaque, `alpha = 0.0` is fully transparent

## Custom Shader System

Par-term supports two independent shader systems that can be enabled separately or together:

1. **Background Shaders** (`custom_shader`): Post-processing effects applied to the entire terminal
2. **Cursor Shaders** (`cursor_shader`): Visual effects that follow the cursor

Both use the same GLSL format and share uniforms.

### Shader Location

Custom shaders are stored in the par-term configuration directory:

| Platform | Path |
|----------|------|
| macOS/Linux | `~/.config/par-term/shaders/` |
| Windows | `%APPDATA%\par-term\shaders\` |

The shaders directory is created automatically when par-term starts.

### Shader Format

Par-term uses **Ghostty/Shadertoy-style GLSL shaders**. Each shader must define a `mainImage` function:

```glsl
void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    // Your shader code here
    fragColor = vec4(1.0, 0.0, 0.0, 1.0);  // Red output
}
```

The shader is automatically wrapped with the necessary boilerplate for uniforms, samplers, and vertex shader code.

### Available Uniforms

Par-term provides a comprehensive set of Shadertoy-compatible uniforms:

#### Standard Shadertoy Uniforms

| Uniform | Type | Description |
|---------|------|-------------|
| `iResolution` | `vec2` | Viewport resolution in pixels (`xy` = width, height). Note: par-term splits Shadertoy's `vec3` into `vec2 iResolution` plus a separate `iResolutionZ` uniform — shaders ported from Shadertoy that read `iResolution.z` must use `iResolutionZ` instead |
| `iResolutionZ` | `float` | Pixel aspect ratio (usually 1.0). Companion to `iResolution`; replaces Shadertoy's `iResolution.z` |
| `iTime` | `float` | Time in seconds since shader started (animated) |
| `iTimeDelta` | `float` | Time since last frame in seconds |
| `iFrame` | `float` | Frame counter (increments each frame) |
| `iFrameRate` | `float` | Current frame rate in FPS |
| `iMouse` | `vec4` | Mouse state (see below) |
| `iDate` | `vec4` | Date/time (year, month 0-11, day 1-31, seconds since midnight) |
| `iChannel0` | `sampler2D` | User texture channel 0 (Shadertoy compatible) |
| `iChannel1` | `sampler2D` | User texture channel 1 |
| `iChannel2` | `sampler2D` | User texture channel 2 |
| `iChannel3` | `sampler2D` | User texture channel 3 |
| `iChannel4` | `sampler2D` | Terminal content texture (par-term specific) |
| `iChannelResolution[0-4]` | `vec3` | Channel resolutions `[width, height, 1.0]` (backed by std140-aligned vec4 uniforms) |
| `iCubemap` | `samplerCube` | Cubemap texture for environment mapping |
| `iCubemapResolution` | `vec4` | Cubemap face size `[size, size, 1.0, 0.0]` |

#### iMouse Behavior

The `iMouse` uniform follows Shadertoy conventions with Y-axis flipped to bottom-left origin:

- **xy**: Current mouse position in pixels when left button is held, otherwise last drag position
- **z**: Click X position (positive when button down, negative when released)
- **w**: Click Y position (positive when button down, negative when released)

Example usage:
```glsl
void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord / iResolution.xy;

    // Check if mouse is being dragged
    if (iMouse.z > 0.0) {
        // Draw circle at mouse position
        float dist = length(fragCoord - iMouse.xy);
        if (dist < 20.0) {
            fragColor = vec4(1.0, 0.0, 0.0, 1.0);
            return;
        }
    }

    fragColor = texture(iChannel4, uv);
}
```

#### Par-term Specific Uniforms

| Uniform | Type | Description |
|---------|------|-------------|
| `iOpacity` | `float` | Window opacity (0.0 - 1.0). Set to 0.0 in chain mode (when shader output feeds another shader) |
| `iTextOpacity` | `float` | Text opacity (0.0 - 1.0). Respects `keep_text_opaque` setting |
| `iBrightness` | `float` | Shader brightness multiplier (0.05 - 1.0). Default is 0.15 for readability |
| `iFullContent` | `float` | Full content mode flag (0.0 or 1.0) |
| `iBackgroundColor` | `vec4` | Solid background color `[R, G, B, A]` (0.0-1.0). When A > 0, solid color mode is active |
| `iTimeKeyPress` | `float` | Time when last key was pressed (same timebase as iTime) |
| `iProgress` | `vec4` | Progress bar state: `x` = state (0-4), `y` = percent (0-1), `z` = isActive (0/1), `w` = activeCount |
| `iCommand` | `vec4` | Command state: `x` = state (0=unknown, 1=running, 2=success, 3=failure), `y` = exit code, `z` = event time, `w` = running (0/1) |
| `iFocusedPane` | `vec4` | Focused pane bounds: `xy` = position (pixels, GLSL bottom-left origin), `zw` = size |
| `iScroll` | `vec4` | Scrollback context: `x` = offset, `y` = visible lines, `z` = scrollback lines, `w` = normalized depth |
| `iReadability` | `vec4` | Auto-dim options: `x` = auto-dim enabled (0/1), `y` = auto-dim strength (0.0 - 1.0). Driven by `custom_shader_auto_dim_under_text` and `custom_shader_auto_dim_strength` |
| `iBackgroundChannel` | `vec4` | Background-as-`iChannel0` options: `x` = blend mode. Also exposed as the `iBackgroundBlendMode` int define with `BACKGROUND_BLEND_*` constants |

#### Cursor Uniforms (Ghostty-Compatible)

These uniforms enable cursor trail and glow effects:

| Uniform | Type | Description |
|---------|------|-------------|
| `iCurrentCursor` | `vec4` | Current cursor: `xy` = top-left corner of the cursor rect in y-up pixels, `zw` = rect size (pixels), following the cursor style |
| `iPreviousCursor` | `vec4` | Previous cursor position and size |
| `iCurrentCursorColor` | `vec4` | Current cursor RGBA color |
| `iPreviousCursorColor` | `vec4` | Previous cursor RGBA color |
| `iTimeCursorChange` | `float` | Time when cursor last moved (same timebase as `iTime`) |
| `iCursorTrailDuration` | `float` | Trail animation duration in seconds |
| `iCursorGlowRadius` | `float` | Glow radius in pixels |
| `iCursorGlowIntensity` | `float` | Glow intensity (0.0 - 1.0) |
| `iCursorShaderColor` | `vec4` | User-configured cursor shader color |

### Shader Modes

Par-term supports two shader modes controlled by the `custom_shader_full_content` configuration option:

#### Background-Only Mode (Default)

In this mode (`iFullContent = 0.0`):

- Shader provides a **background** effect
- Terminal **text is composited cleanly on top** of shader output
- Text remains sharp and unaffected by shader distortions
- Best for animated backgrounds, gradients, and visual effects behind text

```mermaid
graph TB
    subgraph "Background-Only Mode"
        Shader[Shader Output<br/>Background Effect]
        Terminal[Terminal Content<br/>Text + Cell Colors]
        Composite[Compositor Logic]
        Output[Final Output]
    end

    Shader --> Composite
    Terminal --> Composite
    Composite --> Output


    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:2px,color:#ffffff
    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef external fill:#4a148c,stroke:#9c27b0,stroke-width:2px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff

    class Shader primary
    class Terminal data
    class Composite external
    class Output active
```

#### Full Content Mode

In this mode (`iFullContent = 1.0`):

- Shader receives **full terminal content** (text + background) via `iChannel4`
- Shader output is used **directly** - no automatic text compositing
- Enables text distortion, warping, color manipulation
- Best for CRT effects, underwater distortion, glitch effects

```mermaid
graph TB
    subgraph "Full Content Mode"
        Terminal[Terminal Content<br/>Text + Background]
        Shader[Shader Processing<br/>Distort / Transform]
        Output[Final Output<br/>Modified Content]
    end

    Terminal --> Shader
    Shader --> Output


    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:3px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff

    class Terminal data
    class Shader primary
    class Output active
```

## Writing Custom Shaders

### Basic Structure

Every shader follows this pattern:

```glsl
void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    // 1. Normalize coordinates to 0-1 range
    vec2 uv = fragCoord / iResolution.xy;

    // 2. Sample terminal content (iChannel4 in par-term)
    vec4 terminal = texture(iChannel4, uv);

    // 3. Apply your effect
    vec3 color = /* your effect */;

    // 4. Output with alpha
    fragColor = vec4(color, 1.0);
}
```

### Background-Only Mode

For background effects that preserve text readability:

```glsl
// Animated gradient background
void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec2 uv = fragCoord / iResolution.xy;

    // Create animated gradient
    float t = iTime * 0.5;
    vec3 color1 = vec3(0.1, 0.1, 0.3);  // Dark blue
    vec3 color2 = vec3(0.3, 0.1, 0.2);  // Dark purple

    float gradient = sin(uv.x * 3.14159 + t) * 0.5 + 0.5;
    vec3 bg = mix(color1, color2, gradient);

    // Output background color
    // The wrapper will composite text on top automatically
    fragColor = vec4(bg, 1.0);
}
```

### Full Content Mode

For effects that manipulate the entire terminal content:

```glsl
// Underwater distortion effect (requires full_content mode)
void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec2 uv = fragCoord / iResolution.xy;

    // Create wave distortion
    float wave = sin(uv.y * 20.0 + iTime * 2.0) * 0.01;
    vec2 distorted_uv = uv + vec2(wave, 0.0);

    // Sample distorted terminal content (iChannel4)
    vec4 color = texture(iChannel4, distorted_uv);

    // Apply blue tint
    color.rgb *= vec3(0.8, 0.9, 1.0);

    fragColor = color;
}
```

## Example Shaders

### Static Gradient Background

A simple diagonal gradient from dark blue to dark red:

```glsl
// gradient-background.glsl
void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec2 uv = fragCoord.xy / iResolution.xy;

    // Diagonal gradient factor
    float gradientFactor = (uv.x + uv.y) / 2.0;

    // Define colors
    vec3 startColor = vec3(0.1, 0.1, 0.5);  // Dark blue
    vec3 endColor = vec3(0.5, 0.1, 0.1);    // Dark red

    vec3 gradientColor = mix(startColor, endColor, gradientFactor);

    // Sample terminal to detect content
    vec4 terminal = texture(iChannel4, uv);

    // Blend: use terminal color where content exists
    float mask = 1.0 - step(0.5, dot(terminal.rgb, vec3(1.0)));
    vec3 blended = mix(terminal.rgb, gradientColor, mask);

    fragColor = vec4(blended, terminal.a);
}
```

### Animated Water Distortion

Caustic water effect that distorts terminal content (use with full content mode):

```glsl
// water.glsl
#define TAU 6.28318530718
#define MAX_ITER 6

void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec3 water_color = vec3(1.0) * 0.5;
    float time = iTime * 0.5 + 23.0;
    vec2 uv = fragCoord.xy / iResolution.xy;

    // Generate caustic pattern
    vec2 p = mod(uv * TAU, TAU) - 250.0;
    vec2 i = vec2(p);
    float c = 1.0;
    float inten = 0.005;

    for (int n = 0; n < MAX_ITER; n++) {
        float t = time * (1.0 - (3.5 / float(n + 1)));
        i = p + vec2(cos(t - i.x) + sin(t + i.y),
                     sin(t - i.y) + cos(t + i.x));
        c += 1.0 / length(vec2(p.x / (sin(i.x + t) / inten),
                               p.y / (cos(i.y + t) / inten)));
    }

    c /= float(MAX_ITER);
    c = 1.17 - pow(c, 1.4);
    vec3 color = vec3(pow(abs(c), 15.0));
    color = clamp((color + water_color) * 1.2, 0.0, 1.0);

    // Distort UV based on caustic
    vec2 tc = vec2(cos(c) - 0.75, sin(c) - 0.75) * 0.04;
    uv = clamp(uv + tc, 0.0, 1.0);

    fragColor = texture(iChannel4, uv);
    if (fragColor.a == 0.0) fragColor = vec4(1.0);
    fragColor *= vec4(color, 1.0);
}
```

### CRT Retro Effect

Classic CRT monitor simulation with curvature and scanlines (use with full content mode):

```glsl
// retro-terminal.glsl
float warp = 0.25;  // CRT curvature
float scan = 0.50;  // Scanline darkness

void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec2 uv = fragCoord / iResolution.xy;

    // Calculate distance from center (for curvature)
    vec2 dc = abs(0.5 - uv);
    dc *= dc;

    // Apply CRT warp
    uv.x -= 0.5;
    uv.x *= 1.0 + (dc.y * (0.3 * warp));
    uv.x += 0.5;
    uv.y -= 0.5;
    uv.y *= 1.0 + (dc.x * (0.4 * warp));
    uv.y += 0.5;

    // Black outside boundaries
    if (uv.y > 1.0 || uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0) {
        fragColor = vec4(0.0, 0.0, 0.0, 1.0);
    } else {
        // Apply scanline effect
        float apply = abs(sin(fragCoord.y) * 0.5 * scan);

        // Sample and apply color tint
        vec3 color = texture(iChannel4, uv).rgb;
        vec3 tint = vec3(0.0, 0.8, 0.6);  // Teal/green tint

        fragColor = vec4(mix(color * tint, vec3(0.0), apply), 1.0);
    }
}
```

### Bloom/Glow Effect

Adds a soft glow to bright text (use with full content mode):

```glsl
// bloom.glsl
// Golden spiral samples for blur kernel
const vec3[24] samples = vec3[24](
    vec3(0.169, 0.986, 1.0),
    vec3(-1.333, 0.472, 0.707),
    vec3(-0.846, -1.511, 0.577),
    vec3(1.554, -1.259, 0.5),
    // ... additional samples
    vec3(-2.877, 3.965, 0.204)
);

float lum(vec4 c) {
    return 0.299 * c.r + 0.587 * c.g + 0.114 * c.b;
}

void mainImage(out vec4 fragColor, in vec2 fragCoord) {
    vec2 uv = fragCoord.xy / iResolution.xy;
    vec4 color = texture(iChannel4, uv);

    vec2 step = vec2(1.414) / iResolution.xy;

    // Sample surrounding pixels for bloom
    for (int i = 0; i < 24; i++) {
        vec3 s = samples[i];
        vec4 c = texture(iChannel4, uv + s.xy * step);
        float l = lum(c);
        if (l > 0.2) {
            color += l * s.z * c * 0.2;
        }
    }

    fragColor = color;
}
```

### Negative Color Inversion

Simple color inversion effect (use with full content mode):

```glsl
// negative.glsl
void mainImage(out vec4 fragColor, in vec2 fragCoord)
{
    vec2 uv = fragCoord / iResolution.xy;
    vec4 color = texture(iChannel4, uv);

    // Invert RGB, preserve alpha
    fragColor = vec4(1.0 - color.rgb, color.a);
}
```

## Configuration

Custom shader settings in `~/.config/par-term/config.yaml`:

```yaml
# ========== Background Shader Settings ==========
# Path to shader file (relative to shaders/ directory or absolute path)
custom_shader: "water.glsl"

# Enable/disable the background shader
custom_shader_enabled: true

# Enable animation (updates iTime each frame)
custom_shader_animation: true

# Animation speed multiplier (1.0 = normal, default: 1.0)
custom_shader_animation_speed: 1.0

# Text opacity when using shader (0.0 - 1.0, default: 1.0)
custom_shader_text_opacity: 1.0

# Brightness multiplier (0.05 - 1.0, default: 0.15)
custom_shader_brightness: 0.15

# Full content mode - shader can manipulate text (default: false)
custom_shader_full_content: false

# Texture channels (iChannel0-3, Shadertoy compatible)
# Paths can be relative to the shaders/ directory or absolute
custom_shader_channel0: "textures/packs/noise/soft-value-128.png"
custom_shader_channel1: null
custom_shader_channel2: null
custom_shader_channel3: null

# Cubemap texture for environment mapping (6-face cubemap prefix)
custom_shader_cubemap: "textures/cubemaps/env-outside"
custom_shader_cubemap_enabled: true

# Use background image as iChannel0 instead of custom_shader_channel0
custom_shader_use_background_as_channel0: false

# Blend mode when using background image as iChannel0
# Options: replace, multiply, screen, overlay, luminance_mask
custom_shader_background_channel0_blend_mode: replace

# Auto-dim shader under text for readability (default: false)
custom_shader_auto_dim_under_text: false

# Auto-dim strength (0.0 = no extra dim, 1.0 = black, default: 0.35)
custom_shader_auto_dim_strength: 0.35

# Readability mode: temporary low-power/readability toggle (default: false)
custom_shader_readability_mode: false

# Brightness cap while readability mode is enabled (default: 0.35)
custom_shader_readability_brightness: 0.35

# ========== Cursor Shader Settings ==========
# Path to cursor shader file (relative to shaders/ directory or absolute)
cursor_shader: "cursor_glow.glsl"

# Enable/disable cursor shader (default: false)
cursor_shader_enabled: false

# Animation settings
cursor_shader_animation: true
cursor_shader_animation_speed: 1.0

# Cursor effect parameters
cursor_shader_color: [255, 255, 255]        # RGB color for shader effects
cursor_shader_trail_duration: 0.5           # Trail duration in seconds
cursor_shader_glow_radius: 80.0             # Glow radius in pixels
cursor_shader_glow_intensity: 0.3           # Glow intensity (0.0 - 1.0)

# Hide default cursor when shader is active (default: false)
cursor_shader_hides_cursor: false

# Disable cursor shader in alt screen apps like vim, less, htop (default: true)
cursor_shader_disable_in_alt_screen: true

# ========== General Settings ==========
# Window opacity (affects shader background, 0.0 - 1.0)
window_opacity: 1.0

# Background image settings (rendered before terminal content)
background_image: "~/image.png"
background_image_enabled: true
background_image_mode: stretch  # fit, fill, stretch, tile, center
background_image_opacity: 1.0
```

## Troubleshooting

### Shader Not Loading

**Symptom:** Terminal starts but no shader effect visible

**Solutions:**
- Verify shader file exists in `~/.config/par-term/shaders/`
- Check `custom_shader_enabled: true` in config
- Look for shader compilation errors in terminal output
- Ensure shader has `mainImage` function signature

### Black Screen

**Symptom:** Terminal content not visible

**Solutions:**
- Ensure shader outputs alpha > 0.0: `fragColor = vec4(color, 1.0);`
- Check UV coordinates are in 0.0-1.0 range
- Verify `iChannel0` sampling with valid coordinates

### Text Not Readable

**Symptom:** Text is distorted or hard to read

**Solutions:**
- Use background-only mode (`custom_shader_full_content: false`) for most effects
- Increase `custom_shader_text_opacity` to 1.0
- Reduce distortion intensity in shader

### Performance Issues

**Symptom:** Low frame rate with custom shader

**Solutions:**
- Reduce shader complexity (fewer iterations, simpler math)
- Disable animation when not needed: `custom_shader_animation: false`
- Use `iTime * speed` with small speed values

### Shader Compilation Errors

**Symptom:** Error messages on startup

**Common fixes:**
- GLSL version compatibility: shaders are compiled as GLSL 450
- Use `texture(sampler2D, vec2)` not `texture2D`
- Declare constants with `const` keyword
- Array initialization: `vec3[N] arr = vec3[N](...)`

## Related Documentation

- [README.md](../../README.md) - Project overview and configuration reference
- [Custom Shaders Guide](../features/CUSTOM_SHADERS.md) - Installing and creating custom shaders
- [Included Shaders](../features/SHADERS.md) - Complete list of all available shaders
- [Architecture](ARCHITECTURE.md) - System architecture overview
- [Shadertoy](https://www.shadertoy.com) - Shader inspiration and examples
- [Ghostty Shaders](https://ghostty.org/) - Compatible shader format reference
