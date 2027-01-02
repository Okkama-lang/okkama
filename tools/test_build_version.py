"""tools/build-version.sh (#1971): the name of a build, from Cargo.toml and the names that are taken."""

import pathlib
import shutil
import subprocess
import tempfile
import time
import unittest

SCRIPT = pathlib.Path(__file__).resolve().parent / "build-version.sh"


class BuildVersionTests(unittest.TestCase):
    def version(self, package, taken=()):
        with tempfile.TemporaryDirectory() as directory:
            root = pathlib.Path(directory)
            (root / "tools").mkdir()
            (root / "okkama-rs").mkdir()
            shutil.copy(SCRIPT, root / "tools")
            (root / "okkama-rs/Cargo.toml").write_text(f'[workspace.package]\nversion = "{package}"\nrust-version = "1.1"\n')
            return subprocess.run([root / "tools" / SCRIPT.name], input="".join(f"{name}\n" for name in taken),
                                  capture_output=True, text=True, check=True).stdout.strip()

    def test_a_release_is_its_number(self):
        for package in ["0.12.9", "0.14.0", "0.13.0-alpha.1"]:
            self.assertEqual(self.version(package, [f"0.13-{time.strftime('%Y%m%d')}-4"]), package)

    def test_an_unstable_build_takes_the_next_number_of_the_day(self):
        day = time.strftime("%Y%m%d")
        self.assertEqual(self.version("0.13.0"), f"0.13-{day}-1")
        self.assertEqual(self.version("0.13.0", ["0.13.0-dev", "0.13-20260101-7", "okkama-nightly-2026-12-31"]), f"0.13-{day}-1")
        self.assertEqual(self.version("0.13.0", [f"0.13-{day}"]), f"0.13-{day}-1")
        self.assertEqual(self.version("0.13.0", [f"okkama-nightly-{day}-{n}" for n in [2, 10, 9]]), f"0.13-{day}-11")
        self.assertEqual(self.version("0.13.0", [f"okkama-0.13-{day}-08-macos-aarch64.tar.gz.sha256"]), f"0.13-{day}-9")


if __name__ == "__main__":
    unittest.main()
