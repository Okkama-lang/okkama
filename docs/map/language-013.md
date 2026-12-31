# Language changes for 0.13

Integration includes Application Design v0.8 from f3f699694. Its only change here is the delegation keyword.

The owner asked for a release branch from main (465d9f5b1) and a single
combined macOS run. Each feature has its own branch. The batch entered
release/013-language at 2c9c820c2 after [Wave](https://github.com/Okkama-lang/okkama/actions/runs/52446541827).
[Release CI](https://github.com/Okkama-lang/okkama/actions/runs/52448304023)
and [Audit](https://github.com/Okkama-lang/okkama/actions/runs/52448303935) passed.

## Verified features

- [x] [#1794 Explicit delegation with by](https://github.com/Okkama-lang/okkama/issues/1794)
- [x] [#1795 Automatic named field constructors](https://github.com/Okkama-lang/okkama/issues/1795)
- [x] [#1797 Successor result ^Self](https://github.com/Okkama-lang/okkama/issues/1797)
- [x] [#1798 Compound successor updates](https://github.com/Okkama-lang/okkama/issues/1798)
- [x] [#1800 Grouped delegation](https://github.com/Okkama-lang/okkama/issues/1800)
- [x] [#1803 Selected cap bindings](https://github.com/Okkama-lang/okkama/issues/1803)
- [x] [#1805 Positional prefix before named arguments](https://github.com/Okkama-lang/okkama/issues/1805)

## Integration on develop

- [x] Merge the batch with f8d2e9dd2. Migrate HTTP and cipher, handle keyed actions and Template2.
  [Wave](https://github.com/Okkama-lang/okkama/actions/runs/52448829235) passed all 21 jobs at ffbd33890.
  [Gate](https://github.com/Okkama-lang/okkama/actions/runs/52448828262) passed all three parts.
  The first debug run counted 19 spins with no sleeps in db_pool. The unchanged check passed on retry.
  Twenty single-CPU runs in Docker on both versions counted 51–53 spins and no sleeps.
- [x] Verify all 415 std sources and the 348 modules with inline tests on develop.
  Check all 507 sources on the release branch. Its known locale/collation failure passed with ICU 76.1,
  as did the new LocaleSorting tests on develop. All 629 std micro programs matched the oracles at 17 and 31 iterations.
- [x] Update CHANGELOG, both Books, the Bible in Markdown, HTML and PDF in both languages, and the agents guides.
  The Book checker processed 318 blocks with no failures. All 176 guide examples passed.
- [x] Compare f8d2e9dd2 and 203c366db before the final guide and test edits.
  All 698 language and std programs produced identical bytecode. We timed 69 language programs
  and 14 HTTP and cipher programs in Docker with two layouts per build, A1 B1 B2 A2.
  Across eleven sets of four campaigns, 57 programs had a reliable comparison, all within the noise band.
  The remaining 26 were inconclusive. Reports and logs live in the sibling okkama-docs
  repository under benchmarks/reports/2026-12-29-013-language.

A push to develop starts Packages. Its own gate verifies the published commit before the nightly appears.
