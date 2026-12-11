# Release startup scenarios

Run this **before tagging every release**, in addition to the regular test gate
and warmed microbenchmarks. Attach the JSON to the release evidence for the
exact candidate commit. A successful script run means outcomes matched and
measurements were collected; it is not itself a performance approval.

The control is an empty program. The realistic short CLI parses two options,
reads and parses a local JSON config, prints one line and exits. Each binary
builds the same sources against its own shipped stdlib. The timer starts before
launching a fresh Sparrow process on the ready `.spb` and stops after exit.
Build time is not included. Measure default JIT and interpreter separately.

```sh
python3 bench/startup/run.py \
  --baseline-bin /path/to/previous/bin --baseline-std /path/to/previous/std \
  --candidate-bin /path/to/candidate/bin --candidate-std /path/to/candidate/std \
  --out startup-ab.json
```

Use the previous published release and the release-profile binaries plus stdlib
for the exact candidate, on the same otherwise idle **native** machine. Record the
baseline tag, candidate SHA and hardware model alongside the JSON. Do not use
an emulated devcontainer or a shared CI timing run as the release baseline.
Pairs alternate execution order; two unreported pairs prime file caches, not
the JIT, which starts fresh on every launch. Both exit status and output are
checked. Keep the raw samples as well as the absolute medians and the paired
difference.

Compare both the absolute CLI latency and the change versus the previous release.
If either looks worse than the established baseline beyond run-to-run noise,
repeat on the same machine and investigate before tagging. Until a release
budget is agreed, record the decision and evidence explicitly; do not silently
treat a missing or inconclusive report as green. See [#1404](https://github.com/Okkama-lang/okkama/issues/1404)
for the existing startup cost and historical investigation. Don't mix this
pre-release check with warmed throughput or attribute a container result to JIT
without a native control.
