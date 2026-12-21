# par-term

[![CI](https://github.com/paulrobello/par-term/actions/workflows/ci.yml/badge.svg)](https://github.com/paulrobello/par-term/actions/workflows/ci.yml)
[![Crates.io](https://img.shields.io/crates/v/par-term)](https://crates.io/crates/par-term)
![Runs on Linux | MacOS | Windows](https://img.shields.io/badge/runs%20on-Linux%20%7C%20MacOS%20%7C%20Windows-blue)
![Arch x86-64 | ARM | AppleSilicon](https://img.shields.io/badge/arch-x86--64%20%7C%20ARM%20%7C%20AppleSilicon-blue)
![Crates.io Downloads](https://img.shields.io/crates/d/par-term)
![License](https://img.shields.io/badge/license-MIT-green)

A cross-platform, GPU-accelerated terminal emulator frontend built with Rust, powered by [par-term-emu-core-rust](https://github.com/paulrobello/par-term-emu-core-rust). Designed for high performance, modern typography, and rich graphics support.

[!["Buy Me A Coffee"](https://www.buymeacoffee.com/assets/img/custom_images/orange_img.png)](https://buymeacoffee.com/probello3)

![par-term screenshot](https://raw.githubusercontent.com/paulrobello/par-term/main/screenshot.png)

## Table of Contents

- [Getting Started](#getting-started)
- [What's New](#whats-new)
- [Features](#features)
- [Documentation](#documentation)
- [Installation](#installation)
  - [Homebrew (macOS)](#homebrew-macos)
  - [Cargo Install](#cargo-install)
  - [From Source](#from-source)
  - [macOS Bundle](#macos-bundle)
  - [Linux Dependencies](#linux-dependencies)
- [Installing Shaders](#installing-shaders)
- [Keyboard Shortcuts](#keyboard-shortcuts)
- [Configuration](#configuration)
- [Technology](#technology)
- [Contributing](#contributing)
- [License](#license)

## Getting Started

New to par-term? The [Getting Started Guide](docs/guides/GETTING_STARTED.md) walks you through installation, essential keyboard shortcuts, fonts, and split panes — everything you need to be productive in under 10 minutes.

- **[Getting Started Guide](docs/guides/GETTING_STARTED.md)** — Install, launch, and configure par-term
- **[Installation](#installation)** — Platform-specific install instructions below
- **[Configuration Reference](docs/CONFIG_REFERENCE.md)** — All 200+ configuration options
- **[Keyboard Shortcuts](docs/guides/KEYBOARD_SHORTCUTS.md)** — Complete keyboard shortcut reference

## What's New

### 0.61.0

A hardening release: the surfaces hostile input can reach — the shader transpiler, the self-update extractor, the MCP server, the ACP harness, the tmux layout parser — survive it, the agent roster sets a superseded claim apart, and closing the active tab lands the highlight on a visible tab. Core 0.100.5 keeps OSC 8 hyperlinks clickable through par-mux attach and no longer strands the cursor on resize; the bundled par-mux daemon needs restaging after install.

- **Superseded agent claims** — a pane whose agent conversation another pane of the same agent has taken over stays on the roster, marked superseded: no question, blocked or done-unseen badges, skipped by the next-agent shortcut, listed last in the palette. See [MUX.md](docs/features/MUX.md).
- **Hostile-input hardening** — round 1 of the adversarial campaign: the GLSL transpiler caps shader nesting where naga recursion used to abort, the self-update extractor clamps file permissions and caps zip bombs, the MCP server validates config writes, the ACP harness stops hanging and stops leaking OSC escapes, and the tmux layout parser survives deep nesting.
- **Visible tab successor** — closing the active tab activates the nearest visible tab instead of a hidden one, whose content used to render while the tab bar highlighted nothing.
- **Core 0.100.5** — OSC 8 hyperlinks survive par-mux attach and re-seed, resizing no longer strands the cursor away from its text (0.100.4), the daemon's accept loop survives a low descriptor limit, and legacy `%layout-change` short forms are accepted. Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Sub-crates** — `par-term-acp` 0.7.3, `par-term-ssh` 0.2.7, `par-term-config` 0.22.2, `par-term-fonts` 0.5.2, `par-term-input` 0.2.4, `par-term-keybindings` 0.3.2, `par-term-mcp` 0.3.4, `par-term-scripting` 0.4.3, `par-term-terminal` 0.12.2, `par-term-tmux` 0.3.6, `par-term-update` 0.6.5, `par-term-mux` 0.7.5, `par-term-render` 0.16.2; root 0.61.0.

### 0.60.1

A stability release: resizing a window no longer leaves blank strips on a full-screen program, a par-mux pane redraws at its new size after a layout change, and a sign-in URL painted across two rows opens whole. Core 0.100.2 repairs the par-mux daemon after a second adversarial review; the bundled par-mux daemon needs restaging after install.

- **Resize blank strips fixed** — the `snap_window_to_grid` setting asked macOS for a cell-aligned size on every resize event of a drag, so the terminal passed through every cell size in a few milliseconds; one request now goes out after the window settles. See [TROUBLESHOOTING.md](docs/guides/TROUBLESHOOTING.md#blank-strips-at-the-right-or-bottom-after-resizing-a-window).
- **Par-mux pane resize fixed** — a resize that found the terminal lock busy was dropped for good, leaving the pane clipped at its old size; it is now parked and applied on a later frame.
- **Sign-in URLs across rows** — an `http` or `https` address with a query string that a program paints across two rows without a wrap marker is detected as one URL; see [MOUSE_FEATURES.md](docs/features/MOUSE_FEATURES.md#known-fixes).
- **Core 0.100.2** — control clients read their reply before a half-close, targets with control characters are refused, `--stop` and `--restart` wait on one reply deadline, one wrong-typed config value no longer rejects the file, resize reflow keeps every cell, and names with an apostrophe rename again. Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Sub-crates** — every sub-crate except `par-term-acp` gets a patch bump so its crates.io manifest carries this release's dependency versions (the published 0.60.0 did not compile from crates.io): `par-term-badge` 0.1.1, `par-term-config` 0.22.1, `par-term-fonts` 0.5.1, `par-term-input` 0.2.3, `par-term-integrations` 0.1.1, `par-term-keybindings` 0.3.1, `par-term-mcp` 0.3.3, `par-term-mux` 0.7.4, `par-term-render` 0.16.1, `par-term-scripting` 0.4.2, `par-term-settings-ui` 0.24.4, `par-term-ssh` 0.2.6, `par-term-terminal` 0.12.1, `par-term-tmux` 0.3.5, `par-term-update` 0.6.4.

### 0.60.0

A clipboard and drag-and-drop release: the OSC 52 clipboard bridge copies the same text twice without silently dropping the second write, file drops report the cell they landed on to programs that ask (DECSET 2032), and a tab whose shell dies closes immediately instead of lingering up to a second. Core 0.99.0 brings the par-mux daemon scrollback limits and attach-TUI color settings; the bundled par-mux daemon needs restaging after install.

- **OSC 52 repeat fix** — copying the same text twice, with another copy in between, writes the clipboard both times; the bridge used to treat the second identical request as a dedup match of the first and skip it while the attach TUI flashed "copied N lines".
- **Drop-target reporting** — a program that enables DECSET 2032 receives the cell a dropped file landed on ahead of the quoted path, so a multi-target program like the par-mux attach TUI can route the drop; see [MOUSE_FEATURES.md](docs/features/MOUSE_FEATURES.md#file-drag-and-drop).
- **Instant shell-exit reaction** — a tab closes the moment its shell dies, waking through the core's exit callback instead of waiting out its poll interval (up to 1 s on a backoffed inactive tab).
- **Core 0.99.0** — the bundled par-mux daemon gains per-pane scrollback limits (`scrollback-lines`, `scrollback-budget-cells`), the attach TUI gains runtime border, per-pane and scrollbar-thumb color settings, and promoting a pane to a tab names the tab. Restage the bundled daemon with `scripts/build-par-mux.sh` after installing.
- **Sub-crates** — `par-term-fonts` 0.5.0 and `par-term-render` 0.16.0 (breaking for library consumers), `par-term-terminal` 0.12.0, `par-term-scripting` 0.4.1, `par-term-update` 0.6.3.

### 0.59.0

A rendering release: apps can draw styled lines on cell edges and centrelines through the draft `DCS 1 + b` cell-border protocol, rendered as GPU quads by the geometry engine shared with the terminal core, with a setting to turn it off. Core 0.95.0 keeps par-mux attach render clients in reflow lockstep with the daemon grid and answers cell-border support declarations with a same-frame snapshot; the bundled par-mux daemon needs restaging after install.

- **Cell borders** — the draft `DCS 1 + b` protocol renders the styled lines an app requests on cell edges and centrelines as GPU quads. Toggle in Settings › Advanced › Terminal Emulation › Cell Borders; see [CELL_BORDERS.md](docs/features/CELL_BORDERS.md).
- **Core 0.95.0** — attach render clients reflow in lockstep with the daemon grid, streaming mirrors no longer count as viewers of their window's active pane, `pane-info` reports `tui_viewers`, and a streaming viewer declaring `cell_border_support` gets the session's border snapshot in the refresh frame.
- **Sub-crates** — `par-term-config` 0.22.0, `par-term-render` 0.15.0, `par-term-terminal` 0.11.0, `par-term-settings-ui` 0.24.3.

### 0.58.0

A performance release: the render frame path stops blocking on terminal locks and drops its per-frame allocations, an idle window stops drawing entirely after 60 seconds, and text shaping moves from the unmaintained rustybuzz to harfrust. Custom shaders switch to Shadertoy's y-up coordinate convention — bundled shaders migrate automatically, hand-written ones need the migration guide. Core 0.92.0 fixes chunked Kitty graphics and the bundled par-mux daemon needs restaging after install. <!-- doc-path: example -->

- **Frame path** — each terminal is read once per frame through one non-blocking snapshot (about 13 blocking lock pairs per pane before), GPU instance buffers are reused when cells are unchanged, and titles, marks, inline graphics, the mux view and the pane layout stop being rebuilt or copied every frame.
- **Idle quiesce** — a window with no input and no output for 60 seconds releases its GPU driver memory and stops drawing until input, output in any pane, or a display change.
- **harfrust shaping** — rustybuzz (RUSTSEC-2026-0206) leaves the dependency graph; shaping output is unchanged for Latin, Arabic, Devanagari and Thai. Breaking for library consumers: `TextShaper::shape_text` takes the font face index.
- **Shadertoy coordinates** — `fragCoord` is bottom-left origin inside `mainImage`; `iMouse`, cursor rects and channel sampling flip to match. Bundled shaders are migrated automatically; port your own with the [migration guide](docs/guides/MIGRATION.md#v0580--custom-shaders-use-shadertoy-coordinates).
- **Chunked Kitty graphics fixed** — a probe or put interleaved between an image's chunks no longer wipes the transmission (core 0.92.0).
- **Scrollback compaction** — new `scrollback.compact_scrollback` setting stores short history lines without trailing blanks; about 200 MB instead of 450 MB for seven terminals with 10,000-line histories.
- **PowerShell shell integration** — the installer covers Windows PowerShell with per-dialect path escaping.
- **Sub-crates** — `par-term-config` 0.21.0, `par-term-keybindings` 0.3.0, `par-term-scripting` 0.4.0, `par-term-terminal` 0.10.0, `par-term-render` 0.14.0, `par-term-fonts` 0.4.0, plus the first publishes of `par-term-badge` 0.1.0 and `par-term-integrations` 0.1.0.

Release notes for every earlier version live in [CHANGELOG.md](CHANGELOG.md).

## Features

### Core Terminal Frontend
- **Cross-platform Support**: Native performance on macOS (Metal), Linux (Vulkan/X11/Wayland), and Windows (DirectX 12).
- **Multi-Window & Multi-Tab**: Multiple windows with independent tabs per window.
- **GPU-Accelerated Rendering**: Powered by `wgpu` with custom glyph atlas for blazing-fast text rasterization.
- **Inline Graphics**: Full support for Sixel, iTerm2, and Kitty graphics protocols.
- **Real PTY Integration**: Full pseudo-terminal support for interactive shells.
- **Advanced Sequence Support**: VT100/VT220/VT320/VT420/VT520 compatibility via `par-term-emu-core-rust`.
- **Intelligent Reflow**: Optional full content reflow on window resize, preserving scrollback and visible state — enable `xterm_resize_reflow` (off by default; see [SCROLLBACK.md](docs/features/SCROLLBACK.md)).

### Modern UI & Visuals
- **Custom GLSL Shaders**: 73 included shaders with hot reload, per-shader config, terminal-aware uniforms, and cubemap support.
- **Background Images**: Support for PNG/JPEG backgrounds with configurable opacity and scaling modes.
- **Window Transparency**: True per-pixel alpha with macOS blur support and text clarity options.
- **Visual Bell**: Flash-based alerts for terminal bell events.
- **Dynamic Themes**: Support for iTerm2-style color schemes (Dracula, Monokai, Solarized, etc.).
- **Standalone Settings**: iTerm2-style settings window (F12) with 12 organized tabs, live search over every control, and a real save model.
- **Leader Key**: tmux-style `Cmd+B` leader arms a one-key table of window, tab, pane, and par-mux session actions, with a which-key overlay listing every key ([LEADER_KEY.md](docs/features/LEADER_KEY.md)).
- **Profiles & Open Profiles**: one keyboard-first launcher for every profile (`Cmd+O`), per-profile shortcuts, automatic profile switching by host or par-mux session — announced and undoable ([PROFILES.md](docs/features/PROFILES.md)).
- **Command Palette**: Fuzzy launcher over every bindable action with ranked matching and keyboard navigation (`Cmd/Ctrl + Shift + P`; [guide](docs/guides/KEYBOARD_SHORTCUTS.md)).

### Extensibility & Agents
- **Plugins**: Status-bar widgets, custom actions, and Settings panels contributed by user scripts, with event subscriptions, restart policy, and git-URL distribution (`par-term plugin add|update|remove`; [PLUGINS.md](docs/features/PLUGINS.md)).
- **Agent Skill**: A shipped SKILL.md that teaches coding agents to configure and extend par-term — config, keybindings, plugins, agent commands, par-mux, and UI verification (`skills/par-term/`; install with `cp -r skills/par-term ~/.claude/skills/`).
- **Agent Usage Panel**: Status-bar widget and popup summarizing coding-agent token/cost usage ([AGENT_USAGE.md](docs/features/AGENT_USAGE.md)).
- **Agent Roster**: See at a glance which coding agents are working or blocked across a par-mux session, with a picker to jump to any agent's pane.
- **par-mux Sessions**: Attach a window to a daemon-owned par-mux session (one tab per session window); sessions survive closing the tab, the window, or par-term itself; reattach anywhere. The session picker attaches, switches, creates, renames, and ends sessions and workspaces without touching a profile ([MUX.md](docs/features/MUX.md)).

### Typography & Fonts
- **Styled Font Variants**: Explicit support for separate Bold, Italic, and Bold-Italic font families.
- **Unicode Range Mapping**: Assign specific fonts to Unicode ranges (perfect for CJK, Emoji, or Symbols).
- **Text Shaping**: HarfBuzz-powered shaping for ligatures, complex scripts, and emoji sequences.
- **Grapheme Clusters**: Proper rendering of flag emoji, ZWJ sequences, skin tone modifiers.
- **Box Drawing**: Geometric rendering for pixel-perfect TUI borders and block characters.
- **Smart Fallback**: Automatic system font discovery and fallback chain.

### Selection & Clipboard
- **Advanced Selection**: Block/Rectangular, Line-based, and Word-based selection modes.
- **Multi-platform Clipboard**: Seamless integration with system clipboards via `arboard`.
- **Middle-click Paste**: Standard Unix-style middle-click paste support.
- **Automatic Copy**: Optional "copy on select" behavior.

### Hyperlinks & URL Detection
- **OSC 8 Support**: Native support for application-provided hyperlinks.
- **Regex Detection**: Automatic detection of URLs in terminal output.
- **Interactive Links**: Ctrl+Click to open links in your default browser, with hover highlighting and tooltips.

### Assistant Panel & ACP Agents
- **Assistant Panel**: DevTools-style side panel for terminal state inspection and ACP agent chat.
- **Bundled + Custom ACP Agents**: Built-in agent definitions plus custom agents via `config.yaml` or `~/.config/par-term/agents/*.toml`.
- **Per-Agent Environment Variables**: Configure local/provider-specific env vars (for example Ollama/OpenRouter endpoints) for each agent.
- **Local Claude via Ollama**: Supports `claude-agent-acp` with Ollama Claude-compatible launch mode (see `docs/ASSISTANT_PANEL.md`).

## Documentation

### Getting Started
- **[Getting Started Guide](docs/guides/GETTING_STARTED.md)** - Install, launch, and configure par-term in under 10 minutes.
- **[Quick Start Fonts Guide](docs/guides/QUICK_START_FONTS.md)** - Get up and running with custom fonts.
- **[Configuration Examples](examples/README.md)** - Annotated YAML configuration examples.
- **[Environment Variables](docs/guides/ENVIRONMENT_VARIABLES.md)** - All recognized environment variables.
- **[Troubleshooting](docs/guides/TROUBLESHOOTING.md)** - Solutions for common issues, including performance diagnosis and known limits.
- **[Documentation Index](docs/README.md)** - Every guide and reference under `docs/`.

### Features
- **[Keyboard Shortcuts](docs/guides/KEYBOARD_SHORTCUTS.md)** - Complete keyboard shortcut reference.
- **[Mouse Features](docs/features/MOUSE_FEATURES.md)** - Text selection, URL handling, and pane interaction.
- **[Semantic History](docs/features/SEMANTIC_HISTORY.md)** - Click file paths to open in your editor.
- **[Automation](docs/features/AUTOMATION.md)** - Regex triggers, actions, and coprocesses.
- **[Profiles](docs/features/PROFILES.md)** - Profile system for saving terminal configurations.
- **[Output Recording](docs/features/SESSION_LOGGING.md)** - Recording terminal output in Plain/HTML/Asciicast formats.
- **[Search](docs/features/SEARCH.md)** - Terminal search with regex, case-sensitive, and whole-word modes.
- **[Paste Special](docs/features/PASTE_SPECIAL.md)** - 29 clipboard transformations for pasting.
- **[Copy Mode](docs/features/COPY_MODE.md)** - Vi-style keyboard-driven text selection and navigation.
- **[Snippets & Actions](docs/features/SNIPPETS.md)** - Text snippets with variables, custom actions, and keybinding management.
- **[Progress Bars](docs/features/PROGRESS_BARS.md)** - OSC 9;4 and OSC 934 progress bar rendering and shader integration.
- **[Accessibility](docs/features/ACCESSIBILITY.md)** - Minimum contrast enforcement and display options.
- **[Integrations](docs/features/INTEGRATIONS.md)** - Shell integration and shader installation system.
- **[Window Management](docs/features/WINDOW_MANAGEMENT.md)** - Window types, multi-monitor, and transparency.
- **[Window Arrangements](docs/features/ARRANGEMENTS.md)** - Save and restore window layouts with auto-restore.
- **[Command Separators](docs/features/COMMAND_SEPARATORS.md)** - Horizontal lines between shell commands with exit-code coloring.
- **[SSH Host Management](docs/features/SSH.md)** - SSH quick connect, host discovery, and SSH profiles.
- **[Status Bar](docs/features/STATUS_BAR.md)** - Configurable status bar with widgets and system monitoring.
- **[Tabs](docs/features/TABS.md)** - Tab management, duplicate tab, and tab behavior.
- **[Command Palette](docs/guides/KEYBOARD_SHORTCUTS.md)** - Fuzzy action launcher with keyboard navigation.
- **[Plugins](docs/features/PLUGINS.md)** - Status-bar widgets, custom actions, and Settings panels from user scripts.
- **[Agent Usage](docs/features/AGENT_USAGE.md)** - Coding-agent token/cost usage panel.
- **[par-mux Sessions](docs/features/MUX.md)** - Daemon-owned sessions with detach/reattach and an agent roster.
- **[Assistant Panel](docs/ASSISTANT_PANEL.md)** - ACP agent chat, custom agents (UI/TOML/YAML), shader assistant, and Claude+Ollama setup/troubleshooting.
- **[File Transfers](docs/features/FILE_TRANSFERS.md)** - OSC 1337 file transfers with shell utilities.
- **[Self-Update](docs/features/SELF_UPDATE.md)** - In-place update capability via CLI and Settings UI.
- **[Debug Logging](docs/LOGGING.md)** - Configurable log levels and troubleshooting.

### Shaders
- **[Shader Gallery](https://paulrobello.github.io/par-term/)** - Visual gallery of 73 included shaders with screenshots.
- **[Shader Reference](docs/features/SHADERS.md)** - Complete list of bundled shaders.
- **[Custom Shaders Guide](docs/features/CUSTOM_SHADERS.md)** - Create custom GLSL shaders with hot reload and per-shader config.
- **[Compositor Details](docs/architecture/COMPOSITOR.md)** - Deep dive into the rendering architecture.

### Technical
- **[Architecture Overview](docs/architecture/ARCHITECTURE.md)** - High-level system architecture and components.
- **[API Documentation Index](docs/API.md)** - Public types across all workspace crates.
- **[Environment Variables](docs/guides/ENVIRONMENT_VARIABLES.md)** - Runtime environment variable reference.
- **[Measuring Performance](docs/guides/MEASURING_PERFORMANCE.md)** - Frame timing, profiling, and benchmarks.
- **[Feature Matrix](MATRIX.md)** - iTerm2 vs par-term feature-by-feature comparison.
- **[Core Library](https://github.com/paulrobello/par-term-emu-core-rust)** - Documentation for the underlying terminal engine.

## Installation

### Homebrew (macOS)

```bash
brew install --cask paulrobello/tap/par-term
```

### Cargo Install

If you have a Rust toolchain installed, install directly from crates.io:

```bash
cargo install par-term
```

This builds and installs the binary to `~/.cargo/bin/par-term`.

### From Source

Requires the Rust toolchain pinned in [rust-toolchain.toml](rust-toolchain.toml) (stable, 2024 edition) and modern graphics drivers:

```bash
# Clone the repository
git clone https://github.com/paulrobello/par-term
cd par-term

# Build with the optimized dev-release profile (~1m20s clean, ~1-2s incremental, ~90-95% of full release performance)
make build

# Run
make run

# Or build the full release binary (~3 min, for distribution)
make build-full

# Install Claude ACP bridge for Assistant Panel (Claude connector)
make install-acp
```

> **Note:** The packages `@zed-industries/claude-code-acp` and `@zed-industries/claude-agent-acp` were renamed/deprecated upstream. Use `@agentclientprotocol/claude-agent-acp` (same `claude-agent-acp` binary; requires Node >= 22).

### macOS Bundle

To create a native macOS `.app` bundle with a dock icon:

```bash
make bundle
make run-bundle
```

To build and install the app bundle plus the CLI binary and Claude ACP bridge in one step:

```bash
make bundle-install
```

### Linux Dependencies

On Linux, you need GTK3 and X11/Wayland libraries. Install the appropriate packages for your distribution:

**Ubuntu/Debian**:
```bash
sudo apt install libgtk-3-dev libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libasound2-dev libssl-dev pkg-config
```

**Fedora/RHEL**:
```bash
sudo dnf install gtk3-devel libxkbcommon-devel wayland-devel libxcb-devel alsa-lib-devel openssl-devel pkg-config
```

**Arch Linux**:
```bash
sudo pacman -S gtk3 libxkbcommon wayland libxcb alsa-lib openssl pkgconf
```

### macOS Gatekeeper Notice

If macOS reports that par-term "is damaged and can't be opened", this is caused by the Gatekeeper quarantine attribute applied to unsigned binaries. Remove it with:

```bash
# For the release binary
xattr -cr target/release/par-term

# For the .app bundle
xattr -cr /Applications/par-term.app
```

> **Note:** The Homebrew cask install (`brew install --cask paulrobello/tap/par-term`) handles this automatically.

## Installing Shaders

par-term includes 73 custom GLSL shaders for background effects and cursor animations. These need to be installed to your config directory.

### Built-in Installer (Recommended)

Use the built-in CLI command to download and install all shaders from the latest release:

```bash
# Install shaders (with confirmation prompt)
par-term install-shaders

# Install without prompts
par-term install-shaders -y

# Force overwrite existing shaders
par-term install-shaders --force
```

### Shell Script

Alternatively, use the shell script installer. The recommended approach is to
download the script first, inspect it, and then run it:

```bash
# Recommended: download, inspect, then run
curl -O https://raw.githubusercontent.com/paulrobello/par-term/main/install_shaders.sh
# Review the script before executing:
less install_shaders.sh
chmod +x install_shaders.sh
./install_shaders.sh
```

> **Note**: The one-liner pipe-to-shell pattern executes remote code without
> review. Use the download-then-inspect workflow above when security matters.

```bash
# Convenience only — inspect the script first when possible
curl -sL https://raw.githubusercontent.com/paulrobello/par-term/main/install_shaders.sh | sh
```

### Manual Install

1. Download `shaders.zip` from the [latest release](https://github.com/paulrobello/par-term/releases/latest)
2. Extract to your config directory:
   - **macOS/Linux**: `~/.config/par-term/shaders/`
   - **Windows**: `%APPDATA%\par-term\shaders\`

### From Source

If building from source, copy the shaders folder manually:
```bash
# macOS/Linux
cp -r shaders ~/.config/par-term/

# Windows (PowerShell)
Copy-Item -Recurse shaders $env:APPDATA\par-term\
```

### Using Shaders

Once installed, enable shaders in your `config.yaml`:
```yaml
# Background shader
custom_shader: "starfield.glsl"
custom_shader_enabled: true

# Cursor shader
cursor_shader: "cursor_glow.glsl"
cursor_shader_enabled: true
```

See the [Shader Gallery](docs/features/SHADERS.md) for previews of all included shaders.

### Linting Shaders

Validate shader metadata, channel references, and control comments from Settings > Effects & Shaders > Background & Shader > Custom Shaders with **Run Lint** (and clear the current output with **Clear Lint**), or from the CLI with:

```bash
par-term shader-lint ~/.config/par-term/shaders/my-shader.glsl
```

Add `--readability` to print a readability score plus suggested `custom_shader_brightness` and `custom_shader_text_opacity` defaults. By default, readability mode prompts before writing those suggestions into shader metadata:

```bash
par-term shader-lint my-shader.glsl --readability
par-term shader-lint my-shader.glsl --apply       # apply suggestions without prompting
par-term shader-lint my-shader.glsl --readability --no-prompt
```

## Keyboard Shortcuts

Essential shortcuts to get started. On macOS, keybindings use `Cmd`; on Linux/Windows, they use `Ctrl+Shift` to avoid conflicts with terminal control codes.

| Shortcut | Action |
|----------|--------|
| `Cmd/Ctrl + T` | New tab |
| `Cmd + W` / `Ctrl + Shift + W` | Close pane, then tab, then window |
| `Cmd/Ctrl + N` | New window |
| `Cmd/Ctrl + C` | Copy selection |
| `Cmd/Ctrl + V` | Paste from clipboard |
| `Cmd/Ctrl + F` | Open search |
| `Cmd + D` / `Ctrl + Shift + E` | Split pane right |
| `Cmd + Shift + D` / `Ctrl + Shift + O` | Split pane down |
| `Cmd/Ctrl + Shift + P` | Command palette |
| `F5` | Reload configuration |
| `F11` | Toggle fullscreen |
| `F12` / `Cmd + ,` | Open Settings |

See the [full keyboard shortcuts reference](docs/guides/KEYBOARD_SHORTCUTS.md) for the complete list, including copy mode, pane management, shader toggles, SSH quick connect, and all customizable keybindings.

## Configuration

Configuration is stored in YAML format:
- **Unix**: `~/.config/par-term/config.yaml`
- **Windows**: `%APPDATA%\par-term\config.yaml`

```yaml
cols: 80
rows: 24
font_size: 13.0
font_family: "JetBrains Mono"
theme: "dark-background"
window_opacity: 0.95
scrollbar_position: "right"

# Tab bar settings
tab_bar_mode: "always"  # always (default), when_multiple, never
tab_bar_height: 28.0
tab_show_close_button: true
tab_inherit_cwd: true
dim_inactive_tabs: true
inactive_tab_opacity: 0.6

# Transparency settings
keep_text_opaque: true
transparency_affects_only_default_background: true
blur_radius: 8  # macOS only

# Power saving
pause_shaders_on_blur: true
unfocused_fps: 30

# Cursor lock options (prevent apps from overriding)
lock_cursor_visibility: false
lock_cursor_style: false
lock_cursor_blink: false

# Custom shader settings
custom_shader: "starfield.glsl"
custom_shader_enabled: true
shader_hot_reload: true  # Auto-reload on file changes

# Per-shader overrides (optional)
shader_configs:
  starfield.glsl:
    animation_speed: 0.8
    brightness: 0.3
```

See `examples/config-complete.yaml` for a full list of options.

## Technology

- **Terminal Engine**: [par-term-emu-core-rust](https://github.com/paulrobello/par-term-emu-core-rust)
- **Graphics**: `wgpu` (WebGPU for Rust)
- **Text**: `swash` + `harfrust` (custom glyph atlas)
- **UI**: `egui` for settings and overlays
- **Windowing**: `winit`
- **Async**: `tokio`

## Contributing

Contributions are welcome! See [CONTRIBUTING.md](CONTRIBUTING.md) for the full development setup, build commands, testing workflow, commit message format, and PR process.

Before submitting a pull request:

```bash
make fmt       # Format code
make lint      # Run clippy
make test      # Run test suite
make checkall  # Format check, lint, typecheck, and test — verification only, never rewrites files
```

For documentation contributions, follow the conventions in [docs/DOCUMENTATION_STYLE_GUIDE.md](docs/DOCUMENTATION_STYLE_GUIDE.md).

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

## Author

Paul Robello - probello@gmail.com

## Links

- **GitHub**: [https://github.com/paulrobello/par-term](https://github.com/paulrobello/par-term)
- **Core Library**: [https://github.com/paulrobello/par-term-emu-core-rust](https://github.com/paulrobello/par-term-emu-core-rust)
