#!/usr/bin/env python3
"""Offline SEC-021 regression tests. Run with python3 -I scripts/test_shell_integration_installer.py."""

import hashlib
import os
import re
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INSTALLER = ROOT / "gh-pages/install-shell-integration.sh"
NAMES = (
    "par_term_shell_integration.bash",
    "par_term_shell_integration.zsh",
    "par_term_shell_integration.fish",
    "pt-dl",
    "pt-ul",
    "pt-imgcat",
)


class InstallerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory(prefix="sec021-")
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)
        self.fixture = self.work / "downloads"
        self.fixture.mkdir()
        self.home = self.work / "home"
        self.home.mkdir()
        self.config = self.home / ".config/par-term"
        self.bin = self.work / "commands"
        self.bin.mkdir()
        self.text = INSTALLER.read_text(encoding="utf-8")
        commit = re.search(r'^SOURCE_COMMIT="([0-9a-f]{40})"', self.text, re.MULTILINE)
        ref = re.search(r'^REF="([^"]+)"', self.text, re.MULTILINE)
        if commit is None or ref is None:
            self.fail("installer is missing its release tag or source commit pin")
        self.commit = commit[1]
        self.ref = ref[1]
        for name in NAMES:
            content = subprocess.check_output(
                ["git", "show", f"{self.commit}:par-term-integrations/shell_integration/{name}"], cwd=ROOT
            )
            (self.fixture / name).write_bytes(content)
        subprocess.run(
            [
                "sh",
                "scripts/release-shell-integration-manifest.sh",
                self.commit,
                str(self.fixture / "shell-integration-SHA256SUMS"),
            ],
            cwd=ROOT,
            check=True,
        )
        self.manifest = self.fixture / "shell-integration-SHA256SUMS"
        # Only these local tools are visible, so downloads cannot use the network.
        for command in (
            "awk",
            "basename",
            "chmod",
            "cp",
            "dirname",
            "grep",
            "mkdir",
            "mktemp",
            "mv",
            "rm",
            "sed",
            "touch",
            "uname",
        ):
            path = shutil.which(command)
            if path is None:
                self.fail(f"{command} is required to run the installer tests")
            (self.bin / command).symlink_to(path)
        self.curl = self.bin / "curl"
        self.curl.write_text(
            "#!/bin/sh\n"
            'case "$4" in\n'
            '  "$EXPECTED_MANIFEST_URL") name=shell-integration-SHA256SUMS ;;\n'
            '  "$EXPECTED_BASE_URL"/*) name=${4##*/} ;;\n'
            "  *) exit 9 ;;\n"
            "esac\n"
            'cp "$FIXTURE/$name" "$3"\n',
            encoding="utf-8",
        )
        self.curl.chmod(0o755)
        self.env = {
            **os.environ,
            "HOME": str(self.home),
            "PATH": str(self.bin),
            "FIXTURE": str(self.fixture),
            "XDG_CONFIG_HOME": str(self.home / ".config"),
            "EXPECTED_MANIFEST_URL": f"https://github.com/paulrobello/par-term/releases/download/{self.ref}/shell-integration-SHA256SUMS",
            "EXPECTED_BASE_URL": f"https://raw.githubusercontent.com/paulrobello/par-term/{self.commit}/par-term-integrations/shell_integration",
        }

    def checksum_tool(self, command: str) -> None:
        target = shutil.which(command)
        if target is None:
            self.skipTest(f"{command} not installed")
        for name in ("sha256sum", "shasum"):
            (self.bin / name).unlink(missing_ok=True)
        (self.bin / command).symlink_to(target)

    def seed_active(self, shell: str = "zsh") -> dict[Path, bytes]:
        rc = (
            self.home
            / {"zsh": ".zshrc", "bash": ".bashrc", "fish": ".config/fish/config.fish"}[
                shell
            ]
        )
        paths = [
            rc,
            self.config / f"par_term_shell_integration.{shell}",
            self.config / "config.yaml",
            *(self.config / "bin" / n for n in NAMES[3:]),
        ]
        for path in paths:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"# existing user content\n")
        return {path: path.read_bytes() for path in paths}

    def install(self, shell: str = "zsh") -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            ["/bin/sh", str(INSTALLER)],
            check=False,
            cwd=ROOT,
            env={**self.env, "SHELL": f"/bin/{shell}"},
            capture_output=True,
            text=True,
        )

    def test_matching_manifest_both_checksum_tools_all_shells(self) -> None:
        for command in ("sha256sum", "shasum"):
            self.checksum_tool(command)
            for shell in ("bash", "zsh", "fish"):
                with self.subTest(command=command, shell=shell):
                    original = self.seed_active(shell)
                    for _ in range(2):
                        result = self.install(shell)
                        self.assertEqual(
                            result.returncode, 0, result.stdout + result.stderr
                        )
                    for name in (f"par_term_shell_integration.{shell}", *NAMES[3:]):
                        path = (
                            self.config / name
                            if name.startswith("par_term")
                            else self.config / "bin" / name
                        )
                        self.assertEqual(
                            path.read_bytes(), (self.fixture / name).read_bytes()
                        )
                        self.assertTrue(os.access(path, os.X_OK))
                    rc = next(iter(original))
                    text = rc.read_text()
                    self.assertIn("# existing user content\n", text)
                    self.assertEqual(
                        text.count("# >>> par-term shell integration >>>"), 1
                    )
                    self.assertEqual(
                        (self.config / "config.yaml").read_bytes(),
                        b"# existing user content\n",
                    )

    def test_failures_leave_every_active_file_unchanged(self) -> None:
        valid = self.manifest.read_bytes()
        cases = {
            "missing": None,
            "empty": b"",
            "malformed": valid.replace(b"  pt-dl", b" *pt-dl"),
            "missing-entry": b"\n".join(valid.splitlines()[:-1]) + b"\n",
            "duplicate": valid.replace(b"  pt-ul", b"  pt-dl"),
            "wrong-commit": valid.replace(self.commit.encode(), b"0" * 40),
            "mismatch-last-file": valid,
        }
        self.checksum_tool("shasum")
        for name, content in cases.items():
            with self.subTest(case=name):
                if content is None:
                    self.manifest.unlink()
                else:
                    self.manifest.write_bytes(content)
                last = self.fixture / "pt-imgcat"
                original_download = last.read_bytes()
                if name == "mismatch-last-file":
                    last.write_bytes(original_download + b"tampered")
                original = self.seed_active()
                result = self.install()
                self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
                for path, data in original.items():
                    self.assertEqual(path.read_bytes(), data, str(path))
                self.manifest.write_bytes(valid)
                last.write_bytes(original_download)

    def test_manifest_hashes_are_committed_release_bytes(self) -> None:
        lines = self.manifest.read_text().splitlines()
        self.assertEqual(lines[0], f"# commit {self.commit}")
        self.assertEqual(len(lines), 7)
        for line, name in zip(lines[1:], NAMES):
            self.assertEqual(
                line,
                f"{hashlib.sha256((self.fixture / name).read_bytes()).hexdigest()}  {name}",
            )


if __name__ == "__main__":
    unittest.main(verbosity=2)
