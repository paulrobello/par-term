#!/bin/bash
# Exercise the gallery generator without building or launching par-term.
set -eu

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SCRATCH="$(mktemp -d)"
trap 'rm -rf "$SCRATCH"' EXIT
PROJECT="$SCRATCH/checkout with spaces"
USER_HOME="$SCRATCH/user-home"
USER_TMP="$SCRATCH/user-tmp"
OUTPUT="$SCRATCH/output with spaces"
APP="$SCRATCH/bin/prebuilt par-term"
mkdir -p "$PROJECT/scripts" "$PROJECT/shaders/textures" "$USER_HOME" "$USER_TMP" "$SCRATCH/bin"
cp "$SCRIPT_DIR/generate_shader_gallery.sh" "$SCRIPT_DIR/shader_gallery_config.yaml" "$PROJECT/scripts/"
touch "$PROJECT/shaders/spotlight.glsl" "$PROJECT/shaders/keypress_ring_fullcontent.glsl" \
    "$PROJECT/shaders/cursor_excluded.glsl" "$PROJECT/shaders/textures/demo.png"
printf 'user config\n' > "$USER_HOME/config.yaml"
printf 'user log\n' > "$USER_TMP/par_term_debug.log"
# The gallery font as the user has it, in two of the directories searched,
# beside a font of another family that must not be carried over.
mkdir -p "$USER_HOME/Library/Fonts" "$SCRATCH/extra-fonts"
printf 'regular\n' > "$USER_HOME/Library/Fonts/JetBrainsMono-Regular.ttf"
printf 'bold\n' > "$USER_HOME/Library/Fonts/JetBrainsMono-Bold.ttf"
printf 'italic\n' > "$SCRATCH/extra-fonts/JetBrainsMono-Italic.ttf"
printf 'other family\n' > "$USER_HOME/Library/Fonts/OtherFont-Regular.ttf"

export GALLERY_TEST_ROOT="$SCRATCH"
export HOME="$USER_HOME" XDG_CONFIG_HOME="$USER_HOME" TMPDIR="$USER_TMP"
export PATH="$SCRATCH/bin:$PATH"
export GALLERY_FONT_DIRS="$USER_HOME/Library/Fonts:$SCRATCH/extra-fonts"
cat > "$SCRATCH/bin/cargo" <<'STUB'
#!/bin/bash
set -eu
printf '%s\n' "$@" >> "$GALLERY_TEST_ROOT/cargo-args"
STUB
cat > "$APP" <<'STUB'
#!/bin/bash
set -eu
root="$GALLERY_TEST_ROOT"
project="$root/checkout with spaces"
[[ "$HOME" != "$root/user-home" && "$TMPDIR" != "$root/user-tmp" ]]
[[ "$XDG_CONFIG_HOME" != "$root/user-home" && "$PAR_TERM_NO_MIGRATE" == 1 ]]
cmp "$XDG_CONFIG_HOME/par-term/config.yaml" "$project/scripts/shader_gallery_config.yaml"
[[ $# == 8 && "$1" == --shader && "$3" == --screenshot && "$5" == --exit-after && "$6" == 5 ]]
[[ "$7" == --command-to-send && "$8" == "echo 'Shader: ${2%.glsl}'; neofetch 2>/dev/null || fastfetch 2>/dev/null || echo 'par-term shader demo'" ]]
[[ "$2" == spotlight.glsl || "$2" == keypress_ring_fullcontent.glsl ]]
[[ -f "$HOME/.config/par-term/shaders/$2" && -f "$HOME/.config/par-term/shaders/textures/demo.png" ]]
# The gallery font must be in the capture home, in the directory the app
# searches on this platform, and nothing else may be.
case "$(uname)" in
    Darwin) capture_fonts="$HOME/Library/Fonts" ;;
    *) capture_fonts="$HOME/.local/share/fonts" ;;
esac
[[ -f "$capture_fonts/JetBrainsMono-Regular.ttf" && -f "$capture_fonts/JetBrainsMono-Bold.ttf" && -f "$capture_fonts/JetBrainsMono-Italic.ttf" ]]
cmp "$capture_fonts/JetBrainsMono-Regular.ttf" "$root/user-home/Library/Fonts/JetBrainsMono-Regular.ttf"
[[ "$(ls -A "$capture_fonts")" == "$(printf 'JetBrainsMono-Bold.ttf\nJetBrainsMono-Italic.ttf\nJetBrainsMono-Regular.ttf')" ]]
grep -q '^font_family: JetBrains Mono$' "$XDG_CONFIG_HOME/par-term/config.yaml"
grep -q '^font_size: 13.0$' "$XDG_CONFIG_HOME/par-term/config.yaml"
printf '%s\n' "$2" >> "$root/captures"
printf '%s\n' "$HOME" "$TMPDIR" "$XDG_CONFIG_HOME" > "$root/capture-dirs"
printf 'capture log\n' > "$TMPDIR/par_term_debug.log"
printf 'stub image\n' > "$4"
STUB
chmod +x "$APP" "$SCRATCH/bin/cargo"
GENERATOR="$PROJECT/scripts/generate_shader_gallery.sh"

run() {
    if ! bash "$GENERATOR" "$@" > "$SCRATCH/run.log" 2>&1; then
        cat "$SCRATCH/run.log" >&2
        return 1
    fi
}

run --binary "$APP" "$OUTPUT"
if [[ -e "$SCRATCH/cargo-args" ]]; then
    printf 'The prebuilt override must bypass Cargo.\n' >&2
    exit 1
fi
[[ -f "$OUTPUT/spotlight.png" && -f "$OUTPUT/keypress_ring_fullcontent.png" ]]
[[ ! -e "$OUTPUT/cursor_excluded.png" ]]
grep -q 'src="spotlight.png"' "$OUTPUT/index.html"
[[ $(wc -l < "$SCRATCH/captures") -eq 2 ]]
while IFS= read -r dir; do
    [[ ! -e "$dir" ]]
done < "$SCRATCH/capture-dirs"
[[ $(< "$USER_HOME/config.yaml") == 'user config' ]]
[[ $(< "$USER_TMP/par_term_debug.log") == 'user log' ]]
[[ $(< "$USER_HOME/Library/Fonts/JetBrainsMono-Regular.ttf") == 'regular' ]]

# Without the gallery font the generator must stop before opening a window
# or creating anything. Two separate tests, so that a failure names which
# expectation broke.
if GALLERY_FONT_DIRS="$SCRATCH/no-such-fonts" bash "$GENERATOR" --binary "$APP" "$SCRATCH/fontless-output" > "$SCRATCH/run.log" 2>&1; then
    printf 'The generator ran without the gallery font.\n' >&2
    exit 1
fi
grep -q 'No JetBrains Mono font found' "$SCRATCH/run.log"
[[ ! -e "$SCRATCH/fontless-output" ]]
[[ $(wc -l < "$SCRATCH/captures") -eq 2 ]]

run --binary "$APP" "$OUTPUT"
[[ $(wc -l < "$SCRATCH/captures") -eq 2 ]]
run --force --binary "$APP" "$OUTPUT"
[[ $(wc -l < "$SCRATCH/captures") -eq 4 ]]

# A failed forced capture must not report or replace the existing image.
printf 'old image\n' > "$OUTPUT/spotlight.png"
if bash "$GENERATOR" --force --binary /usr/bin/false "$OUTPUT" > "$SCRATCH/run.log" 2>&1; then
    printf 'A run with failed captures returned success.\n' >&2
    exit 1
fi
grep -q 'Screenshot not created for spotlight' "$SCRATCH/run.log"
[[ $(< "$OUTPUT/spotlight.png") == 'old image' ]]

for invalid in "$SCRATCH/missing" "$SCRATCH/bin" "$USER_HOME/config.yaml"; do
    if bash "$GENERATOR" --binary "$invalid" "$SCRATCH/invalid-output" > "$SCRATCH/run.log" 2>&1; then
        printf 'Accepted invalid binary: %s\n' "$invalid" >&2
        exit 1
    fi
    grep -q 'not an executable file' "$SCRATCH/run.log"
done
if bash "$GENERATOR" --binary > "$SCRATCH/run.log" 2>&1; then
    printf 'Accepted --binary with no value.\n' >&2
    exit 1
fi
grep -q -- '--binary requires a path' "$SCRATCH/run.log"
[[ ! -e "$SCRATCH/cargo-args" && ! -e "$SCRATCH/invalid-output" ]]

mkdir -p "$PROJECT/target/release"
cp "$APP" "$PROJECT/target/release/par-term"
run "$SCRATCH/default-output"
diff -u <(printf 'build\n--release\n--manifest-path\n%s/Cargo.toml\n' "$PROJECT") "$SCRATCH/cargo-args"
[[ -f "$SCRATCH/default-output/spotlight.png" ]]
printf 'Shader gallery stub test passed.\n'
