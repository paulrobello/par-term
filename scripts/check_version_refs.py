#!/usr/bin/env python3
"""Fail when an intra-workspace manifest version ref drifts from its dependency.

ARC-108 (audit 2026-11-27): sub-crate publish choreography is a manual
checklist in CLAUDE.md ("Sub-Crate Dependency Graph"); a missed version ref
publishes a crate against a nonexistent released version. This gate mechanizes
the checklist: every `par-term-*` dependency declared with `path` + `version`
must ref the dependency's own `[package] version`. In the root `par-term`
package the ref is `=` plus that version: the root pins every sibling exactly,
because a caret requirement let a later sub-crate patch change what an
installed par-term resolved (0.58.0 stopped compiling once settings-ui 0.24.3
was published against config 0.22).
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent

# Publish order from CLAUDE.md; a crate's own version is recorded before any
# dependent ref to it is validated.
LAYER_ORDER = [
    "par-term-acp",
    "par-term-ssh",
    "par-term-config",
    "par-term-mcp",
    "par-term-fonts",
    "par-term-input",
    "par-term-keybindings",
    "par-term-scripting",
    "par-term-terminal",
    "par-term-tmux",
    "par-term-update",
    "par-term-mux",
    "par-term-render",
    "par-term-settings-ui",
    "par-term",
]

SECTION_HDR_RE = re.compile(r"^\[([A-Za-z-]+)")
DEP_RE = re.compile(r'^(par-term[a-z0-9-]*)\s*=\s*(\{.*\}|".*")')
VERSION_RE = re.compile(r'version\s*=\s*"([^"]*)"')


def deps_with_version_refs(manifest: Path) -> list[tuple[str, str]]:
    """(dep name, version ref) for path-declared intra-workspace deps."""
    section = ""
    refs: list[tuple[str, str]] = []
    for line in manifest.read_text(encoding="utf-8").splitlines():
        hdr = SECTION_HDR_RE.match(line)
        if hdr:
            section = hdr.group(1)
            continue
        if section not in ("dependencies", "dev-dependencies", "build-dependencies"):
            continue
        dep = DEP_RE.match(line)
        if not dep:
            continue
        body = dep.group(2)
        if "path" not in body:
            continue
        ver = VERSION_RE.search(body)
        if ver:
            refs.append((dep.group(1), ver.group(1)))
    return refs


def main() -> int:
    versions: dict[str, str] = {}
    for name in LAYER_ORDER:
        manifest = REPO_ROOT / "Cargo.toml" if name == "par-term" else REPO_ROOT / name / "Cargo.toml"
        match = re.search(r'(?m)^version\s*=\s*"([^"]*)"', manifest.read_text(encoding="utf-8"))
        if not match:
            print(f"FAIL: no [package] version in {manifest}")
            return 1
        versions[name] = match.group(1)

    failures: list[str] = []
    for name in LAYER_ORDER:
        is_root = name == "par-term"
        manifest = REPO_ROOT / "Cargo.toml" if is_root else REPO_ROOT / name / "Cargo.toml"
        for dep, ref in deps_with_version_refs(manifest):
            expected = versions.get(dep)
            if not expected:
                continue
            if is_root:
                if ref != f"={expected}":
                    failures.append(
                        f'{name}/Cargo.toml refs {dep} "{ref}" but the root pins siblings '
                        f'exactly: "={expected}"'
                    )
            elif ref != expected:
                failures.append(
                    f'{name}/Cargo.toml refs {dep} "{ref}" but {dep} is "{expected}"'
                )

    if failures:
        print("FAIL: intra-workspace version refs do not match dependency versions")
        print('(the root par-term crate must pin every sibling exactly, version = "=x.y.z": a caret')
        print("requirement let a later sub-crate patch change what an installed par-term resolved):")
        for failure in failures:
            print(f"  {failure}")
        return 1
    print("OK: all intra-workspace version refs match.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
