# File Transfers

Native file transfer support for downloading, uploading, and displaying inline images using the iTerm2 OSC 1337 protocol, with native OS file dialogs and a real-time progress overlay.

## Table of Contents
- [Overview](#overview)
- [File Downloads](#file-downloads)
  - [Download Flow](#download-flow)
  - [Save Location Preferences](#save-location-preferences)
  - [Desktop Notifications](#desktop-notifications)
- [File Uploads](#file-uploads)
  - [Upload Flow](#upload-flow)
  - [Upload Cancellation](#upload-cancellation)
- [Progress Overlay](#progress-overlay)
- [Shell Integration Utilities](#shell-integration-utilities)
  - [pt-dl -- Download Files](#pt-dl----download-files)
  - [pt-ul -- Upload Files](#pt-ul----upload-files)
  - [pt-imgcat -- Display Inline Images](#pt-imgcat----display-inline-images)
  - [Installation](#utility-installation)
  - [SSH Usage](#ssh-usage)
  - [tmux and screen Support](#tmux-and-screen-support)
- [Configuration](#configuration)
  - [Settings UI](#settings-ui)
  - [Config File Options](#config-file-options)
- [Troubleshooting](#troubleshooting)
- [Related Documentation](#related-documentation)

## Overview

par-term implements the iTerm2 OSC 1337 File protocol for bidirectional file transfers between local and remote hosts. The system provides:

- **Native file dialogs** for save and open operations, matching OS conventions
- **Real-time progress overlay** showing all active transfers with progress bars
- **Desktop notifications** for transfer lifecycle events (received, completed, failed)
- **Shell utilities** (`pt-dl`, `pt-ul`, `pt-imgcat`) that work over SSH on any remote host

```mermaid
graph TD
    Protocol[iTerm2 OSC 1337 Protocol]
    Downloads[File Downloads]
    Uploads[File Uploads]
    Overlay[Progress Overlay]
    Utilities[Shell Utilities]

    Protocol --> Downloads
    Protocol --> Uploads
    Protocol --> Overlay

    Downloads --> SaveDialog[Native Save Dialog]
    Downloads --> Notify[Desktop Notifications]

    Uploads --> FilePicker[Native File Picker]
    Uploads --> Notify

    Utilities --> PtDl[pt-dl]
    Utilities --> PtUl[pt-ul]
    Utilities --> PtImgcat[pt-imgcat]

    class Protocol primary
    class Downloads active
    class Uploads data
    class Overlay external
    class Utilities utility
    class SaveDialog,FilePicker,Notify,PtDl,PtUl,PtImgcat neutral

    classDef primary fill:#e65100,stroke:#ff9800,stroke-width:3px,color:#ffffff
    classDef active fill:#1b5e20,stroke:#4caf50,stroke-width:2px,color:#ffffff
    classDef data fill:#0d47a1,stroke:#2196f3,stroke-width:2px,color:#ffffff
    classDef external fill:#4a148c,stroke:#9c27b0,stroke-width:2px,color:#ffffff
    classDef utility fill:#880e4f,stroke:#c2185b,stroke-width:2px,color:#ffffff
    classDef neutral fill:#37474f,stroke:#78909c,stroke-width:2px,color:#ffffff
```

## File Downloads

When a remote application or shell utility sends file data using the OSC 1337 File protocol with `inline=0`, par-term presents a native save dialog after any required confirmation.

### Download Flow

```mermaid
sequenceDiagram
    participant R as Remote Host
    participant T as Terminal (PTY)
    participant P as par-term
    participant D as Save Dialog
    participant F as Filesystem

    R->>T: OSC 1337 File=name=...;size=...;inline=0:base64data ST
    T->>P: Parse file transfer sequence
    P->>P: Show progress in overlay
    P->>P: Desktop notification (download received)
    P->>D: Open native save dialog
    D-->>P: User selects save path
    P->>F: Write file to disk
    P->>P: Desktop notification (download saved)
    P->>P: Update last used directory
```

The download process:

1. The terminal emulator core parses the OSC 1337 `File` escape sequence from the PTY output
2. The transfer appears in the progress overlay with a progress bar
3. When the transfer completes, par-term waits briefly for the overlay to render. After any required confirmation, the save dialog opens with the suggested filename.
4. The default directory in the save dialog is determined by your save location preference
5. After saving, a desktop notification confirms the download with the filename and size

### Save Location Preferences

You can configure where the save dialog opens by default. The setting controls the initial directory shown in the native save dialog:

| Option | Behavior |
|--------|----------|
| **Downloads folder** | Opens the system Downloads directory (default) |
| **Last used directory** | Remembers the directory from your most recent save |
| **Current working directory** | Uses the shell's current directory (requires shell integration) |
| **Custom directory** | Always opens a specific directory you choose |

> **Note:** If the configured directory is unavailable (e.g., shell integration not installed for CWD mode, or custom path does not exist), the save dialog falls back to the system Downloads folder.

### Desktop Notifications

par-term sends desktop notifications for file transfer lifecycle events:

- **Upload Requested** -- When a remote application requests a file upload
- **Download Received** -- When download data has been fully received (before the save dialog)
- **Download Rejected** -- When the remote-supplied filename is invalid
- **Download Saved** -- After a file is successfully written to disk, including filename, path, and size
- **Download Save Failed** -- If writing the file to disk fails
- **Upload Complete** -- After upload data is successfully transmitted
- **Upload Failed** -- If the upload file cannot be read or archived
- **File Transfer Failed** -- When a transfer fails for any reason

## File Uploads

When a terminal application requests an upload, par-term asks for confirmation by default before showing the native file picker. Any selected file is sent to the terminal that requested it, even if another tab is now active.

### Upload Flow

```mermaid
sequenceDiagram
    participant R as Remote Host
    participant T as Terminal (PTY)
    participant P as par-term
    participant F as File Picker

    R->>T: OSC 1337 RequestUpload=format=tgz ST
    T->>P: Upload request detected
    P->>P: Desktop notification (upload requested)
    P->>P: Confirm upload (default)
    P->>F: Open native file picker after approval
    alt User selects file
        F-->>P: File path
        P->>P: Read file from disk
        P->>T: Send base64-encoded data
        P->>P: Desktop notification (upload complete)
    else User cancels
        F-->>P: Cancelled
        P->>T: Cancel upload
    end
```

### Upload Cancellation

If you decline the confirmation or dismiss the picker without selecting a file, par-term cancels the upload request without sending file data. It attempts to send an abort signal to the requesting terminal if it is still open.

## Progress Overlay

A semi-transparent progress overlay appears at the bottom-right corner of the terminal window whenever file transfers are active. The overlay:

- Shows active transfers and transfers completed within the last 3 seconds, with directional indicators (down arrow for downloads, up arrow for uploads)
- Displays a progress bar for each transfer when the total size is known
- Shows an animated indeterminate bar when the total size is unknown
- Indicates how many completed downloads are waiting for the save dialog
- Indicates how many upload requests are pending
- Auto-hides 3 seconds after the last transfer completes
- Renders at the `Foreground` layer so it appears above terminal content and the scrollbar

Only one native dialog (save or file picker) is open at a time. If multiple transfers complete simultaneously, they queue up and each dialog opens in sequence after the previous one closes.

## Shell Integration Utilities

Three POSIX shell scripts provide convenient commands for file transfers and inline image display. They use the iTerm2 OSC 1337 protocol and work on any host, including remote servers accessed via SSH.

### pt-dl -- Download Files

`pt-dl` encodes files as base64 and sends them via OSC 1337 `File` with `inline=0`, triggering a native save dialog in par-term.

```bash
# Download a single file
pt-dl report.pdf

# Download multiple files
pt-dl file1.txt file2.txt file3.log

# Pipe data from stdin (requires --name)
cat /var/log/syslog | pt-dl --name syslog.txt
mysqldump mydb | pt-dl --name backup.sql
```

**Dependencies:** `base64`, `wc`, `printf`, `tr`, `basename` (standard Unix utilities)

### pt-ul -- Upload Files

`pt-ul` requests an upload. After any required confirmation, par-term opens the native file picker. It sends the selected file to the requesting terminal as a base64-encoded tar.gz archive.

```bash
# Upload to current directory
pt-ul

# Upload to a specific directory
pt-ul /tmp/uploads
```

**Dependencies:** `base64`, `printf`, `mktemp`, `tar`, `stty`

### pt-imgcat -- Display Inline Images

`pt-imgcat` displays images inline in the terminal. By default it sends iTerm2 OSC 1337 `File` sequences with `inline=1`; `--format kitty` switches to the Kitty graphics protocol. See [Inline Graphics](INLINE_GRAPHICS.md) for the underlying protocols.

```bash
# Display an image (iTerm2 OSC 1337, the default)
pt-imgcat photo.png

# Display with size constraints (cells or pixels)
pt-imgcat --width 80 --height 24 diagram.png
pt-imgcat --width 400px --height 300px image.jpg

# Display from stdin
cat screenshot.png | pt-imgcat
pt-imgcat - < screenshot.png

# Allow stretching (disable aspect ratio preservation)
pt-imgcat --no-preserve-aspect-ratio banner.png

# Kitty graphics protocol
pt-imgcat --format kitty photo.png
pt-imgcat --format kitty --width 80 --height 24 diagram.png
```

**Options:**

| Flag | Description |
|------|-------------|
| `--format <iterm2\|kitty>` | Graphics protocol: iTerm2 OSC 1337 (default) or Kitty APC |
| `--width <N>` | Width in cells or pixels (e.g., `80`, `400px`). Kitty format accepts cells only |
| `--height <N>` | Height in cells or pixels. Kitty format accepts cells only |
| `--preserve-aspect-ratio` | Maintain aspect ratio (default) |
| `--no-preserve-aspect-ratio` | Allow stretching |

**Kitty format behavior:**

- Sends `a=T,f=100,q=2` APC sequences, splitting the base64 payload into chunks of at most 4096 characters with `m=1`/`m=0` continuation markers.
- Cell-unit `--width`/`--height` values become `c=`/`r=` placement keys; pixel-unit values are rejected with an error.
- Input is validated as PNG (by magic bytes). JPEG, GIF, and WebP are auto-converted via `sips` (macOS) or ImageMagick `convert` when available; without a converter the script exits with guidance to install one or use `--format iterm2`.

**Dependencies:** `base64`, `wc`, `printf`, `tr`, `basename`. Kitty format additionally uses `fold`, `awk`, `mktemp`, and `sips` or ImageMagick `convert` for non-PNG input.

### Utility Installation

The utilities are installed automatically as part of shell integration. There are two ways to install them:

**From par-term Settings:**

Open Settings (F12) > General > Integration & Files > Shell Integration > **Install**

**Via curl on a remote host:**

```bash
curl -fsSL https://paulrobello.github.io/par-term/install-shell-integration.sh | bash
```

Both methods install the scripts to `~/.config/par-term/bin/` and configure your shell's PATH to include that directory. After installation, restart your shell or source your shell configuration:

```bash
source ~/.bashrc   # bash
source ~/.zshrc    # zsh
```

### SSH Usage

All three utilities work transparently over SSH because they rely only on standard Unix tools available on virtually any system. Install shell integration on the remote host and the utilities are immediately available:

```bash
# On the remote host
curl -fsSL https://paulrobello.github.io/par-term/install-shell-integration.sh | bash
source ~/.bashrc

# Download a remote log file to your local machine
pt-dl /var/log/app.log

# Display a remote chart inline
pt-imgcat /tmp/chart.png

# Upload a local config file to the remote host
pt-ul /etc/myapp/
```

The escape sequences travel through the SSH connection and are interpreted by par-term on your local machine.

### tmux and screen Support

The utilities automatically detect when running inside tmux or screen (by checking the `TERM` environment variable for `tmux*` or `screen*` prefixes) and wrap escape sequences in the appropriate passthrough format. No additional configuration is needed.

Kitty-format output (`--format kitty`) is wrapped the same way, with every ESC inside the passthrough doubled. After displaying an image the script advances tmux's cursor by the estimated image height so the shell prompt lands below the image (tmux's virtual terminal does not see passthrough content).

## Configuration

### Settings UI

File transfer settings are accessible in the Settings window under **General > Integration & Files > File Transfers**:

1. Open Settings with **F12** (or **Cmd+,** on macOS)
2. Navigate to the **General** tab in the sidebar and open the **Integration & Files** page
3. Expand the **File Transfers** section
4. Select your preferred download save location from the dropdown
5. If "Custom directory" is selected, enter a path or use the browse button to pick a folder
6. Use **Confirm file transfers** to select which transfers require approval before a picker opens

You can also find this section by typing `download`, `upload`, `transfer`, or `save location` in the Settings search box.

### Config File Options

The following options can be set in `config.yaml`:

```yaml
# Options: never, downloads, uploads, or both
file_transfer_confirmation: uploads

# Options: downloads, last_used, cwd, or !custom with a path
download_save_location: downloads

# Example: custom directory (YAML tag syntax, not a mapping)
# download_save_location: !custom "/Users/me/Transfers"
```

| Option | Type | Default | Description |
|--------|------|---------|-------------|
| `file_transfer_confirmation` | enum | `uploads` | Which transfers to confirm before a picker opens: `never`, `downloads`, `uploads`, or `both` |
| `download_save_location` | enum | `downloads` | Where the save dialog opens by default: `downloads`, `last_used`, `cwd`, or `!custom /path/to/dir` |
| `last_download_directory` | string | (none) | Automatically tracked; the directory from the most recent save (used when `last_used` is selected) |

## Troubleshooting

### Confirmation does not appear on Linux

Install `zenity` and ensure it is on par-term's `PATH`. Linux requires it for transfer confirmation. If confirmation is required and the dialog is unavailable, par-term refuses the request rather than opening a picker.

### Save dialog does not appear

**Symptom:** A file transfer completes but no save dialog opens.

**Possible causes:**
- Another native dialog is already open (dialogs are serialized and process one at a time)
- The terminal lock could not be acquired due to heavy concurrent activity

**Solution:** Wait for any open dialog to close. The pending download is queued and the save dialog appears automatically.

### Utilities not found after installation

**Symptom:** Running `pt-dl`, `pt-ul`, or `pt-imgcat` returns "command not found".

**Solution:**
1. Verify the scripts exist in `~/.config/par-term/bin/`
2. Check that `~/.config/par-term/bin` is in your PATH
3. Restart your shell or source your shell configuration file

### Transfers do not work over SSH

**Symptom:** Running `pt-dl` or `pt-imgcat` on a remote host produces no effect.

**Solution:**
- Verify shell integration is installed on the remote host
- Confirm `base64` is available on the remote system (`which base64`)
- Check that the SSH connection is not stripping escape sequences (some SSH configurations or jump hosts may filter non-standard escape sequences)

### Upload shows "Error: tar is required"

**Symptom:** `pt-ul` fails with a tar-related error on the remote host.

**Solution:** Install `tar` on the remote host. The upload utility packages files as tar.gz archives and requires tar for extraction.

### Current working directory option not working

**Symptom:** The save dialog opens to Downloads instead of the shell's current directory when `cwd` is selected.

**Solution:** Install shell integration, which provides working directory tracking via OSC 7. Without shell integration, par-term cannot determine the shell's current directory and falls back to the Downloads folder.

### Large file transfers are slow

**Symptom:** Transferring large files takes a long time.

**Explanation:** The OSC 1337 protocol base64-encodes all file data, which increases the transfer size by approximately 33%. For very large files, consider using `scp`, `rsync`, or other dedicated file transfer tools instead.

## Related Documentation

- [Integrations](INTEGRATIONS.md) - Shell integration installation and configuration
- [Keyboard Shortcuts](../guides/KEYBOARD_SHORTCUTS.md) - All keyboard shortcuts including Settings access
- [SSH](SSH.md) - SSH connection features and remote host management
- [Inline Graphics](INLINE_GRAPHICS.md) - Sixel, iTerm2, and Kitty protocol details, including Kitty placement geometry
