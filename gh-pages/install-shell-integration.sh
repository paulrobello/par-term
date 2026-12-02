#!/bin/sh
# install-shell-integration.sh - Install par-term shell integration
#
# This script downloads and installs shell integration for par-term.
# It provides directory tracking, command notifications, and CWD sync.
#
# Usage: curl -sSL https://paulrobello.github.io/par-term/install-shell-integration.sh | sh
#
# Cross-platform compatible: macOS, Linux, Windows (Git Bash/WSL)

set -e

REPO="paulrobello/par-term"
# The tag selects the release manifest; the immutable commit selects its content.
# Update both with make bump-installer-ref when a release is published.
REF="v0.59.0"
SOURCE_COMMIT="89d414c380bdfd08e2ef789b586b7d79c69ee931"
BASE_URL="https://raw.githubusercontent.com/$REPO/$SOURCE_COMMIT/par-term-integrations/shell_integration"
MANIFEST_URL="https://github.com/$REPO/releases/download/$REF/shell-integration-SHA256SUMS"

# Markers for RC file updates
MARKER_START="# >>> par-term shell integration >>>"
MARKER_END="# <<< par-term shell integration <<<"

# Colors for output (if terminal supports it)
if [ -t 1 ]; then
    RED='\033[0;31m'
    GREEN='\033[0;32m'
    YELLOW='\033[1;33m'
    CYAN='\033[0;36m'
    NC='\033[0m' # No Color
else
    RED=''
    GREEN=''
    YELLOW=''
    CYAN=''
    NC=''
fi

# Detect OS and set config directory
detect_config_dir() {
    case "$(uname -s)" in
        Darwin)
            echo "$HOME/.config/par-term"
            ;;
        Linux)
            echo "${XDG_CONFIG_HOME:-$HOME/.config}/par-term"
            ;;
        MINGW*|MSYS*|CYGWIN*)
            # Backslash Windows paths break bash `source` lines; convert to
            # the POSIX form Git Bash understands.
            if command -v cygpath >/dev/null 2>&1; then
                cygpath -u "$APPDATA/par-term"
            else
                echo "$APPDATA/par-term"
            fi
            ;;
        *)
            echo "$HOME/.config/par-term"
            ;;
    esac
}

# Detect shell from $SHELL environment variable
detect_shell() {
    case "$(basename "$SHELL")" in
        bash) echo "bash" ;;
        zsh)  echo "zsh" ;;
        fish) echo "fish" ;;
        *)    echo "unknown" ;;
    esac
}

# Get the RC file for a shell
get_rc_file() {
    shell="$1"
    case "$shell" in
        bash)
            # Prefer .bashrc for interactive shells, but check for .bash_profile on macOS
            if [ -f "$HOME/.bashrc" ]; then
                echo "$HOME/.bashrc"
            elif [ -f "$HOME/.bash_profile" ]; then
                echo "$HOME/.bash_profile"
            else
                echo "$HOME/.bashrc"
            fi
            ;;
        zsh)
            echo "$HOME/.zshrc"
            ;;
        fish)
            echo "$HOME/.config/fish/config.fish"
            ;;
        *)
            echo ""
            ;;
    esac
}

# Get the script filename for a shell
get_script_name() {
    shell="$1"
    echo "par_term_shell_integration.$shell"
}

# Download a file using curl or wget
download_file() {
    url="$1"
    dest="$2"

    if command -v curl >/dev/null 2>&1; then
        curl -fsSL -o "$dest" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -qO "$dest" "$url"
    else
        printf "${RED}Error: curl or wget is required but not installed.${NC}\n"
        exit 1
    fi
}

# Hashes detect content changes, but do not authenticate a compromised publisher.
verify_manifest() {
    LC_ALL=C awk -v commit="$SOURCE_COMMIT" '
        NR == 1 { if ($0 != "# commit " commit) exit 1; next }
        {
            if (length($1) != 64 || $1 ~ /[^0-9a-f]/ ||
                $0 != $1 "  " $2) exit 1
            if ($2 !~ /^(par_term_shell_integration\.(bash|zsh|fish)|pt-dl|pt-ul|pt-imgcat)$/ ||
                seen[$2]++) exit 1
            count++
        }
        END { if (NR != 7 || count != 6) exit 1 }
    ' "$STAGE_DIR/SHA256SUMS" || {
        printf '%s\n' 'Error: missing, malformed, or wrong-commit shell integration manifest.' >&2
        exit 1
    }
}

verify_download() {
    expected=$(awk -v name="$1" '$2 == name { print $1 }' "$STAGE_DIR/SHA256SUMS")
    if command -v sha256sum >/dev/null 2>&1; then
        actual=$(sha256sum "$STAGE_DIR/$1")
    elif command -v shasum >/dev/null 2>&1; then
        actual=$(shasum -a 256 "$STAGE_DIR/$1")
    else
        printf '%s\n' 'Error: sha256sum or shasum is required.' >&2
        exit 1
    fi
    actual=${actual%% *}
    if [ -z "$expected" ] || [ "$actual" != "$expected" ]; then
        printf 'Error: SHA-256 mismatch for %s; active files were not changed.\n' "$1" >&2
        exit 1
    fi
}

# Escape a string for one double-quoted POSIX shell string (SEC-019): inside
# double quotes only \, ", $, and the backtick are special; backslashing each
# makes it literal, so a crafted config path cannot become command
# substitution or code at shell startup.
dq_escape() {
    printf '%s' "$1" | sed -e 's/["`$\\]/\\&/g'
}

# Escape a string for one double-quoted fish string: fish's special set is
# \, " and $ only (the backtick is literal there, and a backslash before a
# backtick is NOT an escape inside fish double quotes — it would leave a
# stray backslash in the path).
fish_dq_escape() {
    printf '%s' "$1" | sed -e 's/["\\$]/\\&/g'
}

# Generate the source block content for an RC file
get_source_line() {
    shell="$1"
    script_path="$2"
    bin_dir="$3"

    case "$shell" in
        fish)
            printf 'if test -d "%s"\n    set -gx PATH "%s" $PATH\nend\nsource "%s"' \
                "$(fish_dq_escape "$bin_dir")" "$(fish_dq_escape "$bin_dir")" "$(fish_dq_escape "$script_path")"
            ;;
        *)
            printf 'if [ -d "%s" ]; then\n    export PATH="%s:$PATH"\nfi\n[ -f "%s" ] && source "%s"' \
                "$(dq_escape "$bin_dir")" "$(dq_escape "$bin_dir")" "$(dq_escape "$script_path")" "$(dq_escape "$script_path")"
            ;;
    esac
}

# Remove existing integration block from RC file
remove_existing_block() {
    rc_file="$1"

    if [ ! -f "$rc_file" ]; then
        return
    fi

    if grep -q "$MARKER_START" "$rc_file" 2>/dev/null; then
        # Create a temp file and remove the block
        temp_file=$(mktemp)
        awk -v start="$MARKER_START" -v end="$MARKER_END" '
            $0 ~ start { skip=1; next }
            $0 ~ end { skip=0; next }
            !skip { print }
        ' "$rc_file" > "$temp_file"
        mv "$temp_file" "$rc_file"
    fi
}

# Add integration block to RC file
add_integration_block() {
    rc_file="$1"
    source_line="$2"

    # Ensure RC file exists
    touch "$rc_file"

    # Add the block
    printf "\n%s\n%s\n%s\n" "$MARKER_START" "$source_line" "$MARKER_END" >> "$rc_file"
}

# Main installation
main() {
    CONFIG_DIR=$(detect_config_dir)
    SHELL_TYPE=$(detect_shell)

    echo "============================================="
    echo "  par-term Shell Integration Installer"
    echo "============================================="
    echo ""

    if [ "$SHELL_TYPE" = "unknown" ]; then
        printf "${RED}Error: Unsupported shell: %s${NC}\n" "$(basename "$SHELL")"
        echo "Supported shells: bash, zsh, fish"
        exit 1
    fi

    SCRIPT_NAME=$(get_script_name "$SHELL_TYPE")
    RC_FILE=$(get_rc_file "$SHELL_TYPE")
    SCRIPT_PATH="$CONFIG_DIR/$SCRIPT_NAME"

    printf "Detected shell: ${CYAN}%s${NC}\n" "$SHELL_TYPE"
    printf "Config directory: ${CYAN}%s${NC}\n" "$CONFIG_DIR"
    printf "RC file: ${CYAN}%s${NC}\n" "$RC_FILE"
    echo ""

    # Verify the entire download set before touching active scripts or RC files.
    STAGE_DIR=$(mktemp -d)
    trap 'rm -rf "$STAGE_DIR"' 0
    trap 'exit 1' HUP INT TERM
    printf 'Downloading and verifying shell integration...\n'
    download_file "$MANIFEST_URL" "$STAGE_DIR/SHA256SUMS"
    verify_manifest
    for file in "$SCRIPT_NAME" pt-dl pt-ul pt-imgcat; do
        download_file "$BASE_URL/$file" "$STAGE_DIR/$file"
        verify_download "$file"
        chmod +x "$STAGE_DIR/$file"
    done

    BIN_DIR="$CONFIG_DIR/bin"
    mkdir -p "$CONFIG_DIR" "$BIN_DIR"
    if [ "$SHELL_TYPE" = "fish" ]; then
        mkdir -p "$(dirname "$RC_FILE")"
    fi
    cp "$STAGE_DIR/$SCRIPT_NAME" "$SCRIPT_PATH"
    for util in pt-dl pt-ul pt-imgcat; do
        cp "$STAGE_DIR/$util" "$BIN_DIR/$util"
    done
    chmod +x "$SCRIPT_PATH" "$BIN_DIR/pt-dl" "$BIN_DIR/pt-ul" "$BIN_DIR/pt-imgcat"
    printf "${GREEN}Verified and installed:${NC} %s\n" "$SCRIPT_PATH"
    echo ""

    # Update RC file
    printf "Updating RC file...\n"
    SOURCE_LINE=$(get_source_line "$SHELL_TYPE" "$SCRIPT_PATH" "$BIN_DIR")

    # Remove any existing block first
    remove_existing_block "$RC_FILE"

    # Add new block
    add_integration_block "$RC_FILE" "$SOURCE_LINE"
    printf "${GREEN}Updated:${NC} %s\n" "$RC_FILE"

    echo ""
    echo "============================================="
    printf "  ${GREEN}Installation complete!${NC}\n"
    echo "============================================="
    echo ""
    echo "Shell integration provides:"
    echo "  - Directory tracking (OSC 7)"
    echo "  - Command notifications (OSC 777)"
    echo "  - Current working directory sync"
    echo "  - File transfer utilities (pt-dl, pt-ul, pt-imgcat)"
    echo ""
    printf "${YELLOW}Restart your shell or run:${NC}\n"
    case "$SHELL_TYPE" in
        fish)
            echo "  source $RC_FILE"
            ;;
        *)
            echo "  source $RC_FILE"
            ;;
    esac
    echo ""
}

main "$@"
