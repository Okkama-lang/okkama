# DRAFT — Okkama Standard Library Compilation Exception (additional permission under GNU GPL v3 section 7)

> **Status: draft 2, 2026-12-05, the text for legal review. NOT IN EFFECT.** This text needs legal review by the
> owner before anything is adopted. Nothing in this repository refers to it as a licence term: the root `LICENSE` and `README.md` do not link
> to it, the packages do not ship it, and until it is adopted the standard library is GPL-3.0-only with no
> exception.
>
> **Git history is not consent of the copyright holders.** An additional permission can be granted only by the
> holders of the copyright in the code it covers, here every file of `std/`. Who they are, and whether every one of
> them agrees, is for the owner to establish; commit authorship and `Co-Authored-By` trailers do not settle it.
> `SPB-STD-PROVENANCE.md` records what Git shows for `std/` and the third-party material in it. The owner's
> confirmation of rights of 2026-12-05 names the SDK and ok-mail, not std.
>
> **Why it exists.** A compiled program carries the standard library's code. Fable's review of the extension draft
> (2026-12-05, kept outside the repository, section 2) checked with `okkama build` and `sparrow --disassemble`
> on 0.7.4-nightly 54f9821: an `.spb` holds the bodies of the std actions the program reaches, the instances of std
> generics, std's object, role and enum declarations, and std's scalar constants substituted by value; `native` and
> `intrinsic` functions stay names that the runtime provides. So shipping a compiled program ships std in object
> form, and the extension permission (`LICENSE-EXCEPTION.draft.md`) does not touch it.
>
> **What it does not do.** It does not relicense std: std stays GPL-3.0-only (owner, 2026-12-05: a separate narrow
> exception for `.spb`, all of std stays under the GPL). It is modelled on the GCC Runtime
> Library Exception 3.1 (its "Eligible Compilation Process"), not copied from it.
>
> The operative text is between the two horizontal rules. The notes after it are for reviewers and are not part
> of the permission.

---

## Okkama Standard Library Compilation Exception, version 1 (draft)

Additional permission under GNU GPL version 3 section 7

### 0. Definitions

"**GPL**" means the GNU General Public License, version 3, as published by the Free Software Foundation.

"**Okkama Project**" means the maintainers of the repository https://github.com/Okkama-lang/okkama.

"**Licensor**" means each copyright holder of the Standard Library who has granted this permission for their
contribution.

"**Release**" means a version of Okkama that the Okkama Project releases under a version tag (`vX.Y.Z`).

"**Standard Library**" means the Okkama source files of the standard library (`std/` in a Release) that are
licensed under the GPL by the Licensor and that a copy of this permission accompanies.

"**Eligible Standard Library**" means the Standard Library of a Release, unmodified, or a modified version of it
that is itself conveyed under the GPL with this permission.

"**Compiler**" means the Okkama compiler of a Release (as run by `okkama build`, `okkama build -t`, `okkama run`,
`blade build` and `blade run`), unmodified, or a modified version of it that is itself conveyed under the GPL.

"**Eligible Compilation**" means translating Okkama source code into Target Code with the Compiler, where every
part of the Standard Library that the Target Code contains was put there by the Compiler from an Eligible Standard
Library, and no part of it was afterwards changed, added or taken out by any other means.

"**Target Code**" means the output of the Compiler for a program: a Sparrow bytecode file (`.spb`), in its main or
test profile, or the same program held in memory, together with whatever parts of the Standard Library the
Compiler placed in it (such as the bodies of actions, instances of generic declarations, declarations of objects,
roles and enums, and constant values and tables, including code the Compiler copies into the program's own
functions). Target Code does not include the Sparrow runtime, the native providers, or any machine code of them.

"**Independent Program**" means Okkama source code, together with the Target Code compiled from it, that uses the
Standard Library only through the language, by importing its modules and naming their public declarations, and that
does not copy, translate or adapt the source of the Standard Library.

### 1. Permission

As an additional permission under section 7 of the GPL, the Licensor grants you permission to convey Target Code
formed by Eligible Compilation of an Independent Program, under terms of your choice, even though that Target Code
contains parts of the Standard Library in object form, and without the GPL's requirements applying to those parts
or to the Independent Program by reason of that combination.

### 2. What this permission does not cover

This permission does not grant, waive or change anything for:

1. **The Standard Library itself.** Its source files, and any modified version of them, remain under the GPL. If you
   modify the Standard Library, you may extend this permission to your version, but you are not obliged to; if you
   do not, delete it from your version. Copying or adapting the source of the Standard Library into another work is
   not covered.
2. **The runtime.** The Sparrow runtime, its native providers, the compiler and the `okkama`, `sparrow` and `blade`
   programs remain under the GPL (and under any separate permission they carry for native extensions). Running or
   conveying Target Code together with the runtime does not change the runtime's terms.
3. **Linking the runtime.** Target Code combined with the runtime, or with any part of its machine code, into one
   executable or library — including self-contained builds of the kind planned under #1154 — is not covered.
4. **Other output.** Text that the tools of Okkama print or write (documentation pages, `okkama agents init`,
   `blade new`, dumps and listings) is not Target Code, and this permission says nothing about it.
5. **Third-party rights.** This permission is granted only for what the Licensor holds. Material in the Standard
   Library that others hold rights in keeps its own terms, also inside Target Code: for example data derived from
   the Unicode Character Database and the Unicode CLDR, tables from the IANA Language Subtag Registry, the HTML
   named character references and tables from RFCs. Where those terms ask for a notice or a licence text with
   copies, conveying Target Code that contains such material requires it. The rights of any copyright holder of the
   Standard Library who has not granted this permission, patents, trademarks (including the name Okkama) and any
   other right of a third party are not granted, waived or narrowed.
6. **The rest of the GPL.** This permission is not a warranty and grants no patent licence beyond the GPL's own.

### 3. Notices

The Okkama Project publishes with each Release a list of the third-party material it knows of in the Standard
Library, with the terms and notices that apply to it. That list is for information: it does not limit section 2.5,
and material missing from it keeps its own terms. This permission does not require a notice of its own in Target
Code.

That this permission is silent about a work does not mean the GPL applies to that work, and it does not narrow any
right you have without it. As section 7 of the GPL allows, anyone who conveys a copy of the Standard Library may
remove this permission from that copy. It applies only to copies that carry it; releases made before it was adopted
remain under the GPL alone unless their copyright holders state otherwise.

---

## Notes for reviewers (not part of the permission)

**What is in an `.spb` (facts, not conclusions).**
- Fable's check (0.7.4-nightly 54f9821, `io/stdout`, `cell`, `math/constants`): reachable std action bodies as
  bytecode (`function f4 "io.stdout::Stdout.write#2"`), generic instances (`cell::Cell<int>.replace`), std
  declarations (`role "io.stream::Writing"`, `enum "encoding.utf::ByteOrder"`), a scalar constant by value (`TAU`
  as `const r6, float …` in `main`); `native` and `intrinsic` as names only; no std source text or doc comments
  found (one weak search).
- Not checked by Fable; two probes with the same binary (details in `SPB-STD-PROVENANCE.md`, section 1):
  - **Constant maps** reach the `.spb` whole, as global data: the nine IANA tables of `locale/internal/iana`
    (probe 1) and `HTML_ENTITIES` (2231 entries) and `HTML_C1` of `html/events` (probe 2), not only the entries the
    program uses. Constant arrays (as opposed to maps) were not seen.
  - **Literal tables inside std actions** go in as constants of their bytecode: the CLDR plural rules of
    `locale/internal/plurals` (probe 2).
  - **Test profile.** `okkama build -t` gave the program's own test and the std functions it reaches; no std tests.
    One program only.
  - **Inlining of std bodies.** In probe 1 `main` calls std through `call`; no std body was copied into a user
    function. The adopted inliner (#541, slice 1) works in the JIT on machine code at run time, not in the `.spb`;
    a general inliner is deferred. Not checked across programs.
  So third-party data does reach Target Code (section 2.5).
  The text does not depend on these details: Target Code is defined by "whatever parts of the Standard Library the
  Compiler placed in it", inlined code and constant tables named.
- The runtime is not in an `.spb`; the program runs on an installed `okkama`/`sparrow`, which stays GPL. There is no
  self-contained build today (`okkama build` writes `.spb` only; #1154 is postponed), and item 2.3 keeps it out.

**What changed from draft 1.** Section 2.5 says the permission covers only what the Licensor holds and that a
notice third-party terms ask for is owed with Target Code that contains the material; new section 3 (Notices): the
Project publishes the list of known third-party material in std with each Release, for information only, and this
permission asks for no notice of its own. The owner's decision of 2026-12-05 is in the status block. No change to
the definitions, the permission or the other exclusions.

**How it fits with the extension draft.** A typical distribution "official runtime + `app.spb` + `extension.so`":
the runtime is GPL (with the extension permission), `extension.so` is covered by the extension permission, `app.spb`
by this one. Both permissions would apply to `std/` files (the extension draft lists the standard library in its
open "Runtime" list).

**Eligibility, as in GCC's exception.** The condition is on how std got into the output (the Compiler, from an
Eligible Standard Library, nothing changed afterwards), not on the program's licence. A post-processor that rewrites
std's bytecode in an `.spb` breaks eligibility; a modified std qualifies only while it is itself conveyed under the
GPL with this permission, so std's changes stay open source. A modified compiler qualifies only while it is conveyed
under the GPL; GCC allows any GPL-compatible compiler, the draft is narrower ("the Okkama compiler").

**Where it would live once adopted.** A plain-text file next to the extension permission (for example
`LICENSE-STD-EXCEPTION`), or one file with two sections; the README's License section as the one canonical notice
(the core has no per-file headers); every artifact that conveys std, through the list #1340 introduced
(`tools/package-licenses.txt`, checked by `tools/check-installed-license.sh`). The list of third-party material that
section 3 promises does not exist yet: `SPB-STD-PROVENANCE.md` section 3 is its draft for std, #1341 the binaries'.

**SPDX.** For `std/` files with both permissions, SPDX 3.0 allows one addition per `WITH`:
`(GPL-3.0-only WITH AdditionRef-Okkama-Extension-Exception) AND (GPL-3.0-only WITH AdditionRef-Okkama-Std-Compile-Exception)`
reads as two licences; one combined addition (`AdditionRef-Okkama-Exceptions`, one file, two sections) is simpler.
Machine fields without text (Cargo, rpm, image label) keep `GPL-3.0-only`. Syntax not checked against the spec text.

**Open questions for the owner.**
1. The copyright holders of `std/` who would grant it (all std files, generated ones included, and the history
   before 2026-10-24 in the laboratory repository); the owner's confirmation of 2026-12-05 does not name std.
2. Modified std and modified compiler: eligible while conveyed under the GPL (the draft), or only unmodified std and
   compiler of a Release (stricter, simpler)?
3. Should Target Code carry a notice (for example "contains the Okkama standard library, GPL-3.0-only with the
   compilation exception")? GCC's exception asks for none; the draft asks for none.
4. Who "the Okkama Project" is, and whether nightly builds count as Releases (the draft: only `vX.Y.Z`).
5. One combined exception file with two sections, or two files?
6. #1154 (self-contained executables), if it returns: a separate permission for linking the runtime, or never.
7. The playground (`okkama-wasm` embeds all of `std/**/*.ok` as source) is the project's own artifact and is not
   Target Code; it stays a GPL compliance question (source and licence on the page), outside this text.
8. Contribution terms: as for the extension draft, "and later versions published by the Okkama Project" or a CLA.
