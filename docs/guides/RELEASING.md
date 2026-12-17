# Releasing par-term

The checklist for cutting a par-term release. Work through it in order; every
step has an owner command.

1. **List the stale crates**: run `make check-published` before bumping
   anything. A crate that inherits a dependency version from the root
   `[workspace.dependencies]` table gets a different published manifest
   although no file in its directory changes, and the release publishes only
   versions missing from crates.io, so a crate that keeps its version ships its
   stale crates.io copy. Every crate the check reports as `STALE` needs a bump.
2. **Bump the version** in the root `Cargo.toml` (`par-term` package) and in
   every crate the first step listed as stale (CLAUDE.md "Quick bump
   checklist"), then run `cargo check --workspace` to settle `Cargo.lock`.
3. **Cut the release build**: `make release` (full LTO build, ~3 min).
4. **Prove the published crates**: `make check-published` (nothing `STALE`)
   and `make check-publish-graph` must both pass before the tag is pushed. The
   second one patches the crates this release publishes over the crates.io
   copies of the rest and type-checks that graph, which is what a `cargo
   install` consumer resolves. The release workflow runs both.
5. **Tag**: `git tag vX.Y.Z` (matching the new version), push the tag.
6. **Bump the installer pins**: after the new tag exists locally, run
   `make bump-installer-ref REF=vX.Y.Z` and commit the tag and source commit
   pins together. `make check-installer-ref` checks both pins.
7. **Verify the release CI** passes for the tag. Confirm the release includes
   `shell-integration-SHA256SUMS` and that its commit header matches the
   installer's source commit pin.
8. **Publish the installer only after the manifest is available.** A push to
   `main` that changes `gh-pages/` deploys the installer. It fetches files from
   the pinned source commit and checks them against the release manifest before
   replacing any installed files. A missing or mismatched manifest stops the
   install. The hashes check file integrity, not publisher identity.
9. **Announce** per project practice.
