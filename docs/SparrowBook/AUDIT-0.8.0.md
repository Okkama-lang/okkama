# The Sparrow Book: audit for 0.8.0 (#1428)

Candidate: release/0710 HEAD `65af5319d` (binaries report 0.7.9: the version bump is not in this commit).
Toolchain: `cargo build --release -p okkama-cli -p sparrow-cli -p blade-cli` into `okkama-work/t-080-sparrow`;
`T=…/t-080-sparrow/release`. Probe programs: `gen.py` straight-line `.spa` probes (scratchpad, not committed);
each probe ran with the JIT and with `SPARROW_CORE_INTERPRET=1`, and the two outputs were identical everywhere.

Since the book's last edit (`bc89d08f0`, #1402) `okkama-rs/crates/okkama-sparrow` has no commits; SPB stays 20
(`codec.rs:23`, the instruction-set fingerprint test pins `(20, …)` at `codec.rs:689`). 0.7.10 changed only how
Sparrow runs code (float groups #1184, literal sharing #1222, background/speculative codegen #1404/#1442, collector
work #1183/#1185/#1186), so the changes below are corrections of older text plus chapter 17.

| Document / section | What was checked | SHA | Evidence | Outcome |
|---|---|---|---|---|
| Intro | SPB version, "runs it as machine code" | 65af5319d | `codec.rs:23` VERSION = 20; `sparrow --help` "SPB 20 is supported"; `sparrow-core/src/lib.rs` doc: two engines (JIT, interpreter #1120) | fixed: names the interpreter; "0.7.9 and 0.7.10" |
| 1 Tools | every command line | 65af5319d | `sparrow-cli/src/main.rs` HELP_BODY; all ten examples assemble/disassemble/check/run; `okkama build`, `okkama exec` of p.ok print 8 | ok |
| 1 Tools | round trip claim | 65af5319d | for each example: `--assemble` → `--disassemble -o` → `--assemble`, `cmp` equal (10/10) | ok |
| 1 Tools | exit status | 65af5319d | main returning 300: `main() must return an int in 0..255, got 300`, exit 1 (`okkama-runtime-core/src/failure.rs:104`) | fixed: added; budgets, `--ext`, `--no-native`, `--stats`, `sparrow FILE.spb` added |
| 2 hello | output | 65af5319d | `build.py --check`: hello ok | ok |
| 3 File shape | declaration syntax | 65af5319d | `asm.rs` `program()` 701–850 | fixed: `builtin` on role/object, `variant` declaration added |
| 3 File shape | disassembly order | 65af5319d | `asm.rs` `disassemble()` 187–318: types, enums, roles, objects, variants, handles, caps, globals, functions, entry/tests, unimplemented | fixed: variants and globals were missing |
| 3 File shape | global `data` syntax | 65af5319d | `const NAMES = ["a","b"]` → `global g0 t1 f3 data array 2 str "a" str "b"` | ok; size claim reworded (no cost claim) |
| 3 File shape | `unimplemented` line, launch warning | 65af5319d | `...` in g.ok → `unimplemented "g.ok" 10`, stderr `unimplemented at "g.ok" line 10`, body `panic` with that text | ok |
| 3 File shape | consecutive indices | 65af5319d | `asm.rs` line tests: "expected t0, found t1" | ok |
| 4 Types | type keywords | 65af5319d | `asm.rs` `print_type`, `parse_type` | ok; column marked "(JIT)" since the interpreter keeps words |
| 5 Functions | registers, numbering, fall-off, naming | 65af5319d | probe: `execution falls off the end of the code`; p.ok disassembly `Point.new#0`, `Point.twice` | ok |
| 6 Arithmetic | factorial output | 65af5319d | build.py --check | ok |
| 6 Arithmetic | "integer operations never overflow" | 65af5319d | probe shl2: `int.shl 1, 63` = −9223372036854775808; `(2^65) & 1` fails `Bitwise operand is outside signed-64 range`; shift count −1/70 fails `Shift count must be in 0..63`; Bible 05-numbers "Bits: a 64-bit window" | fixed: bitwise ops on the 64-bit word explained |
| 6 Arithmetic | int.mod, rat.new zero | 65af5319d | probe: −7 mod 2 = −1; mod 0 `Modulo by zero`; rat.new 1/0 `Division by zero` | ok |
| 6 Arithmetic | float failures | 65af5319d | probes: max+max, 10^400 pow `Float value must contain a finite number`; 1/0 `Division by zero`; mod 0 `Modulo by zero`; sqrt(−1) `Can't take sqrt of -1` | fixed: added |
| 7 Control flow | fibonacci, edge-move semantics | 65af5319d | build.py --check (55); `verify.rs` target(): a register assigned twice by one transfer is refused | ok |
| 8 Strings | lengths in scalars, escapes, str.fn | 65af5319d | probe strs: len "héllo wörld" 11, find "ö" 7, upper, repeat, find missing −1, slice, chomp; `asm.rs` quote() escapes `\r` too | fixed: `\r`, −1 of find |
| 9 Objects | shapes example, variant rules | 65af5319d | build.py --check (17); `verify.rs` 141–157 (own plain object per case); `sparrow-core/src/contracts.rs:565` (consecutive cases at load) | ok |
| 10 Collections | example, lookup edges, map order | 65af5319d | build.py --check (88); probe mapkeys `a,b,c`; arr.get 9 of 4 `Array index out of bounds` | ok |
| 10 Collections | `arr.concat` "allocates once" | 65af5319d | protocol: no cost claims | fixed: reworded to semantics |
| 11 Calls | closures example, natives, intrinsics | 65af5319d | build.py --check (42); `typing.rs` 1281–1287 native signature check; `--native-capabilities` in help | ok |
| 12 Failures | errors example | 65af5319d | build.py --check (7) | ok |
| 12 Failures | rejection without `jmp @7` | 65af5319d | errors.spa with 2 removed and renumbered: `Sparrow assembly line 0: Sparrow @main instruction 2: register r2 may be read before it is written` | ok (byte for byte) |
| 13 Resources | resources example | 65af5319d | build.py --check (`closing data.txt`) | ok |
| 14 Async | tasks example, `main` async | 65af5319d | build.py --check (11) | ok |
| 15 Tests | testing example, fresh runtime | 65af5319d | build.py --check; `sparrow-core/src/lib.rs:652` "Each test runs on a fresh runtime" | ok |
| 16 Verifier | type error text | 65af5319d | typeerr.spa: `… instruction 2: r1 has type str, expected int` | ok (byte for byte) |
| 16 Verifier | undef stub rule | 65af5319d | probe: read of a stub refused (`may hold the stub of undef`); read on the `true` side of a `false` guard accepted | ok |
| 16 Verifier | handlers sorted/disjoint, entry rules | 65af5319d | probes: `handlers must be sorted and disjoint`; `entry @main takes parameters`; `typing.rs:1289` int result | ok |
| 16 Verifier | memory bounds, security model | 65af5319d | `codec.rs` MAX_FILE_BYTES / MAX_DECODED_BYTES, `verify.rs:660`, `liveness.rs:14`; `docs/security-model.md` exists | ok |
| 17 How Sparrow runs it | "there is no interpreter" | 65af5319d | `sparrow-core/src/interp.rs` (#1120); `SPARROW_CORE_INTERPRET=1` in `sparrow --help`; all examples equal on both engines | fixed: rewritten |
| 17 | "handlers cost nothing" | 65af5319d | protocol: no performance claims | fixed: removed |
| 17 | float groups, literal sharing, background codegen | 65af5319d | `jit/float_group.rs` doc (#1184), `literals.rs` doc (#1222), `jit/background.rs` and `jit.rs:165` (#1147, default 1 compile thread) | fixed: described as behaviour, no figures |
| 18 Reference | instruction list, opcodes, operand order | 65af5319d | generated by build.py from `lib.rs` `instructions!` (144 rows); `git diff` of generated books empty before edits | ok |
| 18 Reference | `rat.part` result | 65af5319d | `typing.rs` RatPart defines int; probe −3/2 → −3 and 2 | fixed (was "as a str") |
| 18 Reference | byte shifts | 65af5319d | `okkama-runtime-core/src/scalar.rs:5` "both right-shift spellings zero-fill", count 0..7; probe 128 shr 1 = 64; byte.shl by 8 fails `Shift count must be in 0..7` | fixed (was "arithmetic shift right") |
| 18 Reference | int bitwise, float failures, worker.spawn `direct`, move renames | 65af5319d | probes above; `sparrow-core/src/worker.rs:130`; `typing.rs` Move | fixed |
| 18 Reference | `str.concat_n`, `arr.concat` cost wording | 65af5319d | `typing.rs` StrConcatN needs ≥ 2 parts | fixed: cost wording removed, arity added |
| 18 Reference | remaining descriptions | 65af5319d | sampled by probe: int.mod, int.shr, int.ushr, sign, byte.from (with and without context), range.new/part, map.get, map.keys, arr.get, arr.replace, str.len/slice/chomp/fn, bits, trap (6 codes), unreachable, panic; the rest checked by reading `typing.rs`, not run | ok |
