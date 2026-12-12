#!/usr/bin/env python3
"""Measurement guard: child outcome/output must survive the counter wrapper."""
from pathlib import Path
import subprocess
import unittest
from run import fields

HELPER=Path('/Volumes/SamsungSSD/stuff/okkama-work/t-0710-7/blocking/macos-count')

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
