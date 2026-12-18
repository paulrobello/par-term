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

Two more rules keep the published graph stable after the release:

- The root `par-term` crate pins every sibling crate exactly (`=x.y.z`). A
  caret requirement let a later sub-crate patch change what an installed
  par-term resolved: 0.58.0 required settings-ui `^0.24.2` and stopped
  compiling once settings-ui 0.24.3 was published against config 0.22.
- A crate whose requirement on a sibling workspace crate moves to an
  incompatible version takes an incompatible bump of its own. settings-ui
  0.24.3 should have been 0.25.0: a dependent requiring `^0.24.2` could
  select it and inherit the move. Every member not yet on crates.io is
  compared with the newest version crates.io holds, over its sibling
  workspace crates only: a private external bump (notify inside
  par-term-config) must not force minor bumps through every dependent, and
  the staleness gate and the root pins already cover the stale and
  retro-break cases for external dependencies.

Python 3.11+ stdlib only. Exits 0 when every rule holds, 1 when one is broken,
2 when cargo or the network failed (a network failure is never NEW).
"""

from __future__ import annotations

import difflib
import http.client
import io
import json
import re
import subprocess
import sys
import tarfile
import tomllib
import urllib.error
import urllib.request
from pathlib import Path
from typing import NamedTuple

REPO_ROOT = Path(__file__).resolve().parent.parent

# Cargo writes these into every package; they describe the packaging, not the
# crate. Cargo.toml is the normalized manifest a consumer builds from.
IGNORED_FILES = frozenset({"Cargo.lock", "Cargo.toml.orig", ".cargo_vcs_info.json"})
CRATE_URL = "https://static.crates.io/crates/{name}/{name}-{version}.crate"
CRATE_API_URL = "https://crates.io/api/v1/crates/{name}"
# crates.io rejects a request without a User-Agent.
USER_AGENT = "par-term-check-published"
DOWNLOAD_TIMEOUT_SECONDS = 60


class ToolFailure(RuntimeError):
    """A cargo or network failure that says nothing about the crates."""


class Workspace(NamedTuple):
    members: list[tuple[str, str]]
    root: tuple[str, str]
    target_dir: Path
    root_dependencies: list[dict]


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


def version_key(text: str) -> tuple[int, int, int]:
    """The first three numeric components of a version; pre-release and build are ignored."""
    components = [int(digits) for digits in re.findall(r"\d+", text)[:3]]
    if not components:
        raise ValueError(f"{text!r} holds no version number")
    major, minor, patch = (components + [0, 0, 0])[:3]
    return major, minor, patch


def requirement_base(req: str) -> str | None:
    """The version a simple requirement names: `*`, `=X`, `^X`, `~X` or bare `X`, partial forms included.

    `*` is the unbounded requirement and reads as 0.0.0. A range, a union or a
    comparator is None.
    """
    text = req.strip()
    if text == "*":
        return "0.0.0"
    match = re.fullmatch(r"[=^~]?\s*(\d+(?:\.\d+){0,2}(?:[-+][0-9A-Za-z.-]+)?)", text)
    return match.group(1) if match else None


def caret_admits(base: str, version: str) -> bool:
    """Whether `^base` accepts `version`: at least base, then the same major from 1.0.0 on,
    the same minor for 0.Y.Z with Y above zero, and exactly base for 0.0.Z."""
    lower = version_key(base)
    candidate = version_key(version)
    if candidate < lower:
        return False
    if lower[0]:
        return candidate[0] == lower[0]
    if lower[1]:
        return candidate[:2] == lower[:2]
    return candidate == lower


def minimum_incompatible(version: str) -> str:
    """The lowest version a `^version` dependent cannot select: 0.(minor+1).0, or (major+1).0.0 from 1.0.0."""
    major, minor, _ = version_key(version)
    return f"{major + 1}.0.0" if major else f"0.{minor + 1}.0"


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


def dependency_requirements(manifest: bytes) -> dict[str, str]:
    """name -> requirement for the normal and build dependencies, target tables included."""
    try:
        document = tomllib.loads(manifest.decode("utf-8"))
    except (tomllib.TOMLDecodeError, UnicodeDecodeError) as error:
        raise ToolFailure(f"a normalized manifest does not parse: {error}") from error
    tables = [document.get("dependencies", {}), document.get("build-dependencies", {})]
    for target in document.get("target", {}).values():
        tables += [target.get("dependencies", {}), target.get("build-dependencies", {})]
    requirements: dict[str, str] = {}
    for table in tables:
        for name, spec in table.items():
            requirements[name] = spec["version"] if isinstance(spec, dict) else spec
    return requirements


def root_pin_lines(root: tuple[str, str], dependencies: list[dict], members: list[tuple[str, str]]) -> list[str]:
    """The ROOT PINS line for the root crate, empty when every path dependency is pinned to its member's version."""
    versions = dict(members)
    problems: list[str] = []
    for dependency in dependencies:
        version = versions.get(dependency["name"]) if "path" in dependency else None
        if version is not None and dependency["req"] != f"={version}":
            problems.append(f'{dependency["name"]} "={version}" expected, found "{dependency["req"]}"')
    if not problems:
        return []
    return [f"{root[0]} {root[1]}: ROOT PINS ({'; '.join(problems)})"]


def incompatible_moves(
    name: str,
    previous: str,
    version: str,
    published_manifest: bytes,
    packaged_manifest: bytes,
    siblings: set[str],
) -> list[str]:
    """INCOMPATIBLE lines for a new version that a `^previous` dependent can still select.

    Only sibling workspace crates are compared. A sibling both manifests
    require whose requirement moved off the old version line (and the new one
    does not contain the old) makes the new version incompatible: the
    dependent would select it and inherit the move. A sibling only one
    manifest requires is not a move, and an unreadable requirement is a tool
    failure for a sibling only.
    """
    published = dependency_requirements(published_manifest)
    packaged = dependency_requirements(packaged_manifest)
    moves: list[tuple[str, str, str]] = []
    for dependency in sorted(published.keys() & packaged.keys() & siblings):
        if published[dependency] == packaged[dependency]:
            continue
        before = requirement_base(published[dependency])
        after = requirement_base(packaged[dependency])
        if before is None or after is None:
            raise ToolFailure(
                f"cannot read {name}'s requirement on sibling {dependency}: "
                f'"{published[dependency]}" published, "{packaged[dependency]}" packaged'
            )
        if caret_admits(before, after) or caret_admits(after, before):
            continue
        moves.append((dependency, before, after))
    if not moves or not caret_admits(previous, version):
        return []
    minimum = minimum_incompatible(version)
    return [
        f"{name} {version}: INCOMPATIBLE (its requirement on {dependency} moves {before} -> {after}, "
        f"yet a ^{previous} dependent would still select it; publish at least {minimum})"
        for dependency, before, after in moves
    ]


def download(url: str) -> bytes | None:
    """The body at url, or None when it answers 404."""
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


def fetch_crate(name: str, version: str) -> bytes | None:
    """The .crate crates.io holds at this exact version, or None when there is none."""
    return download(CRATE_URL.format(name=name, version=version))


def newest_published_version(name: str) -> str | None:
    """The highest non-yanked version crates.io lists for the crate, or None when there is none."""
    body = download(CRATE_API_URL.format(name=name))
    if body is None:
        return None
    try:
        listed = json.loads(body)["versions"]
        published = [entry["num"] for entry in listed if not entry["yanked"]]
        return max(published, key=version_key) if published else None
    except (ValueError, KeyError, TypeError) as error:
        raise ToolFailure(f"crates.io's version list for {name} does not parse: {error}") from error


def incompatible_bump_lines(
    name: str, version: str, packaged_manifest: bytes, siblings: set[str]
) -> list[str]:
    """INCOMPATIBLE lines for a member missing from crates.io: its sibling requirements
    read against the newest version crates.io holds."""
    previous = newest_published_version(name)
    if previous is None:
        return []
    published_crate = fetch_crate(name, previous)
    published_manifest = crate_files(published_crate).get("Cargo.toml") if published_crate else None
    if published_manifest is None:
        raise ToolFailure(f"crates.io lists {name} {previous} but holds no manifest for it")
    return incompatible_moves(name, previous, version, published_manifest, packaged_manifest, siblings)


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
    """Members, the root package with its dependencies, and the target directory, from cargo metadata."""
    metadata = json.loads(run_cargo_or_fail(["metadata", "--no-deps", "--format-version", "1"]))
    root_manifest = (Path(metadata["workspace_root"]) / "Cargo.toml").resolve()
    packages = sorted(metadata["packages"], key=lambda pkg: pkg["name"])
    root = next(
        (pkg for pkg in packages if Path(pkg["manifest_path"]).resolve() == root_manifest), None
    )
    if root is None:
        raise ToolFailure("no workspace member has its manifest at the workspace root")
    members = [(pkg["name"], pkg["version"]) for pkg in packages]
    return Workspace(
        members,
        (root["name"], root["version"]),
        Path(metadata["target_directory"]),
        root["dependencies"],
    )


def package_workspace() -> None:
    """Write every member's .crate under <target dir>/package without building anything."""
    run_cargo_or_fail(["package", "--workspace", "--no-verify", "--allow-dirty"])


def crate_path(target_dir: Path, name: str, version: str) -> Path:
    return target_dir / "package" / f"{name}-{version}.crate"


def main() -> int:
    classes: dict[str, list[str]] = {"NEW": [], "IDENTICAL": [], "STALE": []}
    root_pins: list[str] = []
    incompatible: list[str] = []
    try:
        workspace = load_workspace()
        package_workspace()
        root_pins = root_pin_lines(workspace.root, workspace.root_dependencies, workspace.members)
        siblings = {member for member, _ in workspace.members}
        report: list[str] = list(root_pins)
        for name, version in workspace.members:
            packaged = crate_files(crate_path(workspace.target_dir, name, version).read_bytes())
            kind, lines = describe_member(name, version, packaged, fetch_crate(name, version))
            classes[kind].append(f"{name} {version}")
            report.extend(lines)
            if kind == "NEW":
                moves = incompatible_bump_lines(name, version, packaged["Cargo.toml"], siblings)
                incompatible.extend(moves)
                report.extend(moves)
    except (ToolFailure, OSError, tarfile.TarError) as failure:
        print(f"error: {failure}", file=sys.stderr)
        return 2

    print("\n".join(report))
    if not (classes["STALE"] or root_pins or incompatible):
        print(
            f"OK: {len(classes['NEW'])} new, {len(classes['IDENTICAL'])} identical to crates.io, "
            "none stale, the root pins its siblings, no incompatible bump"
        )
        return 0
    print(
        f"FAIL: {len(classes['STALE'])} stale, {len(root_pins)} root-pin and "
        f"{len(incompatible)} incompatible-bump failures ({len(classes['NEW'])} new, "
        f"{len(classes['IDENTICAL'])} identical); fix them before releasing:"
    )
    for entry in classes["STALE"]:
        print(f"  {entry}")
    for line in root_pins + incompatible:
        print(f"  {line}")
    return 1


if __name__ == "__main__":
    sys.exit(main())
