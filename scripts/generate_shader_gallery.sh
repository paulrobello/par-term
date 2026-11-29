#!/bin/bash
# Generate a gallery of screenshots for all background shaders
# Usage: ./scripts/generate_shader_gallery.sh [-f|--force] [--binary PATH] [output_dir]

set -e

usage() {
    printf 'Usage: %s [-f|--force] [--binary PATH] [output_dir]\n' "$0"
    printf '%s\n' \
        '  -f, --force    Overwrite existing screenshots (default: skip existing)' \
        '  --binary PATH  Use an already-built par-term executable instead of building release' \
        '  output_dir     Output directory (default: gh-pages/gallery)' \
        '' \
        'Captures open visible windows and require a macOS or Linux graphical desktop.'
}

FORCE=false
OUTPUT_DIR=""
PAR_TERM=""

while [[ $# -gt 0 ]]; do
    case $1 in
        -f|--force)
            FORCE=true
            shift
            ;;
        --binary)
            if [[ $# -lt 2 || -z "$2" || "$2" == -* ]]; then
                printf '%s\n' '--binary requires a path' >&2
                exit 1
            fi
            PAR_TERM="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        -*)
            printf 'Unknown option: %s\n' "$1" >&2
            exit 1
            ;;
        *)
            if [[ -n "$OUTPUT_DIR" ]]; then
                printf 'Unexpected extra output directory: %s\n' "$1" >&2
                exit 1
            fi
            OUTPUT_DIR="$1"
            shift
            ;;
    esac
done

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
SHADERS_DIR="$PROJECT_ROOT/shaders"
OUTPUT_DIR="${OUTPUT_DIR:-$PROJECT_ROOT/gh-pages/gallery}"

if [[ -z "$PAR_TERM" ]]; then
    echo "Building par-term in release mode..."
    cargo build --release --manifest-path "$PROJECT_ROOT/Cargo.toml"
    PAR_TERM="$PROJECT_ROOT/target/release/par-term"
fi
if [[ ! -f "$PAR_TERM" || ! -x "$PAR_TERM" ]]; then
    printf 'Not a usable par-term binary: %s is not an executable file\n' "$PAR_TERM" >&2
    exit 1
fi
# A bare filename is a path in the caller's directory, not a PATH lookup.
[[ "$PAR_TERM" == /* ]] || PAR_TERM="$PWD/$PAR_TERM"

SHADERS=()
for shader in "$SHADERS_DIR"/*.glsl; do
    [[ -f "$shader" && "${shader##*/}" != cursor_* ]] || continue
    SHADERS+=("${shader##*/}")
done
SHADER_COUNT=${#SHADERS[@]}
if [[ "$SHADER_COUNT" -eq 0 ]]; then
    echo "No shaders found in $SHADERS_DIR" >&2
    exit 1
fi

# The capture home also hides the user's fonts. The app then falls back to
# its embedded font with nothing but a debug-log line to show for it, and
# the line height changes: 36 rows are 540 px in the embedded font against
# 612 in JetBrains Mono. Stop here, before anything is created, when the
# gallery font is not installed rather than capture in another font.
GALLERY_FONT_DIRS="${GALLERY_FONT_DIRS:-$HOME/Library/Fonts:$HOME/.local/share/fonts:$HOME/.fonts:/Library/Fonts:/usr/share/fonts}"
GALLERY_FONTS="$(printf '%s\n' "$GALLERY_FONT_DIRS" | tr ':' '\n' | while IFS= read -r dir; do
    ls -- "$dir"/JetBrainsMono-*.ttf 2>/dev/null
done | sort -u)"
if [[ -z "$GALLERY_FONTS" ]]; then
    printf 'No JetBrains Mono font found (no JetBrainsMono-*.ttf in %s).\n' "$GALLERY_FONT_DIRS" >&2
    printf 'The gallery is captured in JetBrains Mono, whose line height sets the image height. Install it, or set GALLERY_FONT_DIRS to the directories that hold it.\n' >&2
    exit 1
fi

mkdir -p -- "$OUTPUT_DIR"
SCRATCH="$(mktemp -d)"
trap 'rm -rf -- "$SCRATCH"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
CAPTURE_HOME="$SCRATCH/home"
CAPTURE_CONFIG="$CAPTURE_HOME/.config"
CAPTURE_TMP="$SCRATCH/tmp"
mkdir -p "$CAPTURE_CONFIG/par-term" "$CAPTURE_TMP"
cp "$SCRIPT_DIR/shader_gallery_config.yaml" "$CAPTURE_CONFIG/par-term/config.yaml"
# The app resolves shaders under HOME, independent of XDG_CONFIG_HOME. Use
# basenames so shader_configs keys still match and relative textures resolve.
cp -R "$SHADERS_DIR" "$CAPTURE_CONFIG/par-term/shaders"
# Carry the gallery font into the capture home (see GALLERY_FONTS above).
if [[ "$(uname)" == Darwin ]]; then
    CAPTURE_FONT_DIR="$CAPTURE_HOME/Library/Fonts"
else
    CAPTURE_FONT_DIR="$CAPTURE_HOME/.local/share/fonts"
fi
mkdir -p "$CAPTURE_FONT_DIR"
while IFS= read -r font; do
    [[ -e "$CAPTURE_FONT_DIR/${font##*/}" ]] && continue
    cp -- "$font" "$CAPTURE_FONT_DIR/"
done <<< "$GALLERY_FONTS"

echo "Found $SHADER_COUNT background shaders"
echo "Output directory: $OUTPUT_DIR"
echo ""

# Counter for progress
CURRENT=0
SKIPPED=0
GENERATED=0
FAILED=0

for SHADER in "${SHADERS[@]}"; do
    CURRENT=$((CURRENT + 1))
    SHADER_NAME="${SHADER%.glsl}"
    OUTPUT_FILE="$OUTPUT_DIR/${SHADER_NAME}.png"

    # Skip if file exists and force is not enabled
    if [ -f "$OUTPUT_FILE" ] && [ "$FORCE" = false ]; then
        echo "[$CURRENT/$SHADER_COUNT] Skipping $SHADER_NAME (exists)"
        SKIPPED=$((SKIPPED + 1))
        continue
    fi

    echo "[$CURRENT/$SHADER_COUNT] Capturing $SHADER_NAME..."

    # The CLI sends the command at 1s, captures at 4s, and exits at 5s.
    CAPTURE_FILE="$SCRATCH/$SHADER_NAME.png"
    CAPTURE_LOG="$SCRATCH/capture.log"
    if env -u ENV -u BASH_ENV \
        HOME="$CAPTURE_HOME" XDG_CONFIG_HOME="$CAPTURE_CONFIG" \
        XDG_CACHE_HOME="$SCRATCH/cache" XDG_DATA_HOME="$SCRATCH/data" \
        XDG_STATE_HOME="$SCRATCH/state" TMPDIR="$CAPTURE_TMP" \
        PAR_TERM_NO_MIGRATE=1 RUST_LOG=info "$PAR_TERM" \
        --shader "$SHADER" \
        --screenshot "$CAPTURE_FILE" \
        --exit-after 5 \
        --command-to-send "echo 'Shader: $SHADER_NAME'; neofetch 2>/dev/null || fastfetch 2>/dev/null || echo 'par-term shader demo'" \
        > "$CAPTURE_LOG" 2>&1 && [[ -s "$CAPTURE_FILE" ]]; then
        grep -iE '(screenshot|error|failed|warning)' "$CAPTURE_LOG" || true
        mv -f -- "$CAPTURE_FILE" "$OUTPUT_FILE"
        echo "  Saved: $OUTPUT_FILE"
        GENERATED=$((GENERATED + 1))
    else
        cat "$CAPTURE_LOG" >&2
        printf '  Warning: Screenshot not created for %s\n' "$SHADER_NAME" >&2
        FAILED=$((FAILED + 1))
    fi
done

echo ""
echo "Gallery generation summary:"
echo "  Generated: $GENERATED"
echo "  Skipped:   $SKIPPED"
echo "  Failed:    $FAILED"
echo "  Total:     $SHADER_COUNT"
echo "Screenshots saved to: $OUTPUT_DIR"
if [ "$SKIPPED" -gt 0 ] && [ "$FORCE" = false ]; then
    echo ""
    echo "Tip: Use -f or --force to regenerate existing screenshots"
fi
echo ""

# Generate a simple HTML index if there are screenshots
if ls "$OUTPUT_DIR"/*.png &>/dev/null; then
    INDEX_FILE="$OUTPUT_DIR/index.html"
    echo "Generating HTML index..."

    cat > "$INDEX_FILE" << 'HTMLHEAD'
<!DOCTYPE html>
<html lang="en">
<head>
    <meta charset="UTF-8">
    <meta name="viewport" content="width=device-width, initial-scale=1.0">
    <title>par-term Shader Gallery</title>
    <style>
        * { box-sizing: border-box; }
        body {
            font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
            background: #1a1a2e;
            color: #eee;
            margin: 0;
            padding: 20px;
        }
        h1 {
            text-align: center;
            color: #00d4ff;
            margin-bottom: 30px;
        }
        .gallery {
            display: grid;
            grid-template-columns: repeat(auto-fill, minmax(400px, 1fr));
            gap: 20px;
            max-width: 1600px;
            margin: 0 auto;
        }
        .shader-card {
            background: #16213e;
            border-radius: 12px;
            overflow: hidden;
            box-shadow: 0 4px 20px rgba(0, 0, 0, 0.3);
            transition: transform 0.2s, box-shadow 0.2s;
        }
        .shader-card:hover {
            transform: translateY(-5px);
            box-shadow: 0 8px 30px rgba(0, 212, 255, 0.2);
        }
        .shader-card img {
            width: 100%;
            height: auto;
            display: block;
        }
        .shader-name {
            padding: 15px;
            text-align: center;
            font-weight: 500;
            color: #00d4ff;
            background: #0f0f23;
        }
    </style>
</head>
<body>
    <h1>par-term Shader Gallery</h1>
    <div class="gallery">
HTMLHEAD

    for PNG in "$OUTPUT_DIR"/*.png; do
        BASENAME=$(basename "$PNG")
        SHADER_NAME="${BASENAME%.png}"
        echo "        <div class=\"shader-card\">" >> "$INDEX_FILE"
        echo "            <img src=\"$BASENAME\" alt=\"$SHADER_NAME\" loading=\"lazy\">" >> "$INDEX_FILE"
        echo "            <div class=\"shader-name\">$SHADER_NAME</div>" >> "$INDEX_FILE"
        echo "        </div>" >> "$INDEX_FILE"
    done

    cat >> "$INDEX_FILE" << 'HTMLFOOT'
    </div>
</body>
</html>
HTMLFOOT

    echo "HTML index created: $INDEX_FILE"
fi

[[ "$FAILED" -eq 0 ]]
