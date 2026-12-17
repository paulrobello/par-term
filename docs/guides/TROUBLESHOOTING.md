# Troubleshooting

Centralized guide for diagnosing and resolving common issues with par-term. Each issue follows a consistent pattern: symptom, cause, and solution.

## Table of Contents

- [Overview](#overview)
- [Using Debug Logging](#using-debug-logging)
- [Installation Issues](#installation-issues)
  - [macOS Gatekeeper Blocking the App](#macos-gatekeeper-blocking-the-app)
  - [Missing Linux Dependencies](#missing-linux-dependencies)
  - [Build From Source Failures](#build-from-source-failures)
- [Display and Rendering Issues](#display-and-rendering-issues)
  - [Black Screen or No Output](#black-screen-or-no-output)
  - [Font Rendering Problems](#font-rendering-problems)
  - [HiDPI and Scaling Issues](#hidpi-and-scaling-issues)
  - [Window Blank or Stale After a Display Change (macOS)](#window-blank-or-stale-after-a-display-change-macos)
  - [Blank Strips at the Right or Bottom After Resizing a Window](#blank-strips-at-the-right-or-bottom-after-resizing-a-window)
  - [Pane Blank at the Bottom or Side After a Layout Change](#pane-blank-at-the-bottom-or-side-after-a-layout-change)
  - [Inline Graphics Not Displaying](#inline-graphics-not-displaying)
- [Shader Issues](#shader-issues)
  - [Shader Not Loading](#shader-not-loading)
  - [Black or White Screen With Shader](#black-or-white-screen-with-shader)
  - [Text Hard to Read With Shader](#text-hard-to-read-with-shader)
  - [Shader Compilation Errors](#shader-compilation-errors)
  - [Low Frame Rate With Shaders](#low-frame-rate-with-shaders)
  - [Default Cursor Showing Through Cursor Shader](#default-cursor-showing-through-cursor-shader)
  - [Debugging Shaders](#debugging-shaders)
- [Terminal Behavior Issues](#terminal-behavior-issues)
  - [Shell Integration Not Working](#shell-integration-not-working)
  - [Keyboard Shortcuts Not Recognized](#keyboard-shortcuts-not-recognized)
  - [Shift+Letter or Shift+Digit/Symbol Produces Wrong Character in crossterm Apps (macOS/Linux)](#shiftletter-or-shiftdigitsymbol-produces-wrong-character-in-crossterm-apps-macoslinux)
  - [Windows Modifier Keys Break After Notification](#windows-modifier-keys-break-after-notification)
  - [Modifier Keys Ignored for Special Keys Outside tmux](#modifier-keys-ignored-for-special-keys-outside-tmux)
  - [Ctrl+Alt+Letter Shortcuts Behave Identically to Plain Ctrl+Letter](#ctrlaltletter-shortcuts-behave-identically-to-plain-ctrlletter)
  - [Shift+Enter Ignored Inside Tmux by pi / Other Kitty-Keyboard TUIs](#shiftenter-ignored-inside-tmux-by-pi--other-kitty-keyboard-tuis)
  - [Copy and Paste Issues](#copy-and-paste-issues)
  - [Text Selection Highlight Stays Fixed While Scrolling](#text-selection-highlight-stays-fixed-while-scrolling)
  - [Mouse Behavior Issues](#mouse-behavior-issues)
  - [Keyboard Input Stalls](#keyboard-input-stalls)
  - [URL Underline Misaligned in Split Panes or During Scroll](#url-underline-misaligned-in-split-panes-or-during-scroll)
- [SSH and Remote Issues](#ssh-and-remote-issues)
  - [Hosts Not Appearing in Quick Connect](#hosts-not-appearing-in-quick-connect)
  - [Profile Not Auto-Switching on SSH](#profile-not-auto-switching-on-ssh)
  - [mDNS Hosts Not Appearing](#mdns-hosts-not-appearing)
  - [Shell Integration on Remote Hosts](#shell-integration-on-remote-hosts)
- [Performance Issues](#performance-issues)
  - [High CPU Usage](#high-cpu-usage)
  - [Slow Rendering](#slow-rendering)
  - [High Memory Usage](#high-memory-usage)
- [Configuration Issues](#configuration-issues)
  - [Config Not Loading](#config-not-loading)
  - [Settings Not Saving](#settings-not-saving)
  - [Profile Switching Issues](#profile-switching-issues)
  - [Arrangement Restore Issues](#arrangement-restore-issues)
- [Crash Recovery](#crash-recovery)
  - [Tabs Lost After a Crash](#tabs-lost-after-a-crash)
  - [What Crash Recovery Does Not Cover](#what-crash-recovery-does-not-cover)
  - [Finding the Crash Report](#finding-the-crash-report)
- [Update Issues](#update-issues)
  - [Self-Update Refused](#self-update-refused)
  - [Platform Binary Not Found](#platform-binary-not-found)
  - [Update Failed Network Error](#update-failed-network-error)
  - [Permission Denied During Update](#permission-denied-during-update)
  - [Updated App Blocked by Gatekeeper](#updated-app-blocked-by-gatekeeper)
  - [Old Version Still Running After Update](#old-version-still-running-after-update)
- [Getting Help](#getting-help)
- [Related Documentation](#related-documentation)

## Overview

This guide covers the most common issues encountered when installing, configuring, and using par-term. For each issue, the **Symptom** describes what you observe, the **Cause** explains why it happens, and the **Solution** provides actionable steps to fix it.

Before diving into specific issues, enable debug logging -- it is the primary diagnostic tool for most problems.

## Using Debug Logging

par-term writes debug logs to a file rather than the terminal, so logging never interferes with your terminal.

**Log file location:**

| Platform | Current run | Previous run |
|----------|-----------------|------------------|
| macOS/Linux | `$TMPDIR/par_term_debug.log` (defaults to `/tmp/`) | `$TMPDIR/par_term_debug.log.1` |
| Windows | `%TEMP%\par_term_debug.log` | `%TEMP%\par_term_debug.log.1` |

The previous run's log is rolled aside to `.1` on startup rather than discarded, so a crash report survives the restart that follows it. Only one generation is kept. See [Logging](../LOGGING.md#log-file-location) for the cases where the roll is skipped.

**Enabling debug logging:**

par-term has two parallel logging systems that write to the same file: the standard `log` crate (controlled by `--log-level`, `RUST_LOG`, or `log_level`) and the custom `debug_*!()` macros (controlled by `DEBUG_LEVEL`). For full diagnostic output, enable both.

The recommended way is to use the Makefile targets, which enable both systems together:

```bash
# Recommended: enables both systems (RUST_LOG=debug + DEBUG_LEVEL=3 + --log-level debug)
make run-debug

# Most verbose: enables both systems (RUST_LOG=trace + DEBUG_LEVEL=4 + --log-level trace)
make run-trace
```

Alternatively, set each system directly:

```bash
# Standard log crate (CLI flag -- highest priority, overrides config and RUST_LOG)
par-term --log-level debug

# Standard log crate via env var (also mirrors to stderr)
RUST_LOG=debug par-term

# Custom debug macros via env var (separate system, 0-4)
DEBUG_LEVEL=4 par-term

# Via config file (~/.config/par-term/config.yaml)
log_level: debug
```

**Standard log levels** (from least to most verbose): `off`, `error`, `warn`, `info`, `debug`, `trace`

**Custom `DEBUG_LEVEL` values:** `0` = off (default), `1` = error, `2` = info, `3` = debug, `4` = trace (all macros)

**Monitoring logs in real time:**

```bash
# Recommended (Makefile target)
make tail-log

# Or directly
tail -f "${TMPDIR:-/tmp}"/par_term_debug.log
```

**Filtering logs by component:**

Custom debug categories are uppercase tags (`SHADER`, `TERMINAL`, `RENDER`, `MOUSE`, `CONCURRENCY`, etc. -- see [LOGGING.md](../LOGGING.md) for the full list).

```bash
tail -f "${TMPDIR:-/tmp}"/par_term_debug.log | grep --line-buffered "SHADER"
tail -f "${TMPDIR:-/tmp}"/par_term_debug.log | grep --line-buffered "TERMINAL"
tail -f "${TMPDIR:-/tmp}"/par_term_debug.log | grep --line-buffered "RENDER"
```

**Capturing logs for a bug report:**

```bash
# Start with full trace logging (both log systems), reproduce the issue, then exit
make run-trace

# Copy the log file
cp "${TMPDIR:-/tmp}"/par_term_debug.log ~/Desktop/par-term-debug.log
```

If par-term crashed and you have already restarted it, the panic report is in the rolled-aside log instead — copy `"${TMPDIR:-/tmp}"/par_term_debug.log.1`. (A run started with `make run-debug` or `make run-trace` produces no `.1` of its own: those targets pipe through `tee`, which truncates the log before par-term opens it.)

The Settings UI also provides debug logging controls under **Settings > Advanced > Logging**, including a log level dropdown, log file path display, and an Open Log File button. Changes take effect immediately without restarting.

> **Note:** High-frequency components (rendering, input, shaders) use the custom `debug_*!()` macros, which are controlled by `DEBUG_LEVEL` (separate from `log_level`). Use `make run-trace` (or `DEBUG_LEVEL=4 par-term`) to capture them. See [LOGGING.md](../LOGGING.md) for the full category list and the two-system architecture.

## Installation Issues

### macOS Gatekeeper Blocking the App

**Symptom:** macOS reports that par-term "is damaged and can't be opened" or shows an "unidentified developer" warning.

**Cause:** Release assets are Developer ID signed, notarized, and stapled by the release workflow, so they pass Gatekeeper assessment out of the box. macOS still applies a quarantine attribute to binaries downloaded from the internet, which triggers the first-launch "downloaded from the internet" prompt. Clearing it is needed for scripted or MDM installs that must bypass that prompt, or in edge cases such as a broken staple or a download path that bypasses normal Gatekeeper verification.

**Solution:**

Clear the quarantine attribute:

```bash
# For the release binary
xattr -cr target/release/par-term

# For the .app bundle
xattr -cr /Applications/par-term.app
```

> **Note:** The Homebrew cask install (`brew install --cask paulrobello/par-term/par-term`) handles this automatically.

### Missing Linux Dependencies

**Symptom:** Build errors or runtime crashes on Linux related to missing libraries (GTK, X11, Wayland, XCB, audio).

**Cause:** par-term requires GTK3 and X11/Wayland libraries for window management and display.

**Solution:**

Install the required packages for your distribution:

**Ubuntu/Debian:**

```bash
sudo apt install libgtk-3-dev libxkbcommon-dev libwayland-dev libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libasound2-dev
```

**Fedora/RHEL:**

```bash
sudo dnf install gtk3-devel libxkbcommon-devel wayland-devel libxcb-devel alsa-lib-devel
```

**Arch Linux:**

```bash
sudo pacman -S gtk3 libxkbcommon wayland libxcb alsa-lib
```

### Build From Source Failures

**Symptom:** Compilation errors when running `cargo build` or `make build`.

**Cause:** Missing Rust toolchain, outdated compiler version, or missing system dependencies.

**Solution:**

1. Ensure you have Rust 1.99+ installed (2024 edition required):

   ```bash
   rustup update stable
   rustc --version
   ```

2. On Linux, install the required system dependencies listed in [Missing Linux Dependencies](#missing-linux-dependencies).

3. Ensure modern graphics drivers are installed (Vulkan on Linux, Metal on macOS, DirectX 12 on Windows).

4. Clean and rebuild:

   ```bash
   cargo clean
   cargo build --release
   ```

## Display and Rendering Issues

### Black Screen or No Output

**Symptom:** The terminal window opens but displays a black screen with no text or cursor.

**Cause:** GPU driver incompatibility, missing graphics backend, or wgpu initialization failure.

**Solution:**

1. Update your graphics drivers to the latest version.
2. Check the debug log for GPU-related errors:

   ```bash
   par-term --log-level debug
   grep -i "wgpu\|gpu\|surface\|adapter" "${TMPDIR:-/tmp}"/par_term_debug.log
   ```

3. On Linux, verify Vulkan support:

   ```bash
   vulkaninfo --summary
   ```

4. If using a virtual machine or remote desktop, ensure GPU passthrough or software rendering is available.

### Font Rendering Problems

**Symptom:** Characters appear as blank squares (tofu), fonts look blurry, or incorrect glyphs display.

**Cause:** Missing fonts, font fallback chain not finding the correct glyphs, or font hinting settings.

**Solution:**

1. Ensure your configured font is installed on the system. par-term defaults to a built-in font if the configured one is not found.
2. Toggle font hinting in **Settings > Appearance > Text & Fonts > Font Hinting** -- enabling hinting improves sharpness at common sizes.
3. Install a Nerd Font for icon support in the tab bar and profile picker.
4. Check font-related messages in the debug log:

   ```bash
   par-term --log-level debug
   grep -i "font\|glyph\|shap" "${TMPDIR:-/tmp}"/par_term_debug.log
   ```

### HiDPI and Scaling Issues

**Symptom:** UI elements appear too large, too small, or incorrectly scaled on high-DPI displays. The scrollbar appears at the wrong position or with incorrect width on HiDPI screens or after moving a window between displays with different DPI values.

**Cause:** Pixel-dimension config values or window positions not scaling correctly for the display's DPI factor. Scrollbar width and position calculations may not account for the current scale factor.

**Solution:**

1. Ensure your operating system's display scaling is configured correctly.
2. par-term auto-detects the display scale factor. If text or UI elements appear incorrect, try adjusting the font size in **Settings > Appearance > Text & Fonts**.
3. For multi-monitor setups with mixed DPI values, par-term stores window positions in logical pixels and applies per-monitor DPI conversion automatically. If positions seem off, save and restore a window arrangement to recalibrate.
4. Scrollbar width and positioning scale with the display DPI factor and rescale dynamically when a window moves between monitors with different DPI values.

### Window Blank or Stale After a Display Change (macOS)

**Symptom:** After plugging in or unplugging a monitor -- or after a display's resolution changes -- one or more par-term windows go blank or stop updating until you resize them.

**Cause:** The GPU surface became invalid when the display configuration changed. Older par-term versions only reconfigured the rendering surface on a window resize, so a monitor change without a resize left the surface stale.

**Solution:** par-term 0.45.0 and later recover automatically: screen-parameter change notifications are coalesced and routed through the event loop, and the `CAMetalLayer` and wgpu surface are reconfigured without waiting for a resize. If you see this behavior, update par-term. As a workaround on older versions, briefly resize the affected window.

### Blank Strips at the Right or Bottom After Resizing a Window

**Symptom:** After resizing a window by dragging its edge, a full-screen program such as an editor shows blank strips at the right and bottom edges until the next resize.

**Cause:** The `snap_window_to_grid` setting asked the window system for a cell-aligned size on every resize event of the drag. macOS holds those requests until the drag ends and then honors them back to back, so the terminal passed through every cell size the drag had crossed within a few milliseconds. A grid cropped by the smallest of them and regrown stays blank, because the program sees no net size change and never repaints.

**Solution:** par-term 0.60.1 and later send one alignment request, after the window has stopped changing size for 250 ms and is no longer in a live resize. If you see this behavior, update par-term. As a workaround on older versions, resize the window again; the strips disappear on the next resize.

### Pane Blank at the Bottom or Side After a Layout Change

**Symptom:** After a divider drag or another layout change, one pane keeps blank areas at its bottom or side, although the program in it has already redrawn at the new size.

**Cause:** In a tab attached to a par-mux session the daemon resizes the PTY on its own. par-term applies the same resize to its copy of the pane's grid, and a resize that found the terminal busy was dropped and never retried, so the redraw stayed clipped at the old size until a later resize succeeded.

**Solution:** par-term 0.60.1 and later hold a resize that finds the terminal busy and apply it on a later frame. If you see this behavior, update par-term. As a workaround on older versions, change the layout again.

### Inline Graphics Not Displaying

**Symptom:** Sixel, iTerm2, or Kitty inline images do not appear in the terminal.

**Cause:** The graphics protocol is not enabled, the image data is too large, or the terminal is in split-pane mode with an older version.

**Solution:**

1. Verify inline graphics support is enabled -- par-term supports Sixel, iTerm2, and Kitty protocols by default.
2. Ensure the image data is valid. Test with a known working image:

   ```bash
   # iTerm2 protocol test
   printf '\033]1337;File=inline=1;size=%d:%s\a' "$(wc -c < image.png)" "$(base64 < image.png)"
   ```

3. Check the debug log for graphics-related messages:

   ```bash
   par-term --log-level debug
   grep -i "sixel\|iterm\|kitty\|graphic\|image" "${TMPDIR:-/tmp}"/par_term_debug.log
   ```

## Shader Issues

par-term has two separate shader systems -- **background shaders** (`custom_shader`) and **cursor shaders** (`cursor_shader`). When debugging one type, temporarily disable the other to isolate the issue.

### Shader Not Loading

**Symptom:** No visual effect after enabling a shader.

**Cause:** Shader file not found, shader not enabled in config, or configuration not reloaded.

**Solution:**

1. Verify the shader file exists in `~/.config/par-term/shaders/`
2. Check that `custom_shader_enabled: true` is set in your config
3. Press `F5` to reload configuration
4. Check the debug log for shader loading errors

### Black or White Screen With Shader

**Symptom:** Terminal content becomes invisible after enabling a shader.

**Cause:** The shader is not outputting correct alpha values or UV coordinates are out of range.

**Solution:**

1. Ensure `fragColor.a = 1.0` for opaque output in your shader
2. Verify UV coordinates are in the 0.0 to 1.0 range
3. Check that `texture(iChannel4, uv)` is sampling terminal content correctly
4. Try switching to background-only mode: `custom_shader_full_content: false`

### Text Hard to Read With Shader

**Symptom:** Text is blurry, distorted, or the shader background is too bright to read against.

**Cause:** Full-content mode distorting text, text opacity too low, or shader brightness too high.

**Solution:**

1. Use background-only mode: set `custom_shader_full_content: false`
2. Increase text opacity: `custom_shader_text_opacity: 1.0`
3. Lower shader brightness: `custom_shader_brightness: 0.3` (range: 0.05 to 1.0)
4. Reduce effect intensity within the shader code itself

### Shader Compilation Errors

**Symptom:** Error messages in the log about GLSL compilation failures.

**Cause:** Incompatible GLSL syntax or unsupported constructs.

**Solution:**

Common GLSL fixes:

- Use `texture()` not `texture2D()`
- Declare constants with the `const` keyword
- Use proper array syntax: `vec3[N] arr = vec3[N](...)`
- Do not include a `#version` directive (par-term adds it automatically)
- Expand `mat2(vec4)` to `mat2(v.x, v.y, v.z, v.w)` for GLSL 450 compatibility

Check the transpiled output for details -- see [Debugging Shaders](#debugging-shaders).

### Low Frame Rate With Shaders

**Symptom:** Stuttering or choppy animation when shaders are active.

**Cause:** Shader complexity exceeds GPU capacity at the target frame rate.

**Solution:**

1. Reduce shader complexity (fewer loops, simpler math)
2. Lower animation speed: `custom_shader_animation_speed: 0.5`
3. Disable animation entirely: `custom_shader_animation: false`
4. Enable power saving: `pause_shaders_on_blur: true` to pause animations when the window loses focus

### Default Cursor Showing Through Cursor Shader

**Symptom:** The default block/beam cursor is visible behind or through your cursor shader effect.

**Cause:** The renderer is drawing the default cursor in addition to the cursor shader.

**Solution:**

Set `cursor_shader_hides_cursor: true` in your config. This tells the renderer to skip drawing the default cursor when a cursor shader is active. Recommended for shaders that fully replace the cursor appearance.

### Debugging Shaders

par-term writes intermediate shader files for debugging. Paths use the OS temp directory (`$TMPDIR` on macOS/Linux, `%TEMP%` on Windows):

| File | Description |
|------|-------------|
| `<temp_dir>/par_term_<shader_name>_shader.wgsl` | Transpiled WGSL output for each shader (debug builds only) |
| `<temp_dir>/par_term_debug_wrapped.glsl` | Wrapped GLSL input sent to the transpiler (last shader processed) |
| `<temp_dir>/par_term_debug_wrapped_source.glsl` | Raw GLSL source before wrapping (last shader processed) |

Enable `shader_hot_reload: true` in your config for faster iteration during shader development. Set `shader_hot_reload_delay: 100` (milliseconds) for the debounce interval.

## Terminal Behavior Issues

### Shell Integration Not Working

**Symptom:** Directory tracking, prompt navigation, or command notifications do not work. Tab titles do not update to show the current directory.

**Cause:** Shell integration script not installed, not sourced, or the shell was not restarted after installation.

**Solution:**

1. Install shell integration:

   ```bash
   par-term install-shell-integration
   ```

   Or open **Settings > General > Integration & Files** and click **Install Shell Integration**.

2. Restart your shell or source the RC file:

   ```bash
   source ~/.bashrc    # bash
   source ~/.zshrc     # zsh
   ```

3. Verify the integration script exists:

   ```bash
   ls ~/.config/par-term/shell_integration.*
   ```

4. Check that your shell RC file contains the source block:

   ```bash
   # >>> par-term shell integration >>>
   if [ -d "$HOME/.config/par-term/bin" ]; then
       export PATH="$HOME/.config/par-term/bin:$PATH"
   fi
   if [ -f "$HOME/.config/par-term/shell_integration.bash" ]; then
       source "$HOME/.config/par-term/shell_integration.bash"
   fi
   # <<< par-term shell integration <<<
   ```

5. If reinstalling, uninstall first:

   ```bash
   par-term uninstall-shell-integration
   par-term install-shell-integration
   ```

### Keyboard Shortcuts Not Recognized

**Symptom:** Keybindings do not trigger the expected action, or modifier keys seem wrong.

**Cause:** On Linux/Windows, par-term uses `Ctrl+Shift` modifiers (not plain `Ctrl`) for most shortcuts to avoid conflicts with terminal control codes like `Ctrl+C`. macOS uses `Cmd`.

**Solution:**

1. Check the correct modifier for your platform:
   - **macOS**: `Cmd` for most shortcuts
   - **Linux/Windows**: `Ctrl+Shift` for most shortcuts
2. Review your keybindings in **Settings > Keys > Key Bindings**
3. See [KEYBOARD_SHORTCUTS.md](KEYBOARD_SHORTCUTS.md) for the complete shortcut reference
4. Custom keybindings in `config.yaml` override defaults -- check for conflicts

### Shift+Letter or Shift+Digit/Symbol Produces Wrong Character in crossterm Apps (macOS/Linux)

**Symptom:** On macOS or Linux, inside a crossterm-based application (e.g. Claude Code, Ratatui TUIs) pressing `Shift+a` produces lowercase `a`, or `Shift+1` produces `1` instead of `!`, `Shift+[` produces `[` instead of `{`, etc. Only reproduces outside tmux — tmux re-encodes the sequence and masks the bug.

**Cause:** The application sets modifyOtherKeys mode 2, which caused par-term to encode any Shift-modified printable as `CSI 27;2;<codepoint>~`. Crossterm receives this as `KeyEvent { code: Char(<base>), modifiers: SHIFT }` but cannot reverse-map a base codepoint to the layout-shifted character without keyboard-layout tables.

**Solution:**

Update to par-term v0.30.6+ — par-term now matches iTerm2's `iTermModifyOtherKeysMapper` reference exactly: any Shift-only combination (letters, digits, and symbols alike) is exempted from modifyOtherKeys encoding, and winit's layout-resolved shifted character is passed through verbatim. Ctrl+digit and Ctrl+Shift+digit still encode via modifyOtherKeys as before.

### Windows Modifier Keys Break After Notification

**Symptom:** On Windows, after a toast notification or popup briefly steals focus, `Shift`, `Ctrl`, or `Alt` stop working or behave incorrectly until the key is physically re-pressed.

**Cause:** `WM_NCACTIVATE(false)` fires when a notification becomes active, causing winit to emit `ModifiersChanged(empty)`. Because keyboard focus is never actually lost, no `WM_SETFOCUS` fires to restore state.

**Solution:**

1. Press and release the broken modifier key once to resynchronize state
2. Update to par-term v0.30.0+ — modifier state is now synthesized directly from physical `KeyboardInput` events as a fallback, preventing permanent breakage

### Modifier Keys Ignored for Special Keys Outside tmux

**Symptom:** Pressing `Shift+Arrow`, `Ctrl+Home`, `Alt+F1`, or other modifier combinations with special keys (arrows, Home, End, Insert, Delete, PageUp, PageDown, F1--F12) has no effect or sends the unmodified key sequence. This affects applications like vim, emacs, and readline that rely on modifier-parameterized sequences.

**Cause:** The input handler was not emitting xterm-standard modifier-parameterized escape sequences (e.g., `CSI 1;2A` for `Shift+Up`) for special keys when running outside tmux.

**Solution:**

par-term now emits correct xterm-standard modifier-parameterized sequences for all special keys with `Shift`, `Ctrl`, `Alt`, and their combinations when running outside a tmux session. No configuration changes are required.

> **Note:** Inside tmux, tmux handles modifier encoding independently.

### Ctrl+Alt+Letter Shortcuts Behave Identically to Plain Ctrl+Letter

**Symptom:** An app-level shortcut such as `Ctrl+Alt+R` (or `Ctrl+Alt+P`, etc.) triggers the same action as the plain `Ctrl+letter` shortcut, even when both modifiers are held. This affects TUI apps running under legacy keyboard encoding (no `modifyOtherKeys`/kitty-keyboard).

**Cause:** Without enhanced modifier reporting, `Ctrl+A`–`Ctrl+Z` are normally encoded as C0 control bytes (`\x01`–`\x1a`). The previous input path returned this byte before checking whether Alt/Option was also held, so `Ctrl+Alt+P` and `Ctrl+P` both produced `\x10`.

**Solution:**

par-term now preserves the Alt modifier for Ctrl+letter chords when enhanced modifier reporting is unavailable. With the default `esc` Option-key mode, `Ctrl+Alt+P` emits `\x1b\x10` — an ESC-prefixed control byte that terminals and TUI apps treat as Meta+Ctrl+letter, distinct from plain `Ctrl+P`. The `meta` mode emits the high-bit form (`\x90`) instead. No configuration changes are required.

### Shift+Enter Ignored Inside Tmux by pi / Other Kitty-Keyboard TUIs

**Symptom:** Inside a tmux session, `Shift+Enter` silently does nothing in the `pi` agent (and other TUIs that use the kitty-keyboard protocol), even though it inserts a soft newline correctly outside tmux. Claude Code and non-kitty TUIs are unaffected.

**Cause:** Apps that detect `$TMUX` negotiate the kitty-keyboard protocol with tmux. In that mode a raw `\n` is no longer interpreted as Shift+Enter — only the kitty escape `\x1b[13;2u` is. par-term was always emitting LF per the iTerm2 convention, so the keystroke silently no-op'd once kitty-keyboard was active.

**Solution:**

Update to par-term v0.30.8+ — the input path now detects tmux on both code paths and emits the correct sequence:

1. **Gateway mode (`tmux -CC`):** Shift+Enter is routed via `send-keys -t %N -H 0a` so the literal LF bypasses tmux's per-pane `modifyOtherKeys` re-encoding.
2. **Subprocess tmux:** uses the terminal's alternate screen buffer state as the primary detection signal — TUI apps (and tmux wrapping TUIs) always enter alternate screen. When active, Shift+Enter emits `\x1b[13;2u` so tmux's `extended-keys on` parser can re-encode for the pane's negotiated protocol. Process-tree detection via `sysinfo` is kept as a fallback.
3. **Outside tmux / shell context (no alternate screen):** the iTerm2 `\n` convention is preserved, so Claude Code and other non-kitty TUIs keep seeing a soft newline.

### Copy and Paste Issues

**Symptom:** `Cmd+V` or `Ctrl+V` does not paste, or copied text is empty.

**Cause:** On macOS, the system menu accelerators (muda) intercept `Cmd+V/C/A` before the terminal processes them. Clicking the window to focus it can clear the clipboard selection.

**Solution:**

1. Ensure you are using the correct shortcut for your platform (`Cmd+C/V` on macOS, `Ctrl+Shift+C/V` on Linux/Windows)
2. If paste does not work in the settings window, par-term injects paste events directly -- this is handled automatically
3. For clipboard images, `Cmd+V` forwards to the terminal when the clipboard contains an image but no text
4. If focus-clicking clears your clipboard, this is a known mitigation where the first mouse click that focuses the window is suppressed

### Text Selection Highlight Stays Fixed While Scrolling

**Symptom:** After making a text selection and then scrolling, the highlight remains frozen at its original visual position on screen while the selected content scrolls out of view.

**Cause:** In versions before v0.30.1, selection coordinates were stored as viewport-relative rows with no record of the scroll offset at capture time. After scrolling, the highlight tested the original viewport rows, freezing it visually.

**Solution:**

Update to par-term v0.30.1+ — `Selection` now records the scroll offset at capture time, and the renderer adjusts the highlighted rows by the offset delta before drawing. This applies to normal, line, and rectangular selection modes in both single-pane and split-pane layouts.

### Mouse Behavior Issues

**Symptom:** Mouse clicks or scroll events behave unexpectedly, or text selection triggers accidentally on trackpad.

**Cause:** Applications running in the terminal may capture mouse events (mouse tracking mode). Trackpad jitter can cause micro-selections. In versions before v0.30.11, mouse event encoding also used exclusive write locks on the terminal, causing clicks to be silently dropped when the lock was contended.

**Solution:**

1. To select text when an application has mouse tracking enabled, hold `Shift` while clicking or dragging to bypass the application's mouse capture
2. par-term includes a drag dead-zone to suppress accidental micro-selections from trackpad jitter
3. Check mouse-related settings in **Settings > Pointer > Mouse**
4. If clicks are intermittently ignored in TUI apps (htop, lazygit), update to v0.30.11+ where mouse event paths use shared read locks

### Keyboard Input Stalls

**Symptom:** Keyboard input appears to stall or lag every 1–2 seconds, especially in tmux sessions. Keystrokes may be delayed or dropped entirely.

**Cause:** In versions before v0.30.11, keyboard write tasks used exclusive write locks on the outer `RwLock<TerminalManager>`, blocking the render pipeline and refresh polling. The lock contention was especially visible in tmux because tmux status-bar plugin scripts can block tmux's single-threaded event loop, causing the inner PTY mutex to be held longer.

**Solution:**

1. Update to par-term v0.30.11+ where all keyboard write paths use shared read locks
2. If stalls persist in tmux, check for heavy tmux status-bar plugins (e.g., `tmux-cpu`, `tmux-mem-cpu-load`) that run external scripts every few seconds — these can block tmux's event loop independently of par-term

### URL Underline Misaligned in Split Panes or During Scroll

**Symptom:** Hovering over a URL shows the underline at the wrong position -- offset horizontally in split panes, vertically during scroll, misaligned when a scrollbar is present, or incorrectly placed in alt-screen editors (vim, nano, etc.).

**Cause:** The URL detection overlay was not accounting for pane offsets in split layouts, scroll position, scrollbar width, or alt-screen viewport coordinates.

**Solution:**

URL underline positioning now correctly accounts for split pane offsets, scrollbar width, scroll position, and alt-screen mode. URL detection also runs without blocking the render loop, eliminating brief frame stalls when hovering over text. No configuration changes are required.

## SSH and Remote Issues

### Hosts Not Appearing in Quick Connect

**Symptom:** The SSH Quick Connect dialog (`Cmd+Shift+S` / `Ctrl+Shift+S`) shows no hosts or is missing expected entries.

**Cause:** SSH config file is missing or contains only wildcard entries, known_hosts is unreadable, or mDNS is not enabled.

**Solution:**

1. Verify `~/.ssh/config` exists and contains valid `Host` entries (not just `Host *` wildcards)
2. Check that `~/.ssh/known_hosts` is readable
3. For network-discovered hosts, enable mDNS in **Settings > Profiles > SSH > mDNS/Bonjour Discovery** or set `enable_mdns_discovery: true` in config

### Profile Not Auto-Switching on SSH

**Symptom:** Connecting to a remote host does not trigger automatic profile switching.

**Cause:** Auto-switch is disabled, profile hostname patterns do not match, or shell integration is not installed on the remote host.

**Solution:**

1. Ensure `ssh_auto_profile_switch: true` in your config
2. Verify the profile has `hostname_patterns` that match the remote hostname
3. Install shell integration on the remote host for OSC 7 hostname reporting (see [Shell Integration on Remote Hosts](#shell-integration-on-remote-hosts))

### mDNS Hosts Not Appearing

**Symptom:** Local network SSH hosts are not discovered in the Quick Connect dialog.

**Cause:** mDNS discovery is disabled, scan timeout is too short, or remote hosts do not advertise the SSH service.

**Solution:**

1. Enable mDNS in **Settings > Profiles > SSH > mDNS/Bonjour Discovery** or set `enable_mdns_discovery: true`
2. Increase `mdns_scan_timeout_secs` for slower networks (range: 1 to 10 seconds)
3. Ensure remote hosts advertise `_ssh._tcp` via Bonjour (macOS) or Avahi (Linux)

### Shell Integration on Remote Hosts

**Symptom:** Directory tracking and prompt navigation do not work in SSH sessions.

**Cause:** Shell integration is only installed locally and needs to be installed on each remote host separately.

**Solution:**

1. From the menu bar while connected to a remote host: **Shell > SSH > Install Shell Integration on Remote Host...**

   On Linux, open the in-app menu with the `☰` button in the tab bar (or the
   `toggle_menu` action) — the same **Shell** menu is there.

2. Or run manually in the SSH session:

   ```bash
   curl -sSL https://paulrobello.github.io/par-term/install-shell-integration.sh | sh
   ```

3. Restart the remote shell after installation for changes to take effect
4. Requirements: `curl` must be available on the remote host and you need write permission to modify shell RC files

## Performance Issues

### High CPU Usage

**Symptom:** par-term consumes excessive CPU even when idle.

**Cause:** Animated shaders rendering continuously, high refresh rate, or frequent terminal redraws.

**Solution:**

1. Enable power saving when the window is not focused:

   ```yaml
   pause_shaders_on_blur: true
   pause_refresh_on_blur: true
   unfocused_fps: 30
   ```

2. Disable animated shaders if not needed: `custom_shader_animation: false`
3. Reduce animation speed: `custom_shader_animation_speed: 0.5`
4. Check if a background process in the terminal is producing continuous output

### Slow Rendering

**Symptom:** Visible lag when scrolling, typing, or resizing the terminal.

**Cause:** Complex shaders, large scrollback buffer, or GPU driver performance.

**Solution:**

1. Reduce shader complexity or disable shaders temporarily to isolate the cause
2. Update GPU drivers to the latest version
3. Reproduce the lag with frame timing enabled, then read the log. The `FRAME_TIMING` and `EVENT_LOOP` lines come from par-term's own debug macros, which the `DEBUG_LEVEL` environment variable gates — `--log-level`, `log_level`, and `RUST_LOG` do not enable them:

   ```bash
   DEBUG_LEVEL=2 par-term
   grep -i "FRAME_TIMING\|EVENT_LOOP" "${TMPDIR:-/tmp}"/par_term_debug.log
   ```

   Per-phase render timing (`FRAME_TIMING`) reports animation, layout, gather, GPU, and post-render durations for frames exceeding 16ms. Inter-frame gap detection (`EVENT_LOOP`) reports gaps exceeding 100ms between event-loop iterations. Both thresholds are fixed constants. For development builds, `make run-debug` and `make run-trace` set `DEBUG_LEVEL=3` and `4`.
4. For a no-log diagnosis, press **F3** (`toggle_fps_overlay`, also `Ctrl+Alt+B`) to show the app's own rolling FPS overlay, reproduce the lag, and read the number directly. For deeper measurement procedure, see [Measuring Performance](MEASURING_PERFORMANCE.md).

### High Memory Usage

**Symptom:** par-term memory footprint is larger than comparable terminals.

**Cause:** Full-width scrollback rows, cached inline graphics, and per-pane background textures; the shared instance buffers also grow to hold the summed capacity of every pane in the window and are never shrunk.

**Solution:**

1. Reduce the scrollback buffer size in **Settings > Advanced > Terminal Emulation > Scrollback > Scrollback Lines**
2. Close unused tabs
3. Large inline images are cached in RGBA texture memory -- closing tabs with many inline images frees this memory

### Costs and caps worth knowing while tuning

- **`custom_shader_auto_dim_under_text` draws every pane twice** when enabled with a non-zero `custom_shader_auto_dim_strength`: panes are rendered into the shader's intermediate texture as a content mask, then rendered again into the surface. That is the one configuration costing two pane submits per frame; disable auto-dim if frame time matters more than the effect.
- **The inline-image cache is hard-capped at 100 entries and 256 MiB** and is not configurable (`par-term-render/src/graphics_renderer/upload.rs`). When either bound is exceeded, the least-recently-used textures are evicted and a scrolled-back image is re-uploaded when scrolled into view again.
- **Instance-buffer exhaustion is logged, never asserted.** When a frame's instances exceed the renderer's buffers, par-term logs `Instance buffers exhausted while building a pane batch: ... Later panes in this frame will be missing content.` and keeps going: panes drawn later in that frame lose content until the next frame. Grep the debug log for `Instance buffers exhausted` if content flickers in or out per frame.

### Known performance limits

Measured on an installed par-term build on an Apple Silicon Mac (M4), 2026-11-24, during ordinary use with one par-mux tab streaming output and the Settings window open for part of the capture; no load was generated. On that capture, 43,582 frames took a median 2.72 ms of work per frame (p90 5.02 ms), but only 39.5% of frame gaps were under 20 ms: 26.4% of gaps fell in the 52-58 ms band. The dominant causes were identified by the frame-path review and are being remediated, so treat these as current-state numbers rather than a permanent ceiling.

- **Many panes under a custom background shader.** Frame rate collapses when many panes share a window while a custom shader is active; the frame-path review attributed the cost to blocking core terminal locks taken about thirteen times per pane per drawn frame, on the same locks the PTY reader holds while parsing, plus a full rebuild of every pane each frame. This scenario has **not** been re-measured on the current build. Workaround: use fewer panes while a custom shader is enabled, or disable the shader while working in many-pane layouts.
- **Memory footprint.** par-term's footprint is several times Ghostty's for comparable content; a 2026 profiling effort measured 837 MB for a multi-pane composition. The largest contributors are full-width scrollback rows (the core's compact scrollback mode is not enabled), per-pane background-image textures that are never evicted, and the caps described above. Not re-measured on the current build.
- **The old macOS frame-rate cap is unverified.** A 2025 changelog entry recorded macOS holding about 22-25 FPS despite `displaySyncEnabled = false` on the pre-wgpu rendering stack. Whether that cap still applies on the current wgpu-based renderer has **not** been re-measured; do not assume it is still current in either direction. The entry in [CHANGELOG.md](../../CHANGELOG.md) carries the same annotation.

## Configuration Issues

### Config Not Loading

**Symptom:** Settings revert to defaults on startup, or config changes have no effect.

**Cause:** Config file is missing, has syntax errors, or is in the wrong location.

**Solution:**

1. Verify the config file location:
   - **macOS/Linux**: `~/.config/par-term/config.yaml`
   - **Windows**: `%APPDATA%\par-term\config.yaml`

2. Check for YAML syntax errors. A common issue is incorrect indentation or missing quotes:

   ```bash
   # Validate YAML syntax
   python3 -c "import yaml; yaml.safe_load(open('$HOME/.config/par-term/config.yaml'))"
   ```

3. Press `F5` to reload the configuration without restarting par-term
4. Check the debug log for config-related errors:

   ```bash
   par-term --log-level debug
   grep -i "config\|yaml\|parse" "${TMPDIR:-/tmp}"/par_term_debug.log
   ```

### Settings Not Saving

**Symptom:** Changes made in the Settings UI revert after closing or restarting par-term.

**Cause:** The config file is not writable, or another process is modifying it.

**Solution:**

1. Settings are saved automatically when the Settings window is closed and are debounced during live editing -- there is no manual Save button
2. Verify the config directory is writable:

   ```bash
   ls -la ~/.config/par-term/
   ```

3. Check that no other process has the config file locked

### Profile Switching Issues

**Symptom:** Profiles do not apply correctly, or the wrong profile activates.

**Cause:** Profile order matters for auto-switching (first match wins), or directory patterns do not match the current path.

**Solution:**

1. Check profile order in **Settings > Profiles > Profiles** -- the first matching profile wins
2. For directory-based switching, verify patterns use correct glob syntax:
   - Patterns support `~` for home directory expansion
   - Pattern matching is case-insensitive
3. Directory switching requires shell integration for OSC 7 CWD tracking
4. Profiles are stored in `~/.config/par-term/profiles.yaml`

### Arrangement Restore Issues

**Symptom:** Restoring a window arrangement places windows on the wrong monitor, or tabs appear with incorrect properties.

**Cause:** Monitor layout has changed since the arrangement was saved, or the arrangement file is corrupted.

**Solution:**

1. par-term maps saved monitors to current monitors by name first, then by index, and falls back to the primary monitor. If your monitor configuration has changed, windows may land on a different display.
2. Window positions are clamped to ensure at least 100 pixels remain visible -- if a window appears in an unexpected position, this clamping moved it onto the visible area.
3. Save a new arrangement to capture the current monitor layout.
4. Arrangements are stored in:
   - **macOS/Linux**: `~/.config/par-term/arrangements.yaml`
   - **Windows**: `%APPDATA%\par-term\arrangements.yaml`

## Crash Recovery

par-term has a panic boundary that can preserve your open tabs when the process dies from a Rust panic. It is narrow on purpose, and it is off unless you have enabled Restore windows on launch — read this before assuming a crash cost you nothing, or that it should have cost you nothing.

### Tabs Lost After a Crash

**Symptom:** par-term disappeared and reopened with no tabs, or with windows much older than what was open.

**Cause:** one of three things, in rough order of likelihood.

**1. `restore_session` is disabled.** This is the default (`restore_session: false`), and crash recovery is gated on the same setting as the ordinary save of your windows. With it off nothing is ever captured, so there is nothing for the panic handler to write — no crash file appears, and none would be consumed if it did.

```yaml
# ~/.config/par-term/config.yaml
restore_session: true
```

**2. Nothing had been captured yet.** With `restore_session` enabled, the event loop republishes a snapshot at most every **5 seconds**, and only while at least one window is actually open. A panic during startup, before the first snapshot, has nothing to preserve. A panic later loses at most whatever changed in the last few seconds — a tab you opened a moment before the crash may be missing while everything else returns.

**3. The crash was not a panic.** See the next section.

**How recovery works when it does fire:** the handler writes `crash_session.yaml` into your config directory — deliberately *not* over `last_session.yaml`, so a bad snapshot can never destroy the good saved-windows file. On the next launch, par-term prefers the crash file over the normal saved-windows file (the normal one is only written on a clean exit, so after a crash it is stale) and shows the toast *"Recovered your windows after a crash — scrollback not restored"* in every restored window. Either file is consumed on use. A crash file that is empty or unparseable is discarded rather than retried forever. See [Restoring Windows and Reopening Tabs > Recovery After a Crash](../features/SESSION_MANAGEMENT.md#recovery-after-a-crash) for the feature-side description.

A `crash_session.yaml` left in your config directory is safe to delete — the next launch consumes it regardless. par-term removes a stale one itself on any clean exit, with one deliberate exception: if *this* run's panic handler wrote the file, a later clean exit keeps it, because on some platforms the event loop can return normally after a panic the handler already rescued.

### What Crash Recovery Does Not Cover

**Only panics reach the handler.** A `SIGSEGV`, a `SIGBUS`, a stack overflow, an out-of-memory abort, a `kill -9`, or a double panic all terminate the process without running any hook. Nothing is written in those cases and there is nothing to recover — the absence of a crash file is not evidence that recovery is broken.

**Only the main event-loop thread.** A panic on a spawned worker thread does not end the process; par-term keeps running and reports it to the log. No crash file is written, because manufacturing a "crash recovery" out of a survivable fault would be worse than the fault.

**Only window structure, not terminal content.** What comes back is window geometry, the tab list, per-tab working directories and titles, and split-pane layout. **Scrollback, shell history, running processes and anything typed but not yet run are gone.** Restored tabs start fresh shells in the recorded directories; they are not the same processes.

**Only the first panic.** If the process panics more than once, the first snapshot is the one kept — everything after the first panic was produced by a program already in an unknown state.

### Finding the Crash Report

The panic report goes to the debug log, but by the time you look you have almost certainly restarted par-term, and startup rolls the previous log aside. **The report is in `par_term_debug.log.1`, not the live log:**

```bash
cat "${TMPDIR:-/tmp}"/par_term_debug.log.1
```

Look for `PANIC` category lines: the panic message with its source location, followed by a line reporting what the panic boundary managed to do — `session snapshot written`, `no snapshot to write`, `session already preserved by an earlier panic`, or `snapshot write FAILED`. That last one means a snapshot existed but the file could not be written (a full disk or a read-only config directory).

Only one generation of the log is kept, so relaunching a second time overwrites `.1` and the report is gone. Copy it before reproducing. Set `RUST_BACKTRACE=1` before the run to get a backtrace alongside the panic. Full rotation details are in [LOGGING.md](../LOGGING.md).

## Update Issues

### Self-Update Refused

**Symptom:** Running `par-term self-update` displays a message about Homebrew or cargo installation and refuses to update.

**Cause:** par-term detected that it was installed via a package manager (Homebrew or cargo) and will not perform in-place updates to avoid inconsistencies with the package manager's tracking.

**Solution:**

Use the appropriate package manager command:

```bash
# Homebrew
brew upgrade --cask par-term

# Cargo
cargo install par-term
```

### Platform Binary Not Found

**Symptom:** Error: "Could not find asset '<asset>' in the latest GitHub release."

**Cause:** The latest GitHub release does not contain a binary for your OS and architecture.

**Solution:**

Check the [releases page](https://github.com/paulrobello/par-term/releases) for supported platforms. If your platform is not listed, build from source.

### Update Failed Network Error

**Symptom:** Error: "Failed to fetch latest release info from GitHub: <error>."

**Cause:** Network connectivity issue or GitHub API rate limit.

**Solution:**

1. Check your internet connection
2. Try again later -- GitHub enforces API rate limits
3. par-term enforces a minimum one-hour interval between API requests to avoid rate limiting

### Permission Denied During Update

**Symptom:** Error: "Failed to replace binary: Permission denied"

**Cause:** The running process does not have write access to its installation directory.

**Solution:**

On Linux, if the binary is in a system directory (e.g., `/usr/local/bin/`), you may need elevated permissions. Consider installing to a user-writable location or using a package manager instead.

### Updated App Blocked by Gatekeeper

**Symptom:** After updating, macOS reports the app "is damaged and can't be opened."

**Cause:** macOS quarantine attributes were applied to the downloaded update. The self-updater normally strips these via `xattr -cr`, but this can fail if the update was interrupted.

**Solution:**

```bash
xattr -cr /Applications/par-term.app
```

If the problem persists, verify that the binary is not corrupted by comparing its checksum against the release asset on the [GitHub releases page](https://github.com/paulrobello/par-term/releases).

### Old Version Still Running After Update

**Symptom:** After a successful update, `par-term --version` still shows the old version.

**Cause:** The update replaces the binary on disk, but the running process continues using the old version until restarted.

**Solution:**

Close and reopen par-term. A restart is required after every update to use the new version.

## Getting Help

If the solutions in this guide do not resolve your issue:

1. **Collect diagnostic information:**
   - Start par-term with `make run-trace` (enables `RUST_LOG=trace`, `DEBUG_LEVEL=4`, and `--log-level trace`)
   - Reproduce the issue
   - Copy the debug log for your bug report — `make tail-log` prints its path, or use `"${TMPDIR:-/tmp}"/par_term_debug.log`. For a crash you have already restarted from, take `"${TMPDIR:-/tmp}"/par_term_debug.log.1` instead

2. **Include system information:**
   - Operating system and version
   - GPU model and driver version
   - par-term version (`par-term --version`)
   - Installation method (Homebrew, cargo, standalone binary, app bundle)

3. **Config file location:**
   - **macOS/Linux**: `~/.config/par-term/config.yaml`
   - **Windows**: `%APPDATA%\par-term\config.yaml`

4. **Report bugs** on GitHub Issues: [https://github.com/paulrobello/par-term/issues](https://github.com/paulrobello/par-term/issues)

## Related Documentation

- [Debug Logging](../LOGGING.md) - Full logging configuration and module filtering
- [Custom Shaders Guide](../features/CUSTOM_SHADERS.md) - Shader creation, uniforms, and debugging
- [Integrations](../features/INTEGRATIONS.md) - Shell integration installation and management
- [SSH Host Management](../features/SSH.md) - SSH profiles, discovery, and auto-switching
- [Profiles](../features/PROFILES.md) - Profile system, auto-switching, and storage
- [Arrangements](../features/ARRANGEMENTS.md) - Window layout save and restore
- [Restoring Windows and Reopening Tabs](../features/SESSION_MANAGEMENT.md) - Restore windows on launch, reopen closed tab, and crash recovery
- [Self-Update](../features/SELF_UPDATE.md) - Update checking, installation types, and CLI usage
- [Keyboard Shortcuts](KEYBOARD_SHORTCUTS.md) - Complete keybinding reference
- [Architecture Overview](../architecture/ARCHITECTURE.md) - System design and component overview
