# Semantic History

Click file paths in terminal output to open them directly in your editor. Semantic history detects file paths with optional line and column numbers, letting you jump straight from compiler output, stack traces, and build logs to the relevant source code.

## Table of Contents

- [Overview](#overview)
- [How It Works](#how-it-works)
  - [Path Detection](#path-detection)
  - [Supported Path Formats](#supported-path-formats)
  - [Opening Files](#opening-files)
- [Editor Modes](#editor-modes)
  - [Environment Variable (Default)](#environment-variable-default)
  - [Custom Editor Command](#custom-editor-command)
  - [System Default](#system-default)
- [Configuration](#configuration)
- [Link Handler](#link-handler)
- [Settings UI](#settings-ui)
- [Examples](#examples)
  - [Editor Command Examples](#editor-command-examples)
  - [Common Scenarios](#common-scenarios)
- [Troubleshooting](#troubleshooting)
- [Related Documentation](#related-documentation)

## Overview

```mermaid
graph TD
    Output[Terminal Output]
    Detect[Path Detection]
    Highlight[Highlight Path]
    Click[Cmd/Ctrl + Click]
    Resolve[Resolve Path]
    Open[Open in Editor]

    Output --> Detect
    Detect --> Highlight
    Highlight --> Click
    Click --> Resolve
    Resolve --> Open

    class Output primary
    class Detect data
    class Highlight external
    class Click active
    class Resolve neutral
    class Open primary

    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:3px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff
    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef external fill:#4a148c,stroke:#9c27b0,stroke-width:2px,color:#ffffff
    classDef neutral fill:#37474f,stroke:#78909c,stroke-width:2px,color:#ffffff
```

**Purpose:** Jump from terminal output directly to source code in your editor

**Key Features:**
- Detects file paths in terminal output with optional line:column numbers
- Opens files in your configured editor at the exact location
- Opens directories in your system file manager
- Resolves relative paths using the shell's current working directory
- Visual highlighting of detected paths

## How It Works

### Path Detection

Semantic history scans terminal output for file path patterns. Detected paths are highlighted with a configurable color (default: bright cyan `#4FC3F7`) and an optional underline to indicate they are clickable. The highlight color, underline visibility, and underline style (solid or stipple) are all configurable.

Paths are detected when they start with:
- `./` (current directory)
- `../` (parent directory)
- `~/` (home directory)
- `/` (absolute path — must have at least two components and appear at the start of a line or after whitespace to reduce false positives)
- A bare relative form like `docs/foo.html`: one or more `name/` components followed by a filename that carries an extension, at the start of a line or after whitespace. Because that grammar also fits ordinary `word/word.ext` text, a bare-relative match is only highlighted and clickable when the path actually exists under the pane's current working directory.

### Supported Path Formats

| Format | Example | Description |
|--------|---------|-------------|
| Path only | `./src/main.rs` | Opens file at line 1 |
| Path only (bare relative) | `docs/guide.html` | Opens file at line 1; must exist under the pane's working directory <!-- doc-path: example --> |
| Path only (absolute) | `/usr/local/bin/cargo` | Opens absolute path (two+ components required) |
| Path:line | `./src/main.rs:42` | Opens file at line 42 |
| Path:line:col | `./src/main.rs:42:10` | Opens file at line 42, column 10 |
| Bracket notation | `./src/main.rs[42]` | Opens file at line 42 |
| Bracket with col | `./src/main.rs[42, 10]` | Opens file at line 42, column 10 |
| Parenthesis notation | `./src/main.rs(42)` | Opens file at line 42 |
| Parenthesis with col | `./src/main.rs(42, 10)` | Opens file at line 42, column 10 |

### Opening Files

| Platform | Action |
|----------|--------|
| macOS | `Cmd + Click` on a highlighted path |
| Windows/Linux | `Ctrl + Click` on a highlighted path |

**Path resolution:**
1. `~/` is expanded to the user's home directory
2. `./`, `../`, and bare relative paths (`docs/foo.html`) are resolved relative to the shell's current working directory
3. The path is verified to exist before attempting to open
4. Directories open in the system file manager (Finder, Explorer, Nautilus)

## Editor Modes

Three modes control how files are opened:

### Environment Variable (Default)

Uses the `$EDITOR` or `$VISUAL` environment variable to determine the editor.

1. Checks `$EDITOR` first
2. Falls back to `$VISUAL` if `$EDITOR` is not set
3. Falls back to system default if neither is set

### Custom Editor Command

Specify a custom editor command with placeholder support:

| Placeholder | Replaced With |
|-------------|---------------|
| `{file}` | The file path |
| `{line}` | Line number (defaults to 1) |
| `{col}` | Column number (defaults to 1) |

If no `{file}` placeholder is found, the file path is appended to the command.

**How the command is run:** when the command contains `{file}` and no shell metacharacters (pipes, `&`, `;`, `$`, backticks, parentheses, braces, redirects, `~`, backslashes, or single quotes outside the placeholders), it is split into arguments and spawned directly, with no shell involved. Otherwise the command runs through your login shell (`$SHELL -lc`, or `cmd /C` on Windows) with the substituted values shell-escaped. A bare `$EDITOR` value such as `vim` has no `{file}` placeholder, so it takes the shell path with the file appended.

If Custom mode is selected but the command is empty, the file opens with the system default application.

### System Default

Opens files with the operating system's default application for that file type. Ignores custom editor settings.

## Configuration

```yaml
# Enable/disable semantic history (default: true)
semantic_history_enabled: true

# Editor selection mode: environment_variable, custom, system_default
semantic_history_editor_mode: environment_variable

# Custom editor command (only used with "custom" mode; default: empty)
# Supports {file}, {line}, {col} placeholders
semantic_history_editor: "code -g {file}:{line}"

# Link highlight color as RGB array (default: bright cyan #4FC3F7)
link_highlight_color: [79, 195, 247]

# Apply highlight color to link text (default: true)
# Disable to underline only without changing text color
link_highlight_color_enabled: true

# Show underlines on highlighted links (default: true)
link_highlight_underline: true

# Underline style: solid or stipple (default: stipple)
link_underline_style: stipple

# Allow Cmd/Ctrl+Click to open file:// hyperlinks via the OS handler (default: false)
allow_file_scheme_urls: false
```

## Link Handler

By default, clicking a URL in the terminal opens it in the system's default browser. The `link_handler_command` option lets you override this behavior with a custom command.

```yaml
# Custom link handler command (empty string uses system default)
link_handler_command: ""
```

The command is split into arguments before `{url}` is substituted, so the URL always stays a single argument. Clicked URLs without a scheme (for example `www.example.com`) get `https://` prepended.

Only `http`, `https`, and `mailto` URLs are opened. `file://` links are refused unless `allow_file_scheme_urls` is enabled (default: false), and other schemes such as `ftp://` are always refused.

**Examples:**

```yaml
# Open links in Firefox
link_handler_command: "firefox {url}"

# Open links in a specific Chrome profile
link_handler_command: "open -a \"Google Chrome\" {url}"

# Open links in a private browsing window
link_handler_command: "firefox --private-window {url}"
```

When `link_handler_command` is empty (the default), par-term falls back to the operating system's default browser.

**Settings UI:** Settings > General > Search & Links > Semantic History > "Link handler"

> **⚠️ Warning:** The Settings UI validates that the `{url}` placeholder is present in the command. A warning appears if the placeholder is missing, since the URL would not be passed to the handler.

## Settings UI

Semantic history is configured in **Settings > General > Search & Links > Semantic History**:

- **Link handler** - Custom command to open URLs (empty uses system default browser)
- **Allow opening file:// links** - Toggle to let Cmd/Ctrl+Click open `file://` hyperlinks via the OS handler (off by default; see [Mouse Features](MOUSE_FEATURES.md) for the URL scheme allowlist)
- **Enable file path detection** - Toggle to turn file path detection on or off
- **Link highlight color** - Color picker for the highlight color applied to detected paths and URLs
- **Change text color on hover** - Toggle to apply highlight color to link text (disable to underline only)
- **Underline highlighted links** - Toggle underlines on highlighted links
- **Underline style** - Choose between Solid and Stipple (dotted) underline styles (shown only when "Underline highlighted links" is enabled)
- **Editor mode** - Dropdown to select between Environment Variable, Custom, or System Default
- **Editor command** - Text field for the editor command (shown only in Custom mode)

## Examples

### Editor Command Examples

```yaml
# VS Code
semantic_history_editor: "code -g {file}:{line}"

# Sublime Text
semantic_history_editor: "subl {file}:{line}"

# Vim (in terminal)
semantic_history_editor: "vim +{line} {file}"

# Neovim
semantic_history_editor: "nvim +{line} {file}"

# Emacs
semantic_history_editor: "emacs +{line} {file}"

# IntelliJ IDEA
semantic_history_editor: "idea --line {line} {file}"

# Zed
semantic_history_editor: "zed {file}:{line}"
```

### Common Scenarios

**Rust compiler output:**
```
error[E0425]: cannot find value `x` in this scope
 --> ./src/main.rs:42:10
```
Cmd/Ctrl+Click on `./src/main.rs:42:10` opens `src/main.rs` at line 42, column 10.

**Python stack trace:**
```
  File "./app/handlers.py", line 15, in process
```
Cmd/Ctrl+Click on `./app/handlers.py` opens `handlers.py`. The path is detected, but Python's `, line N` suffix is not one of the supported line-number formats (`:N`, `[N]`, `(N)`), so the file opens at line 1. <!-- doc-path: example -->

**Build output with relative paths:**
```
../shared/utils.rs:30: warning: unused variable
```
Cmd/Ctrl+Click on `../shared/utils.rs:30` resolves the relative path and opens at line 30.

## Troubleshooting

**Paths are not highlighted:**
- Verify `semantic_history_enabled` is `true` in config
- Relative paths must start with `./`, `../`, or `~/`
- Absolute paths (starting with `/`) are detected only when they have at least two path components and appear at the start of a line or after whitespace

**Editor doesn't open:**
- Check that the editor command is correct and the editor is in your PATH
- For custom mode, verify placeholder syntax: `{file}`, `{line}`, `{col}`
- Try `system_default` mode to verify the file can be opened at all

**Wrong file opens:**
- Relative paths are resolved from the shell's current working directory
- Ensure shell integration is installed for accurate CWD tracking

**Editor opens but wrong line:**
- Verify your editor supports the line number syntax in your command
- Some editors use `+line` (vim), others use `:line` (VS Code with `-g`)

## Related Documentation

- [Mouse Features](MOUSE_FEATURES.md) - All mouse interactions including URL clicking
- [Keyboard Shortcuts](../guides/KEYBOARD_SHORTCUTS.md) - Keyboard shortcut reference
- [Integrations](INTEGRATIONS.md) - Shell integration for CWD tracking
