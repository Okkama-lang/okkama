#!/usr/bin/env python3
"""Measurement guard: child outcome/output must survive the counter wrapper."""
import os
from pathlib import Path
import subprocess
import sys
import unittest
from run import fields

# The macOS counter helper that `run.py prepare` builds under the target dir; without it (CI, Linux) the
# measurement guard has nothing to test and is skipped.
TARGET=Path(os.environ.get('CARGO_TARGET_DIR', Path(__file__).resolve().parents[2]/'okkama-rs'/'target'))
HELPER=Path(os.environ.get('BLOCKING_COUNT_HELPER', TARGET/'blocking'/'macos-count'))

@unittest.skipUnless(sys.platform == 'darwin' and HELPER.exists(), 'needs the macOS counter helper from run.py prepare')
class CounterWrapper(unittest.TestCase):
    def test_counts_and_preserves_success_stdout_and_failure(self):
        for command,code,stdout in [(['/usr/bin/true'],0,''),(['/usr/bin/false'],1,''),
                                    (['/bin/echo','measurement-output'],0,'measurement-output\n')]:
            child=subprocess.run([str(HELPER),*command],capture_output=True,text=True)
            self.assertEqual(child.returncode,code,child.stderr)
            self.assertEqual(child.stdout,stdout)
            counts=fields(child.stderr)
            self.assertGreater(counts['instructions'],0)
            self.assertGreater(counts['footprint'],0)
            self.assertIn('voluntary',counts)
            self.assertIn('interrupt_wakeups',counts)

if __name__=='__main__':
    unittest.main()
