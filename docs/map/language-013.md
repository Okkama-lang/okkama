# Language changes for 0.13

Base: main at 465d9f5b1 (owner, 2026-12-29). Integrate on release/013-language.
Test the prospective merge with develop separately before publishing a nightly.
The owner grouped all seven changes on 2026-12-29 after hosted macOS capacity
prevented the first release CI from starting its macOS job. Each feature has
its own branch, tests and project status. Run Wave on batch/013-language,
then fast-forward the release branch for one combined CI. Check the merged
develop tree before publishing. Keep issues open in v0.13 and In Testing
until verification passes.

#1794 passed [Wave](https://github.com/Okkama-lang/okkama/actions/runs/52369693512)
and the [develop preview](https://github.com/Okkama-lang/okkama/actions/runs/52377558604).
Use integration/013-language (0ee1b7ddb) for the remaining develop adaptations.

- [ ] [#1794 Explicit delegation with by](https://github.com/Okkama-lang/okkama/issues/1794)
- [ ] [#1795 Automatic named field constructors](https://github.com/Okkama-lang/okkama/issues/1795)
- [ ] [#1797 Successor result ^Self](https://github.com/Okkama-lang/okkama/issues/1797)
- [ ] [#1798 Compound successor updates](https://github.com/Okkama-lang/okkama/issues/1798)
- [ ] [#1800 Grouped delegation](https://github.com/Okkama-lang/okkama/issues/1800)
- [ ] [#1803 Selected cap bindings](https://github.com/Okkama-lang/okkama/issues/1803)
- [ ] [#1805 Positional prefix before named arguments](https://github.com/Okkama-lang/okkama/issues/1805)
- [ ] Verify develop-specific sources, including HTTP, crypto, agent guides and keyed actions.
- [ ] Run the integration gate, performance comparison and nightly.
