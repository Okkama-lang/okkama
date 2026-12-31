# The idiom records behind `okkama agents idioms`

One file per accepted idiom of [okkama-idioms](https://github.com/Okkama-lang/okkama-idioms), built into the `okkama`
binary (`okkama-rs/crates/okkama-cli/src/agents/idioms.rs`). Every view is read out of these files:

| Part of `OI-NNN.md` | Written by | Shown by |
|---|---|---|
| `In short`, `When`, `Ask`, `Limit` | this repository | `okkama agents idioms`; `Ask` alone in `--checklist` |
| from the worked example to `Related` | this repository | `okkama agents idioms OI-NNN` |
| below the marker line | the catalogue, byte for byte | the same page, under `Accepted text` |

The catalogue quotation retains its original wording. Its older term `cap` for a representation means a **view**
in this toolchain. An object declares a view with `shows`.

The guidance is derived advice and may not add rules: the accepted text wins, and the rules of the language are in
`../language.md`. Its examples are written for these records; `../check.py` compiles and runs them.

`manifest.json` holds the catalogue revision, the accepted IDs, their decisions and the SHA-256 of each accepted text,
and the reserved numbers. The CLI tests compare the records with it.

The catalogue is under the MIT License: its notice is in `LICENSE` here and, for the binaries, in
`tools/third-party/THIRD-PARTY-NOTICES`. The guidance is under this repository's GPL-3.0-only.

## Refreshing the snapshot

1. Update a local clone of the catalogue and read what changed since the revision in `manifest.json`:
   `git -C DIR log -p REVISION.. -- idioms/README.md 'idioms/OI-*.md' decisions corpus`.
2. For a newly accepted idiom, write the guidance part of `OI-NNN.md` and add its ID to `RECORDS` in `idioms.rs` and to
   the tests. For one that is no longer accepted, remove both.
3. `python3 docs/agents/idioms/snapshot.py --refresh DIR` replaces the accepted texts, the manifest and `LICENSE`, and
   names every idiom whose text changed. Read the guidance of each again: definition, question, limit, examples.
4. `python3 docs/agents/check.py`, then the tests: `cargo test -p okkama-cli --test agents`. The list has to stay within
   12 KiB. If `LICENSE` or the revision changed, update `tools/third-party/inventory.json` and run
   `tools/third-party/notices.py`.

`snapshot.py --check` compares the records with the manifest, `--check --catalogue DIR` with the catalogue as well.
