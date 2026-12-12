# Okkama Bible: audit for 0.8.0 (#1428)

The acceptance record of the Bible (EN and RU) against the 0.8.0 candidate. 0.8.0 ships the code of 0.7.10; the
candidate is release/0710 HEAD **65af5319d**. Toolchain: `okkama`, `sparrow`, `blade` built from that commit
(`cargo build --release`, it reports itself as 0.7.9 because the version is not bumped yet), run with the std of the
same commit. Audit date 2026-12-12.

## How it was checked

- Every chapter and appendix, every `##`/`###` section, read in EN against the code (compiler sources, std sources,
  `okkama man`, `--help` of `okkama` and `blade`, conformance cases in `conformance/`), then RU compared with EN
  (all code blocks, numbers, issue numbers, warnings and cross-references by script; prose sampled and read where
  changed). Rows say where a section was sampled rather than checked in full.
- `build.py --check`: all 258 chapter examples run on the candidate and match their `.expected` (stdout and exit
  status; `-rejected` examples match the compiler's diagnostic; `-tests` run with `-t`). Final run: exit 0.
- The 76 inline ```okkama blocks per language (not checked by build.py) were classified: each is a fragment or
  identical to a checked example; fragments were wrapped into scratch programs and checked or run, except those
  written with `…` bodies, which only illustrate.
- Quoted diagnostics were reproduced with probe programs or found in the compiler sources.
- Every issue a chapter cites as open or future was checked with `gh issue view`.
- Probe programs lived in a scratch directory and are not kept; "probe" in the evidence column means a small
  program run with the candidate binary. Repros of the findings are inline below.

## Rules applied

- The truth is the code at 65af5319d (conformance, then sources), not the spec.
- The Bible covers the language only: passages about engines, runtime mechanisms and costs were moved to
  `internals/` (marked "described 0.7.10"), not deleted.
- No performance numbers or timing claims (owner, 2026-12-12). Qualitative cost remarks with no figures
  ("rationals are slower than floats") were kept.
- The release the book describes is named 0.8.0 (owner, 2026-12-12): Chapter 27, Appendix C, the std index and the
  PDF/HTML title (`OKKAMA_BIBLE_VERSION=0.8.0`, new in `build.py`).

## Findings (behaviour against the intended rule; code not changed)

| # | What | Repro | Where the book marks it |
|---|---|---|---|
| F1 | A role-typed argument passes a generic bound when *some* object does both roles; the object behind the value is not checked, so the body fails at run time: `RuntimeError: Value must be Named, got Counted`. | `role Named { name() is string; } role Counted { name() is string; count() is int; } object C does Counted, Named { C(); name() is string { "c"; } count() is int { 3; } } object D does Counted { D(); name() is string { "d"; } count() is int { 4; } } object Tagged<T: Named> { has v is T; Tagged(:v); named() is Named { v; } } main() is int { let c is Counted = D(); let t = Tagged(v: c); Stdout().writeln(t.named().name()); 0; }` | 17.4, "a known gap" |
| F2 | The #1350 diagnostic gives the comparison's place as a byte range (`at bible/compared:329..343`), not `file:line:col`. | `examples/17-compare-rejected.ok` | shown as printed |
| F3 | CHANGELOG 0.7.9 says `m == Maybe.none` is directed "either side"; a bare `Maybe.none == m` fails: `Cannot infer type arguments for Maybe.none; provide an expected type or explicit type arguments` (`Maybe<int>.none == m` works). | `let m is Maybe<int> = Maybe.some(1); let x = Maybe.none == m;` | 7.6 states the right-hand form only |
| F4 | Diagnostics quality (minor): `m else next` says `Undefined variable next`; `else return 1` is a parse error. Both correctly refused, neither says why. | `let m is Maybe<int> = Maybe.none; let a = m else next;` | not marked |
| F5 | Diagnostics quality (minor): without `import "compare"`, the "its builtin actions" list for `char` omits `order`. | `let c = 'a'.less('b');` | not marked |
| N1 | Note: `InvalidReply` is declared in `web/internal/reply.ok`, so a program cannot import it by name; it can only catch it as `Error`. | — | 24.3 names it as the failure; not marked |

## Ledger

| Document/section | Checked | Candidate | Evidence | Outcome |
|---|---|---|---|---|
| 01-razor §1.1 A Franciscan from Surrey | history only (skimmed) | 65af5319d | no claims about Okkama | ok |
| 01-razor §1.2 What the razor says | claims list of removed constructs (null, inheritance, setters, truthiness, implicit conversions, catch-all) | 65af5319d | t/r_*.ok, c1-c3.ok, n15.ok rejections | ok |
| 01-razor §1.3 Why simple explanations predict better (+3 subsections) | function type spelling `(int) is int` | 65af5319d | t/e1.ok: `let f is (int) is int = …` runs | ok |
| 01-razor §1.4 Rediscovered for software | history (skimmed); "private fields and nominal roles" | 65af5319d | 03-field-rejected checked | ok |
| 01-razor §1.5 Worse is better | big integers, deterministic release | 65af5319d | t/n1.ok (2^63 exact) | ok |
| 01-razor §1.6 Entity by entity | table rows; reserved words null nil none isa super abstract protected with finally | 65af5319d | syntax/token.rs:189-215 is_reserved; t/r_*.ok each a syntax error; `fake` is optional per role | fixed (row "fake blocks shipped with roles", was "every role") |
| 01-razor §1.7 A first taste | example 01-bottle | 65af5319d | build.py --check 01-: checked | ok |
| 01-razor §1.8 What the razor costs | #190 `a.divided(b)` (std/numbers/bigint.ok:124); gap issues #145–#155, #210–#216 claimed open | 65af5319d | gh: all 18 CLOSED (14 completed, #146/#148/#155/#213 not planned) | fixed (gaps mostly closed or declined; ch.27 lists them) |
| 01-razor §1.9 Three decisions | #146 declined, #491 accepted, #153 accepted; refs 2.12, 13.13, 19.6 | 65af5319d | gh states; headings exist | ok |
| 01-razor §1.10 How to read | build.py --check; `okkama agents`, `okkama agents init` | 65af5319d | `okkama agents --help` lists both | ok |
| 02-objects-history §2.1–2.6 | history (skimmed); "no syntax to read another object's field" | 65af5319d | 03-field-rejected | ok |
| 02-objects-history §2.7 Elegant Objects table | null/nil reserved, no extends/super/abstract/protected, fake, confirm | 65af5319d | t/r_*.ok | ok |
| 02-objects-history §2.8 Composition | example 02-decorators; shorthand ctor requires named args; int/int is rat | 65af5319d | checked; t/p1.ok "Constructor of \"D\" takes named arguments only" | ok |
| 02-objects-history §2.9 Roads not taken | refs 13.5, 20.6, 14.7, 16.5, 14.2, 1.9 | 65af5319d | headings exist | ok |
| 02-objects-history §2.10 The harbour | example 02-harbour; "nine harbours", history[2] | 65af5319d | checked; expected "waiting after hour 2: 3" | ok |
| 02-objects-history §2.11 Values come back | Cell, Atomic exist; refs 12.9, 3.1, 27.4 | 65af5319d | ch.13.11/20.8, std async/atomic | ok |
| 02-objects-history §2.12 What was lost | #146 declined | 65af5319d | gh NOT_PLANNED | ok |
| 03-manifesto §3.1 Rule one | example 03-field-rejected diagnostic | 65af5319d | checked | ok |
| 03-manifesto §3.2 Rule two | 03-invariant; confirm without else = panic | 65af5319d | checked | ok |
| 03-manifesto §3.3 Rule three | 03-discard-rejected "Successor action result must be used" | 65af5319d | checked; qualitative cost kept, no figures | ok |
| 03-manifesto §3.4 Rule four | 03-null-rejected, 03-absence; bare none | 65af5319d | checked; t/r_none.ok bare `none` also fails to parse | fixed ("null, nil and a bare none do not even parse") |
| 03-manifesto §3.5 Rule five | if/confirm/!/&& need bool | 65af5319d | 03-truth-rejected; t/c1-c3.ok | ok |
| 03-manifesto §3.6 Rule six | 03-mixed-rejected "Cannot compare int and float"; 7/2 exact | 65af5319d | checked; t/n1.ok | ok |
| 03-manifesto §3.7 Rule seven | #146 | 65af5319d | gh NOT_PLANNED | ok |
| 03-manifesto §3.8 Rule eight | #148 "proposes a construct" | 65af5319d | gh #148 CLOSED NOT_PLANNED; ch.10, ch.27 say declined | fixed |
| 03-manifesto §3.9 Rule nine | destroy, defer | 65af5319d | ch.11 (sampled) | ok |
| 03-manifesto §3.10 Rule ten | budgets "steps, memory, output and time" | 65af5319d | sparrow-core/src/budget.rs:1 (steps, memory, output, external interruption); ch.21 line 663 | fixed (steps, memory, output; host can interrupt) |
| 03-manifesto §3.11 Rule eleven | #147 completed | 65af5319d | gh COMPLETED | ok |
| 03-manifesto §3.12 Eleven rules in one program | example 03-together and its bullet claims | 65af5319d | checked (200/3, 115/3) | ok |
| 03-manifesto §3.13 Weaknesses table | refs 12.10, 13.11, 20.8, 13.6, 5.2, 5.12, 11.10, 21.6, 21.7; float never NaN/inf; big product refused by memory budget | 65af5319d | headings exist; t/n12.ok "Float value must contain a finite number"; budget.rs:13 BigInt product checked | ok |
| 03-manifesto §3.14 One design | prose | 65af5319d | — | ok |
| 04-types §4.1 What a type is for | prose | 65af5319d | — | ok |
| 04-types §4.2 Inventory | all type spellings; no void value | 65af5319d | t/e1.ok (function type), t/n1.ok | ok |
| 04-types §4.3 Where types are written | example 04-types | 65af5319d | checked | ok |
| 04-types §4.4 Nominal | roles nominal | 65af5319d | 04-incomplete-rejected | ok |
| 04-types §4.5 Inference | mixed literal needs @any; generic args; "empty literal needs a declared type" | 65af5319d | t/e10.ok diagnostic; t/g1/g2.ok; t/e15/e17/e19.ok: untyped [] and [:] compile and take the first boundary (conformance L05 literal.empty-collections, typed-identity.first-boundary-tags-empty) | fixed (empty literal takes first boundary/neighbour; declared type only where nothing gives one) |
| 04-types §4.6 any | 04-any-rejected; any comparison | 65af5319d | checked; t/e5.ok "Cannot compare any and any: any is opaque" | ok |
| 04-types §4.7 Equality and order | 0.7.9 rules #1348–#1352: role values, nested roles with path, any/caps at depth, generic comparable params, enum-constructor-directed ==; order on bool/char/array; string less | 65af5319d | 04-equality, 04-compare-rejected checked; t/e2,e3,e4,e5,e12,e14 diagnostics; t/e1.ok directed ==; t/e6-e9,e13,e16; conformance L02 equality.static-constructors | fixed (added any/caps at depth with path, comparing operations, generic parameter rule, directed == bullet) |
| 04-types §4.8 Conversions | every row of the table; byte(250)+byte(10)=260; "Operator + cannot be applied to int and float" | 65af5319d | t/n1.ok, n11, n15, n17, n18 | ok |
| 04-types §4.9 Compiler checks | value match exhaustive; statement match over plain enum allowed | 65af5319d | t/x1.ok runs, t/x2.ok rejected; 04-mix/role-call/incomplete-rejected checked | ok |
| 04-types §4.10 Units | 04-units, 04-units-rejected | 65af5319d | checked | ok |
| 04-types §4.11 Among other languages | comparison table (other languages, skimmed) | 65af5319d | — | ok |
| 04-types §4.12 Limits | empty collections annotation | 65af5319d | as 4.5 | fixed |
| 05-numbers §5.1 Four categories | literals 0xFF 0b1010; mixing rejected (1==1.0, 1.5+1, 1+1/2); #230 | 65af5319d | 05-exact checked; t/n6,n7 diagnostics; gh #230 COMPLETED | ok |
| 05-numbers §5.2 Exact integers | (2).pow(100); negative int pow fails, rat.pow inverts (#228); memory budget | 65af5319d | t/n1.ok, t/n9.ok "int.pow needs a non-negative exponent"; budget.rs:13 | ok (qualitative cost, no figures) |
| 05-numbers §5.3 Integer operations | 05-integers; % sign; shifts; bit methods on int/byte; #1433 exact 0x literals; "Bitwise operand is outside signed-64 range"; shift count 0..63; min/max/clamp | 65af5319d | checked; t/n1.ok; t/n2,n3 (0x8000_0000_0000_0000 & 1 fails); t/n10 "Shift count must be in 0..63"; rat and byte have no min (t/b2.ok, n1 first run) | fixed (min/max/clamp: on int and float) |
| 05-numbers §5.4 Exact rationals | rat(2,6)=1/3, 6/2 prints 3; 05-money | 65af5319d | t/n1.ok; checked | ok |
| 05-numbers §5.5 Float kept finite | runtime message; 1e400 and 1e-400 compile errors; exponent makes float | 65af5319d | t/n12, n4 "Float value must contain a finite number", n5 "Float literal is too small", n16 | ok |
| 05-numbers §5.6 Bytes | byte(256) fails, byte(255.9)=255, byte arithmetic is int | 65af5319d | t/n11, n1 | ok |
| 05-numbers §5.7 Conversions | table rows incl. float(x), 0.125.rat(), 0.1.rat()=1/10, byte(7/2) | 65af5319d | t/n1.ok, t/b1.ok | ok |
| 05-numbers §5.8 Numbers from text | 05-parse (bases, strictness, errors) | 65af5319d | checked | ok |
| 05-numbers §5.9 Other languages | Okkama row | 65af5319d | t/n1 (% follows dividend), n12 | ok |
| 05-numbers §5.10 Drift | 05-drift; 22-digit 2^70 | 65af5319d | checked | ok |
| 05-numbers §5.11 Digits | numbers in prose vs 05-growth.expected (9/136 chars, 2820 chars, ≈17 cents, <2e-15) | 65af5319d | checked | ok |
| 05-numbers §5.12 Cancellation | numbers vs 05-kahan.expected | 65af5319d | checked | ok |
| 05-numbers §5.13 Randomness | 05-random; PCG-XSH-RR 64/32, rejection sampling | 65af5319d | checked; std/random/source.ok:16-20 | ok |
| 05-numbers §5.14 Limits | Decimal (#191), BigInt holds int (#189, #190), float functions (#192) | 65af5319d | std/math/decimal.ok:79-133, numbers/bigint.ok:44; t/n1.ok floor..atan2, round half away; t/n8 0.0.ln() fails; gh all COMPLETED | ok |
| 06-text §6.1 Three layers | prose (other languages) | 65af5319d | — | ok |
| 06-text §6.2 Immutable code points | 06-text, 06-buffer | 65af5319d | checked | ok |
| 06-text §6.3 Writing strings | escapes, \u{} 1–6 digits, unknown escape lexical error, raw literal, no interpolation, "n = " + 1 rejected | 65af5319d | t/s1 (raw literal fragment and \u{e9} run), t/s3, t/x3, t/s2 | ok (inline L95 fragment checked in t/s1.ok) |
| 06-text §6.4 What a string can do | every table row; "ß".upper(); LocalizedCase (#261) | 65af5319d | t/s1.ok all rows; t/s5 repeat(-1), t/s6 slice past end; İSTANBUL | ok |
| 06-text §6.5 Normalisation | unicode/normalization Unicode 18.0.0 | 65af5319d | std/unicode/normalization.ok:5 | ok |
| 06-text §6.6 Text and bytes | Utf8Encoded/Decoded, UTF-16/32 byte order, single_byte ASCII/Latin-1, strict decoding, lenient replacement available | 65af5319d | t/s1.ok (inline L184 fragment run); std/encoding/utf.ok:20-29, single_byte.ok; io/stdin.ok:97 | ok |
| 06-text §6.7 Characters | char literal one code point, order() but no less/<, code(), char(n), string(c), #231 | 65af5319d | t/s7 (combining é rejected), t/e7, t/e9, t/e16, t/n17, t/s1 | ok |
| 06-text §6.8 What text costs | engine claim "ASCII positions are constant-time" | 65af5319d | — | fixed (language-level wording; old paragraph appended to internals/06-text.{en,ru}.md, described 0.7.10) |
| 06-text §6.9 Laying out text | Formatted/Wrapped/Indented/Dedented/Shortened signatures; 06-layout | 65af5319d | std/strings/format.ok:19-22, text/layout.ok:53-133; checked | ok |
| 06-text §6.10 Slug | 06-slug; Unicode 18.0.0/17.0.0 | 65af5319d | checked | ok |
| 06-text §6.11 Patterns | 06-patterns; \p{L}, \p{Script=Greek}, \P{…} (#1220); limits 4096/256/1024/16384; Unicode 17.0; timing claims ("On this machine Python 3.9 0.6 s", "answers at once") | 65af5319d | checked; t/s1.ok regex line "2 true 1"; std/regex/pattern.ok:22-38 | fixed (timing measurement removed; linear-time guarantee and doubling work stated; cited Cox figures and outage history kept) |
| 06-text §6.12 Limits | text + piece cost, LocalizedCase | 65af5319d | kept as stated (no figure) | ok |
| 07-absence §7.1 What null means | prose | 65af5319d | — | ok |
| 07-absence §7.2 One construct per meaning | null diagnostic text; "`.none` in a choice" | 65af5319d | t/r2.ok exact text; t/d1,d2.ok `.none` is a syntax error | fixed (none only as Maybe.none / Presence.none) |
| 07-absence §7.3 Maybe<T> (+ No automatic wrapping) | 07-maybe; try?, try!; else panic | 65af5319d | checked; t/m1.ok | ok |
| 07-absence §7.4 Where a Maybe comes from | 07-sources; Environment.maybe, json maybe, row.maybe(...).text(); Maybe<T>.none inference | 65af5319d | checked; std/db/read.ok:562, os/environment.ok:123, json.ok:344; t/m6.ok | ok |
| 07-absence §7.5 else in detail | lazy fallback; "Fallback must be int, got string"; no else return/next | 65af5319d | t/m1, t/m2 exact text, t/m3, t/m8 | ok |
| 07-absence §7.6 A Maybe is a value | equality; "It is not a map key … rejected" | 65af5319d | t/m7.ok, t/k1.ok (%Maybe<int>:string works, order some(1), some(2), none), t/k2.ok Maybe<@int> rejected; #289 CLOSED; ch.8.3 | fixed (now a key when payloads are keys; directed == mentioned) |
| 07-absence §7.7 Presence | 07-presence, 07-presence-rejected; fold, as_presence | 65af5319d | checked; t/m1.ok | ok |
| 07-absence §7.8 Absence at the edges | InvalidEnvironmentValue, MalformedSetting, JsonError.wrong_kind, presence(name), DbText(Maybe<string>) | 65af5319d | std/os/environment.ok:83, config/source.ok:159, json.ok:52,344, db/value.ok:273 | ok |
| 07-absence §7.9 Settings | 07-settings | 65af5319d | checked | ok |
| 07-absence §7.10 Generic code | 07-cache; Cache<@int,string> rejected | 65af5319d | checked; t/m5.ok "Map key type @int is not a scalar key type" | ok |
| 07-absence §7.11 Null object | prose | 65af5319d | — | ok |
| 07-absence §7.12 Other languages | Okkama row | 65af5319d | — | ok |
| 07-absence §7.13 What it costs | fold, as_presence | 65af5319d | t/m1.ok | ok |
| 07-absence §7.14 Limits | no Maybe combinators; "A Maybe cannot be a map key" | 65af5319d | t/m4.ok "Unknown variant action"; t/m7, k1 | fixed (map-key limit removed) |
| all 01–07 EN↔RU | code spans, numbers, issue numbers, examples, cross-refs compared per section by script; edited sections re-compared | 65af5319d | A/tools/cmp.py: only wrapping/locale differences | ok (sampled prose read in 1.5–1.10, 3.4, 3.8, 3.10, 4.5, 4.7, 4.12, 6.8, 6.11, 7.2, 7.6, 7.14) |
| inline snippets 06 L95/L184 (EN), L97/L188 (RU) | fragments | 65af5319d | wrapped and run in t/s1.ok | ok |
| examples 01-* … 07-* | 39 examples | 65af5319d | OKKAMA_BIBLE_CHECK_FILTER=NN- build.py --check, 39 checked, 0 failures (A/check.log) | ok |
| 08-collections intro | prose; EN/RU parity | 65af5319d | read | ok |
| 08-collections §8.1 Arrays | builtins, take/drop, replaced/removed_at, range expansion, ordering() import diagnostic (#233); example 08-collections | 65af5319d | build.py 08- checked; B/p/p14 ([9,0,2..=4,1] → 9 0 2 3 4 1; take(5)); B/p/p15: exact "compares elements through the role Comparing … add `import "compare" take Comparing;`" | ok |
| 08-collections §8.1 Typed identity | [[1]]==[[]], if-branch [[]] vs [[2]], ["a":[1],"b":[]] | 65af5319d | B/p/p14 runs (type-checks) | ok |
| 08-collections §8.1 Equality | 0.7.9 role equality (#1348) in collections | 65af5319d | B/p/p12, p13: `contains` and array `-` on @Shape → "Cannot compare Shape and Shape: Shape is a role" | fixed (role sentence added EN+RU, points to §4.7) |
| 08-collections §8.2 Functional operations | inline map/filter/reduce (fragment, wrapped) | 65af5319d | B/w/w08-L81.ok → "3 55" | ok |
| 08-collections §8.3 Maps | key types incl. variants (#289), value-object fields (byte, variants, no caps), key order, dup keys (#954), else-throw fallback (#1267), key params (#242) | 65af5319d | analysis/registry.rs:583-653,835-872; OCS L05.map.variant-keys / map.variant-key-rejected; B/p/p6 (order value,value,empty,pair = case order; value object with variant field is a key); B/p/p11 %Maybe<int>:string; p17 "Duplicate key in map literal: \"a\""; p14 dynamic dup fails at run time | fixed (variants + field rule + order + else throw, EN+RU) |
| 08-collections §8.4 Ranges | chained range rejected | 65af5319d | B/p/p16 "Range expressions cannot be chained." | ok |
| 08-collections §8.5 Building and changing | + / - semantics, const difference (#1437), engine cost claims, inline map idiom | 65af5319d | B/p/p5: [3,1,2,1,2]-[1,9]=3,2,2; const REST=[3,1,2,1]-[1]=3,2; map - ignores values and absent keys; OCS L06.const.collection-difference; B/w/w08-L191.ok runs | fixed (array/map - defined, const noted; amortized/copy claims moved to internals/08) |
| 08-collections §8.6 Iterating user collections | Cursor/Iterating/Batching role text vs std | 65af5319d | std/collections/iteration.ok:24-47 signatures identical (role snippets are illustrative copies) | ok |
| 08-collections §8.7 Counts and positions | table; example 08-edges | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 08-collections §8.8 Sorting | example 08-sorting | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 08-collections §8.9 Worked example: words | example 08-words | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 08-collections §8.10 Worked example: grouping | example 08-report | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 08-collections §8.11 Library collections | example 08-library; Deque O(1) (std doc) | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; std/collections/deque.ok:25-28 | ok |
| 08-collections §8.12 Among other languages | comparison table | 65af5319d | read (no Okkama claim changed) | ok |
| 08-collections §8.13 Limits | engine copy claims | 65af5319d | — | fixed (engine bullets → internals/08, replaced by map-idiom bullet) |
| 09-expressions §9.1 Blocks have values | example 09-expressions; `let v = { … };` syntax error | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; B/n/n6 "Expect expression." | ok |
| 09-expressions §9.2 Names bound once | example 09-rebind-rejected; inline let (wrapped) | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; B/w/w09-L52.ok | ok |
| 09-expressions §9.3 Operators | precedence table, bitwise vs ==, no conversions | 65af5319d | B/n/n12 (flags & mask != 0 type-checks as bool), n7 "If condition must be bool, got int", n8 "Operator < cannot be applied to int and float"; precedence table sampled, not re-derived from parser | ok (sampled) |
| 09-expressions §9.4 if / compact if | examples 09-if-rejected, 09-if-compact | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 09-expressions §9.4 match | guards (#1242), bool exhaustiveness (#1241), case 1..5 | 65af5319d | B/p/p1 bool match without else + `case _ if n < 0`; p9 "Cannot compare int and range"; p10 int match without else rejected; OCS match.guard-remainder | fixed (guards + bool exhaustiveness, EN+RU) |
| 09-expressions §9.4 Compact cases | inline compact match (wrapped); `??` removed | 65af5319d | B/w/w09-L187.ok; B/n/n5 syntax error points to compact cases | ok |
| 09-expressions §9.5 for / loop | example 09-dice; "Bare `last` …" | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; B/n/n4 exact text | ok |
| 09-expressions §9.5 next/last/postfix | postfix return/throw, return if-expr, next in functional block | 65af5319d | B/n/n10 runs; n9 "`next` cannot be used directly in a functional block" | ok |
| 09-expressions §9.5 Unbounded loops and budgets | --max-steps | 65af5319d | B/p/q10: "Execution budget exhausted: steps", exit 1 | ok |
| 09-expressions §9.6 return | prose | 65af5319d | read | ok |
| 09-expressions §9.7 Order of evaluation | named arguments as written then defaults (#1434) | 65af5319d | OCS L03.args.named-order-written; example 09-order extended (high, low, default step) | fixed (example now shows #1434, EN+RU text already right) |
| 09-expressions §9.8 Worked example: calculator | example 09-rpn | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 09-expressions §9.9 Worked example: binary search | example 09-search | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 09-expressions §9.10 Other languages | prose | 65af5319d | read | ok |
| 09-expressions §9.11 What is not there | quoted diagnostics | 65af5319d | B/n/n1, n2, n3, n11: exact texts match | ok |
| 09-expressions §9.12 Limits | issue states #256-258 | 65af5319d | gh: closed | ok |
| 10-failure intro, §10.1–10.3 | history/prose; example 10-failure, 10-policy | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; prose read | ok |
| 10-failure §10.4 Bugs are not values | example 10-panic, report text; RuntimeError texts | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; run of 10-panic matches quoted report; B/p/q6 "RuntimeError: Modulo by zero", q7 "Array index out of bounds" | ok |
| 10-failure §10.4 Stubs | `...` (#1402) forms, warnings, panic report; inline stub (wrapped) | 65af5319d | example 10-stub run: stderr lines 11/15/22 and panic at 22:9, main 29:22 identical to text; OCS stub.* cases; B/w/w10-L234.ok warns | ok |
| 10-failure §10.5 Error enums | payload rule, generic refused, Fault diagnostic, text() escaping; inline enums (wrapped) | 65af5319d | B/p/q1 exact Fault text; q2 char payload refused; q8 generic refused; B/w/w10-L297.ok text() | ok |
| 10-failure §10.6 throw | throw forms; else throw after index/key (#1267) | 65af5319d | B/w/w10-L358.ok, w10-L375.ok; B/p/p4 + B/w/w10-elsethrow.ok (key/index else throw, else panic) | fixed (else-throw paragraph + snippet added, EN+RU) |
| 10-failure §10.7 try and catch | catch patterns (names/_ only), guards refused in catch | 65af5319d | variants.rs:406 (nested=false from expr.rs:1422); B/p/p2, p3 "Expected a binding or _ in variant pattern"; OCS match.catch-guard-rejected (syntax); example 10-catchall-rejected | fixed (clarified catch vs match patterns/guards, EN+RU) |
| 10-failure §10.8 Causes | cause-chain report format | 65af5319d | B/u/uncaught.ok actual report: cause printed after location+stack | fixed (snippet replaced by real output, EN+RU) |
| 10-failure §10.9 confirm | 3 forms, #521 precedence; inline (wrapped) | 65af5319d | B/w/w10-L498.ok; B/p/q3 "RuntimeError: confirm failed" | ok |
| 10-failure §10.10 try? and try! | example 10-marks; try! message | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; B/p/q5 "Panic: Unexpected error: E.a" | ok |
| 10-failure §10.11 Host failures | NativeFailure fields; crypto/error mapping | 65af5319d | B/w/w10-L567.ok: stat of missing path → core.fs / not_found; std/crypto/error.ok:43-50 | fixed (`open(path, 1, 0)` was no real call; now `stat(path_encode(path))` of runtime/fs, EN+RU) |
| 10-failure §10.12 Boundary in practice | example 10-config | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 10-failure §10.13 Budgets | flags, messages, no destroy, 1 s after deadline | 65af5319d | B/p/q10 steps + --timeout: messages, exit 1, no destroy; okkama-cli/src/main.rs:169-176, 427-437 (1 s watchdog) | ok |
| 10-failure §10.14 Across tasks | example 10-tasks; unobserved failure | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; B/u/unobserved.ok reports E.a after main | ok |
| 10-failure §10.15 What reaches the top | report format; main exit range message | 65af5319d | B/u/uncaught.ok; B/p/q4, q4b: "main() must return an int in 0..255, got N" (no RuntimeError: prefix), exit 1; okkama-runtime-core/src/failure.rs:108 | fixed (report snippet and message, EN+RU) |
| 10-failure §10.16 Error vocabulary | prose, std names | 65af5319d | read; crypto/error names checked | ok |
| 10-failure §10.17 Testing failures | inline test (wrapped) | 65af5319d | B/w/w10-L726.ok run -t PASS | ok |
| 10-failure §10.18–10.19 | table; costs; #148 state | 65af5319d | gh #148 closed NOT_PLANNED | fixed (catch-pattern bullet wording) |
| 11-resources intro, §11.1, §11.2 | example 11-resources; prose | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.3 defer | form of defer (one expression), #1246 return/next diagnostics | 65af5319d | OCS defer.return-in-defer-rejected / next-leaves-defer-rejected: exact texts; B/p/p7b `defer { … }` → syntax error; inline (fragment) | fixed (expression form stated, EN+RU) |
| 11-resources §11.4 destroy | inline Handle (wrapped) | 65af5319d | B/w/w11-L111.ok open/defer/close | ok |
| 11-resources §11.5 Who owns what (+ role, Atomic) | examples 11-owners, 11-role-resource, 11-atomic-borrows; 0.7.2–0.7.5 task-borrow rules vs CHANGELOG | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; text compared with CHANGELOG 0.7.4/0.7.5 (#1313, #1346, #1356…) — sampled, not each fix re-run | ok (sampled) |
| 11-resources §11.6 Collections and closures | example 11-containers | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.7 Failure path | example 11-unwind | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.8 async destroy | examples 11-async-destroy, 11-async-owner-rejected; cost claim | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | fixed (cost claim → internals/11) |
| 11-resources §11.9 Resources and tasks | example 11-tasks | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.10 Close early | example 11-closing | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.11 Replacing a resource | example 11-rotation | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.12 Pool | example 11-pool | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.13 Transaction | example 11-transaction | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0 | ok |
| 11-resources §11.14 Cleanup fails | example 11-cleanup-fails; secondary report | 65af5319d | build.py --check OKKAMA_BIBLE_CHECK_FILTER=NN- (release toolchain): all examples checked, rc=0; B/u/cleanup.ok report identical to quoted lines | ok |
| 11-resources §11.15 Not promised | budget runs no destroy | 65af5319d | B/p/q10 (no close after budget stop) | ok |
| 11-resources §11.16 Costs | prose | 65af5319d | read | ok |
| 08–11 RU parity | all code blocks, inline code spans | 65af5319d | extracted inline blocks EN vs RU identical (comments aside); code-span multisets diff only by line wrapping; every edit mirrored | ok |
| 12-objects intro + {{example:12-objects}} | bullet claims vs example output (Cash==Cash true, InvalidCash.negative(-50)) | 65af5319d | build.py --check 12- (17/17 examples checked, exit 0); 12-objects.expected | ok |
| 12-objects §12.1 Declaring an object | body parts, no extends/super; inline L24 (illustrative, `…` bodies) | 65af5319d | inline en-12-L24 = ru-12-L24; wrapped equivalent in C/p/i12.ok runs (exit 0) | ok |
| 12-objects §12.2 Fields are private and permanent | inferred field type; `has digit;` asks for type; inline L64 | 65af5319d | C/p/i12.ok runs; C/p/c12h.ok → `Field "digit" of object "Cash" needs a type…`; 12-field-rejected, 12-assign-rejected checked | ok |
| 12-objects §12.3 Constructors are explicit | `Object "Marker" must declare a constructor`, `field "cents" was not initialized`, named/positional; inline L119, L134 | 65af5319d | C/p/c12a.ok, c12a2.ok, c12b.ok exact text; i12.ok runs `325 200` | ok |
| 12-objects §12.4 Shorthand constructors | named-only message, required-field message; inline L161 | 65af5319d | C/p/c12c.ok, c12d.ok exact text; i12.ok `Cash(digit: 2, currency: "EUR")` | ok |
| 12-objects §12.5 Several constructors | conflicting-overload diagnostic | 65af5319d | C/p/c12e.ok: message continues `; parameter names and the shorthand form do not distinguish constructors` | fixed (full quote EN+RU) |
| 12-objects §12.6 Validation belongs in the constructor | confirm/throw; ParsedIni claim (sampled); inline L214 | 65af5319d | i12.ok; 12-objects.expected `InvalidCash.negative(-50)` | ok |
| 12-objects §12.7 Actions and hidden actions | bare call → `Undefined action "in_cents"` | 65af5319d | C/p/c12f.ok exact | ok |
| 12-objects §12.8 Caps (+ ### Inside/beside, What a cap field may do, Every read computes, A cap keeps its owner whole) | cap examples, self refused, reads recompute, owner/snapshot | 65af5319d | 12-cap, 12-cap-outside, 12-cap-self-rejected, 12-cap-reads, 12-cap-owner, 12-cap-snapshot checked | ok |
| 12-objects §12.8 ### What a cap is not | caps refused at every depth (#1349) | 65af5319d | 12-cap-compare-rejected checked; C/p/c12j.ok → `Cannot compare @Holder and @Holder: @Holder → Holder.v → Owner::View is a cap`; conformance L02 equality.static-nested-cap | fixed (depth sentence added EN+RU) |
| 12-objects §12.8 ### Cap, role or hidden action | "about 130 caps", cited caps exist | 65af5319d | grep std: 137 `cap` declarations; http/exchange.ok:173 Head.status, regex/range.ok:36 Bounds.start, time/duration.ok:60 Span.seconds, time/date.ok:68 Calendar.year | ok |
| 12-objects §12.8 ### Caps elsewhere | comparison prose only | 65af5319d | read; no language claims beyond §12.8 | ok |
| 12-objects §12.9 Objects are values | structural ==, value-object map keys, key refusal message, role field (#1348/#1349) | 65af5319d | C/p/c12l.ok `1 true`; c12g.ok exact key message; c12i.ok `Cannot compare Basket and Basket: Basket.order → Order.pricing → Pricing is a role`; c12k.ok `Box.v → any is opaque`; conformance equality.role-refused.field | fixed (depth + path added EN+RU) |
| 12-objects §12.10 Handing self out of a constructor | static and run-time refusal | 65af5319d | 12-self-call-rejected, 12-escape, 12-escape-call-rejected checked | ok |
| 12-objects §12.11 When construction fails | unbound field compile/run, release order | 65af5319d | 12-unbound-rejected, 12-unbound, 12-partial checked | ok |
| 12-objects §12.12 Worked domain model | 69/2 EUR etc. | 65af5319d | 12-order checked | ok |
| 12-objects §12.13 Objects elsewhere | table (comparative, sampled) | 65af5319d | read | ok |
| 12-objects §12.14 What this design costs | Atomic in async/atomic; no perf numbers | 65af5319d | std/async/atomic.ok exists | ok |
| 13-actions intro + {{example:13-successors}} | outputs | 65af5319d | build.py --check 13- (14/14, exit 0) | ok |
| 13-actions §13.1 An action is a typed request (+ ### Recursion) | return rules; inline L22 (illustrative `…`), L37 | 65af5319d | C/p/c13g.ok `first_negative` → -2; 13-recursion, 13-recursion-rejected checked; §10.13/17.3/18.11/20.7 refs exist | ok |
| 13-actions §13.2 Parameters and calls | named-argument order (#1434) wording | 65af5319d | 13-actions checked; CHANGELOG 0.7.9 #1434 matches text | ok |
| 13-actions §13.3 Overloads | conflict message, no-match message | 65af5319d | C/p/c13a.ok exact; c13b.ok exact (plus `Available:` line); 13-ambiguous-rejected checked | ok |
| 13-actions §13.4 Variadic actions | `...string` conversion | 65af5319d | C/p/c13j.ok `count: 5, ready: true` | ok |
| 13-actions §13.5 Successors | staging reads receiver, last stage wins; inline L207 | 65af5319d | C/p/c13c.ok `2/2`, `20/0`; L207 = 13-successors.ok:17-22; 13-staged-rejected, 13-replacement-rejected checked | ok |
| 13-actions §13.6 The result must be used | must-use rule, #1215 | 65af5319d | 13-unused-rejected checked; gh #1215 CLOSED | ok |
| 13-actions §13.7 Rebinding a name | rebind loop; inline L284 | 65af5319d | C/p/c13g.ok total 60; 13-rebind-rejected checked | ok |
| 13-actions §13.8 Successors and failure | output block | 65af5319d | 13-successors.expected lines 4-5 | ok |
| 13-actions §13.9 Naming a transition | with_ refused | 65af5319d | 13-with-rejected checked | ok |
| 13-actions §13.10 Composition | hidden successors; inline L376 | 65af5319d | 13-composition checked; C/p/c13e.ok `false true` | ok |
| 13-actions §13.11 Cell | Cell ops, identity equality (#956), no Cell field; inline L399 | 65af5319d | C/p/c13d.ok → 6; conformance L08 atomic.identity-equality (`cell false true`); 13-cell-field-rejected checked | ok |
| 13-actions §13.12 What a successor costs | no perf numbers | 65af5319d | read: no timings | ok |
| 13-actions §13.13 once let | inline L451 | 65af5319d | C/p/c13f.ok → 6 | ok |
| 13-actions §13.14 Async successors | obligation follows Future | 65af5319d | 13-async-successor checked | ok |
| 13-actions §13.15 Worked example: an order's life | "Successor action result must be used" | 65af5319d | 13-lifecycle checked; C/p/c13h.ok exact | ok |
| 13-actions §13.16 Immutability elsewhere | table (sampled) | 65af5319d | read | ok |
| 13-actions §13.17 What this design costs | consistency with §13.6 | 65af5319d | read | ok |
| 14-roles intro + {{example:14-roles}} | outputs | 65af5319d | build.py --check 14- (17/17, exit 0) | ok |
| 14-roles §14.1 Declaring a role | inline L23, L42 (illustrative); exact param match | 65af5319d | C/p/i14.ok runs; 14-mismatch-rejected checked | ok |
| 14-roles §14.2 Nominal, not structural | | 65af5319d | 14-nominal-rejected checked | ok |
| 14-roles §14.3 A role reference limits its holder | role == refused (#1351), mixed shape==Square, untyped if, replaced(), match on role (#1438) | 65af5319d | C/p/c14a.ok `Cannot compare Shape and Shape: Shape is a role`; c14b.ok; c14c.ok; c14e.ok (contains); c14f.ok; c14d.ok `Variant pattern Kind.sq(s) cannot take apart…`; 14-restricted/downcast/error-rejected checked | fixed (match sentence added EN+RU) |
| 14-roles §14.4 Moving between roles | | 65af5319d | 14-narrowing, 14-widen-rejected checked | ok |
| 14-roles §14.5 Successors through a role | `is ^Package` on object is an error | 65af5319d | C/p/c13i.ok `Successor action "opened" on object "Bottle" must return ^Bottle…`; 14-states, 14-state-rejected checked | ok |
| 14-roles §14.6 Composition instead of inheritance | 345 → 294 → 290 | 65af5319d | 14-decorators checked; arithmetic from source | ok |
| 14-roles §14.7 Operators are roles | | 65af5319d | 14-operators, 14-operator-undeclared-rejected checked | ok |
| 14-roles §14.8 Iterating and Cursor | | 65af5319d | 14-iterating checked | ok |
| 14-roles §14.9 Async actions in a role | 1.17 / 1.2 rates | 65af5319d | 14-async-role, 14-async-shape-rejected, 14-async-caller-rejected checked | ok |
| 14-roles §14.10 Where roles came from | history (sampled) | 65af5319d | read | ok |
| 14-roles §14.11 Roles elsewhere | table (sampled) | 65af5319d | read | ok |
| 14-roles §14.12 What this design costs | | 65af5319d | read | ok |
| 15-testing intro + {{example:15-library-tests}} | | 65af5319d | build.py --check 15- (7/7, exit 0) | ok |
| 15-testing §15.1 Tests live next to the code | inline L19; --filter; --report formats | 65af5319d | L19 = 15-library-tests.ok:51-54; `run -t --report tap` → `unknown report format tap: use human, json or junit` | ok |
| 15-testing §15.2 The test binding | test.is limits (#1348), failure output | 65af5319d | C/p/c15a.ok `Cannot compare Shape and Shape: Shape is a role`; conformance equality.static-assertion-is; c15d.ok `expected 3, got 2`; 15-skip-tests checked | fixed (limits added EN+RU) |
| 15-testing §15.3 Why a fake and not a mock | inline L127 (Books fake) | 65af5319d | C/p/c15e.ok PASS | ok |
| 15-testing §15.4 Writing a fake | fake diagnostics; stubs in fakes/tests (#1402) | 65af5319d | c15c.ok, c15g.ok exact (under -t); C/p/c15b.ok: warnings `unimplemented at "c15b.ok" line 7/12`, reached stub fails that test only; normal run silent (conformance stub.run-skips-fakes, stub.test-run-warns-fakes) | fixed (stub bullet added EN+RU) |
| 15-testing §15.5 State in a fake | inline L186 (Door fake) | 65af5319d | C/p/c15d.ok PASS | ok |
| 15-testing §15.6 Properties | Property parameter order | 65af5319d | std/testing/property.ok:91-98; 15-property-tests checked | ok |
| 15-testing §15.7 Worked suite | | 65af5319d | 15-service-tests checked | ok |
| 15-testing §15.8 Retry policy | Duration failure text | 65af5319d | 15-backoff-tests checked; C/p/c15h.ok `expected Duration(origin: 2), got Duration(origin: 1)` | ok |
| 15-testing §15.9 The rest of the toolbox | std object names; test.case; runner flags; inline L363 | 65af5319d | std/testing/{check,time,double,generation,snapshot}.ok; C/p/c15f.ok sub-cases + `--filter "postage/50 g"`; okkama-cli main.rs:150-163 help; snapshot "separate commands" wrong: they are objects Snapshot / SnapshotUpdate (snapshot.ok:1-8) | fixed (EN+RU) |
| 15-testing §15.9 ### Examples in documentation are tests too | | 65af5319d | 15-doc-examples-tests checked | ok |
| 15-testing §15.10 Okkama among other languages | table (sampled) | 65af5319d | read | ok |
| 15-testing §15.11 What does not work yet | #339, #938 cited as pending | 65af5319d | gh: #339 CLOSED, #938 CLOSED, no open issue for TAP/in-process deadline; CLI still has no `tap` | fixed (limits kept, framed as shipped limits, EN+RU) |
| 15-testing §15.12 What this design costs | | 65af5319d | read | ok |
| 16-enums intro + {{example:16-enums}} | | 65af5319d | build.py --check 16- (11/11, exit 0) | ok |
| 16-enums §16.1 A closed set of names | diagnostics; enum keys order; inline L26, L84 | 65af5319d | C/p/c16a.ok `Expect enum case name.`, c16b.ok, c16c.ok, c16d.ok exact; c16u.ok key order c,k,f; 16-order-rejected checked | ok |
| 16-enums §16.2 Cases that carry data | payload message, inference message; equality; constructor-directed == (#1348/#1349); inline L94 | 65af5319d | c16e.ok, c16f.ok exact; C/p/c16w.ok `true true false`; c16v.ok `Cannot compare Payment and Payment: Payment.accepted(payment) → Pricing is a role`; conformance equality.static-constructors, equality.role-allowed | fixed (directed == added EN+RU) |
| 16-enums §16.3 match | literal subpatterns (#1241), guards (#1242), `case _ if`, const not rebound (#1244); inline L145, L186, L207 | 65af5319d | c16g, c16h, c16y (`Guards cannot await; await before the match`), c16j exact; c16i.ok `negative`, bool match without else; L186 called free functions `review(order)` (no free functions) | fixed (L186 → `desk.review(order)` etc., EN+RU; C/p/i16.ok runs) |
| 16-enums §16.3 ### Exhaustiveness | lint text, Duplicate/Unreachable messages, Maybe.some(_), guarded remainder | 65af5319d | `okkama lint C/p/c16k.ok` exact warning; c16l, c16m, c16n (`Unreachable else: the cases already cover every value`), c16z (`Unreachable case: …`), c16z3, c16o exact; 16-missing/value/tail-rejected checked | ok |
| 16-enums §16.3 ### Nested patterns | | 65af5319d | 16-nested-eval, 16-nested-rejected checked | ok |
| 16-enums §16.4 Compact cases | inline L312; not-cover message | 65af5319d | C/p/i16b.ok: original `suffix` line rejected against §16.1's 3-case Unit (`does not cover fahrenheit`); `Reading.none` does not exist in the chapter's Reading (it has `missing`); c16t.ok exact | fixed (fahrenheit case added, `Reading.missing`, EN+RU) |
| 16-enums §16.5 Closed or open | role cannot be matched (#1438) | 65af5319d | C/p/c14d.ok exact message | fixed (diagnostic added EN+RU) |
| 16-enums §16.6 Worked example: state machine | | 65af5319d | 16-machine checked | ok |
| 16-enums §16.7 Where enums came from | history (sampled) | 65af5319d | read | ok |
| 16-enums §16.8 Enums elsewhere | table (sampled) | 65af5319d | read | ok |
| 16-enums §16.9 Limits | recursive variants (#287), float/catch-guard/payload messages, variant map keys (#289) | 65af5319d | 16-recursive-tree, 16-recursive-rejected checked; c16p, c16q (`Catch patterns take no guard; test the error inside the catch.`), c16r, c16s exact; c16u map lookup `one` | ok |
| 16-enums §16.10 What this design costs | final list ended with `;` | 65af5319d | read | fixed (period, EN+RU) |
| 12–16 RU vs EN | all code blocks, warnings, numbers, diagnostics | 65af5319d | inline en/ru snippets diffed (no code differences); RU read in full, every section compared; all edits mirrored | ok |
| 17-generics intro | example 17-generics; EN/RU code and numbers compared (script nums.py/blocks.py) | 65af5319d | build.py --check 17- rc 0 (12 checked) | ok |
| 17-generics §17.1 Parameters on objects, roles and enums | arity diagnostics, unique params, param≠decl name, no `T<int>`, `Slot<int>.vacant`; default values naming T (#1294) | 65af5319d | probes D/t/g/a1–a5: `Generic type "Pair" expects 2 type argument(s), got 1`, `Type "Coin" is not generic…`, `…declared more than once`, `…cannot shadow object`, `Type parameter "T" cannot accept type arguments`; inline L29 wrapped (D/t/i17_29.ok) runs; D/t/dflt.ok (`= Maybe<T>.none`) runs | fixed (added #1294 sentence) |
| 17-generics §17.1 No generic actions | rule only (no syntax for `first<T>`) | 65af5319d | parser has no action type params; text only | ok |
| 17-generics §17.1 Where the idea comes from | history; RU/EN dates match | 65af5319d | text compare | ok |
| 17-generics §17.2 One T, one type | `Least(1, 2.0)` rejected; `[1, 2.0]` rejected without `@any` | 65af5319d | 17-exact-rejected checked; D/t/g/c2.ok: `Array elements have incompatible types int and float…` | ok |
| 17-generics §17.3 Inference at construction | equations, `cannot be both`, target evidence, `Box<int> = Box(value:"x")` error, nested target fragment | 65af5319d | 17-evidence-rejected checked; a7: `…"Box" cannot be both int and string`; inline L171 wrapped (i17_171b.ok) prints 0 | fixed (fragment used `item:` where §17.1's Box has `value`) |
| 17-generics §17.3 Roles as evidence | `@Echo<string>` gives T; role stays | 65af5319d | 17-identity checked | ok |
| 17-generics §17.3 Several constructors | ambiguity message | 65af5319d | D/t/g/b5.ok: `Ambiguous construction of "Two": constructors infer different generic arguments` | ok |
| 17-generics §17.3 Functions as evidence | SortedBy key result gives K | 65af5319d | inline L216 wrapped (i17_216.ok) compiles; 17-library checked | ok |
| 17-generics §17.3 A parameter that stands for a result: void (#1295) | void inference, refusals, `passed on as "T" of "Kept"`, `cannot be both void and int`, FutureGroup<void> unwritable, variant param never void | 65af5319d | 17-void-result/-rejected checked; b3: `…"U" for object "Wrap" cannot be void: it is passed on as "T" of "Kept"…`; a9: `cannot be both void and int`; b4: `void is only allowed as an action result marker`; c4 variant not inferred | ok |
| 17-generics §17.3 No explicit specialization | `Box<int>(…)` | 65af5319d | a6: `A type is not a value` | ok |
| 17-generics §17.4 Bounds | Comparing for int/float/rat/byte/string/char; bool rejected; role-typed args (narrowing); one bound; no role-param bounds; no defaults | 65af5319d | a12 runs; 17-bound-rejected checked; a13 `Generic bounds are currently supported only on object declarations`; a14/a15 syntax errors; b6/b7/b8/b9/b10 narrowing probes; registry.rs:3567 `narrows` | fixed + finding (bound on a role argument only checks that some object does both roles; D/finding-role-bound-unchecked.ok fails at run time `Value must be Named, got Counted`); marked as known gap |
| 17-generics §17.5 Parameters used as map keys | key rule incl. variants (#289), #242 | 65af5319d | 17-key-rejected checked; D/t/vkey.ok (`Tally` over `Reading` variant keys) prints 2 | fixed (variants of key types added, error-table fix) |
| 17-generics §17.6 A specialization is a type | Same<int>→Echo<string> message; no variance message | 65af5319d | b1: `Cannot initialize variable "e2" of type Echo<string> with Same<int>`; a16: `Cannot initialize variable "s2" of type Box<Shape> with Box<Square>` | fixed (quoted message was `cannot be both string and int`, wrong for this case) |
| 17-generics §17.6 A parameter that a body compares (new, #1350/#1352) | generic equality obligation, forwarding, Atomic CAS exception | 65af5319d | new example 17-compare-rejected (checked); cmp2.ok `Atomic<Priced>` legal; cmp3.ok forwarding through `Wrap<U>`; conformance L05.equality.generic-* (spec_refs point to 17.6); comparable.rs:229 | fixed (section added EN/RU + error-table row) |
| 17-generics §17.6 Generic fakes | symbolic conformance, target needed | 65af5319d | inline L374 wrapped (i17_374.ok, run -t PASS); c1 `Cannot infer generic parameter "T" for object "Echo$fake"`; c3 `…must be T, got int` | ok |
| 17-generics §17.6 Reading the errors | each message grepped in compiler | 65af5319d | D/diag.sh: registry.rs, generics.rs, expr.rs, lowering/ctx.rs | fixed (two rows) |
| 17-generics §17.7 A parameter or a role? | inline Totals/Total | 65af5319d | inline L401 wrapped (i17_401.ok) prints 7/4/7 | ok |
| 17-generics §17.8 A worked example: the best N | example 17-top | 65af5319d | build.py --check | ok |
| 17-generics §17.9 Generics in the standard library | counts and names | 65af5319d | grep std: 189 generic objects, 18 generic roles; all named types exist (http/form.ok, collections/views.ok, …) | fixed (185 → 189) |
| 17-generics §17.10 Okkama among other languages | table vs §17.4/17.11 | 65af5319d | text | ok |
| 17-generics §17.11 Limits | limits; 17-grow-rejected | 65af5319d | build.py --check; a13/a14/a15 | ok |
| 17-generics §17.12 What this design costs | no perf numbers | 65af5319d | text | ok |
| 18-closures intro | example 18-closures | 65af5319d | build.py --check 18- rc 0 (19 checked) | ok |
| 18-closures §18.1 Writing an anonymous action | syntax, action types, positional calls | 65af5319d | inline L28/L43 wrapped (i18_28.ok) prints 48; 18-positional-rejected checked | ok |
| 18-closures §18.1 Not the blocks of map and for | next/last boundary | 65af5319d | 18-escape-rejected checked | ok |
| 18-closures §18.2 What a closure remembers | snapshot, receiver capture | 65af5319d | 18-capture checked | ok |
| 18-closures §18.2 Values, not variables | rebind-captured error | 65af5319d | d1: `Cannot rebind captured variable "counter" inside an anonymous action: …` (chapter quotes the prefix) | ok |
| 18-closures §18.2 Closures made in a loop | example | 65af5319d | 18-loop checked | ok |
| 18-closures §18.2 Captured successors | #322/#324 | 65af5319d | 18-successor, 18-successor-rejected checked | ok |
| 18-closures §18.3 Types are exact | no variance, any/native refused, no role conversion | 65af5319d | 18-exact-rejected, 18-any-rejected checked; d7 `No action "use" … accepts ((int) is int)` | ok |
| 18-closures §18.3 Equality is identity | identity incl. field holding action (0.7.9 equality: actions compare by identity) | 65af5319d | 18-identity checked; d2 prints true/false; comparable.rs:79; d3 `Map key type (int) is int is not a scalar key type` | fixed (key list sentence updated for #289) |
| 18-closures §18.4 Action values as data | examples | 65af5319d | 18-table, 18-compose checked | ok |
| 18-closures §18.5 Bound actions | type required, identity, async binding | 65af5319d | 18-bound, 18-bound-rejected checked | ok |
| 18-closures §18.6 Closures in the standard library | SortedBy, Cell frame-bound rules, Eventually | 65af5319d | 18-std, 18-cell-local, 18-cell-escape-rejected checked; std/testing/check.ok:555 `Eventually(condition is () is bool, …)` | ok |
| 18-closures §18.7 Closures or objects | guidance | 65af5319d | text | ok |
| 18-closures §18.7 Behaviour that waits needs an object | async closure parse error (#323), await refused | 65af5319d | d4: `Anonymous actions cannot be async; declare a named async action instead.`; 18-await-rejected, 18-async checked | ok |
| 18-closures §18.8 Resources and failure reports | (heading) | 65af5319d | see subsections | ok |
| 18-closures §18.8 Closures and resources | resource moves with returned closure | 65af5319d | d6: `made / got r / release r / after block` | ok |
| 18-closures §18.8 In a failure report | complete program + report text | 65af5319d | inline L426 saved as report.ok: output identical incl. `lambda#0`, 12:26, 7:40, 15:5 | ok |
| 18-closures §18.9 Where closures came from | history | 65af5319d | text | ok |
| 18-closures §18.10 Okkama among other languages | table | 65af5319d | text | ok |
| 18-closures §18.11 Limits | recursion by name, default params (#958) | 65af5319d | d5: `Undefined action "fact"`; `Anonymous action parameters cannot declare default values.` | ok |
| 18-closures §18.12 What this design costs | text | 65af5319d | text | ok |
| 19-modules intro | shop example (three files) | 65af5319d | build.py --check 19- rc 0 (10 checked) | ok |
| 19-modules §19.1 A module is a file | module decl syntax; run without main (#1436) | 65af5319d | inline L54 decls (ver.ok runs; up.ok/v2.ok syntax errors); nomain.ok: `run` → `semantic error: Program requires main() declaration` rc 1, `check` rc 0 | ok |
| 19-modules §19.1 What a version means | major-only identity | 65af5319d | 19-identity-rejected checked | ok |
| 19-modules §19.1 Multi-file modules | name/version, imports per file, name order, dup, one main | 65af5319d | D/t/mf: `conflicting versions`, `Undefined action "Stdout"` (imports stay), dup reported in both files by `check`, `Module declares main() more than once` | ok |
| 19-modules §19.2 Three forms of import | `as out take Stdout` form | 65af5319d | mf/main.ok runs | ok |
| 19-modules §19.2 One name, one source | collision message | 65af5319d | inline L148 (mf/i19_148.ok): exact message | ok |
| 19-modules §19.2 Standard library paths | std. paths, reserved word message | 65af5319d | 19-std-path checked; stdp.ok exact message | ok |
| 19-modules §19.2 Naming a module | conventions | 65af5319d | text | ok |
| 19-modules §19.3 Where an import is found | lookup order, bounds 1024/16384/256 MiB, std counts | 65af5319d | lowering/modules.rs:131–135; grep std: compare imported by 84, collections/iteration by 42, both import nothing | fixed (83→84, 41→42) |
| 19-modules §19.3 No cycles | example | 65af5319d | 19-cycle-rejected checked | ok |
| 19-modules §19.3 Breaking a cycle with a contract module | example | 65af5319d | 19-contracts checked | ok |
| 19-modules §19.4 What crosses the boundary | no re-export | 65af5319d | 19-reexport-rejected checked | ok |
| 19-modules §19.4 Two names, two types | diagnostics naming | 65af5319d | 19-identity-rejected checked | ok |
| 19-modules §19.5 Hidden declarations | hidden rules; public const hidden type (#1435); lint hidden-error | 65af5319d | 19-hidden-rejected checked; hconst.ok `Public constant "DEFAULT" exposes hidden type "Secret"`, `hidden const` accepted; ide/lint.rs:228 | fixed (message quoted) |
| 19-modules §19.5 A contract and a hidden implementation | example | 65af5319d | 19-payments checked | ok |
| 19-modules §19.6 Module constants | constants, const-call refused | 65af5319d | 19-constants, 19-const-call-rejected checked | fixed (engine claim "do not copy the whole collection" moved to internals/19-modules.{en,ru}.md) |
| 19-modules §19.7 Packages and blade | stamp contents | 65af5319d | blade/src/lib.rs, native.rs (`blade-stamp`) | ok |
| 19-modules §19.7 A project | `blade new` manifest and main | 65af5319d | D/t/bl: `blade new demo` writes identical blade.toml and src/main.ok; `blade run` prints `hello from okkama`; `my-app` refused | ok |
| 19-modules §19.7 Several programs in one project (#1406) | [apps], selection, --all, args, status | 65af5319d | D/t/bl/multi: no-name error lists apps, `web` refused, `run --all` prefixes `[cmd/web]`, exit 3 from failing app, `--all -- x` refused | fixed (status wording ambiguous; `--` with `--all` refusal added) |
| 19-modules §19.7 A package is a repository | layout, checks | 65af5319d | blade/src/install.rs (sampled) | ok (sampled) |
| 19-modules §19.7 The lowest version that satisfies everyone | `no single major` text | 65af5319d | install.rs:617 | ok |
| 19-modules §19.7 The lock and sync | messages | 65af5319d | install.rs:337, `tag moved:`, `in blade.lock`, lib.rs `dependencies are up to date` | ok |
| 19-modules §19.7 Work done by hand is never lost | local-changes message, pkg.blade-new | 65af5319d | install.rs:1410 | ok |
| 19-modules §19.7 What blade does not do yet | gaps | 65af5319d | blade --help (no publish/tree/why) | ok |
| 19-modules §19.8 A program and its dependencies | resolution before run | 65af5319d | text | ok |
| 19-modules §19.9 Where modules came from | history | 65af5319d | text | ok |
| 19-modules §19.10 Okkama among other languages | table | 65af5319d | text | ok |
| 19-modules §19.11 Limits | limits | 65af5319d | text | ok |
| 19-modules §19.12 What this design costs | text | 65af5319d | text | ok |
| 20-async intro | example 20-lazy | 65af5319d | build.py --check 20- rc 0 (28 checked) | ok |
| 20-async §20.1 A future is a value that is not computed yet | future API, await rules, dropped future error (#1194) | 65af5319d | dropf.ok: `Future result must be used: …`; unused `let f` compiles; conformance L08.future.* | ok |
| 20-async §20.2 Where futures came from | history | 65af5319d | text | ok |
| 20-async §20.3 One scheduler, one task at a time | wake order | 65af5319d | 20-wake checked | ok |
| 20-async §20.3 Where the rule came from | history | 65af5319d | text | ok |
| 20-async §20.4 spawn | sync worker spawn, bound action spawn | 65af5319d | inline L201 wrapped (i20_201.ok) prints 194; 20-started checked; L08.spawn.existing-object-call-rejected message | ok |
| 20-async §20.5 Structured await and cancellation | structured cancel | 65af5319d | 20-cancel checked; L08.cancel.* run | ok |
| 20-async §20.5 When the await has already finished | late cancel, nested frame, #548 | 65af5319d | L08.cancel.late-after-last-await, cancel.nested-frame-next-await, cancel.final-exit-window | ok |
| 20-async §20.5 Where structured concurrency came from | history | 65af5319d | text | ok |
| 20-async §20.6 Channels and the state owner | channel contract; unread values (#1312/#1347/#1362/#1363) | 65af5319d | 20-ledger checked; D/t/g/f1.ok, f2.ok (unread message destroyed with the channel's scope / after the child's group) | fixed (rule for unread values added) |
| 20-async §20.6 Several channels at once: SelectedReceiving | errors, rotation | 65af5319d | 20-select checked; std/async/channel.ok:163–210 | ok |
| 20-async §20.7 Fan-out, races and deadlines | Within/Before contract (#1335), void (#1295) | 65af5319d | 20-fanout, 20-deadline-void checked; e1 (Raced/FirstSuccessful/FutureCompletions over void), e2 AllFutures void refused | fixed ("one exception" → two exceptions) |
| 20-async §20.7 The first to finish: Raced and FirstSuccessful | #1339 | 65af5319d | 20-race checked | ok |
| 20-async §20.7 In the order they finish: FutureCompletions | | 65af5319d | 20-completions checked | ok |
| 20-async §20.7 A changing set of children: FutureGroup | | 65af5319d | 20-group checked | ok |
| 20-async §20.7 A body with its children: FutureScope | void children refused | 65af5319d | 20-scope checked; e3 message `FutureGroup and FutureScope do not supervise void futures…` | ok |
| 20-async §20.8 Waiting for each other | Event(true), Lock, Semaphore, Barrier, Atomic, Cancellation | 65af5319d | 20-lock/-semaphore/-barrier/-cancellation checked; std/async/*.ok constructors | fixed (Atomic was "the one place values change in place" though Cell does too; CAS needs comparable T, #1350) |
| 20-async §20.9 Resources across suspension | async destroy shielded; sync owner refused; defer await not shielded | 65af5319d | 20-lease checked; L08.cancel.final-defer-await-interrupted, cancel.final-async-destroy-shielded run as expected; call.rs message | fixed (defer await vs async destroy paragraph) |
| 20-async §20.9 What a future keeps, and for how long | borrow/child rules, end-of-program async destroy (#1367, #1314, #1346, #1354–#1360) | 65af5319d | 20-keeps checked; L08.shutdown.root-async-destroy-awaited; CHANGELOG 0.7.3–0.7.5 entries reviewed (sampled), no mechanism terms in text | ok |
| 20-async §20.10 Streams: for await | | 65af5319d | 20-stream checked | ok |
| 20-async §20.10 What in the standard library is async | counts; stale "rewrite planned for 0.7.0" | 65af5319d | grep std: 134 modules with async actions, 52 under http/ | fixed (count, stale plan removed) |
| 20-async §20.11 Async in roles, generics and tests | shape rule | 65af5319d | 20-shape-rejected, 20-store-tests checked | ok |
| 20-async §20.11 Async actions as values | | 65af5319d | 20-retry, 20-async-closure-rejected checked | ok |
| 20-async §20.11 Time in tests | ManualClock pending/advance | 65af5319d | 20-deadline-tests checked; std/testing/time.ok:24,73,85 | ok |
| 20-async §20.12 Worked examples: a pool and a pipeline | | 65af5319d | 20-pool checked | ok |
| 20-async §20.12 A pipeline with backpressure | | 65af5319d | 20-pipeline checked | ok |
| 20-async §20.13 Failures across tasks | lost failure | 65af5319d | 20-lost checked | ok |
| 20-async §20.13 When nothing can run | messages | 65af5319d | 20-stuck checked; sparrow-core/src/tasks.rs (both messages) | ok |
| 20-async §20.14 Okkama among other languages | table | 65af5319d | text | ok |
| 20-async §20.15 Limits | history refs | 65af5319d | all cited issues closed (gh) | ok |
| 20-async §20.16 What this design costs | size/scale claim | 65af5319d | owner rule: no engine numbers | fixed (moved to internals/20-async.{en,ru}.md, release 0.7.10) |
| 17–20 all | every cited issue's state | 65af5319d | `gh issue view` for 38 issues: all CLOSED; no "open/not yet" claim about a shipped item | ok |
| 17–20 EN/RU | code blocks, examples, numbers, issue refs, backticked text per section | 65af5319d | D/blocks.py (code blocks identical except comments), D/nums.py (only line-wrap differences); new/changed paragraphs written in both | ok |
| 21-processes §21.1 One door to the host | native decl `monotonic_clock`, symbol format, unregistered native failure text and status, `--ext` | 65af5319d | std/runtime/time.ok:15; `okkama run 21-unregistered.ok` → stderr `RuntimeError: Native symbol "bible/unregistered@1::vault_open/1" is not registered`, rc 1; build.py check 21- green | ok |
| 21-processes §21.2 What a native may take and return | ABI types, `any` only in diagnostics natives, no action values/defaults/variadics, 13 async natives in runtime/network, quoted decls | 65af5319d | `grep -c 'native async' std/runtime/network.ok` = 13; runtime/debug.ok, runtime/format.ok take `any`; scratch `okkama check`: "Native parameters cannot have default values", "cannot be variadic", "cannot accept action values" | ok |
| 21-processes §21.3 Native objects: handles | FileHandle/open/close decls, opacity (compare, map key, any, print), 21-handle example | 65af5319d | std/runtime/fs.ok:24,45,57; scratch check: "Cannot compare H and H: H is an opaque handle", "Map key type H is not a scalar key type", "Cannot initialize variable … any with H"; 21-handle example green | fixed (EN redundant "at the end of the run" removed; RU dropped a GC remark "без задержки на автоматическое освобождение памяти" absent from EN) |
| 21-processes §21.4 Authority is a value | DirectoryLocating has one action path(), no chdir, FileRoot quote, 21-directory example | 65af5319d | std/fs/directory.ok:37-40; std/os/directory.ok:21; std/fs/root.ok:30 quote; example green | ok |
| 21-processes §21.4.1 The environment and the clock | Environment API (text/int/boolean/list/maybe/membership/addition/difference), Timing role, IncompatibleClock, explicit domain, which std modules still make their own clock | 65af5319d | std/os/environment.ok:69-175; std/time/clock.ok:22,80,87,126-133; grep of `SystemClock()` in std: HTTP client, cookie jar, sessions take `clock is Timing = SystemClock()`, TlsClientHandshake/WebApplication have clock constructors, async/timeout `Within(…, clock)` has none; remaining own clocks: net/tcp.ok:224 (TcpConnecting race), os/port.ok:180 | fixed (stale list "HTTP client and its sessions, TLS, async/timeout, cookie jar make their own SystemClock()" replaced with the current exceptions; EN+RU) |
| 21-processes §21.5 Running other programs | Command/InheritedCommand/Process/Run/CommandCapture APIs, CommandFailed.exited, 1 MiB capture, streams() snippet | 65af5319d | std/os/command.ok:63,143; std/os/run.ok:1-14,72; inline L201/L232/L251 wrapped in scratch E/w/proc.ok: `okkama check` rc 0; proc_run.ok run prints `apple`/`pear` | ok |
| 21-processes §21.5.1 Process workers | value-only transfer, spawn diagnostic, failure as text, cancellation, output | 65af5319d | okkama-rs/crates/okkama-cli/tests/cli.rs:1134; scratch E/w/sp.ok, sp2.ok: `semantic error: spawn cannot transfer value of type P` / `… type any` (compile time); other paragraphs sampled against Chapter 20 only | fixed (claimed a runtime failure "before any process starts"; it is a compile-time refusal; EN+RU) |
| 21-processes §21.5.2 The program's own streams | stdout buffering (64 KiB blocks, flush points), Stdin lines/lenient/chunks | 65af5319d | okkama-rs okkama-runtime-core/src/stdout.rs:1-9,173 (BLOCK 64 KiB); std/io/stdout.ok:22-27; std/io/stdin.ok:18,20; inline L318 run with piped input prints upper-cased lines, `#` skipped | ok |
| 21-processes §21.5.3 Helper processes: ports | Port(command:, instances:, frame_limit), call overloads/defaults (30 s), PortFailure cases, dispatch to least-loaded helper, protocol doc, okkama-port serve; timing claim | 65af5319d | std/os/port.ok:66-191; docs/port-protocol.md exists; okkama-rs/crates/okkama-port/src/lib.rs:244; inline L338 wrapped (E/w/port.ok, port2.ok) `okkama check` rc 0 | fixed (added incompatible/unsupported/wrong_codec; `crashed` wording per source; removed "a few tens of microseconds" and "faster"; EN+RU) |
| 21-processes §21.5.4 Native extensions | imagekit snippets vs examples/extensions/imagekit, symbol names, --ext/--no-native, blade native flow, SDK on crates.io, greet sample end to end | 65af5319d | `okkama run --help`/`exec --help` list --ext/--no-native; `blade --help` run --no-native; docs/extensions.md:340-346 (0.1.0 on crates.io); built greet cdylib (E/w/greet) → `okkama ext declare` output identical to chapter; `run --ext` prints 42 / Hello, Okkama!; without --ext first line `RuntimeError: Native symbol "greet@0::add/2" is not registered`; greeting("") → `empty_name greet greet@0::greeting/1`; imagekit snippet `okkama check` rc 0 | fixed ("not on crates.io yet … v0.6.8" → published, `okkama-ext = "0.1.0"`; ext declare loads the library; removed speed/copy claims; EN+RU) |
| 21-processes §21.6 What an embedder can deny | group table, refusal text, unclassified refusal, Process workers | 65af5319d | okkama-rs/crates/sparrow-core/src/budget.rs:132-148,167-228,255,261,290 | fixed (Env row said "the local time zone": runtime/time_zone is pure; Env covers preferred languages and system certificates; EN+RU) |
| 21-processes §21.7 The command line keeps the user's authority | no --allow-read flag, comparisons | 65af5319d | `okkama help run`: no --allow-* flags | ok |
| 21-processes §21.8 Limits | consistency with 21.1–21.6 | 65af5319d | cross-read | ok |
| 21-processes §21.9 What this design costs | copy claim | 65af5319d | 0.7.10 CHANGELOG #1300 (extension byte views) | fixed ("costs copies" → "can cost copies"; EN+RU) |
| 22-stdlib §22.1 Why a library needs a style | historical 0.5.3 figures (537 modules) kept as history | 65af5319d | historical statement, #352 closed | ok |
| 22-stdlib §22.2 The reference: json | ParsedJson/root/maybe/pretty, JsonError cases, 128 depth; 22-json example | 65af5319d | std/json.ok:56,72,490,554; example green | ok |
| 22-stdlib §22.3 Objects are mechanisms, not records | caps Captured/Bytes/Head/Calendar/Bounds, Sorted, days_until, AcceptedContentCodings.preference | 65af5319d | grep std: os/command_capture.ok, http/message.ok, calendar.ok, regex/range.ok, collections/ordering.ok, time/date.ok, http/negotiation.ok | ok |
| 22-stdlib §22.4 Flat, short, one way | client.get = response(Request(url:)), FileMode.appending, Status/StatusCode/other, DaysBetween/Crc32/FileEncoding; historical Utf8Arguments snippet | 65af5319d | std/http/client.ok:173-180, 15-18; std/fs/file.ok:135; std/http/status.ok; inline L120 is marked history in text (module no longer exists) | ok |
| 22-stdlib §22.5 Readable and efficient | rules only | 65af5319d | no timing numbers | ok |
| 22-stdlib §22.6 Explicit authority, no global state | "twenty signatures" with clock default, exceptions | 65af5319d | `grep -rn 'Timing = SystemClock()' std` = 20 (jwt, client, cookie_jar, server, websocket_client, logging/named, mail, time/clock Now, time/zone Today, web/around AccessLog, web/session) | fixed (list completed; stale "HTTP and TLS constructors make their own clock" → TcpConnecting and Port; EN+RU) |
| 22-stdlib §22.7 Failures and asynchrony | FileError in fs/error, FileFailure, File.lock would_block → Maybe.none, InvalidStatus.named | 65af5319d | std/fs/error.ok:18-35; std/fs/file.ok:168-175; std/http/status.ok | ok |
| 22-stdlib §22.8 Tests | process description | 65af5319d | sampled | ok |
| 22-stdlib §22.9 Scope | module counts | 65af5319d | `find std -name '*.ok' | wc -l` = 506; files importing encoding/utf = 149, collections/sequence = 116 | fixed (150/499/115 → 149/506/116; EN+RU) |
| 22-stdlib §22.10 Reading like json, everywhere | Missing* errors per source, tables() | 65af5319d | url/query.ok, toml/*.ok, plist/*.ok, csv.ok, os/environment.ok | ok |
| 22-stdlib §22.11 Whole or in pieces | ReadUntilEnd/Copy (64 KiB), JsonItems/JsonLines, ByteSource, IncompleteWrite.after | 65af5319d | std/io/transfer.ok:11-34,92-98; std/json.ok; std/io/stream.ok | ok |
| 22-stdlib §22.12 okkama man | page sections, synopsis sample, Json.int narrowing, builtin pages, --format | 65af5319d | `okkama man --no-pager json` sections NAME/VERSION/SYNOPSIS/DESCRIPTION/PUBLIC API/ERRORS; `man json Json.int`, `man string slice` work; `man --help` | fixed (SYNOPSIS sample did not match the page; now its first lines; EN+RU) |
| 22-stdlib §22.13 Other libraries, other answers | comparison prose | 65af5319d | no API claims beyond §22.4/22.6 | ok |
| 22-stdlib §22.14 What the style costs | 406 renames (historical), module count | 65af5319d | — | fixed ("499 modules" → "five hundred"; EN+RU) |
| 22-stdlib §22.15 Codecs | Base64Encoded/Decoded, alphabets, InvalidBase64/InvalidUtf8.at; timing figures | 65af5319d | std/encoding/*.ok | fixed (removed 0.5.8 µs/ms/s figures; EN+RU) |
| 22-stdlib §22.16 Time zones | Zone, TimeZoneDatabaseVersion 2026c, MissingLocalTime, Fold.later; 22-zones | 65af5319d | std/time/zone.ok:12,20,266; example green | ok |
| 22-stdlib §22.17 The families on tasks | intro | 65af5319d | — | ok |
| 22-stdlib §22.17 Tables: csv | CsvRecords/CsvString/InvalidCsv; 22-csv | 65af5319d | example green; std/csv.ok | ok |
| 22-stdlib §22.17 Addresses: url | 22-url | 65af5319d | example green | ok |
| 22-stdlib §22.17 Bytes | 22-bytes | 65af5319d | example green | ok |
| 22-stdlib §22.17 Configuration: toml | TomlInfinity/TomlNaN/InvalidToml; 22-toml | 65af5319d | example green; std/toml/*.ok | ok |
| 22-stdlib §22.17 Documents: xml | 22-xml | 65af5319d | example green | ok |
| 22-stdlib §22.17 Identifiers and media types | Uuid5/Uuid4s, Standard/SystemMediaTypes; 22-ids | 65af5319d | example green; std/uuid/generation.ok, std/mime/types.ok | ok |
| 22-stdlib §22.17 Numbers | accurate_sum; 22-numbers | 65af5319d | example green; std/math/aggregate.ok | ok |
| 22-stdlib §22.17 Secrets: crypto | PasswordCheck, SecretBytes, AuthenticationFailed; 22-crypto | 65af5319d | example green; ParsedPrivateKey not quoted in chapter | ok |
| 22-stdlib §22.17 Packing | CompressionLimitExceeded, UnsafeArchivePath; 22-packing | 65af5319d | example green | ok |
| 22-stdlib §22.17 Languages | MessageCatalog, CollatedString/UnavailableCollation; 22-locale | 65af5319d | example green | ok |
| 22-stdlib §22.17 Settings and logs | LayeredSettings, Logger default StderrLogs, drain ≤2 s, limit 1 MiB, LogWriting.drain; 22-config | 65af5319d | std/logging/logger.ok:39-43; std/logging.ok:26-45; std/logging/stream.ok:109-130; example green | fixed (dropped "now"/"теперь"; RU host-buffer sentence and EPIPE aligned with EN) |
| 22-stdlib §22.17 The network's formats | MailMessage, IpNetwork; 22-net | 65af5319d | example green | ok |
| 23-cli §23.1 What a tool owes its user | conventions; opening transcript | 65af5319d | scratch E/w/tally: `okkama run main.ok --top 2 notes.txt` prints the three lines shown | ok |
| 23-cli §23.2 The command line as data | CliCommand/Option/Flag/Operand, invocation/usage/completion, typed readers, UndeclaredCliName, cli/arguments | 65af5319d | std/cli/command.ok:767-865,870-885 (typed readers throw `CliFailure.detailed(-1, text, "--NAME: expected an integer")`); CliCommand snippet = examples/tally/tool.ok:105-114 | fixed ("CliFailure naming the argument's index" → message names the option; EN+RU) |
| 23-cli §23.3 The tool | tally/tool walkthrough | 65af5319d | 23-tally, 23-tally-tests green | ok |
| 23-cli §23.4 Deciding, then printing | main snippet, 23-tally | 65af5319d | scratch main.ok with the snippet runs; example green | ok |
| 23-cli §23.5 Failures at the edge | did-you-mean (#1403 pt 2), --colour, CliFailure taken apart, FileError answer | 65af5319d | std/cli/command.ok:22-28,1128,1177,1184-1220; before fix `tally -top 5` printed `tally: CliFailure.detailed(0, "-top", …)` contrary to the text | fixed (examples/tally/tool.ok destructures `CliFailure.detailed`; now `tally: -top: unknown short option; did you mean --top?`, `--colour` → `unknown option`; 23-tally-tests asserts exact lines + new did-you-mean test; FileError answer reworded; EN+RU) |
| 23-cli §23.6 Testing a tool without a terminal | Given/Sources, ProcessArguments(arguments:) | 65af5319d | 23-tally-tests green (6 tests); std/cli/arguments.ok | ok |
| 23-cli §23.7 Input: whole or streamed | strictness, lenient, 4096 args / 1 MiB, ArgumentLimitExceeded; 23-filter | 65af5319d | std/cli/arguments.ok:8,22-27; example green | ok |
| 23-cli §23.8 Output for people and for programs | DetectedTerminalCapabilities; 23-output | 65af5319d | example green | ok |
| 23-cli §23.9 Changing files safely | FileEntry.move, TemporaryFile/Directory, text().replace, Interruption snippet, status 130 | 65af5319d | std/fs/file.ok:62,76; std/os/signal.ok:24-31,148; scratch E/w/interrupt.ok `okkama check` rc 0, runs | ok |
| 23-cli §23.10 Configuration and the environment | InvalidEnvironmentValue, settings()/SettingKey; 23-settings | 65af5319d | std/os/environment.ok:296-312; example green | ok |
| 23-cli §23.11 Growing: subcommands | 23-subcommands | 65af5319d | example green (child command required / unknown child command) | ok |
| 23-cli §23.12 Shipping it | usage width 80, completion, `okkama build -o`, FILE.spb.map, exec stacks with/without map (#1403) | 65af5319d | `okkama build --help` (map paths "relative to the current directory"); scratch E/w/build: build writes fail.spb.map (`file 0 … project fail.ok`), `okkama exec` shows source line + stack, without map `at Picker.pick` / `at main` only | fixed (map paths "relative to the project" → "to the directory the build ran in"; EN+RU) |
| 23-cli §23.13 What the design costs | performance claim | 65af5319d | — | fixed (removed "fast enough for megabytes"; EN+RU) |
| 24-web §24.1 What a service is made of | route table checks (duplicate shape, 405 Allow, HEAD) | 65af5319d | std/web/routing.ok:61-63 | ok |
| 24-web §24.2 The service | notes/api walkthrough | 65af5319d | 24-notes-tests green | fixed (RU cross-refs said 25.9/25.8 instead of 24.9/24.8) |
| 24-web §24.3 Endpoints | request.json limit → 413/415/400/422, InvalidReply for 204 with body | 65af5319d | std/web/request.ok:15,172-247,654; scratch E/w/reply.ok → `InvalidReply.because("status 204 cannot carry a body")` (InvalidReply is declared in web/internal/reply.ok) | ok |
| 24-web §24.4 Lists come in pages | keyset paging; cost wording | 65af5319d | 24-notes-tests "a page links to the next one until the end" | fixed (cost comparisons reworded as rows read; EN+RU) |
| 24-web §24.5 Failures become statuses | problem details body, 500 Connection: close, TimedOut → 503 | 65af5319d | std/web/testing.ok:40-48; CHANGELOG #1269 | ok |
| 24-web §24.6 Exception scopes | StoreRefusals snippet | 65af5319d | inline L201 identical to examples/notes/api.ok:140-152 (checked via 24-notes-tests) | ok |
| 24-web §24.7 Code around endpoints | WebApplication(logger:) log from exchange report (#1281), end field cut/reset/dropped, statuses, AccessLog; WebRequest.route() (#1268); 24-guarded-tests | 65af5319d | std/web/app.ok:63-104; std/web/request.ok:81,530-542; CHANGELOG 0.7.7 #1281 and #1268; example green | ok |
| 24-web §24.8 State shared between requests | Atomic compare_and_replace | 65af5319d | notes/api.ok via example | ok |
| 24-web §24.9 A database behind the role | PostgresStore, DbPool/PoolOptions wiring snippet | 65af5319d | inline L396 identical to examples/24-postgres-wiring.ok (green) | fixed ("thousandth page costs", "pays little" reworded; EN+RU) |
| 24-web §24.10 Testing without a network | WebTestClient errors (#1269): 500 + the five errors | 65af5319d | std/web/testing.ok:40-48,153-173; example green | ok |
| 24-web §24.11 Running it | listen until SIGTERM/SIGINT, 10 s drain, IP literal, TLS listen | 65af5319d | std/web/app.ok:1-13,130-140,435; inline L469 = example's NotesService API (checked by 24-notes-tests imports) | ok |
| 24-web §24.12 What the design costs | performance claims | 65af5319d | — | fixed (removed "invisible for a few thousand notes" and "async costs a little per request"; EN+RU) |
| 21–24 EN/RU agreement | every code block, example/figure list, issue numbers, numbers in prose | 65af5319d | scripted diff: code blocks identical except translated comments; examples, headings, cited issues equal; numbers equal (6.7/6,7, 4,096/4096) | ok |
| 21–24 cited issues | #1081 #1083 #122 #130 #132 #134 #136 #140 #141 #196 #197 #202 #221 #329 #352 #465 #512 #638 | 65af5319d | `gh issue view` → all CLOSED; no chapter claims any of them is open | ok |
| 21–24 brief items not quoted | `okkama check` regex (#1221), `okkama lint` (#1195, #1336–#1338), `okkama run -t` order (#1280), `fmt --check` (#1198), ParsedPrivateKey | 65af5319d | grep of chapters: not mentioned (only `okkama fmt` as a name in §22.5) | ok (n/a) |
| 25-patterns §25.1 What a pattern is | prose only (history, citations); claims about Okkama (no inheritance/null/mutable field/global state/getter syntax) | 65af5319d | grammar/keywords (token.rs), F/t/setv.ok -> "Field "n" cannot be assigned after construction…" | ok |
| 25-patterns §25.2 Behaviour by composition + Composite + Strategy | examples 25-flags, 25-composite, 25-strategy; printed output block; Cell in one sync action | 65af5319d | `OKKAMA_BIBLE_CHECK_FILTER=25- build.py --check` all 17 checked, rc 0; output block = 25-flags.expected | ok |
| 25-patterns §25.3 Change as a value + Builder + Typestate + Memento | examples 25-pipeline/options/typestate/typestate-rejected/undo; quoted diagnostics (field assign, Cell field); Cell API value()/replace(); "named arguments in any order (12.4)"; RU ref to Order | 65af5319d | check.stmt.rs:342, registry.rs:3232; std/cell.ok:42,47; 25-typestate-rejected.expected; RU said "раздел 26.3" | fixed (RU 26.3 -> 25.3) |
| 25-patterns §25.4 Refusals have names | 25-refusals; "Object Failure cannot do Error" diag; "a `Program` failure" (no such type in std/compiler) | 65af5319d | registry.rs:3033; grep `enum Program` in std/compiler: none; F/t/catchall.ok (`catch e is Error`) | fixed (EN+RU: "a panic such as a broken invariant"; "panics and runtime errors") |
| 25-patterns §25.5 Dependencies are roles + Decide, then do | 25-signup-tests, 25-decide; successor-return diagnostic text | 65af5319d | registry.rs:2875 exact text; build.py --check ok | ok |
| 25-patterns §25.6 A table of cases | 25-postage-tests; quoted FAIL report blocks; test.case naming `postage/50 g`; `--filter TEST/CASE` | 65af5319d | F/t/tfail.ok and F/t/tcase.ok output matches the format; `okkama run --help` (--filter TEST/CASE) | ok |
| 25-patterns §25.7 Resources belong to scopes | 25-section output (begin/end order, row -1 refusal, row 4 unreached) | 65af5319d | 25-section.expected | ok |
| 25-patterns §25.8 Absence is a type | 25-edge | 65af5319d | build.py --check | ok |
| 25-patterns §25.9 Shared state has one owner | 25-owner, 25-shared-rejected diag; Cell cannot enter async | 65af5319d | 25-shared-rejected.expected; F/t/cellasync.ok -> "A Cell cannot be used in an async action…" | ok |
| 25-patterns §25.10 Anti-patterns refused | every diagnostic in the table grepped in compiler source | 65af5319d | stmt.rs:168,246,342,374; call.rs:1557,1954; registry.rs:3033,3232; variants.rs:1116 | ok |
| 25-patterns §25.11 Anti-patterns allowed | judgement prose; "reads better and runs faster" (speed claim) | 65af5319d | owner rule 2026-12-12 (no timing claims) | fixed (EN+RU: speed claim removed) |
| 25-patterns §25.12 A refactoring | 25-before, 25-after same output | 65af5319d | build.py --check | ok |
| 25-patterns §25.13 Classic catalogue | section cross-refs (25.2/25.3/25.5/14.5/ch12/ch16/ch20) | 65af5319d | F/refs.py against heading index | ok |
| 25-patterns §25.14 What patterns cost | once let, Atomic, owning task as the only escapes | 65af5319d | std/cell.ok; ch13.13 | ok |
| 26-among §26.1 Rules side by side | Okkama column only (Maybe, successors+Cell, no inheritance, roles, caps 12.8, typed errors+panics, destroy/defer, unbounded int, structured async+process workers) | 65af5319d | F/t/guards.ok (unbounded 0x literal), refs | ok |
| 26-among §26.2-26.5 Java/Kotlin/Go/Rust | Okkama claims only (no null, nominal roles 14.2, lazy future, memory vs resources 11.1) | 65af5319d | ch20.1 lazy (20-lazy example), refs.py | ok |
| 26-among §26.6 Haskell | "asks for every declaration to be annotated" (fields/consts infer from initializer) | 65af5319d | a-grammar has_decl `has x = 1;`, parser/decl.rs:849 const type optional | fixed (EN+RU: parameters and result of every action) |
| 26-among §26.7 OCaml | "literal patterns and guards have not (27.2)" | 65af5319d | #1241/#1242 CLOSED COMPLETED; CHANGELOG 0.7.9; F/t/guards.ok runs | fixed (EN+RU: came in 0.7.9) |
| 26-among §26.8-26.13 Python..TypeScript | Okkama claims only (float finite 5.5, errors not in signature 10.19, caps, no downcast 14.3, future starts at first await) | 65af5319d | refs.py; ch20.1 | ok |
| 26-among §26.14 A port | 26-port output vs prose (ada 1000 in map, updated map); Java block is illustrative (not run) | 65af5319d | build.py --check (26-) ok | ok |
| 26-among §26.15 What the comparison shows | "a standard library being rewritten" vs ch22 (reviewed in place, 0.5.4, #352) | 65af5319d | ch22 lines 17-27, 295-302 | fixed (EN+RU) |
| 27-road §intro | "state after November 2026, when written" | 65af5319d | — | fixed (EN+RU: December 2026, checked against 0.7.10) |
| 27-road §27.1 Closed + What writing found | every issue state (#145-#154, #210-#216, #231, #233, #256-#258, #743, #754, #756; #146/#213 declined) | 65af5319d | `gh issue view N --json state,stateReason`: all CLOSED; #146,#213,#148 NOT_PLANNED | ok |
| 27-road §27.2 Missing from the language | #287/#288/#1241/#1242 closed and shipped; nothing left open | 65af5319d | gh: CLOSED COMPLETED; CHANGELOG 0.7.9 | fixed (EN+RU: says no intended feature is missing in 0.7.10) |
| 27-road §27.3 Library and tools | "std is to be rewritten"; #260/#261/#131/#329/#339 closed; TAP absent; set addition returns role; blade no registry; authority per group | 65af5319d | `okkama run --help` (--report human/json/junit); std/collections/set.ok:58; `blade --help`; ch21.8 | fixed (opening: reviewed #352, not "to be rewritten"); items ok |
| 27-road §27.4 Open questions | any opaque; no Maybe combinators; #148 declined; no generic actions (grammar); sync-for-async rule | 65af5319d | grep and_then std: none; parser action_decl has no generics; #148 NOT_PLANNED | ok |
| 27-road §27.5 Costs accepted | partial constructor binding found at run time; catch e is Error; enum order | 65af5319d | F/t/partial.ok -> RuntimeError "field b was not initialized"; F/t/catchall.ok prints 7; ch16 l.82 (#289 map keys sort by declaration order) | fixed (EN+RU: enum order except map-key declaration order) |
| 27-road §27.6 Road ahead | "implementation is being rebuilt … how fast"; "issues in 27.2" (none open now) | 65af5319d | 0.7.10 = end of active engineering (protocol.md) | fixed (EN+RU) |
| a-grammar §A.1 Lexical | keywords vs lexer; reserved words; INT hex/bin exact (#1433); octal message (#968) | 65af5319d | lexer/mod.rs:18,503-557; F/t/guards.ok prints 9223372036854775808 and 2^64; RU literals block was truncated after `| "```` (raw string, endl, CHAR, ESCAPE, BOOL lost) | fixed (RU block restored from EN) |
| a-grammar §A.2 Modules and declarations (+Objects, Caps, Roles/fakes/enums, Tests/natives, Generic params) | module_item, hidden const, const_decl, main rules, #1436 | 65af5319d | parser/decl.rs:40-130,849; F/t/mainvoid.ok -> "The module entry point must be declared `main() is int`."; F/t/nomain.ok run -> "Program requires main() declaration", check -> ok | fixed (EN+RU: main result message, no-main note #1436); rest sampled from parser, ok |
| a-grammar §A.3 Statements | match arms with guards (#1242), literal subpatterns (#1241), else-after-cases, catch no guard, stub `...` (#1402) | 65af5319d | parser/stmt.rs:374-376, 463-505, 110-126; F/t/guards.ok, catchguard.ok, constpat.ok ("Constant … cannot be rebound by a pattern"), floatpat.ok ("Float patterns are not supported"), stubcase.ok/stublet.ok (syntax errors) | fixed (EN+RU: new match_arm/else_arm productions and notes; catch guard note) |
| a-grammar §A.4 Expressions | precedence table, functional ops, try?/try! (sampled) | 65af5319d | builtin.rs/parser expr.rs (sampled, not exhaustive) | ok (sampled) |
| a-grammar §A.5 Types | type productions (sampled) | 65af5319d | parser/types.rs (sampled) | ok (sampled) |
| b-builtins §intro | Order/Cursor imports named (#952) | 65af5319d | F/t/o1.ok -> "…add `import "compare" take Order;`" | ok |
| b-builtins §B.1 Numbers | table vs analysis/check/builtin.rs signature(); byte+byte=int; rat(n) error; conversions | 65af5319d | builtin.rs:178-350; F/t/bytes.ok (300), bsample.ok, r1.ok | ok |
| b-builtins §B.2 bool and char | char has code/order/string, no less (#953) | 65af5319d | F/t/c1.ok -> "Type "char" has no builtin action "less"" | ok |
| b-builtins §B.3 string | all 21 string builtins and less/less_or_equal | 65af5319d | builtin.rs:228-268 | ok |
| b-builtins §B.4 Arrays | 15 array builtins, casts, `-`; equality refusal for roles/any (0.7.9 #1348-#1352) | 65af5319d | builtin.rs:178-217; F/t/rolecontains.ok, roleminus.ok, anyc.ok -> "Cannot compare …" | fixed (EN+RU: note that contains/index_of/- refuse non-comparable elements) |
| b-builtins §B.5 Maps | size/has/keys/values; `m - [...]` by key | 65af5319d | builtin.rs:218-227; bsample.ok | ok |
| b-builtins §B.6 Future | done/cancel/cancelled | 65af5319d | builtin.rs Future arms | ok |
| b-builtins §B.7 Conversion functions | string("s"), char('a'), rat(a,b) | 65af5319d | bsample.ok, r1.ok | ok |
| c-stdlib (whole) | std index regenerated with `build.py --std-index`; prose version/counts | 65af5319d | data/std-index.json: 464 modules unchanged, version 0.7.4 -> "okkama 0.7.9" (binary label), 1 summary changed (crypto/key_format); man listing 506 modules, 42 internal | fixed (EN+RU: 0.6.2 -> 0.7.10, 38 -> 42 internal, 464 public) |
| d-glossary (all entries) | every § reference resolved; terms vs rules (equality, roles, caps, successors, stubs, guards); EN/RU term set | 65af5319d | F/refs.py (all targets exist); RU merges field+has (ok) | fixed (EN+RU: added guard, stub; any and role reference "do not compare with ==") |
| inline snippets | none extracted for this group | 65af5319d | scratchpad/r080/bible/inline has no 25/26/27/a/b/c/d files | ok |
| 11-resources §11.3 (coordinator) | `defer await` and cancellation: the text said the wait holds "cancellation included" | 65af5319d | conformance `L08.cancel.final-defer-await-interrupted` (a cancellation interrupts a final `defer await`); 20.9 says the same | fixed (EN, RU) |
| whole book | `build.py --check` after all edits | 65af5319d | 258 examples checked, exit 0 | ok |
| whole book | HTML and PDF editions rebuilt (`build.py --check --pdf`, image okkama-bible-pdf) | 65af5319d | see the commit | ok |
