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


def manifest(name: str, version: str, requirements: dict[str, str]) -> bytes:
    """A normalized-style manifest: one [dependencies.<name>] table per requirement."""
    lines = ["[package]", f'name = "{name}"', f'version = "{version}"', ""]
    for dependency, requirement in requirements.items():
        lines += [f"[dependencies.{dependency}]", f'version = "{requirement}"']
    return ("\n".join(lines) + "\n").encode()


class SemverHelperTests(unittest.TestCase):
    def setUp(self) -> None:
        self.gate = load_gate()

    def test_version_key_keeps_three_numeric_components_and_drops_the_rest(self) -> None:
        for text, key in [
            ("0.100.2", (0, 100, 2)),
            ("0.22", (0, 22, 0)),
            ("1", (1, 0, 0)),
            ("1.2.3-alpha.1", (1, 2, 3)),
            ("0.0.7+build.5", (0, 0, 7)),
        ]:
            with self.subTest(text=text):
                self.assertEqual(self.gate.version_key(text), key)

    def test_version_key_refuses_a_text_without_a_number(self) -> None:
        with self.assertRaises(ValueError):
            self.gate.version_key("beta")

    def test_requirement_base_strips_the_operator_and_accepts_partial_versions(self) -> None:
        for requirement, base in [
            ("0.22.1", "0.22.1"),
            ("^0.22.1", "0.22.1"),
            ("=0.22.1", "0.22.1"),
            ("~0.22", "0.22"),
            ("*", "0.0.0"),
        ]:
            with self.subTest(requirement=requirement):
                self.assertEqual(self.gate.requirement_base(requirement), base)

    def test_requirement_base_returns_none_for_a_form_it_cannot_read(self) -> None:
        for requirement in (">=1.0", ">=0.1, <0.3", "1.0 || 2.0", "$0.22.1"):
            with self.subTest(requirement=requirement):
                self.assertIsNone(self.gate.requirement_base(requirement))

    def test_caret_admits_exactly_the_base_for_0_0_z(self) -> None:
        self.assertTrue(self.gate.caret_admits("0.0.3", "0.0.3"))
        self.assertFalse(self.gate.caret_admits("0.0.3", "0.0.4"))
        self.assertFalse(self.gate.caret_admits("0.0.3", "0.1.0"))

    def test_caret_admits_the_same_minor_for_0_y_z(self) -> None:
        self.assertTrue(self.gate.caret_admits("0.22.1", "0.22.1"))
        self.assertTrue(self.gate.caret_admits("0.22.1", "0.22.9"))
        self.assertFalse(self.gate.caret_admits("0.22.1", "0.22.0"))
        self.assertFalse(self.gate.caret_admits("0.21.0", "0.22.0"))
        self.assertFalse(self.gate.caret_admits("0.99.0", "0.100.2"))

    def test_caret_admits_the_same_major_from_1_0_0(self) -> None:
        self.assertTrue(self.gate.caret_admits("1.2.3", "1.9.0"))
        self.assertFalse(self.gate.caret_admits("1.2.3", "2.0.0"))
        self.assertFalse(self.gate.caret_admits("1.2.3", "1.2.2"))

    def test_caret_admits_pads_a_partial_base_with_zeros(self) -> None:
        self.assertTrue(self.gate.caret_admits("0.22", "0.22.5"))
        self.assertFalse(self.gate.caret_admits("0.22", "0.23.0"))

    def test_minimum_incompatible_bumps_the_minor_below_1_0_0_and_the_major_from_it(self) -> None:
        self.assertEqual(self.gate.minimum_incompatible("0.24.5"), "0.25.0")
        self.assertEqual(self.gate.minimum_incompatible("0.0.7"), "0.1.0")
        self.assertEqual(self.gate.minimum_incompatible("1.2.3"), "2.0.0")


class DependencyRequirementsTests(unittest.TestCase):
    def setUp(self) -> None:
        self.gate = load_gate()

    def test_reads_normal_build_and_target_tables_but_not_dev(self) -> None:
        manifest_bytes = (
            b'[package]\nname = "probe"\nversion = "0.1.0"\n\n'
            b'[dependencies]\npar-term-config = "0.22.1"\n\n'
            b"[build-dependencies]\ncc = \"1.0\"\n\n"
            b"[dev-dependencies]\ntempfile = \"3.0\"\n\n"
            b'[target."cfg(windows)".dependencies]\nwinapi = "0.3"\n\n'
            b'[target."cfg(windows)".build-dependencies]\nwindres = "0.2"\n'
        )
        self.assertEqual(
            self.gate.dependency_requirements(manifest_bytes),
            {"par-term-config": "0.22.1", "cc": "1.0", "winapi": "0.3", "windres": "0.2"},
        )

    def test_a_manifest_that_does_not_parse_is_a_tool_failure(self) -> None:
        with self.assertRaises(self.gate.ToolFailure):
            self.gate.dependency_requirements(b"[dependencies\n")


class IncompatibleMoveTests(unittest.TestCase):
    """A sibling requirement that moves off its old version line needs a version `^previous` cannot select."""

    SIBLINGS = {"par-term-config", "par-term-keybindings", "par-term-scripting", "par-term-tmux", "par-term-mux"}

    def setUp(self) -> None:
        self.gate = load_gate()

    def moves(
        self, name: str, previous: str, version: str, published: bytes, packaged: bytes
    ) -> list[str]:
        return self.gate.incompatible_moves(name, previous, version, published, packaged, self.SIBLINGS)

    def test_settings_ui_0_24_3_with_a_config_minor_move_is_a_violation(self) -> None:
        # The real case: par-term 0.58.0 required settings-ui ^0.24.2 and
        # stopped compiling once 0.24.3 arrived requiring config 0.22.
        published = manifest("par-term-settings-ui", "0.24.2", {"par-term-config": "^0.21.0"})
        packaged = manifest("par-term-settings-ui", "0.24.3", {"par-term-config": "^0.22.0"})
        self.assertEqual(
            self.moves("par-term-settings-ui", "0.24.2", "0.24.3", published, packaged),
            [
                "par-term-settings-ui 0.24.3: INCOMPATIBLE (its requirement on par-term-config moves "
                "0.21.0 -> 0.22.0, yet a ^0.24.2 dependent would still select it; publish at least 0.25.0)"
            ],
        )

    def test_settings_ui_0_25_0_with_the_same_move_is_fine(self) -> None:
        published = manifest("par-term-settings-ui", "0.24.3", {"par-term-config": "^0.22.1"})
        packaged = manifest("par-term-settings-ui", "0.25.0", {"par-term-config": "^0.23.0"})
        self.assertEqual(self.moves("par-term-settings-ui", "0.24.3", "0.25.0", published, packaged), [])

    def test_tmux_patch_with_a_config_minor_move_is_a_violation(self) -> None:
        published = manifest("par-term-tmux", "0.3.4", {"par-term-config": "^0.21.0"})
        packaged = manifest("par-term-tmux", "0.3.5", {"par-term-config": "^0.22.0"})
        self.assertEqual(
            self.moves("par-term-tmux", "0.3.4", "0.3.5", published, packaged),
            [
                "par-term-tmux 0.3.5: INCOMPATIBLE (its requirement on par-term-config moves "
                "0.21.0 -> 0.22.0, yet a ^0.3.4 dependent would still select it; publish at least 0.4.0)"
            ],
        )

    def test_terminal_patch_with_a_core_minor_move_is_out_of_scope(self) -> None:
        # The core is an external crate, not a sibling workspace crate. A private
        # external bump must not force minor bumps through every dependent; the
        # staleness gate and the root pins cover the stale and retro-break cases.
        published = manifest("par-term-terminal", "0.12.0", {"par-term-emu-core-rust": "^0.99.0"})
        packaged = manifest("par-term-terminal", "0.12.1", {"par-term-emu-core-rust": "^0.100.2"})
        self.assertEqual(self.moves("par-term-terminal", "0.12.0", "0.12.1", published, packaged), [])

    def test_an_unreadable_requirement_on_an_external_crate_is_not_looked_at(self) -> None:
        published = manifest("par-term-terminal", "0.12.0", {"notify": ">=8.0, <10.0"})
        packaged = manifest("par-term-terminal", "0.12.1", {"notify": "^9.0"})
        self.assertEqual(self.moves("par-term-terminal", "0.12.0", "0.12.1", published, packaged), [])

    def test_a_root_pin_move_inside_the_same_minor_is_fine(self) -> None:
        published = manifest("par-term", "0.60.1", {"par-term-mux": "=0.7.4"})
        packaged = manifest("par-term", "0.60.2", {"par-term-mux": "=0.7.5"})
        self.assertEqual(self.moves("par-term", "0.60.1", "0.60.2", published, packaged), [])

    def test_a_lowered_requirement_is_fine(self) -> None:
        published = manifest("par-term-settings-ui", "0.24.4", {"par-term-config": "^0.22.1"})
        packaged = manifest("par-term-settings-ui", "0.24.5", {"par-term-config": "^0.22.0"})
        self.assertEqual(self.moves("par-term-settings-ui", "0.24.4", "0.24.5", published, packaged), [])

    def test_a_sibling_only_one_manifest_requires_is_not_a_move(self) -> None:
        published = manifest("par-term-settings-ui", "0.24.4", {"par-term-config": "^0.22.1"})
        packaged = manifest("par-term-settings-ui", "0.24.5", {"par-term-config": "^0.22.1", "par-term-mux": "^0.7.0"})
        self.assertEqual(self.moves("par-term-settings-ui", "0.24.4", "0.24.5", published, packaged), [])

    def test_an_unreadable_sibling_requirement_is_a_tool_failure_naming_it(self) -> None:
        published = manifest("par-term-settings-ui", "0.24.4", {"par-term-config": ">=0.21, <0.23"})
        packaged = manifest("par-term-settings-ui", "0.24.5", {"par-term-config": "^0.22.1"})
        with self.assertRaises(self.gate.ToolFailure) as caught:
            self.moves("par-term-settings-ui", "0.24.4", "0.24.5", published, packaged)
        self.assertIn("par-term-settings-ui", str(caught.exception))
        self.assertIn("par-term-config", str(caught.exception))
        self.assertIn(">=0.21, <0.23", str(caught.exception))


class RootPinTests(unittest.TestCase):
    """The root's every path dependency is `=` plus the member's version."""

    MEMBERS = [("par-term-config", "0.22.1"), ("par-term-render", "0.16.1"), ("par-term", "0.60.1")]

    def setUp(self) -> None:
        self.gate = load_gate()
        self.pins = self.gate.root_pin_lines

    @staticmethod
    def dependency(name: str, req: str, path: bool = True) -> dict:
        entry: dict = {"name": name, "req": req, "kind": None, "optional": False}
        if path:
            entry["path"] = f"/repo/{name}"
        return entry

    def test_exact_pins_on_every_path_dependency_pass(self) -> None:
        dependencies = [
            self.dependency("par-term-config", "=0.22.1"),
            self.dependency("par-term-render", "=0.16.1"),
            self.dependency("serde", "^1.0", path=False),
        ]
        self.assertEqual(self.pins(("par-term", "0.60.1"), dependencies, self.MEMBERS), [])

    def test_a_caret_ref_fails(self) -> None:
        dependencies = [
            self.dependency("par-term-config", "^0.22.1"),
            self.dependency("par-term-render", "=0.16.1"),
        ]
        self.assertEqual(
            self.pins(("par-term", "0.60.1"), dependencies, self.MEMBERS),
            ['par-term 0.60.1: ROOT PINS (par-term-config "=0.22.1" expected, found "^0.22.1")'],
        )

    def test_a_pin_to_the_wrong_version_fails(self) -> None:
        dependencies = [
            self.dependency("par-term-config", "=0.22.0"),
            self.dependency("par-term-render", "=0.16.1"),
        ]
        self.assertEqual(
            self.pins(("par-term", "0.60.1"), dependencies, self.MEMBERS),
            ['par-term 0.60.1: ROOT PINS (par-term-config "=0.22.1" expected, found "=0.22.0")'],
        )

    def test_every_wrong_ref_is_listed_on_the_one_line(self) -> None:
        dependencies = [
            self.dependency("par-term-config", "^0.22.1"),
            self.dependency("par-term-render", "0.16.1"),
        ]
        self.assertEqual(
            self.pins(("par-term", "0.60.1"), dependencies, self.MEMBERS),
            [
                'par-term 0.60.1: ROOT PINS (par-term-config "=0.22.1" expected, found "^0.22.1"; '
                'par-term-render "=0.16.1" expected, found "0.16.1")'
            ],
        )


if __name__ == "__main__":
    unittest.main(verbosity=2)
