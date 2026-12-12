# Intent audit for 0.8.0: the books state the intended rule (#1428)

The owner's rule of 2026-12-12: the Bible, the Book and every document describe how Okkama is meant to work. They
never document a bug, a "known gap", a defect's output or a workaround for one; a defect is a ticket and a fix, and the
document states the intended rule.

Scope: the Bible's chapters (`docs/OkkamaBible/chapters/{en,ru}`), the Book (`docs/OkkamaBook.md`,
`docs/OkkamaBook-RU.md`), `docs/tour.md` and `docs/extensions.md`. Searched in both languages for "known gap", "not
yet", "yet", "currently", "today", "rough edge", "wart", "gap", "workaround", "for now", "still", "planned", "future",
"Limits", "What does not work", "пока", "известн", "шероховат", "пробел", "обходн", "сегодня", "сейчас", "ещё не",
then read each hit in context. Toolchain: release build of this worktree (the 0.7.10 candidate code, reports 0.7.9),
`OKKAMA_STDLIB_DIR` = the worktree's `std/`.

Classes: **a** the code contradicts the intended rule (a defect; the text states the rule; also a closed defect whose
history the text still told); **b** a deliberate design choice or its cost (kept); **c** a feature that does not
exist (stated plainly as today's rule, or left to the road-ahead chapter).

Examples that show an intended output a fix has not produced yet are marked so the checkers skip them:
`docs/OkkamaBible/examples/NAME.pending` (holds the issue; `build.py --check` skips it) and the `PENDING` table of
`docs/tools/book_diagnostics.py`. Remove the marker when the fix lands.

| Document / section | Passage | Class | Action | Ticket |
|---|---|---|---|---|
| Bible 17.4 (EN, RU) | a role-typed argument passes a bound when some object does both roles; fails at run time, "a known gap" | a | intended rule: a role argument satisfies a bound only through what its role declares; refused at compile time; a compiled program never fails a bound at run time | #1456 |
| Book, generics bullets (EN ~3822, RU ~3976) | "a role argument satisfies a role bound when it narrows to it" | a | same intended rule | #1456 |
| Bible 7.6 (EN, RU) | only `m == Maybe.none` shown; `Maybe.none == m` fails to infer | a | both spellings, symmetric | #1457 |
| Bible 4.7 (EN, RU); Book variant equality (EN ~955, RU ~992) | an enum constructor directs the comparison | a | "on either side of `==`", `Maybe.none == m` named | #1457 |
| Book 28.2 (EN, RU) | `main() must return an int in 0..255, got 256` quoted without the prefix | a | intended `RuntimeError: main() …`; `book_diagnostics.py` PENDING | #1455 |
| Bible 10.15 (EN, RU) | the report `main() must return …` | a | intended `RuntimeError: main() …` | #1455 |
| Bible 17.5, example `17-compare-rejected` | the #1350 diagnostic places the comparison as a byte range `bible/compared:329..343` | a | `.expected` now gives `17-compare-rejected.ok:17:35`; `17-compare-rejected.pending` | #1458 |
| Bible 21.4, 22.6 (EN, RU) | `TcpConnecting` by host name and `Port` make their own `SystemClock`, "the exceptions the rule is meant to remove" | a | intended rule: no std object makes its own system clock; the clock is the caller's value (a default the caller can replace) | new (see report) |
| extensions.md, values taken from a source | "#1302: on 0.7.2 a `Within` or a task cancel … can still drop a published value" | a (closed) | defect history removed; the rule (a settled await is kept) stated with #1302 | #1302 (closed) |
| extensions.md, state bytes | "Hosts before 0.7.4 count it only until the next collection (#1324)" | a (closed) | removed | #1324 (closed) |
| Bible 9.12 (EN, RU) | three defects found writing the chapter, fixed in 0.4.1 | a (closed) | removed from Limits; 27.1 keeps the record | #256–#258 (closed) |
| Bible 13.x consumption (EN, RU) | "before 0.5.0 it pointed at the first line of `main`" | a (closed) | removed | #272 (closed) |
| Bible 15.11 (EN, RU) | "Until 0.4.1, a successor passed to `test.is` crashed the compiler" | a (closed) | crash history removed; the rule kept | #275 (closed) |
| Bible 14.4 (EN, RU) | role narrowing: "the underlying object nominally does the target role" is enforced at run time when some object does both roles (`RuntimeError: Cannot initialize variable "tag" of type Labelled with Account`) | a? | text unchanged; it states the condition, not the failure. Same soundness question as #1456: needs the owner's rule | finding (see report) |
| Bible 4.5 (EN, RU) | "one known rough edge": an empty literal has no evidence | b | "one limit by design" | — |
| Bible 8.5 (EN, RU) | "The language's answer today" | b | "today" removed | — |
| Bible 10.19 (EN, RU) | "No named handlers yet" (declined, #148) | b | "yet" removed | #148 |
| Bible 15.11 (EN, RU); 27.3, 27.5 | "What does not work yet": TAP and per-test deadlines, built so on purpose | b | retitled "Limits of the runner"; the item moved from 27.3 (lacks) to 27.5 (costs accepted) | #339, #938 |
| Bible 24.8, 24.9 (EN, RU) | "today its loop always succeeds", "cannot lose an update today" | b | "as written" | — |
| Bible Limits: 5.14, 6.12, 16.9, 17.11, 18.11, 19.11, 21.8 | design limits | b | kept | — |
| Bible 7.14 | no `else return`/`else next`, deliberate | b | kept | — |
| Bible "What this design costs" sections | design costs | b | kept | — |
| Bible 27.1 "What writing this book found" | three closed defects (#743, #754, #756) as the history of the book-as-test | b | kept: closed record in the history chapter, no current defect | — |
| extensions.md, Limits and trust | no callbacks into Okkama, nested Maybe, trust | b | kept | — |
| Bible 4.12 (EN, RU) | "No explicit narrowing of `any` yet" | c | "No narrowing of `any`"; open question, 27.4 | — |
| Bible 7.14 (EN, RU) | `Maybe` combinators "in the language today" | c | stated plainly; 27.4 | — |
| Bible 7.14 (EN, RU) | "Standard-library APIs are not yet uniform … being aligned" | c | each API chooses and documents its form; 27.3 | — |
| Bible 8 intro (EN, RU) | "what is still missing" | c | "what they leave out" | — |
| Bible 8.11 (EN, RU) | "One wart … roles do not compose yet" | c | `Set<T>` offers no `Iterating<T>`, stated; 27.3 | — |
| Bible 17.4 (EN, RU) | "No bounds on role parameters yet" | c | "yet" removed | — |
| Bible 19.7 (EN, RU) | "What blade does not do yet", "ordinary gaps of a young ecosystem" | c | "What blade does not do"; 27.3 | — |
| Bible 20.15 (EN, RU) | "Parts of std are still synchronous … still read and write" | c | "Some std I/O is synchronous" | — |
| Bible 21.5.3 (EN, RU) | "For now Blade does not carry helper binaries" | c | stated plainly | — |
| Bible 27 intro (EN, RU) | "what does not work yet" | c | "what it leaves out" | — |
| Bible 3 manifesto (EN, RU) | data objects: "today is to write them; … Chapter 27" | c | kept (points to 27.4) | — |
| Bible A.5 grammar | quotes "Generic bounds are currently supported only on object declarations." | c | kept: the compiler's text (wording is code's) | — |
| Book ch. 9 `any` (EN, RU) | "(Explicit narrowing syntax is a future feature.)" | c | "There is no narrowing syntax; Section 31.2 discusses one" | — |
| Book ch. 10 (EN, RU) | "Runtime-supported today:" | c | "Supported:" | — |
| Book test runner (EN ~3486, RU ~3642) | "TAP is not a report format yet" | c | not a CLI format; `testing/report` writes it | — |
| Book RU raw strings (~442) | "внутри значения она пока невозможна" | c | stated plainly, as EN | — |
| Book RU 24.1 (~3826) | "литералы … охранные условия … вариантные ключи map пока не поддерживаются" | c (stale) | synced with EN: literal patterns (#1241), guards (#1242), variant keys (#289) | — |
| Book ch. 31, App. B | "(future)", "Still planned" | c | kept: the road-ahead chapter and the status appendix | — |
| extensions.md C ABI 1 | "ABI 1 currently loads on Unix" | c | "loads on Unix hosts built with the host feature" | — |
| extensions.md state bytes | "the extras below have none yet" | c | "nor do the extras below" | — |
| extensions.md Limits | "no rational type mapping yet" | c | "the Rust SDK maps no rational type" | — |
| tour.md | whole page | — | no passage describes a defect or a missing feature | — |

Checks after the edits (this worktree's release build): `build.py --check --pdf` with `OKKAMA_BIBLE_VERSION=0.8.0`
(`17-compare-rejected` skipped, pending #1458); `docs/tools/book_diagnostics.py`: 53 diagnostics, 0 failures (one
skipped, pending #1455); `docs/tools/book_examples.py`: 0 failures. The CI copy in `examples/bible/` has no
`17-compare-rejected`, so the Wave is not affected.
