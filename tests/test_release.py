"""Offline tests for version gates, archive layout, and complete release checksums."""
import hashlib
import importlib.util
import json
import os
import tarfile
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("release", Path(__file__).parents[1] / "scripts/release.py")
release = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(release)


class ReleaseTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="luogu_release_test_")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.patch = patch.object(release, "ROOT", self.root)
        self.patch.start()
        self.addCleanup(self.patch.stop)
        (self.root / "Cargo.toml").write_text('[package]\nversion = "1.2.3"\n')
        (self.root / "Cargo.lock").write_text('[[package]]\nname = "luogu"\nversion = "1.2.3"\n')
        (self.root / "CHANGELOG.md").write_text("# Changes\n\n## [1.2.3]\n\n- Test release.\n")
        (self.root / "README.md").write_text("Readme")
        (self.root / "examples").mkdir()
        (self.root / "examples/luogu_config.json").write_text(json.dumps({}))

    def test_version_tag_and_lock_must_match(self):
        release.check("v1.2.3")
        for tag in ["main", "1.2.3", "v1.2.4"]:
            with self.assertRaises(AssertionError): release.check(tag)
        (self.root / "Cargo.lock").write_text('[[package]]\nname="luogu"\nversion="0.0.0"')
        with self.assertRaises(AssertionError): release.check()

    def test_archives_and_checksums_cover_all_targets(self):
        out = self.root / "dist"
        with self.assertRaises(AssertionError): release.checksums(out)
        for target in sorted(release.TARGETS):
            binary = self.root / "target" / target / "release" / ("luogu.exe" if "windows" in target else "luogu")
            binary.parent.mkdir(parents=True)
            binary.write_bytes(b"fake binary for packaging tests")
            binary.chmod(0o755)
            with patch.object(release.subprocess, "check_output", return_value="luogu 1.2.3\n"), \
                 patch.object(release.subprocess, "run"):
                release.package(target, out)
        release.checksums(out)
        self.assertEqual(len((out / "SHA256SUMS").read_text().splitlines()), 5)
        for line in (out / "SHA256SUMS").read_text().splitlines():
            digest, name = line.split("  ")
            self.assertEqual(digest, hashlib.sha256((out / name).read_bytes()).hexdigest())
        for archive in out.glob("*.tar.gz"):
            with tarfile.open(archive) as handle:
                binary = next(member for member in handle.getmembers() if member.name.endswith("/luogu"))
                if os.name != "nt":
                    self.assertTrue(binary.mode & 0o111)
                self.assertTrue(any(n.endswith("/examples/luogu_config.json") for n in handle.getnames()))
                self.assertEqual(sum("/completions/" in n for n in handle.getnames()), 4)
        with zipfile.ZipFile(next(out.glob("*.zip"))) as handle:
            self.assertTrue(any(n.endswith("/luogu.exe") for n in handle.namelist()))
            self.assertEqual(sum("/completions/" in n for n in handle.namelist()), 4)
        (out / "unexpected.zip").write_bytes(b"extra")
        with self.assertRaises(AssertionError): release.checksums(out)

    def test_completion_output_is_explicitly_utf8_even_on_non_utf8_hosts(self):
        def output(args, **kwargs):
            self.assertEqual(kwargs.get("encoding"), "utf-8")
            return "luogu 1.2.3\n" if args[-1] == "--version" else "# 中文补全\n"
        target = "x86_64-pc-windows-msvc"
        binary = self.root / "target" / target / "release" / "luogu.exe"
        binary.parent.mkdir(parents=True)
        binary.write_bytes(b"fixture")
        with patch.object(release.subprocess, "check_output", side_effect=output), \
             patch.object(release.subprocess, "run"):
            release.package(target, self.root / "dist")
        with zipfile.ZipFile(next((self.root / "dist").glob("*.zip"))) as archive:
            completions = [name for name in archive.namelist() if "/completions/" in name]
            self.assertEqual(len(completions), 4)
            for name in completions:
                self.assertEqual(archive.read(name).decode("utf-8"), "# 中文补全\n")

    def test_binary_version_is_smoke_tested(self):
        with patch.object(release.subprocess, "check_output", return_value="luogu 0.0.0\n"):
            with self.assertRaises(AssertionError):
                release.package("x86_64-unknown-linux-gnu", self.root / "dist")


if __name__ == "__main__":
    unittest.main()
