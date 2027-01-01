<!-- written by `okkama agents init`, okkama 0.13.0-dev -->
# Working on this Okkama project

This project is written in Okkama, a new language: do not infer its syntax or idioms from other languages.
The installed toolchain teaches it, offline (`okkama agents` is the entry page). The guides are long: `--index` lists a
guide's steps, each fits one tool call and names the next. Run one command per call; a clipped text was not read.

## Read before writing code

- `okkama agents language --index` — syntax and semantics; read its steps in order (sections 1-8);
- `okkama agents workflow` — the commands, Blade projects, how to run every test.

Before you propose a design or a verdict (design, coding, refactoring, tests, module boundaries, review), read
`okkama agents idioms` in full, then open those that apply: `okkama agents idioms OI-NNN`.

## Then by task

- writing or changing code: `okkama agents style --index`;
- changing behaviour (objects, contracts, effects, failures, tests): `okkama agents design --index`;
- adding, moving or splitting files and modules: `okkama agents layout --index`;
- using the standard library: `okkama man -k QUERY`, `okkama man MODULE [NAME]`; `okkama agents std --index` is the map.

A trivial edit needs only the workflow. `okkama agents evaluate` is only for an explicit request to evaluate or compare designs.

## Every change

1. `okkama check FILE.ok` until no error is left.
2. `okkama fmt -w FILE.ok`.
3. `okkama lint FILE.ok`, then fix what it reports.
4. `okkama run -t FILE.ok` for every module that has tests: it runs the named file's tests, not those of the
   modules it imports. In a Blade project `blade test` runs every test of the project.

## Before you deliver

- any substantive change or review: go through `okkama agents idioms --checklist`;
- a change of behaviour: go through `okkama agents design --checklist`;
- a change of files or modules: go through `okkama agents layout --checklist`.

## Rules of thumb

- Objects answer by behaviour and never hand out their fields; values are immutable (a change is a successor).
- Roles, not inheritance; small objects; errors are enums of your own, never sentinel values.
- No free functions, no `while`, no `+=`.
- Use std before writing a helper of your own.

This file was written by okkama 0.13.0-dev; `okkama agents init --check` tells whether it is current.
