# Releasing par-term

The checklist for cutting a par-term release. Work through it in order; every
step has an owner command.

1. **Bump the version** in the root `Cargo.toml` (`par-term` package) and run
   `cargo check --workspace` to settle `Cargo.lock`.
2. **Cut the release build**: `make release` (full LTO build, ~3 min).
3. **Tag**: `git tag vX.Y.Z` (matching the new version), push the tag.
4. **Bump the installer pins**: after the new tag exists locally, run
   `make bump-installer-ref REF=vX.Y.Z` and commit the tag and source commit
   pins together. `make check-installer-ref` checks both pins.
5. **Verify the release CI** passes for the tag. Confirm the release includes
   `shell-integration-SHA256SUMS` and that its commit header matches the
   installer's source commit pin.
6. **Publish the installer only after the manifest is available.** A push to
   `main` that changes `gh-pages/` deploys the installer. It fetches files from
   the pinned source commit and checks them against the release manifest before
   replacing any installed files. A missing or mismatched manifest stops the
   install. The hashes check file integrity, not publisher identity.
7. **Announce** per project practice.
