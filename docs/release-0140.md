# 0.14.0 release preparation

This branch starts at main (0.12.1), as requested by the owner for the
representation library. Feature branches target `release/0140`; this branch's
pull request targets `main`. No code is imported from `develop` by this work.

Pending scope:

- Merge the reviewed `representation` library feature, including its inline
  tests, examples and lifetime contract.
- Verify the companion `Okkama-lang/okkama-templates` integration against that
  exact standard-library revision.

The release pull request stays a draft while its feature pull requests are
pending. This preparation does not bump the toolchain version or announce a
release. Before shipping, follow `docs/LLM-GUIDE.md` section 10: settle the
release contents, update version/lockfiles and dated changelog, and pass the
release gate. Tagging, publishing and merging require the owner's release
decision; none is performed by this preparation.
