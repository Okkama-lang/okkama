#!/usr/bin/env python3
"""Enforce #1616's line-based similarity bound across every program pair."""
from difflib import SequenceMatcher
from itertools import combinations
from pathlib import Path

files = sorted(Path(__file__).parent.glob("*.ok"))
pairs = [
    (SequenceMatcher(None, a.read_text().splitlines(), b.read_text().splitlines()).ratio(), a.name, b.name)
    for a, b in combinations(files, 2)
]
maximum, left, right = max(pairs)
print(f"Files={len(files)}, pairs={len(pairs)}, maximum={maximum:.6f}")
print(f"Maximum pair: {left} / {right}")
assert len(files) >= 12
assert all(ratio < 0.35 for ratio, _, _ in pairs)
print("PASS: every pair < 0.35")
