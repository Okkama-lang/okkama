# DRAFT — Okkama Extension Exception (additional permission under GNU GPL v3 section 7)

> **Status: draft 1, 2026-12-05. NOT IN EFFECT.** This text needs legal review by the owner before anything is
> adopted. Nothing in this repository refers to it as a licence term: the root `LICENSE` and `README.md` do not link
> to it, the packages do not ship it, and until it is adopted the Okkama core is GPL-3.0-only with no exception.
>
> **Git history is not consent of the copyright holders.** An additional permission can be granted only by the
> holders of the copyright in the code it covers. Who they are, and whether every one of them agrees, is for the
> owner to establish; commit authorship and `Co-Authored-By` trailers do not settle it (see the provenance notes
> that came with #1238).
>
> Scope comes from the owner's decision of 2026-12-05 (#1238): the core stays GPL-3.0-only; the SDK crates are
> MIT OR Apache-2.0; this narrow permission lets independent plugins that use only the documented public C ABI be
> distributed, including together with the official runtime. It does not cover changes to the GPL code of the core,
> code taken from the core, non-public interfaces, or the rights of third parties.
>
> The operative text is between the two horizontal rules. The notes after it are for reviewers and are not part
> of the permission.

---

## Okkama Extension Exception, version 1 (draft)

Additional permission under GNU GPL version 3 section 7

### 0. Definitions

"**GPL**" means the GNU General Public License, version 3, as published by the Free Software Foundation.

"**Licensor**" means each copyright holder of the Runtime who has granted this permission for their contribution.

"**Runtime**" means the parts of Okkama that are licensed under the GPL by the Licensor and that a copy of this
permission accompanies: the compiler, the Sparrow runtime and its extension host, the standard library, and the
`okkama`, `sparrow` and `blade` programs built from them. The SDK crates `okkama-ext`, `okkama-ext-macros` and
`okkama-ext-abi`, which are licensed separately under MIT OR Apache-2.0, are not part of the Runtime.

"**Public Extension Interface**" means the C application binary interface declared in the header `okkama_ext.h`
as published with the release of the Runtime you received (in the `okkama-ext-abi` package and in the repository
at that release's tag), at the wire ABI version that header states (`OKKAMA_EXT_ABI`), together with the rules for
its use written in that release's `docs/extensions.md` (the sections "C ABI 1", "Async and threads", "Loading and
Blade packages" and "Limits and trust", or the sections that replace them for a later ABI version). It consists of
the types, constants and function prototypes the header declares, the descriptor symbol `okkama_extension` an
extension exports, and the host callbacks the Runtime passes to an extension through those types. A later wire ABI
version becomes part of the Public Extension Interface only when the Licensor publishes it in the same way.

"**Independent Extension**" means a work that:

1. interacts with the Runtime only through the Public Extension Interface: the Runtime loads it as a native
   library (for example with `okkama run --ext` or as the native part of a Blade package) and the two exchange
   calls and data only through the types, functions and symbols of that interface; and
2. contains no part of the Runtime, in source or object form, and is not based on the Runtime, apart from what the
   Public Extension Interface itself requires (such as including `okkama_ext.h`, which is part of `okkama-ext-abi`
   and licensed under MIT OR Apache-2.0) and apart from the SDK crates under their own licence.

### 1. Permission

As an additional permission under section 7 of the GPL, the Licensor grants you permission to:

1. convey an Independent Extension, in source or object form, under terms of your choice, notwithstanding that it
   is designed to be loaded into, and runs in the same process as, the Runtime; and
2. convey an Independent Extension together with copies of the Runtime, including the official release archives,
   packages and images of Okkama, in one distribution (an archive, package, container image or medium), without
   the GPL's requirements applying to the Independent Extension by reason of that combination,

provided that the Runtime itself, in every such distribution, is conveyed under the terms of the GPL with this
permission (with its source available as the GPL requires, its licence text, its notices and this permission).

### 2. What this permission does not cover

This permission does not grant, waive or change anything for:

1. **Modifications of the Runtime.** A modified version of the Runtime, or any change to its GPL code (including a
   change made to support an extension), remains subject to the GPL. If you modify the Runtime, you may extend this
   permission to your version, but you are not obliged to; if you do not, delete it from your version.
2. **Code taken from the Runtime.** A work that copies, translates or adapts code, documentation or other material
   of the Runtime (for example parts of the host, the compiler or the standard library) is not an Independent
   Extension, whatever interface it then uses.
3. **Non-public interfaces.** Interaction with the Runtime other than through the Public Extension Interface — Rust
   APIs of its crates (other than the SDK crates), symbols the Runtime exports that the header does not declare,
   internal data layouts, intermediate representations or bytecode formats, debugging or tracing hooks, or linking
   the Runtime or part of it into the extension — is not covered. Embedding the Runtime in another program is not
   covered.
4. **Okkama programs and the standard library.** This permission says nothing about programs written in Okkama, the
   Okkama declaration modules of an extension, or the output of the compiler; those are outside its scope.
5. **Third-party rights.** Material in or with Okkama that is licensed by others (vendored libraries, data such as
   CLDR and the tz database, dependencies), the rights of copyright holders who have not granted this permission,
   patents, trademarks (including the name Okkama), and any other rights of third parties are not affected.
6. **The rest of the GPL.** All other terms of the GPL continue to apply to the Runtime. This permission is not a
   warranty and grants no patent licence beyond the GPL's own.

As section 7 of the GPL allows, anyone who conveys a copy of the Runtime may remove this permission from that copy.
It applies only to copies of the Runtime that carry it; releases made before it was adopted remain under the GPL
alone unless their copyright holders state otherwise.

---

## Notes for reviewers (not part of the permission)

**Where it would live once adopted.**
- A plain-text file `LICENSE-EXCEPTION` at the repository root (the draft is here, under `docs/legal/`, so that
  neither readers nor licence detectors take it as in effect).
- `README.md`, section License: one sentence naming the exception and linking to the file.
- The root `LICENSE` is the verbatim GPL text, which the GPL itself says may be copied but not changed. Rather than
  editing it, the README and the file headers point to both files; if the owner wants the pointer inside `LICENSE`
  as well, a short preface above an unchanged GPL text is the usual form (the Linux kernel's `COPYING` does this).
- The release archives (`tools/package.sh` copies `README.md` and `LICENSE` into each archive and `LICENSE` to the
  Debian package's `/usr/share/doc/okkama/copyright`) and any container image would ship `LICENSE-EXCEPTION` next to
  `LICENSE`, since the permission's condition is that the Runtime is conveyed with it.
- Contribution terms: once adopted, new contributions to the core need to come under GPL-3.0-only with this
  permission (for example a line in a contributing guide or a DCO statement), or the permission will not cover them.

**Which components.** The definition of "Runtime" covers the whole GPL core, not only the extension host. An
extension is loaded into the `okkama` (or `sparrow`, or `blade run`) process, where the host, the interpreter/JIT,
the compiler (for `okkama run`) and the standard library's natives all run; covering only the host crate would
leave the combination with the rest of the process unaddressed. The permission stays narrow through its conditions
(only the Public Extension Interface, no code taken, no modifications), not through a narrow component list. An
alternative for review: name the components (sparrow-core's host, okkama-runtime-abi, okkama-cli, sparrow-cli,
blade, std) explicitly.

**What "documented public C ABI" means here.** `okkama_ext.h` is the contract (docs/extensions.md, "C ABI 1": "The
contract is okkama_ext.h"); its declarations for ABI 1 are pinned by `abi_1_is_the_released_abi_1` in
`okkama-ext-abi/tests/header.rs`. The usage rules (threads, lifetimes of call-scoped tokens, cancellation) are in
docs/extensions.md. The Rust SDK is a wrapper over that interface, so an extension built with `okkama-ext` uses only
the Public Extension Interface; the SDK's own licence (MIT OR Apache-2.0) is separate.

**SPDX.** SPDX 2.x has no syntax for a custom exception after `WITH`; SPDX 3.0 adds `AdditionRef-`:
- SPDX 3.0 / documentation, SBOMs: `GPL-3.0-only WITH AdditionRef-Okkama-Extension-Exception`.
- SPDX 2.x tools: `LicenseRef-Okkama-GPL-3.0-only-with-Extension-Exception` (one LicenseRef for the pair), since
  `GPL-3.0-only AND LicenseRef-…` would wrongly read as two licences that both apply.
- Cargo manifests of the core: crates.io accepts only SPDX-listed exceptions, but the core crates are not published;
  keeping `license = "GPL-3.0-only"` understates nothing a recipient relies on (the permission only adds rights) and
  keeps tooling working. Changing it is optional and for the owner.
- If the text is adopted unchanged for a while, it can be submitted to the SPDX exception list to get a real
  `WITH` identifier.

**Comparable texts** (for the reviewer's reference, not copied): GCC Runtime Library Exception 3.1, the GNU
Classpath exception, the Linux kernel's syscall note (`GPL-2.0 WITH Linux-syscall-note`), the Universal FOSS
Exception.

**Open questions for the owner.**
1. The copyright holders who would grant it, and the AI-assisted contributions recorded in Git (see provenance).
2. Whether the Okkama declaration module of an extension (`okkama ext declare` output, shipped in a Blade package)
   should be named in the permission; item 2.4 leaves it out.
3. Whether a later wire ABI joins automatically or only by publication (the draft says by publication).
4. Whether conveying the Runtime *modified* together with an Independent Extension should keep the permission
   for the extension (the draft lets the modifier decide, as other exceptions do).
