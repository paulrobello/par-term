---
description: Bump version, update docs, sanity check and deploy project
---

- Ensure project is using latest published version of core library
- Run 'make pre-commit' fix all issues
- Bump version update changelog and readme

**IMPORTANT: Subcrate Version Bumping**
Before committing, find every workspace subcrate that differs from its last published version:
1. Run `git log --oneline <last-tag>..HEAD -- par-term-*/` for a first look at changed subcrates. It is not sufficient on its own: a subcrate that inherits a dependency version from the root `[workspace.dependencies]` table (the core pin, egui, notify) gets a different published manifest although no file in its directory changed.
2. Decide by packaged form. Run `make check-published`: it packages the workspace and compares each crate with the crate of the same version on crates.io. A version that is already on crates.io and differs is reported `STALE` and needs a bump; a version missing from crates.io is reported `NEW` and is already being published.
3. For each subcrate with changes, bump in dependency order:

```
Layer 0 — No internal deps (bump in any order):
  par-term-acp
  par-term-ssh

Layer 1 — Foundation (bump before anything that depends on it):
  par-term-config
    └── depends on: (none, only external par-term-emu-core-rust)

Layer 2 — Depend on par-term-config (bump after Layer 1):
  par-term-mcp          → par-term-config
  par-term-fonts        → par-term-config
  par-term-input        → par-term-config
  par-term-keybindings  → par-term-config
  par-term-scripting    → par-term-config
  par-term-terminal     → par-term-config
  par-term-tmux         → par-term-config
  par-term-update       → par-term-config

Layer 3 — Depend on Layer 2 crates (bump after Layer 2):
  par-term-render       → par-term-config, par-term-fonts
  par-term-settings-ui  → par-term-config, par-term-scripting
  par-term-mux          → par-term-config, par-term-tmux

Layer 4 — Root crate (bump last):
  par-term              → all of the above
```

4. For each bumped subcrate:
   - Bump the `version` field in the subcrate's own `Cargo.toml` (patch for bug fixes, minor for features; also minor, or major from 1.0.0, when its requirement on a sibling workspace crate moves to an incompatible version — `make check-published` reports that as `INCOMPATIBLE` and fails until the bump is incompatible; external dependencies are out of scope)
   - Update all crates that depend on it to reference the new version in their `[dependencies]` section

5. **Workspace Dependencies**:
   The root `Cargo.toml` has a `[workspace.dependencies]` table that centralizes all shared external dependency versions. When upgrading external deps:
   - Update the version ONLY in the root `[workspace.dependencies]` table — subcrates inherit via `dep.workspace = true`
   - Do NOT edit individual subcrate `Cargo.toml` files for external dep version bumps
   - If a subcrate needs an extra feature on a workspace dep, it uses `dep = { workspace = true, features = ["extra"] }`
   - Internal workspace crate references (par-term-config, par-term-fonts, etc.) are still path deps with explicit version fields, and the root uses `=x.y.z` so a later sub-crate patch cannot change what an installed par-term resolves — these DO need updating per step 4

6. Run `cargo check --workspace` to verify all version references are correct
7. Run `cargo publish --workspace --dry-run --allow-dirty` before deploying. It packages and compiles every crate in dependency order against a local overlay, so a never-published internal crate, a stale version requirement, or a file outside a crate's directory fails here instead of mid-publish. A crates.io publish cannot be undone. It compiles each crate against the local path crates, so a stale published manifest of another subcrate does not fail here.
8. A new sub-crate must also be added to the `publish_if_needed` list in `.github/workflows/release.yml`, in its layer. The workflow does not discover crates on its own.
9. Prove the published graph before tagging. Run `make check-publish-graph`: it writes a scratch project with `par-term = "=<version>"` and a `[patch.crates-io]` path entry for every crate being republished (subcrates that stay published come from the registry), and requires its lockfile to hold one version of each par-term crate and `cargo check` to pass; otherwise fix the bump set. v0.60.1 is the worked case: the published 0.59.0 and 0.60.0 did not compile from crates.io.

This ensures crates.io publishes have the correct versions with all changes, preventing build failures like missing type exports.

Use docs/DOCUMENTATION_STYLE_GUIDE.md to update all docs/ and or create new docs for all the changes since last release. Cleanup and summarize changelog for this releaswe.

commit changes, then sync with remote before pushing:

1. `git fetch origin` to get the latest remote state.
2. Check for divergence — the remote frequently has an auto-generated commit from the *previous* release (e.g. "Update par-term cask to vX.Y.Z"), so a blind push will be rejected:
   - `git log origin/main..HEAD --oneline` → commits you have that the remote doesn't ("ahead")
   - `git log HEAD..origin/main --oneline` → commits the remote has that you don't ("behind")
3. If "behind" is non-empty, **rebase** onto the remote (keeps history linear; avoids the push rejection):
   `git rebase origin/main` — resolve any conflicts, then continue. Never `git push --force` to `main` — it would discard those remote-only commits.
4. Push: `git push origin main` (fast-forwards cleanly after the rebase).

- Run `make deploy` — publishing is tag-gated: it creates+pushes the `v<version>` tag, which is the release approval and triggers Release and Deploy. A plain `gh workflow run "Release and Deploy"` builds/tests only and publishes nothing. When the tag already exists locally, check `git rev-list -n1 v<version>` against HEAD first: the target pushes an existing local tag instead of creating one, and `git fetch` re-imports a tag deleted from origin. After a tag move, delete the tag on origin first, then locally.
- After the tag exists: `make bump-installer-ref REF=v<version>` (RELEASING.md step 4) and commit `gh-pages/install-shell-integration.sh` — the `check-installer-ref` gate fails while any released tag is newer than the pin, so this step is required for the next gate to pass. If a failed release leg forces a tag move (fix + delete remote tag + re-tag), re-run the bump so the pin references the new tag commit, and commit that as a follow-up.
- Monitor cicd every 5 minutes for issues and fix any found and re-trigger deploy
- After deploy is completed run `git pull; make install clean`

## Final Release Summary

Once the CI/CD run completes successfully, output a release summary in this exact format:

**vX.Y.Z release complete.** Summary:

| Job | Result |
|-----|--------|
| Preflight Checks | ✓ |
| Publish to crates.io | ✓ |
| Build — Linux x86_64 | ✓ |
| Build — Linux ARM64 | ✓ |
| Build — macOS x86_64 | ✓ |
| Build — macOS ARM64 | ✓ |
| Build — Windows x86_64 | ✓ |
| Create GitHub Release | ✓ |
| Publish Homebrew Cask | ✓ |

**What shipped:**
- Bullet-point list of all Added features from the [Unreleased] changelog section
- Bullet-point list of all Fixed items from the [Unreleased] changelog section

Use the CHANGELOG.md [Unreleased] entries (before they were moved to the release section) as the source for "What shipped". Keep each bullet concise — one line per feature/fix.
