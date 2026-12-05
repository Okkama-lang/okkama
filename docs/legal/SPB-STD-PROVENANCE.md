# Review material: what of std reaches a compiled program, and whose it is (#1238)

> Facts for the owner's legal review of the two drafts in this directory. Not a licence and not a legal opinion.
> Git history is not consent of the copyright holders. Where a licence is not recorded in the repository, this file
> says so and does not guess; those items are collected at the end.

Scope: the parts of the standard library (`std/`) that the compiler copies into a program's `.spb` (the subject of
`STD-COMPILE-EXCEPTION.draft.md`), and what of the runtime shares a process with a native extension (the subject of
`LICENSE-EXCEPTION.draft.md`). The inventory of everything linked into the release binaries — Rust crates, vendored
code, the runtime's embedded data (Public Suffix List, tz, CLDR, IDNA, Unicode, ISO 4217, HTML entities) — is #1341
(branch `fix/1341-third-party-notices`) and is not repeated here; the licence texts installed with every package are
#1340 (`tools/package-licenses.txt`: the GPL and the Unicode License V3).

## 1. What a `.spb` holds from std

Checked with `okkama build` and `sparrow --disassemble`, Okkama 0.7.4-nightly 54f9821 (macOS arm64):

| Kind | In the `.spb` | Seen in |
|---|---|---|
| Bodies of reachable std actions | bytecode | Fable's probe (`io.stdout::Stdout.write#2`) |
| Instances of std generics | bytecode, per instance | Fable's probe (`cell::Cell<int>.replace`) |
| std declarations (objects, roles, enums) | with their names | Fable's probe |
| Scalar std constants | substituted by value into the user's code | Fable's probe (`TAU`) |
| `hidden const` maps of std | whole tables as global data, not only the entries used | probe 1: nine IANA maps of `locale/internal/iana`; probe 2: `HTML_ENTITIES` (2231 entries) and `HTML_C1` (27) of `html/events` |
| Literal tables inside std action bodies | as constants of that bytecode | probe 2: CLDR plural rules of `locale/internal/plurals` (locale keys such as `"ast"`) |
| `native` and `intrinsic` functions | names only; the runtime supplies them | Fable's probe |
| std tests | not in a program's test profile (`okkama build -t`) | probe 1 (one program) |
| std bodies inlined into user functions | none seen; the adopted inliner (#541) works in the JIT, not in the `.spb` | probe 1 (`main` only) |

Probe 1: a program using `locale/tag` with one test of its own. Probe 2: a program using `html/entities`
(`UnescapedHtml`) and `i18n/plural` (`PluralCategoryOf`). Not checked: constant arrays (as opposed to maps), other
programs, other optimisation paths.

Data that std reaches only through `native` calls (the CLDR date, number, zone and currency tables, ISO 4217, the
Public Suffix List, tz, IDNA, Unicode properties) stays in the runtime binary and is not in a `.spb`.

## 2. Authorship of std (from Git)

- 506 files under `std/`. Their history in this repository starts on 2026-10-24 with 903cd3279 ("Extracted from the
  laboratory repository (branch feature/rs)"), which added 530 files of std at once; the history before that is in
  a repository that is not this one.
- 477 commits touch `std/`. Author and committer of every one: Alexander Ponomarev. 455 carry
  `Co-Authored-By: Claude Opus 5.5`; 21 messages say "Implemented by Codex", 5 "Implemented by Claude".
- The owner's confirmation of 2026-12-05 covers the relicensed SDK code and ok-mail. It does not cover std, which
  this exception would not relicense but would grant a permission for (open item 1 below).

## 3. Third-party material in std that can reach a `.spb`

| std file | Material | Source as recorded | In a `.spb` | Licence as recorded in the repository |
|---|---|---|---|---|
| `locale/internal/iana.ok` | Preferred values, grandfathered tags, extlang prefixes | IANA Language Subtag Registry, File-Date 2026-09-17 (`tools/data/iana-language-2026-09-17`, SHA-pinned) | yes, nine global maps (probe 1) | CC0 1.0 for the applicable IANA/IETF rights in registry data (joint statement https://www.iana.org/help/licensing-terms; linked RFC text excluded; third-party rights not affected) |
| `locale/internal/plurals.ok` | Plural rules by locale | CLDR 46.1.0 / Unicode 16.0.0, by `tools/generate-cldr.py` | yes, literal maps and rule code (probe 2) | Unicode License V3 (`tools/data/cldr-46.1/LICENSE`) |
| `locale/case.ok` | Language-specific case rules | "Unicode's SpecialCasing.txt" (comment; version not recorded) | when reached (not probed) | Unicode License V3 applies to Unicode data files; the file's version and the licence are not recorded next to it |
| `html/events.ok` | `HTML_ENTITIES` (2231 named references), `HTML_C1` | generated from the runtime's `okkama-runtime-core/data/html_entities.dat` (`docs/html-13/table.py`); the upstream of that file is the WHATWG HTML standard's named character references, but its retrieval and licence are **not recorded** | yes, global data (probe 2) | **none recorded** |
| `http/internal/hpack_static.ok` | HPACK static table | RFC 7541 Appendix A, by `tools/generate-hpack-static.py` | when reached (not probed) | **none recorded** (IETF Trust Legal Provisions govern RFC text; whether this table counts as a code component is not decided here) |
| `http/cookie_date.ok` | Cookie-date algorithm and its token words | RFC 6265bis draft-22 | when reached (not probed) | **none recorded**; an implementation of the algorithm, not copied text (by its own comments) |
| `digest/legacy.ok` (MD5, SHA-1), and digest/checksum modules computed in Okkama (`digest/sha3.ok`, `digest/blake2.ok`, `checksum/crc.ok`); `digest/sha2.ok` delegates to the host provider | Algorithm constants | RFC 1321, RFC 3174, FIPS 202, RFC 7693, CRC polynomials | when reached | **none recorded** (constants of published algorithms; not judged here) |
| `net/tls.ok`, `mail/smtp_session.ok`, `archive/zip.ok` (`*_TEST_*`, `ZIP_*`) | Test certificates, keys and archives | made for the tests (by their names; not checked) | used by std tests only; std tests did not reach a program's test profile (probe 1) | — |

## 4. What shares a process with a native extension

The extension runs inside the `okkama`, `sparrow` or `blade run` process: the GPL runtime with its statically linked
crates and embedded data (inventory: #1341), the standard library's natives and whatever std code the program
reaches (section 3). The extension itself holds the SDK (MIT OR Apache-2.0 since #1238) and its author's own
dependencies; none of the core is linked into it (`sdk_dependencies_stay_outside_the_workspace`).

## 5. Items that are legally open (no guesses)

1. **Rights in std.** Who holds them, including the history before 2026-10-24 (the laboratory repository) and
   the AI-assisted commits; the owner's confirmation of 2026-12-05 does not name std.
2. **IANA Language Subtag Registry** (resolved as a fact, 2026-12-05). The joint IANA/IETF statement
   (https://www.iana.org/help/licensing-terms) dedicates the applicable IANA/IETF rights in registry data to CC0 1.0;
   linked RFC text is excluded and third-party rights are not affected. https://www.iana.org/protocols lists the
   registry and https://www.iana.org/assignments/language-subtags-tags-extensions links the same registry file the
   2026-09-17 snapshot pins. The whole tables still reach every `.spb` that uses `locale/tag`; CC0 asks no notice.
   Whether any third-party right survives in individual registry records is not assessed here.
3. **WHATWG named character references.** The source, its retrieval and its licence are not recorded for
   `html_entities.dat`; the full table reaches every `.spb` that uses `html/entities`.
4. **Unicode License V3 for derived data in a `.spb`.** Whether CLDR plural rules and SpecialCasing rules compiled
   into bytecode are "copies of the Data Files" that must carry the Unicode notice when a `.spb` is conveyed. #1340
   installs the notice with the packages; a third party's `.spb` is not a package.
5. **RFC 7541 Appendix A table** under the IETF Trust Legal Provisions.
6. **Algorithm constants** (digests, CRC) and the RFC 6265bis token words: whether anything is owed.
7. Whether the test fixtures in std (certificates, keys, ZIP samples) were all made for the project.
8. **ISO 4217 currency data.** This item is open and is separate from item 2 (IANA).

   The one fact found: ISO's page (https://www.iso.org/iso-4217-currency-codes.html) allows free use of the ISO 4217
   codes themselves. No permission has been found for either of the following:
   1. the full SIX List One XML (`tools/data/iso-4217-2026-09-17/list-one.xml`, the exact downloaded bytes, kept in
      the repository);
   2. the code-to-minor-unit table that `tools/generate-cldr-currencies.py` derives from that XML and that is
      embedded in the runtime binary. Section 1 says it is not in a `.spb`.

   SIX states no licence for the file. The snapshot is unchanged.
