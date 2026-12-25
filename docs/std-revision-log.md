# Log of the std revision

What the revision changed, module by module, so that nothing is redone or undone by mistake. **Read the entry of a module,
and of the modules it uses, before touching it.** The rules of the work are in
[std-revision-protocol.md](std-revision-protocol.md).

An entry has: the ticket and the state; what was wrong; **the API, old and new, every changed name**; what else behaves
differently; the measurements before and after; the decisions not to reopen, with the reason; what was left for later.
It is started with the work on the module and finished before the merge.

## `archive`: #1675, with #1674. Done 2026-12-25

**What was wrong.** TAR and ZIP had two unrelated APIs; a file took three wrappers; an entry read from TAR gave its bytes
only to a visitor of six actions; 13 error enums. The check for a repeated path made TAR quadratic. An archive made by `tar`
on macOS was refused ("invalid UTF-8": binary attributes), and so was any made with `tar -C dir -c .` (names with `./`).

**API.**

| Was | Is |
|---|---|
| `archive/entry`, `/limits`, `/metadata`, `/path`, `/stream` | one module `archive`; `archive/tar` and `archive/zip` stay |
| `ArchiveFile(path: ArchivePath("a"), metadata: m, text: "x")` | `ArchiveFile("a", "x")`, metadata optional; `bytes:` for bytes (was `data:`) |
| `ArchiveDirectory(path:, metadata:)`, `ArchiveFifo(path:, metadata:)` | `ArchiveDirectory("docs")`, `ArchiveFifo("pipe")` |
| `ArchiveSymbolicLink`, `ArchiveHardLink` | `ArchiveLink("latest", "v2")`; `kind: ArchiveKind.hard_link` |
| `ArchiveEntryKind` | `ArchiveKind` |
| `ArchiveEntryVisitor`, `entry.accept(visitor)` | `entry.kind()`, `size()`, `bytes()`, `text()`, `target()`, `device()` on every entry |
| `entry.path() is ArchivePath` | `entry.path() is string`; `ArchivePath(text)` checks and takes a path apart |
| `ArchiveMetadata(modified:, comment:)`, both required | everything has a default |
| `metadata.modification() is LocalDateTime`, `ArchiveModificationFromEpoch` | `metadata.modified() is Instant` |
| `MissingArchiveMode`, `MissingArchiveOwnership` thrown | `mode()` and `owner()` are `Maybe` |
| `ArchiveOwnership(user:, group:, user_identity:, group_identity:)` | `ArchiveOwner(user:, group:, user_id:, group_id:)`, all with defaults |
| `ArchiveLimits(entries, entry_size, total_size, path_length)`, all required | all with defaults, and `extensions`, `extensions_size` (were arguments of `ParsedTar`) |
| `ArchiveBudget.entered / expanded / completed`, `entries_remaining` and the like | `admitted(path, size)`, `extended(size)`; `entries()`, `size()` say what was admitted |
| `limits.path(name) is ArchivePath` | `limits.path(name) is string`, `""` for the directory the archive was made from |
| `ParsedTar(origin:, limits:).entries()` | `ParsedTar(bytes)`; `entries()`, `get(path)`, `has(path)` |
| `ZipArchive(bytes).entries()` read an archive | `ParsedZip(bytes)` reads, with the same actions; `ZipArchive(entry, …).bytes()` makes one, as `TarArchive` does |
| `await zip_entry.bytes(limit:)` | `entry.bytes()`; the bound is `ArchiveLimits(entry_size:)` |
| `ZipEntry.method()`, `compressed_size()` | `ParsedZip.method(path)`, `compressed_size(path)` |
| `ZipCompression(ZipMethod.deflated, 9)`, `ZipArchiveEntry` | `ZipCompression.smallest`, `stored`, `deflated(9)` |
| `ZipMethod.bzip2`, `lzma`, `zstandard` (nothing could use them) | `ZipMethod.other(code)` |
| `zip.add(name:, bytes:)`; `tar.write(entry)`, `tar.finish()` | `add(entry)` and `close()` in both; role `ArchiveWriting` |
| `TarReading.entry()`, `finished()`, `EndOfArchive`, role `ReadingArchive` | `for TarReading(input) -> entry { … }` |
| 13 enums (`InvalidTar`, `InvalidZip`, `UnsafeArchivePath`, …) | `ArchiveError`; a wrong constructor argument is `InvalidArgument` |
| | new in `fs/stat`: `PermissionMode.bits()` |

**Behaves differently.** Names lose a leading `./` and a directory its `/`; binary attributes of macOS are skipped. ZIP
entries carry a mode, a time, a comment and symbolic links. An unsafe target of a link is refused when `target()` is asked,
not with the whole archive. An encrypted ZIP entry is listed and refused when its content is asked for.

**Speed**, release build, ms. Entries of 15 bytes; TAR before was quadratic.

| | Before | After | Python |
|---|---|---|---|
| TAR write, 4000 entries | 415 | 24 | 59 |
| TAR read, 4000 entries | 318 | 15 | 46 |
| ZIP write, 4000 entries | 65 | 29 | 42 |
| ZIP list, 4000 entries | 10 | 9 | 8 |
| ZIP write, one file of 9 MB | 133 | 8 | 19.5 |
| ZIP read, one file of 9 MB | 94 | 11 | 1.8 |
| CRC-32, 9 MB | 67 | 0.35 | 0.25 |
| deflate, 9 MB | 56 | 8 | 19 |
| inflate, 9 MB | 39 | 7 | 1.9 |

The last three come from the runtime (#1674): bytes went into and out of the shared natives as one value per byte. They are
one copy of memory now (`Array::packed` in `okkama-runtime-core/src/heap.rs`, `native_origin.rs`), and **every** native of
`okkama-runtime-core` with an `@byte` gains by it: compression, checksums, digests, HPACK, split JSON.

**Decided.**
- An entry is a role with every question on it, not one object per kind that has to be cast.
- The default time is 1980-01-01, so that the same entries always make the same bytes.
- `close()` ends an archive in both formats; after a failed write it does not, so half an archive never looks whole.
- All protections stay: unsafe paths, repeated paths, limits, overlaps, bombs, checksums.

**Tests.** Inline in the three modules: archives made by Python (PAX, GNU, ZIP, ZIP64), round trips, every refusal, archives
cut at every byte, limits one by one, a failing sink. By hand: `tar`, `bsdtar`, `zip`, `unzip -t`, `zipinfo` and Python's
`tarfile` and `zipfile`, both ways. Benchmarks: `bench/micro/std/archive-*`, `tar-round-trip`, `zip-round-trip`.

**Left for later.** For `checksum`: CRC-16 (31 ms against 19 in Python for 9 MB) and Adler-32 (3.6 against 0.5). For
`compression`: inflate is still slower than Python's.
