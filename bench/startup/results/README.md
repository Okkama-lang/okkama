# #1404 Phase A evidence (2026-12-12)

See [the report](../1404-phase-a.md) for interpretation and limitations.

- `1404-current.json`: exact collector JSON for base 5d77f8ab0 plus #1404 telemetry,
  plain release, no PGO, worker=0; three batches of seven retained samples.
- `1404-v0.5.8.json`, `1404-v0.6.0.json`: exact collector JSON for untouched local
  tag archives rebuilt offline with their own compiler/std. Interpreter/worker
  controls are absent in those releases and explicitly marked missing.
- `1404-boundary-pairs.json`: three batches of seven alternating pairs, with the first
  pair of each batch discarded; independently confirms the Tomato/Tweed boundary.
- `1404-phases.md`: full median instruction table, including probe/reporting costs.
- `*-cli-stats.txt`: separate stats runs; compile microseconds are diagnostic under
  shared-machine load, not evidence of a time improvement.
- `1404-verification.json`: passed checks and explicitly blocked tests. No green
  full-release OCS or unrestricted host-unit result is claimed.

The collector was extended while builds were queued. Earlier JSON captures do not
contain the later-added SPB-version/input-source-hash fields or compiled-function
call subsets; bytecode versions 15/16/20 were read from the actual `SPRW` headers,
and the report derives compiled-function subsets from the retained units and entry
counters. The numeric samples were not edited. SPB outputs and all per-run traces
remain in the dedicated target directory; fixtures are the unchanged public sources.
