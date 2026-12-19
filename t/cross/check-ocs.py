#!/usr/bin/env python3
"""Compare the six #1616 programs with their predeclared exact stdout."""
import json
import os
from pathlib import Path
import subprocess
import sys

root = Path(__file__).resolve().parents[2]
binary = sys.argv[1] if len(sys.argv) > 1 else "/Volumes/SamsungSSD/stuff/okkama-work/t-1583/dev/debug/okkama"
env = os.environ | {"OKKAMA_STDLIB_DIR": str(root / "std")}
cases = sorted((root / "conformance/cases/L12-cross-feature-adversarial").glob("cross.*"))
assert len(cases) == 6
for case in cases:
    manifest = json.loads((case / "case.json").read_text())
    result = subprocess.run([binary, "run", str(case / "main.ok")], env=env,
                            capture_output=True, text=True, timeout=30)
    assert result.returncode == 0, (manifest["id"], result.stderr)
    assert result.stdout == manifest["expect"]["stdout"]["text"], (manifest["id"], result.stdout)
    print(manifest["id"] + ": exact stdout PASS")
