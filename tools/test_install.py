#!/usr/bin/env python3
"""install.sh over an older installation (#1501): the files that only older versions installed go, everything else in the
prefix stays. The script runs from a copy of the repository's layout with stub binaries, into temporary prefixes; nothing
is built and no real installation is touched."""
import os
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOL = '#!/bin/sh\ncase "$1" in --version) echo "okkama 9.9.9" ;; *) echo "stub $*" ;; esac\n'


class Install(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="okkama install ")
        self.addCleanup(self.temporary.cleanup)
        base = Path(self.temporary.name)
        self.tree, self.prefix = base / "tree", base / "my prefix"
        release = self.tree / "okkama-rs/target/release"
        release.mkdir(parents=True)
        (self.tree / "std").mkdir()
        (self.tree / "std/new.ok").write_text("module new v1.0.0;\n")
        shutil.copy(ROOT / "install.sh", self.tree / "install.sh")
        for tool in ("okkama", "sparrow", "blade"):
            (release / tool).write_text(TOOL)
            (release / tool).chmod(0o755)
        self.lib = self.prefix / "lib/okkama"

    def install(self):
        done = subprocess.run(
            ["bash", str(self.tree / "install.sh"), "--no-build", "--prefix", str(self.prefix)],
            env={"PATH": "/usr/bin:/bin", "HOME": str(self.prefix)}, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stdout + done.stderr)
        self.assertEqual((self.lib / "VERSION").read_text(), "9.9.9\n")
        return done.stdout + done.stderr

    def put(self, path, text="x"):
        path = self.lib / path
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        return path

    def test_a_fresh_installation_and_a_repeated_one_have_nothing_to_remove(self):
        for _ in range(2):
            self.assertNotIn("no longer used", self.install())
            self.assertEqual(sorted(path.name for path in self.lib.iterdir()), ["VERSION", "std", "uninstall.sh"])

    def test_the_native_library_of_0_5_8_is_removed_with_its_empty_directories(self):
        for platform, name in (("macos-aarch64", "libokkama_native.dylib"), ("linux-x86_64", "libokkama_native.so")):
            with self.subTest(platform):
                old = self.put(f"native/{platform}/{name}")
                self.assertIn(f"removed {old}", self.install())
                self.assertFalse((self.lib / "native").exists())
                self.assertNotIn("no longer used", self.install())

    def test_files_of_others_stay(self):
        self.put("native/macos-aarch64/libokkama_native.dylib")
        kept = [self.put("native/macos-aarch64/libmine.dylib"), self.put("native/other/libokkama_native.so"),
                self.put("notes.txt"), self.put("../okkama-tools/native/macos-aarch64/libokkama_native.dylib")]
        self.install()
        self.assertFalse((self.lib / "native/macos-aarch64/libokkama_native.dylib").exists())
        for path in kept:
            self.assertEqual(path.read_text(), "x", path)

    def test_links_are_not_followed(self):
        elsewhere = Path(self.temporary.name) / "elsewhere"
        (elsewhere / "macos-aarch64").mkdir(parents=True)
        library = elsewhere / "macos-aarch64/libokkama_native.dylib"
        library.write_text("x")
        self.lib.mkdir(parents=True)
        (self.lib / "native").symlink_to(elsewhere)
        self.install()
        self.assertTrue(library.exists())
        self.assertTrue((self.lib / "native").is_symlink())

    @unittest.skipIf(os.geteuid() == 0, "root removes files from a read-only directory")
    def test_a_file_that_cannot_be_removed_is_reported_and_the_installation_goes_on(self):
        old = self.put("native/linux-x86_64/libokkama_native.so")
        old.parent.chmod(stat.S_IRUSR | stat.S_IXUSR)
        self.addCleanup(old.parent.chmod, 0o755)
        self.assertIn(f"{old} is no longer used and could not be removed", self.install())
        self.assertTrue(old.exists())


if __name__ == "__main__":
    unittest.main()
