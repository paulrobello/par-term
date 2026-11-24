# Integrations

par-term provides optional integrations to enhance your terminal experience, including shell integration for improved directory tracking and a shader collection for visual effects.

## Table of Contents
- [Overview](#overview)
- [Shell Integration](#shell-integration)
  - [Features](#shell-features)
  - [Installation](#shell-installation)
  - [Supported Shells](#supported-shells)
  - [How It Works](#how-it-works)
  - [Troubleshooting](#troubleshooting-shell)
- [Remote Shell Integration](#remote-shell-integration)
- [par-mux Agent Extensions](#par-mux-agent-extensions)
  - [Session Hooks](#session-hooks)
- [Shader Installation](#shader-installation)
  - [Included Shaders](#included-shaders)
  - [Installation Methods](#shader-installation-methods)
  - [Manifest System](#manifest-system)
  - [Uninstallation](#shader-uninstallation)
- [Settings UI](#settings-ui)
- [CLI Commands](#cli-commands)
- [Related Documentation](#related-documentation)

## Overview

Integrations in par-term are optional enhancements that extend functionality:

```mermaid
graph TD
    Integrations[Integrations System]
    Shell[Shell Integration]
    Shaders[Shader Collection]
    UI[Settings UI]
    CLI[CLI Commands]

    Integrations --> Shell
    Integrations --> Shaders
    Integrations --> UI
    Integrations --> CLI

    Shell --> Bash[bash]
    Shell --> Zsh[zsh]
    Shell --> Fish[fish]

    Shaders --> Background[Background Effects]
    Shaders --> Cursor[Cursor Effects]

    class Integrations primary
    class Shell active
    class Shaders data
    class UI external
    class CLI accent
    class Bash,Zsh,Fish,Background,Cursor neutral

    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:3px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff
    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef external fill:#4a148c,stroke:#9c27b0,stroke-width:2px,color:#ffffff
    classDef accent fill:#880e4f,stroke:#c2185b,stroke-width:2px,color:#ffffff
    classDef neutral fill:#37474f,stroke:#78909c,stroke-width:2px,color:#ffffff
```

## Shell Integration

Shell integration enhances the terminal experience by enabling communication between your shell and par-term.

### Shell Features

- **Directory Tracking (OSC 7)**: Tab titles automatically update to show the current working directory
- **Command Exit Status (OSC 133)**: Last command's exit code is captured for display in the command history
- **Command Marks (OSC 133)**: Visual marks on the scrollbar show command boundaries (requires `scrollbar_command_marks`)
- **Current Working Directory Sync**: New tabs can inherit the current directory from the active tab

### Shell Installation

**Method 1: Settings UI (Recommended)**

1. Press `F12` to open Settings
2. Navigate to **General > Integration & Files**
3. In the **Shell Integration** section, click **Install** (or **Reinstall** if already installed)

**Method 2: CLI Command**

```bash
# Auto-detect shell
par-term install-shell-integration

# Specify shell explicitly
par-term install-shell-integration --shell bash
par-term install-shell-integration --shell zsh
par-term install-shell-integration --shell fish
par-term install-shell-integration --shell powershell
```

**Method 3: Manual Installation (via curl)**

```bash
curl -sSL https://paulrobello.github.io/par-term/install-shell-integration.sh | sh
```

### Supported Shells

| Shell | Script Location | RC File |
|-------|-----------------|---------|
| **bash** | `~/.config/par-term/shell_integration.bash` | `~/.bashrc` or `~/.bash_profile` |
| **zsh** | `~/.config/par-term/shell_integration.zsh` | `~/.zshrc` |
| **fish** | `~/.config/par-term/shell_integration.fish` | `~/.config/fish/config.fish` |
| **powershell** | `%APPDATA%\par-term\shell_integration.ps1` | `%USERPROFILE%\Documents\PowerShell\profile.ps1` (pwsh 7; `Documents\WindowsPowerShell\profile.ps1` on 5.1 is patched too on Windows; cross-platform pwsh uses `~/.config/powershell/profile.ps1`) |

### How It Works

The installation process:

1. Detects your current shell from the `$SHELL` environment variable (on Windows, PowerShell is detected from `PSModulePath` when `$SHELL` is unset)
2. Downloads the appropriate shell integration script
3. Saves it to `~/.config/par-term/`
4. Installs file transfer utilities (`pt-dl`, `pt-ul`, `pt-imgcat`) to `~/.config/par-term/bin/`
5. Adds a source block to your shell's RC file wrapped in markers:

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

### Troubleshooting Shell

**Integration not working after installation:**
1. Restart your shell or run `source ~/.bashrc` (or equivalent)
2. Verify the script exists: `ls ~/.config/par-term/shell_integration.*`
3. Check your RC file for the source line

**Reinstalling:**
```bash
par-term install-shell-integration
# Or uninstall first:
par-term uninstall-shell-integration
par-term install-shell-integration
```

## Remote Shell Integration

When working on a remote host via SSH, you can install shell integration directly from par-term without manually running commands.

### Installing on a Remote Host

**Method 1: Application Menu (Recommended)**

1. Establish an SSH connection to the remote host in a terminal tab
2. From the menu bar: **Shell > SSH > Install Shell Integration on Remote Host...**
   (on Linux, open the in-app menu with the `☰` button in the tab bar)
3. A confirmation dialog appears showing the exact command that will be sent
4. Click **Install** to send the command, or **Cancel** to dismiss

The command sent to the remote host:

```bash
curl -sSL https://paulrobello.github.io/par-term/install-shell-integration.sh | sh
```

**Method 2: Manual Installation**

If the menu option is not available, run the install command directly in your SSH session:

```bash
curl -sSL https://paulrobello.github.io/par-term/install-shell-integration.sh | sh
```

**Requirements:**
- An active SSH session to the remote host
- `curl` available on the remote host
- Permission to modify shell RC files on the remote host

> **📝 Note:** The install script auto-detects the remote shell (bash, zsh, or fish) and installs the appropriate integration script. Restart the remote shell after installation for changes to take effect.

## par-mux Agent Extensions

When you run agents (pi or omp) inside panes of a par-mux session, par-term can install an agent-state extension into each agent's extension directory. The extension reports the agent's state (working / blocked / idle, plus session identity) over the session's control socket, so the roster reflects what the agent itself says rather than screen scraping.

**Installation:**
```bash
par-term install-mux-extensions [-y|--yes]
par-term uninstall-mux-extensions
```

Targets:
- **pi**: `$PI_CODING_AGENT_DIR` or `~/.pi/agent`, under `extensions`
- **omp**: `$PI_CODING_AGENT_DIR` (omp is a pi fork and honors it) or `$PI_CONFIG_DIR`/`~/.omp`, under `agent/extensions`

Behavior notes:
- An agent that is not installed is reported and skipped — the install names the missing directory.
- Because both agents honor `PI_CODING_AGENT_DIR`, setting it makes both targets resolve to the same directory; the installer refuses rather than letting one agent's file shadow the other's.
- The extension is inert outside par-mux panes: it only reports when `PAR_MUX_ENV=1` and the pane's `PAR_MUX_SOCKET`/`PAR_MUX_PANE_ID` are set, which only happens inside a par-mux session.
- Uninstall removes only par-term's own file (identified by its `PAR_MUX_INTEGRATION_ID` header marker); a same-named file without the marker is left untouched.

### Session Hooks

Agents without an extension directory get a hook entry merged into their existing config instead of a file drop:

```bash
par-term install-mux-hooks [-y|--yes]
par-term uninstall-mux-hooks
```

- **claude**: `$CLAUDE_CONFIG_DIR/settings.json`, else `~/.claude/settings.json`
- **codex**: `$CODEX_HOME`, else `~/.codex`
- **grok**: `$GROK_HOME/hooks`, else `~/.grok/hooks`
- **muse**: `$XDG_CONFIG_HOME/muse/settings.json`, else `~/.config/muse/settings.json`
- **droid**: `~/.factory/settings.json`
- **copilot**: `$COPILOT_HOME/settings.json`, else `~/.copilot/settings.json`
- **cursor**: `$CURSOR_CONFIG_DIR/hooks.json`, else `~/.cursor/hooks.json`

These seven agents are the bulk `--install-agent-hooks` targets in par-mux 0.63. All have POSIX shell and Windows PowerShell assets. Additional agents recognized through scrape patterns are not necessarily hook-install targets.

The merge leaves your other settings, comments, and formatting untouched. Reinstalling is a no-op, and uninstalling removes only par-term's entries. All of the install, uninstall, status, and startup self-heal work is delegated to the shipped `par-mux` binary (`--install-agent-hooks`, `--uninstall-agent-hooks`, `--agent-hooks-status`, `--heal-agent-hooks`; the extensions use `--install-agent-extensions` and `--uninstall-agent-extensions`). Settings > Sessions shows the per-agent hook install status. See [MUX.md](MUX.md).

## Shader Installation

par-term includes a collection of 73 ready-to-use GLSL shaders (61 background + 12 cursor), cubemap environments, and texture packs.

### Included Shaders

**Background Effects:**
- Terminal-aware effects for progress, command state, pane focus, and scrollback depth
- CRT/Retro effects (scanlines, phosphor glow)
- Matrix rain, starfield, galaxy
- Plasma, fire, underwater
- Abstract visualizations
- Nature effects (clouds, rain, snow)
- Cubemap-based ambience shaders backed by bundled cubemap textures

**Texture Assets:**
- Cubemap environments under `shaders/textures/cubemaps/`
- Texture packs under `shaders/textures/packs/` for noise, gradients, paper, metal, and starfields

**Cursor Effects:**
- Glow, trail, ripple
- Blaze, sweep, warp
- Particle effects

See [SHADERS.md](SHADERS.md) for the complete shader gallery.

### Shader Installation Methods

**Method 1: First-Run Dialog**

On first launch, par-term offers to install optional integrations. Select **Custom Shaders**, **Shell Integration**, or both, then choose:
- **Install Selected**: Downloads and installs the selected integrations immediately
- **Skip**: Dismiss until par-term restarts
- **Never Ask**: Saves preference, never ask again

**Method 2: Settings UI**

1. Press `F12` to open Settings
2. Navigate to **Effects & Shaders > Background & Shader**
3. In the **Custom Shaders** section, click **Install**

**Method 3: CLI Command**

```bash
# Interactive (with confirmation prompt)
par-term install-shaders

# Non-interactive
par-term install-shaders -y
par-term install-shaders --force
```

**Method 4: Manual Installation (via curl)**

```bash
curl -sSL https://paulrobello.github.io/par-term/install-shaders.sh | sh
```

**Method 5: Combined Installation**

Install both shaders and shell integration at once:

```bash
par-term install-integrations
par-term install-integrations -y  # Non-interactive
```

### Manifest System

par-term tracks installed bundled shaders, cubemaps, and texture packs using a manifest file for safe updates and uninstallation. The `install-shaders` command installs files tracked by `shaders/manifest.json`, including GLSL shaders and bundled texture assets.

**Location:** `~/.config/par-term/shaders/manifest.json`

**Manifest Contents:**
```json
{
  "version": "0.30.12",
  "generated": "2026-04-30T23:05:46.147886+00:00",
  "files": [
    {
      "path": "crt.glsl",
      "sha256": "c70d2c9e6e023affc28eca536bc8c416...",
      "type": "shader",
      "category": "retro"
    },
    {
      "path": "cursor_blaze.glsl",
      "sha256": "f00623d94f15149f6af56ad20e9b6a2...",
      "type": "cursor_shader",
      "category": "cursor"
    },
    {
      "path": "textures/packs/noise/soft-value-128.png",
      "sha256": "8ed431a79fa7244de7f8c70b7c43583c...",
      "type": "texture",
      "category": "texture-pack-noise"
    }
  ]
}
```

The manifest tracks four file types: `shader` (background effects), `cursor_shader` (cursor effects), `texture` (cubemaps and texture packs), and `doc` (asset documentation). The `version` field reflects the par-term release that generated the manifest and updates on each shader release.

**File Status Detection:**
- **Unchanged**: Hash matches manifest (safe to update/remove)
- **Modified**: You've edited a bundled shader
- **UserCreated**: Your custom shader (not in manifest)
- **Missing**: Listed in manifest but deleted

### Shader Uninstallation

```bash
# Interactive (prompts for confirmation)
par-term uninstall-shaders

# Force removal
par-term uninstall-shaders --force
```

**What gets removed:**
- Bundled shader, cubemap, and texture-pack files with matching checksums
- Empty directories

**What gets preserved:**
- User-created shaders (not in manifest)
- Modified bundled shaders (different checksum; removed with `--force`)

## Settings UI

Settings (`F12`) provides a graphical interface for managing integrations: shell integration under **General > Integration & Files**, and custom shaders under **Effects & Shaders > Background & Shader**.

**Shell Integration Section:**
- Installation status indicator
- Detected shell display
- Install/Reinstall/Uninstall buttons
- Manual installation command (click to copy)

**Custom Shaders Section:**
- Installation status with shader count
- Installed version display
- Install/Reinstall/Uninstall buttons
- Open Folder button (reveals shader directory)
- Manual installation command (click to copy)

## CLI Commands

**Shell Integration:**
```bash
par-term install-shell-integration [--shell bash|zsh|fish]
par-term uninstall-shell-integration
```

**Shaders:**
```bash
par-term install-shaders [-y|--yes] [-f|--force]
par-term uninstall-shaders [-f|--force]
```

**Combined:**
```bash
par-term install-integrations [-y|--yes]
```

**par-mux Agent Extensions:**
```bash
par-term install-mux-extensions [-y|--yes]
par-term uninstall-mux-extensions
par-term install-mux-hooks [-y|--yes]
par-term uninstall-mux-hooks
```

## Related Documentation

- [SHADERS.md](SHADERS.md) - Complete shader gallery and descriptions
- [CUSTOM_SHADERS.md](CUSTOM_SHADERS.md) - Creating custom shaders
- [MUX.md](MUX.md) - par-mux sessions and agent roster
- [SSH Host Management](SSH.md) - SSH host profiles and quick connect
- [../README.md](../../README.md) - Project overview
