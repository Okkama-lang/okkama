#!/usr/bin/env python3
"""Counter acceptance checks against observable queries, run after run.py prepare."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT=Path(__file__).resolve().parents[2]
TARGET=Path(os.environ.get('CARGO_TARGET_DIR', ROOT/'okkama-rs'/'target'))

OUT=Path(os.environ.get('OKKAMA_BLOCKING_OUT',str(TARGET/'blocking')))

# Runs only after `run.py prepare` built the release sparrow and the .spb programs.
@unittest.skipUnless((TARGET/'release'/'sparrow').exists() and (OUT/'prepared.spb').exists(),
                     'needs `run.py prepare` artifacts under CARGO_TARGET_DIR')
class Counters(unittest.TestCase):
    def run_query(self, name, n, enabled=True, interpret=False):
        with tempfile.TemporaryDirectory(dir=OUT) as directory:
            env={**os.environ,'SPARROW_CORE_COMPILE_THREADS':'0','OKKAMA_DEV':'runtime' if enabled else 'off',
                 'OKKAMA_DEV_OUT':directory,'SPARROW_CORE_INTERPRET':'1' if interpret else '0'}
            run=subprocess.run([str(TARGET/'release/sparrow'), str(OUT/f'{name}.spb'),str(n),'2'],
                               capture_output=True,text=True,env=env,timeout=60)
            self.assertEqual(run.returncode,0,run.stderr)
            path=Path(directory)/'counters.json'
            if not enabled:
                self.assertFalse(path.exists())
                return {}
            raw=json.loads(path.read_text())
            return raw['counters']

    def test_point_query_boundaries_and_switch(self):
        for interpret in [False,True]:
            for name,op in [('prepared','prepared_rows'),('unprepared','rows')]:
                a=self.run_query(name,1,interpret=interpret)
                b=self.run_query(name,2,interpret=interpret)
                # 128 more successful point queries. Each opens a cursor, fetches,
                # and later disposes it. No prefetch can erase the fetch cancellation point.
                def delta(key):
                    return b.get('runtime.'+key,0)-a.get('runtime.'+key,0)
                self.assertEqual(delta('sqlite request '+op),128)
                self.assertEqual(delta('sqlite request fetch'),128)
                self.assertEqual(delta('sqlite replies posted'),256)
                self.assertEqual(delta('sqlite replies received'),256)
                self.assertEqual(delta('sqlite maintenance queued'),128)
                self.assertEqual(delta('sqlite jobs performed'),384)
                self.assertEqual(delta('sqlite queue ready')+delta('sqlite spin hit')+delta('sqlite recv job'),384)
        self.run_query('unprepared',1,enabled=False)

if __name__=='__main__':
    unittest.main()
