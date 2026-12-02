#!/usr/bin/env python3
"""#1201: per mode, the tax paired by round against none, req/s, p50/p99, CPU per request, lines written."""
import csv, glob, os, re, statistics as st, sys, json, random
out, n = sys.argv[1], int(sys.argv[2])
rows = {}
for f in sorted(glob.glob(os.path.join(out, "r*-*.txt"))):
    r, mode = re.match(r"r(\d+)-([\w-]+)\.txt", os.path.basename(f)).groups()
    t = open(f).read()
    pct = {int(float(a)): float(b) for a, b in list(csv.reader(open(f[:-4] + ".csv")))[1:]}
    non2xx = re.search(r"Non-2xx responses:\s+(\d+)", t)
    rows.setdefault(mode, {})[int(r)] = {"rps": float(re.search(r"Requests per second:\s+([\d.]+)", t).group(1)),
        "p50": pct[50], "p99": pct[99], "failed": int(re.search(r"Failed requests:\s+(\d+)", t).group(1)),
        "non2xx": int(non2xx.group(1)) if non2xx else 0}
for line in open(os.path.join(out, "runs.txt")):
    d = dict(x.split("=") for x in line.split())
    rows[d["mode"]][int(d["round"])].update(cpu_us=float(d["cpu_s"]) * 1e6 / n, lines=int(d["lines"]),
        expected=int(d["expected"]), rss_mib=int(d["rss_hwm_kb"] or 0) / 1024)
def ci(xs):
    random.seed(1201); m = [st.median(random.choices(xs, k=len(xs))) for _ in range(2000)]; m.sort()
    return m[50], m[1949]
summary = {}
for mode in ["none"] + sorted(m for m in rows if m != "none"):
    v = rows[mode]; rounds = sorted(v)
    tax = [v[r]["rps"] / rows["none"][r]["rps"] - 1 for r in rounds if r in rows["none"]]
    cpu = [v[r]["cpu_us"] - rows["none"][r]["cpu_us"] for r in rounds if r in rows["none"]]
    lo, hi = ci(tax)
    s = summary[mode] = {"n": len(rounds), "rps_median": st.median(v[r]["rps"] for r in rounds),
        "tax_median": st.median(tax), "tax_ci95": [lo, hi], "tax_rounds": tax,
        "p50_ms": st.median(v[r]["p50"] for r in rounds), "p99_ms": st.median(v[r]["p99"] for r in rounds),
        "p99_ms_max": max(v[r]["p99"] for r in rounds), "cpu_us_req": st.median(v[r]["cpu_us"] for r in rounds),
        "cpu_us_req_extra": st.median(cpu), "failed": sum(v[r]["failed"] for r in rounds),
        "non2xx": sum(v[r]["non2xx"] for r in rounds), "lines": sum(v[r]["lines"] for r in rounds),
        "expected": sum(v[r]["expected"] for r in rounds), "rss_mib": st.median(v[r]["rss_mib"] for r in rounds)}
    print(f"{mode:8} n={s['n']} req/s {s['rps_median']:8.0f} tax {s['tax_median']*100:+6.1f}% "
          f"[{lo*100:+.1f},{hi*100:+.1f}] p50 {s['p50_ms']:.3f} p99 {s['p99_ms']:.3f} (max {s['p99_ms_max']:.3f}) ms "
          f"cpu {s['cpu_us_req']:.1f} us/req (+{s['cpu_us_req_extra']:.1f}) lines {s['lines']}/{s['expected']} "
          f"failed {s['failed']} non2xx {s['non2xx']} rss {s['rss_mib']:.1f} MiB")
json.dump({"summary": summary, "rows": rows}, open(os.path.join(out, "summary.json"), "w"), indent=1)
