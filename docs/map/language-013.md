# Language changes for 0.13

Base: main at 465d9f5b1 (owner, 2026-12-29). Integrate on release/013-language.
Test the prospective merge with develop separately before publishing a nightly.
Take one issue at a time from Language Proposals. Move it to milestone v0.13
and In Progress on project 1, then In Testing when tests start. Close it and
mark Done after Wave and release CI pass before taking the next issue.

For #1794 on develop, keep the removal of std/http/conversation.ok. Migrate
the internal HTTP modules, crypto/cipher and the additional agent guides.
Check both HTTP implementations in IDE tests. Bump the extension from the
develop version and regenerate the maps, coverage and both Bible editions.

- [ ] [#1794 Explicit delegation with by](https://github.com/Okkama-lang/okkama/issues/1794)
- [ ] [#1795 Automatic named field constructors](https://github.com/Okkama-lang/okkama/issues/1795)
- [ ] [#1797 Successor result ^Self](https://github.com/Okkama-lang/okkama/issues/1797)
- [ ] [#1798 Compound successor updates](https://github.com/Okkama-lang/okkama/issues/1798)
- [ ] [#1800 Grouped delegation](https://github.com/Okkama-lang/okkama/issues/1800)
- [ ] [#1803 Selected cap bindings](https://github.com/Okkama-lang/okkama/issues/1803)
- [ ] [#1805 Positional prefix before named arguments](https://github.com/Okkama-lang/okkama/issues/1805)
- [ ] Verify develop-specific sources, including HTTP, crypto, agent guides and keyed actions.
- [ ] Run the integration gate, performance comparison and nightly.
