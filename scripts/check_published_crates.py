#!/usr/bin/env python3
"""Fail when a workspace crate's packaged form differs from crates.io.

A sub-crate that inherits a dependency version from the root
`[workspace.dependencies]` table (the core pin, egui, notify) gets a different
published manifest although no file in its own directory changes. The release
workflow publishes only versions missing from crates.io, so such a crate kept
its version, the publish step skipped it, and its crates.io copy kept the old
requirements: the published par-term 0.59.0 and 0.60.0 did not compile for a
`cargo install` consumer (yanked 2026-12-17). Neither CI nor
`cargo publish --dry-run` sees this, because both compile against local path
crates. This gate packages every member and compares the files with the crate
of the same version on crates.io; a version already published whose package
differs is stale and needs a bump before the release.

Python 3.11+ stdlib only. Exits 0 when nothing is stale, 1 when a crate is
stale, 2 when cargo or the network failed (a network failure is never NEW).
"""

from __future__ import annotations

import difflib
import http.client
import io
import json
import subprocess
import sys
import tarfile
import urllib.error
import urllib.request
from pathlib import Path
from typing import NamedTuple

REPO_ROOT = Path(__file__).resolve().parent.parent

# Cargo writes these into every package; they describe the packaging, not the
# crate. Cargo.toml is the normalized manifest a consumer builds from.
IGNORED_FILES = frozenset({"Cargo.lock", "Cargo.toml.orig", ".cargo_vcs_info.json"})
CRATE_URL = "https://static.crates.io/crates/{name}/{name}-{version}.crate"
# crates.io rejects a request without a User-Agent.
USER_AGENT = "par-term-check-published"
DOWNLOAD_TIMEOUT_SECONDS = 60


class ToolFailure(RuntimeError):
    """A cargo or network failure that says nothing about the crates."""


class Workspace(NamedTuple):
    members: list[tuple[str, str]]
    root: tuple[str, str]
    target_dir: Path


def crate_files(data: bytes) -> dict[str, bytes]:
    """Relative path -> content for every file in a .crate tarball."""
    files: dict[str, bytes] = {}
    with tarfile.open(fileobj=io.BytesIO(data), mode="r:gz") as tar:
        for member in tar.getmembers():
            if not member.isfile():
                continue
            parts = member.name.split("/", 1)
            if len(parts) != 2 or parts[1] in IGNORED_FILES:
                continue
            stream = tar.extractfile(member)
            assert stream is not None  # every isfile() member carries a stream
            files[parts[1]] = stream.read()
    return files


def diff_files(packaged: dict[str, bytes], published: dict[str, bytes]) -> list[str]:
    """Relative paths whose content changed, appeared or disappeared, sorted."""
    return sorted(
        name
        for name in packaged.keys() | published.keys()
        if packaged.get(name) != published.get(name)
    )


def classify(on_crates_io: bool, differing: list[str]) -> str:
    """NEW, IDENTICAL or STALE for one member."""
    if not on_crates_io:
        return "NEW"
    return "STALE" if differing else "IDENTICAL"


def _section(lines: list[str], index: int) -> str:
    """The nearest table header at or above lines[index]."""
    for candidate in range(index, -1, -1):
        if lines[candidate].startswith("["):
            return lines[candidate]
    return ""


def manifest_changes(published: bytes, packaged: bytes) -> list[str]:
    """Changed manifest lines under their table header: `- published`, `+ packaged`.

    Cargo writes each dependency as its own `[dependencies.<name>]` table with
    `version` on the next line, so a bare `- version = "..."` would not say
    which dependency moved.
    """
    before = published.decode("utf-8", errors="replace").splitlines()
    after = packaged.decode("utf-8", errors="replace").splitlines()
    changes: list[str] = []
    section = ""
    matcher = difflib.SequenceMatcher(None, before, after, autojunk=False)
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal":
            continue
        for sign, lines, start, stop in (("-", before, i1, i2), ("+", after, j1, j2)):
            for index in range(start, stop):
                header = _section(lines, index)
                if header != section:
                    changes.append(header)
                    section = header
                changes.append(f"{sign} {lines[index]}")
    return changes


def describe_member(
    name: str, version: str, packaged: dict[str, bytes], published_crate: bytes | None
) -> tuple[str, list[str]]:
    """(class, report lines) for one member: its status line, then its differences."""
    label = f"{name} {version}"
    if published_crate is None:
        return "NEW", [f"{label}: NEW (version not on crates.io; the release will publish it)"]
    published = crate_files(published_crate)
    differing = diff_files(packaged, published)
    kind = classify(True, differing)
    if kind == "IDENTICAL":
        return kind, [f"{label}: IDENTICAL to crates.io"]
    lines = [f"{label}: STALE (version is on crates.io and the packaged files differ)"]
    for path in differing:
        if path not in published:
            lines.append(f"  {path} (only in the packaged crate)")
        elif path not in packaged:
            lines.append(f"  {path} (only in the published crate)")
        else:
            lines.append(f"  {path}")
            if path == "Cargo.toml":
                lines.extend(
                    f"    {change}" for change in manifest_changes(published[path], packaged[path])
                )
    return kind, lines


def fetch_crate(name: str, version: str) -> bytes | None:
    """The .crate crates.io holds at this exact version, or None when there is none."""
    url = CRATE_URL.format(name=name, version=version)
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    try:
        with urllib.request.urlopen(request, timeout=DOWNLOAD_TIMEOUT_SECONDS) as response:
            return response.read()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise ToolFailure(f"crates.io answered HTTP {error.code} for {url}") from error
    except (OSError, http.client.HTTPException) as error:
        # URLError, DNS failures and socket timeouts are all OSError subclasses.
        raise ToolFailure(f"could not download {url}: {error}") from error


def run_cargo(args: list[str], cwd: Path = REPO_ROOT) -> tuple[int, str]:
    """Run cargo with its output captured: (exit code, stdout + stderr)."""
    try:
        result = subprocess.run(
            ["cargo", *args], cwd=cwd, capture_output=True, encoding="utf-8", check=False
        )
    except FileNotFoundError as error:
        raise ToolFailure("cargo not found on PATH") from error
    return result.returncode, (result.stdout or "") + (result.stderr or "")


def run_cargo_or_fail(args: list[str], cwd: Path = REPO_ROOT) -> str:
    """Run cargo and return its output; a failed command raises with the output attached."""
    code, output = run_cargo(args, cwd)
    if code != 0:
        raise ToolFailure(f"`cargo {' '.join(args)}` exited {code}:\n{output}")
    return output


def load_workspace() -> Workspace:
    """Members, root package and target directory, from cargo metadata."""
    metadata = json.loads(run_cargo_or_fail(["metadata", "--no-deps", "--format-version", "1"]))
    root_manifest = (Path(metadata["workspace_root"]) / "Cargo.toml").resolve()
    packages = sorted(metadata["packages"], key=lambda pkg: pkg["name"])
    root = next(
        (pkg for pkg in packages if Path(pkg["manifest_path"]).resolve() == root_manifest), None
    )
    if root is None:
        raise ToolFailure("no workspace member has its manifest at the workspace root")
    members = [(pkg["name"], pkg["version"]) for pkg in packages]
    return Workspace(members, (root["name"], root["version"]), Path(metadata["target_directory"]))


def package_workspace() -> None:
    """Write every member's .crate under <target dir>/package without building anything."""
    run_cargo_or_fail(["package", "--workspace", "--no-verify", "--allow-dirty"])


def crate_path(target_dir: Path, name: str, version: str) -> Path:
    return target_dir / "package" / f"{name}-{version}.crate"


def main() -> int:
    classes: dict[str, list[str]] = {"NEW": [], "IDENTICAL": [], "STALE": []}
    try:
        workspace = load_workspace()
        package_workspace()
        report: list[str] = []
        for name, version in workspace.members:
            packaged = crate_files(crate_path(workspace.target_dir, name, version).read_bytes())
            kind, lines = describe_member(name, version, packaged, fetch_crate(name, version))
            classes[kind].append(f"{name} {version}")
            report.extend(lines)
    except (ToolFailure, OSError, tarfile.TarError) as failure:
        print(f"error: {failure}", file=sys.stderr)
        return 2

    print("\n".join(report))
    if classes["STALE"]:
        print(
            f"FAIL: {len(classes['STALE'])} stale ({len(classes['NEW'])} new, "
            f"{len(classes['IDENTICAL'])} identical); bump the stale crates before releasing:"
        )
        for entry in classes["STALE"]:
            print(f"  {entry}")
        return 1
    print(
        f"OK: {len(classes['NEW'])} new, {len(classes['IDENTICAL'])} identical to crates.io, none stale"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
