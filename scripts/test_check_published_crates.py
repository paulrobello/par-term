#!/usr/bin/env python3
"""Offline tests for the published-crate gate. Run with python3 -I scripts/test_check_published_crates.py."""

from __future__ import annotations

import importlib.util
import io
import tarfile
import unittest
from pathlib import Path
from types import ModuleType

GATE = Path(__file__).resolve().parent / "check_published_crates.py"

PUBLISHED_MANIFEST = (
    b'[package]\nname = "probe"\nversion = "0.1.0"\n\n[dependencies]\npar-term-config = "0.22.0"\n'
)
PACKAGED_MANIFEST = PUBLISHED_MANIFEST.replace(b"0.22.0", b"0.22.1")


def load_gate() -> ModuleType:
    """Import the gate by path: -I keeps the script directory off sys.path."""
    spec = importlib.util.spec_from_file_location("check_published_crates", GATE)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def make_crate(root: str, files: dict[str, bytes]) -> bytes:
    """An in-memory .crate tarball: a root directory entry plus the files under it."""
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as tar:
        directory = tarfile.TarInfo(f"{root}/")
        directory.type = tarfile.DIRTYPE
        tar.addfile(directory)
        for name, content in files.items():
            member = tarfile.TarInfo(f"{root}/{name}")
            member.size = len(content)
            tar.addfile(member, io.BytesIO(content))
    return buffer.getvalue()


class CrateFilesTests(unittest.TestCase):
    def setUp(self) -> None:
        self.gate = load_gate()

    def test_strips_the_root_directory_and_drops_packaging_bookkeeping(self) -> None:
        crate = make_crate(
            "probe-0.1.0",
            {
                "Cargo.toml": PUBLISHED_MANIFEST,
                "src/lib.rs": b"pub fn f() {}\n",
                "src/nested/mod.rs": b"",
                "Cargo.lock": b"# lock\n",
                "Cargo.toml.orig": b"workspace = true\n",
                ".cargo_vcs_info.json": b"{}\n",
            },
        )
        self.assertEqual(
            self.gate.crate_files(crate),
            {
                "Cargo.toml": PUBLISHED_MANIFEST,
                "src/lib.rs": b"pub fn f() {}\n",
                "src/nested/mod.rs": b"",
            },
        )

    def test_diff_files_lists_changed_added_and_removed_paths(self) -> None:
        packaged = {"same": b"1", "changed": b"new", "added": b"a"}
        published = {"same": b"1", "changed": b"old", "removed": b"r"}
        self.assertEqual(self.gate.diff_files(packaged, published), ["added", "changed", "removed"])


class ClassifyTests(unittest.TestCase):
    def setUp(self) -> None:
        self.gate = load_gate()

    def test_version_missing_from_crates_io_is_new(self) -> None:
        self.assertEqual(self.gate.classify(False, []), "NEW")

    def test_published_version_with_identical_files_is_identical(self) -> None:
        self.assertEqual(self.gate.classify(True, []), "IDENTICAL")

    def test_published_version_with_differing_files_is_stale(self) -> None:
        self.assertEqual(self.gate.classify(True, ["Cargo.toml"]), "STALE")


class MemberReportTests(unittest.TestCase):
    """The 0.59.0/0.60.0 shape: one inherited version ref moved, no other file changed."""

    def setUp(self) -> None:
        self.gate = load_gate()
        self.published_crate = make_crate(
            "probe-0.1.0",
            {"Cargo.toml": PUBLISHED_MANIFEST, "src/lib.rs": b"pub fn f() {}\n", "Cargo.lock": b"v3\n"},
        )
        self.packaged = self.gate.crate_files(
            make_crate(
                "probe-0.1.0",
                {"Cargo.toml": PACKAGED_MANIFEST, "src/lib.rs": b"pub fn f() {}\n", "Cargo.lock": b"v4\n"},
            )
        )

    def test_only_the_manifest_is_reported(self) -> None:
        published = self.gate.crate_files(self.published_crate)
        self.assertEqual(self.gate.diff_files(self.packaged, published), ["Cargo.toml"])

    def test_changed_manifest_lines_are_published_minus_packaged_plus(self) -> None:
        self.assertEqual(
            self.gate.manifest_changes(PUBLISHED_MANIFEST, PACKAGED_MANIFEST),
            ['[dependencies]', '- par-term-config = "0.22.0"', '+ par-term-config = "0.22.1"'],
        )

    def test_changes_name_the_dependency_table_the_version_sits_in(self) -> None:
        # The normalized manifest cargo writes: one table per dependency, the
        # version on its own line, so the changed line alone names nothing.
        published = b'[package]\nversion = "0.1.0"\n\n[dependencies.par-term-config]\nversion = "0.22.0"\n'
        packaged = published.replace(b"0.22.0", b"0.22.1")
        self.assertEqual(
            self.gate.manifest_changes(published, packaged),
            ['[dependencies.par-term-config]', '- version = "0.22.0"', '+ version = "0.22.1"'],
        )

    def test_identical_manifests_have_no_changes(self) -> None:
        self.assertEqual(self.gate.manifest_changes(PUBLISHED_MANIFEST, PUBLISHED_MANIFEST), [])

    def test_manifest_only_difference_is_stale_with_the_changed_lines(self) -> None:
        kind, lines = self.gate.describe_member("probe", "0.1.0", self.packaged, self.published_crate)
        self.assertEqual(kind, "STALE")
        self.assertEqual(
            lines,
            [
                "probe 0.1.0: STALE (version is on crates.io and the packaged files differ)",
                "  Cargo.toml",
                "    [dependencies]",
                '    - par-term-config = "0.22.0"',
                '    + par-term-config = "0.22.1"',
            ],
        )

    def test_version_missing_from_crates_io_is_reported_new(self) -> None:
        kind, lines = self.gate.describe_member("probe", "0.2.0", self.packaged, None)
        self.assertEqual(kind, "NEW")
        self.assertEqual(
            lines,
            ["probe 0.2.0: NEW (version not on crates.io; the release will publish it)"],
        )

    def test_matching_files_are_reported_identical(self) -> None:
        kind, lines = self.gate.describe_member(
            "probe", "0.1.0", self.gate.crate_files(self.published_crate), self.published_crate
        )
        self.assertEqual(kind, "IDENTICAL")
        self.assertEqual(lines, ["probe 0.1.0: IDENTICAL to crates.io"])


if __name__ == "__main__":
    unittest.main(verbosity=2)
