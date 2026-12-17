#!/usr/bin/env python3
"""Type-check the dependency graph a crates.io consumer gets after this release.

The release publishes only versions missing from crates.io. A consumer's build
therefore mixes the crates this release publishes with the crates.io copies of
every member that keeps its version, and only that mixture shows two versions
of a workspace crate or a requirement no published crate satisfies. CI and
`cargo publish --dry-run` compile the git checkout, where path dependencies
always agree, and `check_published_crates.py` proves only that each kept crate
matches its package. This gate packages the members, patches the ones missing
from crates.io into a scratch project that depends on the root crate, and
requires the resolved lockfile to hold one version of each member and
`cargo check` to pass.

Python 3.11+ stdlib only. Exits 0 when the graph holds, 1 when it does not,
2 when cargo or the network failed. `--keep` leaves the scratch project.
"""

from __future__ import annotations

import argparse
import shutil
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from check_published_crates import (  # noqa: E402
    ToolFailure,
    Workspace,
    crate_files,
    crate_path,
    fetch_crate,
    load_workspace,
    package_workspace,
    run_cargo,
)


def members_missing_from_crates_io(workspace: Workspace) -> list[tuple[str, str]]:
    """Members whose version is not on crates.io: the ones this release publishes."""
    return [
        (name, version) for name, version in workspace.members if fetch_crate(name, version) is None
    ]


def unpack_crate(crate: Path, dest: Path) -> None:
    """Write a .crate's files into dest, minus cargo's packaging bookkeeping."""
    for relative, content in crate_files(crate.read_bytes()).items():
        target = dest / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(content)


def write_probe(
    probe: Path, overlay: Path, root: tuple[str, str], new_members: list[tuple[str, str]]
) -> None:
    """A lib crate depending on the exact root version, patched with every new member."""
    (probe / "src").mkdir(parents=True)
    (probe / "src" / "lib.rs").write_text("", encoding="utf-8")
    lines = [
        "[package]",
        'name = "published-graph-probe"',
        'version = "0.0.0"',
        'edition = "2024"',
        "",
        "[dependencies]",
        f'{root[0]} = "={root[1]}"',
        "",
        "[patch.crates-io]",
    ]
    lines.extend(
        f'{name} = {{ path = "{(overlay / name).as_posix()}" }}' for name, _ in new_members
    )
    (probe / "Cargo.toml").write_text("\n".join(lines) + "\n", encoding="utf-8")


def member_versions(lockfile: Path, member_names: set[str]) -> dict[str, dict[str, str]]:
    """member name -> {version: source} for the workspace members a Cargo.lock resolves."""
    with lockfile.open("rb") as handle:
        packages = tomllib.load(handle)["package"]
    resolved: dict[str, dict[str, str]] = {}
    for package in packages:
        if package["name"] in member_names:
            source = "crates.io" if "source" in package else "packaged"
            resolved.setdefault(package["name"], {})[package["version"]] = source
    return resolved


def check_graph(
    scratch: Path, workspace: Workspace, new_members: list[tuple[str, str]]
) -> int:
    overlay = scratch / "overlay"
    probe = scratch / "probe"
    for name, version in new_members:
        unpack_crate(crate_path(workspace.target_dir, name, version), overlay / name)
    write_probe(probe, overlay, workspace.root, new_members)

    code, output = run_cargo(["generate-lockfile"], cwd=probe)
    if code != 0:
        print(f"FAIL: `cargo generate-lockfile` in the published graph exited {code}:\n{output}")
        return 1
    resolved = member_versions(probe / "Cargo.lock", {name for name, _ in workspace.members})
    duplicates = {name: versions for name, versions in resolved.items() if len(versions) > 1}
    if duplicates:
        print("FAIL: the published graph resolves more than one version of a workspace crate:")
        for name, versions in sorted(duplicates.items()):
            offered = ", ".join(
                f"{version} ({source})" for version, source in sorted(versions.items())
            )
            print(f"  {name}: {offered}")
        return 1

    print("Type-checking the published graph (a cold compile)...")
    code, output = run_cargo(["check"], cwd=probe)
    if code != 0:
        print(f"FAIL: `cargo check` in the published graph exited {code}:\n{output}")
        return 1
    print("OK: the published graph resolves one version of each workspace crate and type-checks")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--keep", action="store_true", help="leave the scratch project in place and print its path"
    )
    args = parser.parse_args()

    try:
        workspace = load_workspace()
        package_workspace()
        new_members = members_missing_from_crates_io(workspace)
    except ToolFailure as failure:
        print(f"error: {failure}", file=sys.stderr)
        return 2
    new_names = {name for name, _ in new_members}
    print(f"Patched from the packages ({len(new_names)}): {' '.join(sorted(new_names))}")
    kept = [f"{name} {version}" for name, version in workspace.members if name not in new_names]
    print(f"Kept from crates.io ({len(kept)}): {' '.join(kept)}")

    scratch = Path(tempfile.mkdtemp(prefix="par-term-publish-graph-"))
    try:
        try:
            return check_graph(scratch, workspace, new_members)
        except (ToolFailure, OSError, tarfile.TarError) as failure:
            print(f"error: {failure}", file=sys.stderr)
            return 2
    finally:
        if args.keep:
            print(f"Scratch project kept at {scratch}")
        else:
            shutil.rmtree(scratch, ignore_errors=True)


if __name__ == "__main__":
    sys.exit(main())
