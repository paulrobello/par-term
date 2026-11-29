#!/bin/sh
# Usage: sh scripts/release-shell-integration-manifest.sh <release-ref> <output-file>
# Read committed blobs, never dirty working-tree files, for the release manifest.
set -eu

ref=${1:?release ref required}
output=${2:?output file required}
commit=$(git rev-parse --verify "$ref^{commit}")
work=$(mktemp -d)
trap 'rm -rf "$work"' 0
trap 'exit 1' HUP INT TERM

printf '# commit %s\n' "$commit" > "$work/manifest"
for name in par_term_shell_integration.bash par_term_shell_integration.zsh \
            par_term_shell_integration.fish pt-dl pt-ul pt-imgcat; do
    git show "$commit:par-term-integrations/shell_integration/$name" > "$work/content"
    if command -v sha256sum >/dev/null 2>&1; then
        digest=$(sha256sum "$work/content")
    elif command -v shasum >/dev/null 2>&1; then
        digest=$(shasum -a 256 "$work/content")
    else
        printf '%s\n' 'Error: sha256sum or shasum is required.' >&2
        exit 1
    fi
    printf '%s  %s\n' "${digest%% *}" "$name" >> "$work/manifest"
done
cp "$work/manifest" "$output"
