# DRAFT — Okkama Extension Exception (additional permission under GNU GPL v3 section 7)

> **Status: draft 3, 2026-12-05, the text for legal review. NOT IN EFFECT.** This text needs legal review by the
> owner before anything is adopted. Nothing in this repository refers to it as a licence term: the
> root `LICENSE` and `README.md` do not link to it, the packages do not ship it, and until it is adopted the Okkama
> core is GPL-3.0-only with no exception.
>
> **Git history is not consent of the copyright holders.** An additional permission can be granted only by the
> holders of the copyright in the code it covers. Who they are, and whether every one of them agrees, is for the
> owner to establish; commit authorship and `Co-Authored-By` trailers do not settle it (see the provenance notes
> that came with #1238 and `SPB-STD-PROVENANCE.md`). The owner confirmed on 2026-12-05 that the rights to the SDK
> code relicensed under MIT OR Apache-2.0, including the files moved out of the core, are his; that confirmation
> does not cover hidden third-party rights, the examples, or relicensing the runtime or the standard library.
>
> Scope comes from the owner's decision of 2026-12-05 (#1238): the core stays GPL-3.0-only; the SDK crates are
> MIT OR Apache-2.0; this narrow permission lets independent plugins that use only the documented public C ABI be
> distributed, including together with the official runtime. It does not cover changes to the GPL code of the core,
> code taken from the core, non-public interfaces, or the rights of third parties. Programs written in Okkama and
> the standard library's code inside compiled programs are a separate draft (`STD-COMPILE-EXCEPTION.draft.md`).
>
> The operative text is between the two horizontal rules. The notes after it are for reviewers and are not part
> of the permission.

---

## Okkama Extension Exception, version 1 (draft)

Additional permission under GNU GPL version 3 section 7

### 0. Definitions

"**GPL**" means the GNU General Public License, version 3, as published by the Free Software Foundation.

"**Okkama Project**" means the maintainers of the repository https://github.com/Okkama-lang/okkama.

"**Licensor**" means each copyright holder of the Runtime who has granted this permission for their contribution.

"**Runtime**" means the parts of Okkama that are licensed under the GPL by the Licensor and that a copy of this
permission accompanies, in source or object form, including the compiler, the Sparrow runtime and its extension
host, the native providers, the standard library, and the `okkama`, `sparrow` and `blade` programs built from them.
The SDK crates `okkama-ext`, `okkama-ext-macros` and `okkama-ext-abi`, which are licensed separately under
MIT OR Apache-2.0, are not part of the Runtime.

"**Release**" means a version of Okkama that the Okkama Project releases under a version tag (`vX.Y.Z`).

"**Public Extension Interface**" means the interface between the Runtime and a native library that the Okkama
Project publishes for extensions in a Release, in the C header `include/okkama_ext.h` of the `okkama-ext-abi`
package of that Release. It consists of what that header declares and describes:

1. the types, constants and function prototypes;
2. the symbols it says an extension exports (for ABI 1: `okkama_extension`);
3. the callbacks the Runtime and an extension pass to each other through those types, and the memory the Runtime
   lends through them (views and reserved buffers);
4. the text formats of the names, signatures and parameter lists a descriptor carries; and
5. the rules of use stated in the header and in the parts of that Release's `docs/extensions.md` that describe this
   interface.

An addition that the Okkama Project declares in that header is part of the Public Extension Interface from the
Release in which it is published there, and not before. An addition in another file, or a new symbol an extension
exports, is part of it only from a Release in which the Okkama Project states expressly that it is part of the
Public Extension Interface. Nothing that anyone else adds to the interface or changes in it is part of it.

"**Independent Extension**" means a work that:

1. interacts with the Runtime only through the Public Extension Interface: the Runtime loads it as a native
   library (for example with `okkama run --ext` or as the native part of a Blade package) and the two exchange
   calls and data only through the types, functions and symbols of that interface, including memory the Runtime
   lends through it; and it needs nothing from a Runtime that the Public Extension Interface does not provide; and
2. contains no part of the Runtime, in source or object form, and is not based on the Runtime, apart from what the
   Public Extension Interface itself requires (such as including `okkama_ext.h`, which is part of `okkama-ext-abi`
   and licensed under MIT OR Apache-2.0) and apart from the SDK crates under their own licence.

An Independent Extension may include its declaration module: the Okkama source file of `module`, `native` and
`native object` declarations that names its exports (what `okkama ext declare` prints, edited or written by hand).
Other Okkama code in the same file or package is not part of the declaration module.

A work stays an Independent Extension when the Runtime that loads it is modified or is embedded in another program,
as long as the work itself meets 1 and 2.

### 1. Permission

As an additional permission under section 7 of the GPL, the Licensor grants you permission to:

1. convey an Independent Extension, in source or object form, under terms of your choice, notwithstanding that it
   is designed to be loaded into, and runs in the same process as, the Runtime; and
2. convey an Independent Extension together with copies of the Runtime, including the official release archives,
   packages and images of Okkama, in one distribution (an archive, package, container image or medium), without
   the GPL's requirements applying to the Independent Extension by reason of that combination,

provided that the Runtime itself, in every such distribution, is conveyed under the terms of the GPL with this
permission (with its source available as the GPL requires, its licence text, its notices, the third-party notices
and licence texts that accompany it, and this permission).

### 2. What this permission does not cover

This permission does not grant, waive or change anything for:

1. **Modifications of the Runtime.** A modified version of the Runtime, or any change to its GPL code (including a
   change made to support an extension), remains subject to the GPL. If you modify the Runtime, you may extend this
   permission to your version, but you are not obliged to; if you do not, delete it from your version. Extending it
   does not change what the Public Extension Interface is: a work that needs an interface, symbol, callback or
   behaviour that you added to the Runtime is not an Independent Extension.
2. **Code taken from the Runtime.** A work that copies, translates or adapts code, documentation or other material
   of the Runtime (for example parts of the host, the compiler or the standard library) is not an Independent
   Extension, whatever interface it then uses. An extension's declaration module (section 0) is not such material.
3. **Non-public interfaces.** Interaction with the Runtime other than through the Public Extension Interface — Rust
   APIs of its crates (other than the SDK crates), symbols the Runtime exports that the Public Extension Interface
   does not name, internal data layouts other than memory lent through that interface, intermediate representations
   or bytecode formats, debugging or tracing hooks, or linking the Runtime or part of it into the extension — is not
   covered. A program that embeds the Runtime — links it, its crates or part of them, or registers extensions
   through its Rust API — is not an Independent Extension, and this permission gives it nothing.
4. **Okkama programs.** Apart from an extension's declaration module (section 0), this permission says nothing about
   programs written in Okkama or the output of the compiler. That it is silent about a work does not mean the GPL
   applies to that work, and it does not narrow any right you have without it.
5. **Third-party rights.** This permission is granted only for what the Licensor holds. Material in or with the
   Runtime that others hold rights in — the libraries it links and the data it embeds, such as Unicode and CLDR data,
   the tz database and the Public Suffix List — keeps its own terms, and conveying the Runtime, with or without an
   Independent Extension, requires the notices and licence texts those terms ask for. The rights of any copyright
   holder of the Runtime who has not granted this permission, patents, trademarks (including the name Okkama) and
   any other right of a third party are not granted, waived or narrowed.
6. **The rest of the GPL.** All other terms of the GPL continue to apply to the Runtime. This permission is not a
   warranty and grants no patent licence beyond the GPL's own.

### 3. Notices

The Okkama Project publishes with each Release the licence texts and third-party notices that accompany the
Runtime. That list is for information: it does not limit section 2.5, and material missing from it keeps its own
terms.

As section 7 of the GPL allows, anyone who conveys a copy of the Runtime may remove this permission from that copy.
It applies only to copies of the Runtime that carry it; releases made before it was adopted remain under the GPL
alone unless their copyright holders state otherwise.

---

## Notes for reviewers (not part of the permission)

**What changed from draft 1** (Fable's architecture review of 2026-12-05, kept outside the repository; edits P1–P8):
- P1, with a narrower publisher rule: the interface is what the named Okkama Project publishes in a versioned
  Release, in `okkama_ext.h` of `okkama-ext-abi`; additions in that header join by publication there, another file or
  a new exported symbol only by an express statement; nothing anyone else adds is part of it (closes the fork hole:
  someone who extends the permission to a modified Runtime does not become a publisher of the interface). No
  section names of `docs/extensions.md` in the text.
- The descriptor's string formats (`symbol` as `module@major::name/arity`, the `signature` grammar, `params`, state
  names) are now written in `okkama_ext.h` itself, as comments: the "Okkama declarations" part of the wire is
  documented where the definition points. ABI 1's reference hash ignores comments and is unchanged.
- P2: lent memory and "needs nothing beyond the interface" in the definition; the declaration module is covered
  (checked: `Extension::declarations` writes only `module`, `native`, `native object`, `async`, `is` and type
  spellings around names and types taken from the extension's own descriptor); modified or embedding Runtime does
  not take coverage away from an extension that meets 1 and 2.
- P3 is not in the text: whether the guide's skeleton, `examples/extensions` and `sample.c` can be marked
  MIT OR Apache-2.0 is a question of rights for the owner (below).
- P4: extending the permission does not extend the interface. P5: embedding reworded. P6: the silence clause.
  P7: the Runtime is an open list, with the native providers.

**What changed from draft 2.** Section 2.5 says the permission covers only what the Licensor holds and that the
notices and licence texts of third-party material are owed; the condition of section 1 names them; new section 3
(Notices) says the Project publishes the lists with each Release, for information only. The owner's confirmation of
2026-12-05 is in the status block. No change to the interface, the conditions or the exclusions.

**Where it would live once adopted.**
- A plain-text file `LICENSE-EXCEPTION` at the repository root (the draft is here, under `docs/legal/`, so that
  neither readers nor licence detectors take it as in effect; how GitHub's detector treats a second `LICENSE*` file
  is unchecked and should be tried on a scratch repository before merging).
- One canonical notice: `README.md`, section License, saying who licenses the core under which licence and with
  which permission. The core has no per-file licence headers (only the SDK carries SPDX lines), so the README and
  the file itself are the only places the permission is announced.
- The root `LICENSE` is the verbatim GPL text, which the GPL itself says may be copied but not changed. If the owner
  wants a pointer inside `LICENSE` as well, a short preface above an unchanged GPL text is the usual form (the Linux
  kernel's `COPYING` does this).
- Every artifact that conveys the Runtime must carry the permission, since that is its condition. Since #1340 the
  packages install the licence texts listed in `tools/package-licenses.txt` (the GPL and the Unicode License V3):
  `share/doc/okkama/` in the `tar.gz` and after `install.sh --prefix`, `/usr/local/share/doc/okkama/` from the
  `.pkg`, the `.deb`'s `/usr/share/doc/okkama/copyright` (the texts concatenated), `%license` in the `.rpm`;
  `tools/check-installed-license.sh` checks each format byte for byte. Adopting the permission means one more line
  in that list. The #1237 image copies from the published archive, so old versions stay without it. The third-party
  notices of the binaries are #1341's.
- The definition points at `okkama_ext.h` and `docs/extensions.md` of a Release, which the archives do not ship
  today; `okkama-ext-abi` is unpublished. Shipping the header (MIT OR Apache-2.0) and the guide is the owner's call.
- Contribution terms: there is no root `CONTRIBUTING.md`. Once adopted, new contributions to the core need to come
  under GPL-3.0-only with this permission, written out; a DCO alone points to "the license indicated in the file",
  which core files do not indicate. To keep the possibility of a later version of this permission (or of the std
  draft), the terms need "and later versions published by the Okkama Project" or a CLA, before the first outside
  contribution.

**Which components.** "Runtime" covers the whole GPL core as an open list: an extension is loaded into the `okkama`
(or `sparrow`, or `blade run`) process, where the host, the interpreter/JIT, the native providers, the compiler (for
`okkama run`) and the standard library all run. The permission stays narrow through its conditions (only the Public
Extension Interface, nothing taken, nothing beyond what the Project published), not through a component list.

**SPDX.** SPDX 2.x has no syntax for a custom exception after `WITH`; SPDX 3.0 adds `AdditionRef-` (syntax not yet
checked against the spec text):
- SPDX 3.0 / documentation, SBOMs: `GPL-3.0-only WITH AdditionRef-Okkama-Extension-Exception`.
- SPDX 2.x SBOMs that carry the text: `LicenseRef-Okkama-GPL-3.0-only-with-Extension-Exception` (one LicenseRef for
  the pair), since `GPL-3.0-only AND LicenseRef-…` would read as two licences that both apply.
- Machine fields without text (Cargo manifests of the core, rpm `License:`, the image label): keep `GPL-3.0-only`;
  the permission only adds rights, so it understates nothing, and scanners keep recognising the GPL.
- If the text stays unchanged for a while, it can be submitted to the SPDX exception list.

**Comparable texts** (for the reviewer's reference, not copied): GCC Runtime Library Exception 3.1, the GNU
Classpath exception, the Linux kernel's syscall note (`GPL-2.0 WITH Linux-syscall-note`), the Universal FOSS
Exception.

**Open questions for the owner.**
1. The copyright holders who would grant it, and the AI-assisted contributions recorded in Git (see provenance).
2. Who "the Okkama Project" is: the maintainers of the repository, or the owner by name and successors he names.
   Do nightly builds (`okkama-nightly-*` tags) count as publication? The draft says no: only `vX.Y.Z` Releases.
3. Later entries (#1321): a new entry declared in `okkama_ext.h` of a Release joins by that publication (the draft);
   a separate header or a new exported symbol (such as `okkama_extension_attach`) only by an express statement.
   A new wire ABI number is the same rule. Confirm, or require a new version of this text instead.
4. A modified Runtime with an Independent Extension: after the fork rule, the extension stays covered when it uses
   only the published interface (the draft). Confirm.
5. Materials for extension authors — the walkthrough's files in `docs/extensions.md`, `examples/extensions/**`,
   `okkama-cli/tests/extensions/c/sample.c`, the `blade new` skeleton: may they be marked MIT OR Apache-2.0 (a
   question of rights in that material)? The owner's confirmation of 2026-12-05 does not cover them. Until then an
   author who copies them takes GPL material, and section 2.2 applies.
6. Text the tools write into other projects (`okkama ext declare` is covered as the declaration module; `blade new`,
   `okkama agents init` are not): does it need its own sentence?
7. Shipping `okkama_ext.h` and `docs/extensions.md` in the archives, so that every recipient of a Release has the
   interface the definition names.
8. Contribution terms: "and later versions" or a CLA, before the first outside contribution.
