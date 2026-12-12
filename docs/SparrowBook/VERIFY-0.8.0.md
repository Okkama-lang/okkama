# The Sparrow Book: independent verification for 0.8.0

Candidate `release/080`, `sparrow` and `okkama` built in `okkama-work/t-080-vbooks`. `build.py --check` is green (10 examples).
EN and RU sources have the same 82 paragraphs and the same code and numbers in each.

| Chapter | Claims checked | Evidence | Verdict |
|---|---|---|---|
| Intro | SPB 20, runtime named Tweed, two engines | `sparrow --help` ("SPB 20 is supported"), `SPARROW_CORE_INTERPRET` in help | text fixed: "0.7.9, 0.7.10 and 0.8.0" (EN, RU) |
| 1 Tools | every command line, budgets, `--ext`, `--no-native`, `--stats`, `--native-capabilities`, `sparrow FILE.spb`, `okkama exec`, exit status 0..255 and the 300 message | `sparrow --help`, runs | ok |
| 2 hello | output | `build.py --check` | ok |
| 3 File shape | table order, `unimplemented` line, `global` data | stub program of the Okkama Book 18.7 prints the three warnings | ok |
| 4 Types | keywords | assembler accepts every example | ok |
| 5 Functions | fall-off, naming | examples | ok |
| 6 Arithmetic | `int.mod`/`rat.new` zero, float failures, bitwise range, shift counts | Okkama probes: `Modulo by zero`, `Division by zero`, `Can't take sqrt of -1`, `Shift count must be in 0..7` | ok |
| 7 Control flow | edge moves | fibonacci example | ok |
| 8 Strings | `find` gives -1 | Okkama `find` else path | ok |
| 9 Objects | obj/role/variant instructions | shapes example | ok |
| 10 Collections | builders, lookup edges | collections example | ok |
| 11 Calls | closures, natives, intrinsics | closures example, `--native-capabilities` | ok |
| 12 Failures | handlers, catch, the quoted verifier text | removing the `jmp` of errors.spa gives `register r2 may be read before it is written` | ok |
| 13 Resources | region instructions | resources example | ok |
| 14 Async | cold futures, `main` may be async | tasks example, `spawn` program exits 42 | ok |
| 15 Tests | `sparrow test`, `okkama build -t` | testing example | ok |
| 16 Verifier | quoted type error | e4.spa gives `r1 has type str, expected int`; `docs/security-model.md` exists | ok |
| 17 How it runs | JIT, interpreter switch, budgets | `sparrow --help` | ok (internals not independently measured) |
| 18 Reference | generated from the codec | `build.py --check` | ok |

No findings. The only fix is the version sentence.
