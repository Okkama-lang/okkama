"""The profile build runs the tests of std modules by name: a module that was renamed would stop a release build."""
import re
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


class BuildTest(unittest.TestCase):
    def test_the_modules_of_the_profile_exist(self):
        script = (ROOT / "okkama-rs/tools/pgo/build.sh").read_text()
        modules = re.search(r"for module in (.*?); do", script, re.S)[1].replace("\\\n", " ").split()
        self.assertGreater(len(modules), 10)
        self.assertEqual([m for m in modules if not (ROOT / "std" / f"{m}.ok").is_file()], [])


if __name__ == "__main__":
    unittest.main()
