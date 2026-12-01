#!/usr/bin/env python3
# #1231 (branch experiment/1231-prune only, never merged): covered region and function sets from `llvm-cov export`
# JSON on stdin, the same filename filter as coverage.sh. Writes OUT.regions (covered code regions, one
# "file:l1:c1:l2:c2" per line, covered if any instantiation ran it), OUT.regions-all (every code region),
# OUT.functions (covered function symbols) and OUT.functions-all.
import json, re, sys

out = sys.argv[1]
ignore = re.compile(r'(\.cargo|rustc)/')
data = json.load(sys.stdin)["data"][0]
regions_all, regions_hit, functions_all, functions_hit = set(), set(), set(), set()
for fn in data["functions"]:
    names = fn["filenames"]
    if all(ignore.search(name) for name in names):
        continue
    functions_all.add(fn["name"])
    if fn["count"] > 0:
        functions_hit.add(fn["name"])
    for line_start, col_start, line_end, col_end, count, file_id, _expanded, kind in (r[:8] for r in fn["regions"]):
        if kind != 0 or ignore.search(names[file_id]):
            continue
        key = f"{names[file_id]}:{line_start}:{col_start}:{line_end}:{col_end}"
        regions_all.add(key)
        if count > 0:
            regions_hit.add(key)
for suffix, items in (("regions", regions_hit), ("regions-all", regions_all),
                      ("functions", functions_hit), ("functions-all", functions_all)):
    with open(f"{out}.{suffix}", "w") as f:
        f.writelines(f"{item}\n" for item in sorted(items))
print(f"regions {len(regions_hit)}/{len(regions_all)} functions {len(functions_hit)}/{len(functions_all)}")
