#!/usr/bin/env python3
"""#1201: req/s and latency percentiles per mode from bench.sh output (ab text + ab -e csv)."""
import csv, glob, os, re, statistics as st, sys, json
out = sys.argv[1]
rows = {}
for f in sorted(glob.glob(os.path.join(out, "r*-*.txt"))):
    r, mode = re.match(r"r(\d+)-([\w-]+)\.txt", os.path.basename(f)).groups()
    t = open(f).read()
    rps = float(re.search(r"Requests per second:\s+([\d.]+)", t).group(1))
    failed = int(re.search(r"Failed requests:\s+(\d+)", t).group(1))
    non2xx = re.search(r"Non-2xx responses:\s+(\d+)", t)
    pct = {int(float(a)): float(b) for a, b in list(csv.reader(open(f[:-4] + ".csv")))[1:]}
    rows.setdefault(mode, []).append({"round": int(r), "rps": rps, "p50": pct[50], "p99": pct[99], "failed": failed,
                                      "non2xx": int(non2xx.group(1)) if non2xx else 0})
rss = {}
for line in open(os.path.join(out, "rss.txt")):
    d = dict(x.split("=") for x in line.split())
    rss.setdefault(d["mode"], []).append(int(d["rss_hwm_kb"] or 0) / 1024)
base = st.median(r["rps"] for r in rows["none"])
summary = {}
for mode in ["none"] + sorted(m for m in rows if m != "none"):
    if mode not in rows: continue
    v = rows[mode]; rps = [x["rps"] for x in v]
    summary[mode] = {"n": len(v), "rps_median": st.median(rps), "rps_min": min(rps), "rps_max": max(rps),
                     "vs_none": st.median(rps) / base - 1, "p50_ms_median": st.median(x["p50"] for x in v),
                     "p99_ms_median": st.median(x["p99"] for x in v), "p99_ms_max": max(x["p99"] for x in v),
                     "failed": sum(x["failed"] for x in v), "non2xx": sum(x["non2xx"] for x in v),
                     "rss_hwm_mib_median": st.median(rss.get(mode, [0]))}
    s = summary[mode]
    print(f"{mode:8} n={s['n']} req/s {s['rps_median']:8.0f} [{s['rps_min']:.0f}..{s['rps_max']:.0f}] {s['vs_none']*100:+6.1f}% "
          f"p50 {s['p50_ms_median']:.3f} p99 {s['p99_ms_median']:.3f} (max {s['p99_ms_max']:.3f}) ms failed {s['failed']} non2xx {s['non2xx']} "
          f"RSS hwm {s['rss_hwm_mib_median']:.1f} MiB")
json.dump({"summary": summary, "rows": rows}, open(os.path.join(out, "summary.json"), "w"), indent=1)
