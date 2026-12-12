# The Okkama Book


**A complete guide to the Okkama programming language**

Edition: 19 July 2026 — Okkama 1.0 implementation line
Companion documents (okkama-docs): `docs/okkama-spec-11072026.md` (language
specification), `docs/okkama-grammar-1.0.md` (EBNF grammar),
`docs/okkama-llm-context-1.0.md` (code-generation context pack). Where any of
them disagrees with the implementation, the implementation is right.

This book is a textbook. It teaches the language from first principles,
explains *why* Okkama is shaped the way it is, and walks through every part of
the language: its philosophy, types, objects, roles, and constructs. Where the
book and the implementation disagree, the implementation is right: the
compiler and runtime in `okkama-rs/crates/`, the standard library in `std/`,
and the executable conformance cases in `conformance/cases/`.

## Rust toolchain commands

```sh
okkama run test.ok
okkama build test.ok -o out.spb
sparrow out.spb
```

`run` executes source on Sparrow (JIT) by default, including inline tests
with `run -t`. Sparrow is the only Okkama engine (#584); the IR interpreter
was removed, and the JVM backend was removed in 0.6.0 (#585;
0.5.8 is the last release with it).

`okkama repl` is an interactive session (#588). Enter statements, expressions,
declarations (`object`, `enum`, `role`) or imports; a trailing expression's
value is printed:

```text
okkama> let total = 40
okkama> total + 2
42 (int)
```

- **One live session.** Variables keep their values between inputs, and only
  the new input runs: earlier side effects never repeat.
- **Real ownership lifetimes.** A variable that owns a resource keeps it alive.
  The resource is destroyed once, by the usual rules, when the variable is
  rebound or no longer kept, and on `:reset` or exit, in reverse creation order.
- **Not kept between inputs:** closures and Futures.
- **Rejected declarations.** A declaration that would change how earlier values
  are owned (for example a new type with a `destroy` doing a role an existing
  object holds) is rejected; `:reset` starts afresh.
- **Commands:** `:vars`, `:decls`, `:reset`, `:help`, `:quit`.
- **Terminal input:** the arrows move the cursor and walk the history
  (`~/.okkama_history`), and Ctrl-R searches it. Without a terminal, stdin is
  read line by line, so scripts can be piped in.
`build` emits Sparrow
bytecode, the only target; the `sparrow` binary runs `.spb` on the Sparrow runtime (its current
version, since 0.6.0, is called Tweed). `sparrow check out.spb` verifies without execution.
See the [Rust implementation guide](../okkama-rs/README.md) for building the
tools and current runtime coverage.

Sparrow can bound a run, for untrusted programs or services (`okkama exec`,
`okkama run`, `sparrow run`). Every budget is
off by default and costs nothing then:

```sh
okkama exec --max-steps 100000000 --max-memory 256M --timeout 5 app.spb
```

- `--max-steps N` counts function entries and loop iterations.
- `--max-memory SIZE` (bytes, or `K`/`M`/`G`) bounds the memory the process
  holds beyond the start of the run — the Sparrow heap, big integers, strings and
  collections — and the machine stack, so deep recursion that outgrows it
  ends with the same memory report.
- `--max-output SIZE` bounds what the program writes to stdout and stderr.
- `--timeout SECONDS` interrupts the run after that much wall-clock time, also
  while it awaits.

Running out ends the program with exit status 1 and `Execution budget
exhausted: steps` (`memory`, `output`) or `Execution interrupted`. It is not a
failure of the program: `catch` does not see it and `destroy` does not run. A
long sort stops for the timeout and the memory budget, and PBKDF2 for the
timeout; another single native operation (a long BigInt division, an Argon2
hash) finishes first, but with `--timeout` the command line ends the run at
most a second after the time is up. A BigInt product that cannot fit is
refused before it is computed.

---

## Table of Contents

**Part I — Philosophy and First Steps**
1. Why Okkama
2. A First Program
3. Lexical Structure

**Part II — Values and Types**
4. The Type System at a Glance
5. Numbers: `int`, `float`, `rat`, and `byte`
6. Strings and Characters
7. Booleans and the Absence of Null
8. Arrays, Maps, and Ranges
9. The Top Type `any`
10. Builtin Value Behavior

**Part III — Expressions and Statements**
11. Expressions
12. Statements and Control Flow
13. Functional Collection Operations
14. Failure: `throw`, `panic`, `try`/`catch`
15. `defer`

**Part IV — Objects**
16. Objects and Fields
17. Constructors
18. Actions
19. Successor Actions and Immutability
20. Ownership, Scope, and `destroy`
21. Lexical Scope Boundaries

**Part V — Abstraction**
22. Roles
23. Role Fakes and Testing
24. Enums
25. Generic Type Parameters

**Part VI — Programs in the Large**
26. Modules and Imports
27. The Native Runtime Boundary (Overview)
28. Debugging and Diagnostics
29. What Okkama Deliberately Leaves Out
30. Design Patterns: Composition over Inheritance
31. The Road Ahead: Designed and Planned Features

**Appendices**
A. Reserved and Removed Words
B. Implementation Status
C. Quick Reference Card

---

# Part I — Philosophy and First Steps

## Chapter 1. Why Okkama

Okkama is a statically typed object language built around four ideas:

```text
Objects expose behavior, not state.
Object state is declared with has.
Objects are immutable after construction.
State changes are represented by successor objects.
```

If you have read *Elegant Objects* by Yegor Bugayenko, this list will feel
familiar. Okkama is not merely *influenced* by Elegant Objects — it takes the
EO discipline that in Java or C# must be enforced by convention and code
review, and turns it into language rules that the runtime checks for you.

### 1.1 The Elegant Objects heritage

The mapping between EO principles and Okkama language features is direct:

| Elegant Objects principle | Okkama language rule |
|---|---|
| Never use `null` | There is no `null`, `none`, or `nil`. The words are reserved errors. |
| No getters and setters | Fields are private, always. External field access is a compile-time error. There is no setter syntax at all. |
| Objects are immutable | Fields can only be bound during construction. After that, no mutation. |
| State change returns a new object | Successor actions (`is ^Type`) return a new object with staged updates. |
| No inheritance | There is no `extends`, `isa`, `super`, `abstract`, or `protected`. Composition and decoration are the tools. |
| Interfaces everywhere | Roles are nominal contracts, implemented explicitly with `does`. |
| Fake objects instead of mocks | Roles carry their own test-only `fake` block, so every contract ships with its reference test double. |
| Constructors bind and validate | Constructors bind fields and check invariants with `confirm ... else throw`. |
| Fail fast | `confirm` asserts invariants; failure without `else` panics, while `else throw` raises a typed error. There is no partial or "best effort" result. |
| Objects manage resources | `destroy` blocks run deterministically when an owning scope exits — not when a garbage collector feels like it. |

The consequence is a language where the "right" object-oriented style is not a
matter of taste; it is the only style the compiler and runtime accept.

### 1.2 What Okkama refuses to have

Okkama is defined as much by what it removes as by what it provides:

- **No null.** A missing value is a design error, not a runtime state. Where
  other languages return null, Okkama panics, or the API is designed so the
  question does not arise (for example, map indexing takes an explicit
  `else` fallback).
- **No truthiness.** Conditions require real `bool` values. `if 1 { ... }` is
  a compile-time error, not a convenience.
- **No inheritance.** Behavior is shared through roles (contracts) and
  composition (holding other objects in fields), never through parent classes.
- **No implicit conversions.** `1 == 1.0` is an error: `int` and `float` are
  distinct runtime categories. `byte(1) == 1` is an error too. Numeric
  widening happens only where arithmetic explicitly defines promotion.
- **No mutable variables on objects.** `has` is the only way to declare object
  state, and it is fixed at construction.
- **No hidden state changes.** An action that "changes" state must say so in
  its signature (`is ^Type`) and the caller must use the result. Discarding a
  successor is an error.

### 1.3 The current implementation

The implementation is written in Rust. The compiler parses every source
file, expands its imports and checks the whole program before any code runs:
undeclared names and types, type mismatches, duplicate names, role
conformance, unused successors and misplaced statements are rejected at this
stage (Chapter 28.2). Only checks that depend on values — an index out of
range, a failed `confirm`, a conversion that does not fit — are left for run
time. The checked program is compiled to bytecode and runs on Sparrow, the
Okkama runtime, with a JIT compiler. A native provider layer connects the
language to the host operating system through a strictly portable ABI
(Chapter 27). Conformance cases under `conformance/cases/` pin the language's
behaviour as executable programs with their expected output.

Run a program with:

```sh
okkama run program.ok [program arguments...]
okkama run toaster/pets/*.ok [program arguments...]
```

When several existing `.ok` paths are supplied before the program arguments,
they form one module. Every file is parsed separately, so imports remain
file-local, while object, role, enum, native, and `main` declarations share one
module declaration space. All files must declare exactly the same module name
and version, and the combined module may declare at most one `main`.

---

## Chapter 2. A First Program

### 2.1 Modules and `main`

Every Okkama source file starts with a module declaration, and every
executable module declares `main`:

```okkama
module app v1.0.0;

main() is int {
    42;
}
```

Rules to remember:

- The `module` declaration must be the first thing in the file.
- The module name is one or more lowercase identifiers separated by `/`
  (`app`, `money/cash`).
- The version is optional (`module app;`); when present it must be spelled
  `vMAJOR.MINOR.PATCH`. Modules of a blade project declare none: their
  version is set in `blade.toml`.
- Executable modules must declare `main()`. Library modules may omit it.
- Only *declarations* are allowed at module scope: objects, roles, enums,
  constants, native declarations, test blocks, module-level caps and the
  entry point `main`. Every other action belongs to an object (`Only main()
  may be declared at module scope.`), and there are no top-level executable
  statements.

The entry point must be exactly `main() is int` or `async main() is int`,
with no parameters. Its result is the process exit status: `0` means success,
and `1..255` are application-defined error codes. Use `return 0;` or a final
`0;` for successful completion. The CLI does not print the result.

The ordinary implicit last-statement result still works: the example above
exits with status `42`. Missing results, other value types and integers outside
`0..255` are errors; there is no automatic zero or byte truncation.
An explicit return, including one inside a loop, still runs the reached
`defer` expressions and owned-object `destroy` blocks. The CLI exits only after
task and native-resource shutdown; cleanup failures are reported as failures.
The `-t` runner does not execute `main` and keeps its own test status.
An ordinary object method named `main` can declare another result type.

Actions may use `return expression;` to exit early. Without it, the last
statement's value remains the result in actions, `main`, branches and blocks.

### 2.2 A real program

```okkama
module app v1.0.0;

object Bottle {
    has opened is bool = false;

    Bottle() {}

    open() is ^Bottle {
        confirm !opened;
        ^opened = true;
    }

    is_open() is bool {
        opened;
    }
}

main() is int {
    let bottle = Bottle();
    let opened = bottle.open();
    opened.is_open();   // true
    return 0;
}
```

Everything essential about Okkama is already visible here:

- `has opened is bool = false;` declares private state with a default.
- `Bottle() {}` — every object must declare at least one explicit
  constructor; nothing is generated from fields.
- `open() is ^Bottle` declares a **successor action**: it does not mutate the
  bottle, it returns a *new* `Bottle` whose `opened` field is `true`.
- `confirm !opened;` fails fast if the bottle is already open.
- `bottle` itself is never changed. `bottle.is_open()` would still be `false`.

### 2.3 Comments

Okkama supports line comments and (non-nesting) block comments:

```okkama
// a line comment runs to the end of the line

/* a block comment
   may span lines */
```

---

## Chapter 3. Lexical Structure

### 3.1 Identifiers

Identifier rules depend on their syntactic position; names are case-sensitive:

- **Local bindings** (`let`, `for`, `catch`) accept `[A-Za-z_][A-Za-z0-9_]*`:
  `let USER_NAME="sdfdf";` is valid, as are `A` and `UserName`. Uppercase
  spelling does not create a constant or change binding behavior.
- **Lowercase identifiers** (`name`, `total_cents`, `_private_local`) name
  fields, parameters, actions, and module path segments. The
  pattern is `[a-z_][a-zA-Z0-9_]*`.
- **Type names** (`Cash`, `Bottle`, `InvoiceStatus`) start with an uppercase
  letter: `[A-Z][a-zA-Z0-9_]*`. They name objects, roles, enums, generic
  parameters, and native object types.

Reserved keywords cannot be used as ordinary identifiers even when their
lexeme has a valid lowercase shape. Module path segments and action labels are
contextual namespaces, so unambiguous forms such as `module test/more`, action
`is(...)`, `assertions.is(...)`, and action `has(...)` are valid. In an object
body, `has(` starts that action while `has field is T;` declares state.
Built-in forms such as
`value.last()`, `test.ok()`, and `Role.fake()` follow the same contextual rule.
Removed and deferred reserved words are rejected everywhere, with one
exception: `none` is accepted as an enum case name, so `Maybe.none`,
`Presence.none` and a case of your own such as `Choice.none` all work. It is
never a standalone absence literal.

Action names have one additional guard: `with` and every `with_*` spelling
are forbidden in declarations and member calls. `withdrawal` is unrelated and
remains legal. This blocks the conventional copy-setter API at the source
boundary; fluent builders disguised as other verbs are rejected during API
design review.

### 3.2 Literals

The runtime-supported literals are:

````okkama
10          // int
3.14        // float
1.5e-3      // float, with an exponent
"hello"     // string
```raw "text" \n remains raw``` // string
'x'         // char
true        // bool
false       // bool
````

String literals support the escape sequences `\n` (newline), `\r` (carriage
return), `\t` (tab), `\"` (double quote), `\\` (backslash) and `\u{H}` — the
Unicode scalar value with 1 to 6 hexadecimal digits, such as `"\u{1b}[1m"` or
`"\u{e9}"`. Character literals support `\n`, `\r`, `\t`, `\'`, `\\` and
`\u{H}`, and must contain exactly
one character *after* escape decoding. An escaped quote does not terminate its literal. Unknown escapes and
a trailing lone backslash are lexer errors.

Three backticks provide a fenced raw spelling for the same `string` type:

````okkama
let document = ```
{
    "name": "Ada",
    "escaped-looking": "\n"
}
```;
````

Everything between the delimiters is retained exactly. Quotes, backslashes,
comment-looking text, indentation and line endings — a CRLF or a lone CR
included (#310) — have no special treatment.
There is no interpolation, escape processing, dedenting, trimming or fence
modifier. The first following three-backtick sequence closes the literal, so
that exact sequence cannot occur inside this initial form. One or two
backticks outside a fence and a missing closing fence are lexer errors.

There is no decimal literal and no built-in decimal type. A literal with a
decimal point or an exponent is a `float` (binary64); exact arithmetic uses
`rat` (Chapter 5), and the standard library has a `Decimal` object for money
and similar values.

There is **no byte literal** — bytes are constructed with the checked call
`byte(value)` (Chapter 5) — and **no regex literal**: portable regular
expressions are implemented as an ordinary stdlib object over plain string
patterns (`Regex("[a-z]+")`, Chapter 31.3), never as lexer syntax.

### 3.3 Reserved and removed words

The following words and symbols are not valid Okkama 1.0 syntax and exist
only so the parser can produce clear errors:

```text
null none nil isa super abstract protected with finally ? ?? ?. **
```

`none` remains usable as an enum case name (§3.1). Words such as `var`,
`mutable` or `optional` are not reserved; they are ordinary identifiers.

Additionally, every action/member spelling matching `with_*` is a parse error;
this is an action-name rule rather than a general identifier reservation.

`destroy` is *not* reserved in this sense — it is the object lifecycle block
keyword. Appendix A has the full picture.

---

# Part II — Values and Types

## Chapter 4. The Type System at a Glance

Okkama is statically typed with **nominal** typing for objects and roles, and
strict category checking for built-in values: `int`, `float`, `rat` and
`byte` never mix, and the compiler rejects every place where they would. The public type
spellings you can write in source are:

```okkama
int          // integer
byte         // integer restricted to 0..255, a distinct category
float        // floating point
string       // Unicode text
char         // a single character
bool         // true / false
any          // the explicit top type (opaque transport)
@int         // array of int         (@T in general)
@byte        // array of byte — the raw binary sequence type
%string:int  // map from string to int (%K:V in general)
Cash         // a concrete object type
Package      // a role type
Box<int>     // an applied generic type
^Cash        // a successor type: "returns a new Cash"
```

Types appear at *typed boundaries*: `let x is T = ...`, `has field is T`,
constructor and action parameters, action return types, and `catch` clauses.
The compiler validates every annotation *reference* before execution
(undeclared type names and wrong generic arity are semantic errors, even in
code that never runs), and it checks every typed boundary the same way:
element types of collections, overload selection and generic inference are
all decided before the program starts, so a value of the wrong type is a
compile-time error. Run time keeps only the checks that depend on a value,
such as an index out of range or a number that does not fit a `byte`.

Key properties of the type system:

- **No implicit numeric unification.** `int`, `float`, `rat`, and `byte` are
  distinct categories. Nothing ever silently converts between them.
- **No subtype hierarchy between objects.** A concrete object type is
  compatible with a role type only when the object explicitly declares
  `does Role`.
- **`any` is a boundary, not an escape hatch.** Values crossing into `any`
  become opaque (Chapter 9).
- **Inference is local and exact.** Untyped `let x = expr;` gives `x` the
  exact static type of `expr`. Generic inference (Chapter 25) solves exact
  equations and fails rather than widening.

## Chapter 5. Numbers: `int`, `float`, `rat`, and `byte`

### 5.1 `int` and `float`

Integers and floats are written as ordinary literals (`42`, `3.14`). An
exponent makes a float, with or without a fraction: `1e5` is `100000.0`,
`1.5e-3` is `0.0015`, `2E+10` is `20000000000.0`; `_` separates digits in the
exponent as elsewhere (`1_000e1_0`). The value is the nearest binary64, and a
literal must be one: `1e400` (not finite) and `1e-400` (not zero, but it would
round to `0.0`) are compile errors. `1.e5` stays a member access on `1`, and
there is no hexadecimal float. The arithmetic operators are `+ - * / %`.
Rules:

- `-`, `*`, `/`, `%` require numeric operands;
- both operands must have the **same** numeric category: types never mix.
  `1 + 1.5`, `1 + 1 / 2` and `byte(2) + 3` are compile errors; convert
  explicitly (`1.float()`, `1.rat()`, `byte(2).int()`);
- `+`, `-`, `*` and `%` give `int` for `int`, `rat` for `rat` and `float` for
  `float`; two `byte` operands give `int`;
- `/` gives `float` for `float` and the exact `rat` for integer operands,
  including `6 / 2`;
- division and modulo by zero are runtime errors.

Numeric and scalar conversions are explicit builtin actions:

- `int.float()` returns a `float`, rounding to binary64 precision;
- `float.int()` truncates toward zero and returns `int`;
- `int.byte()` checks `0..255`; `float.byte()` first truncates toward zero,
  then performs the same range check;
- `byte.int()` returns an ordinary `int`;
- `int.string()`, `float.string()`, and `byte.string()` return canonical
  numeric text; an integral float therefore renders without a `.0` suffix;
- `bool.string()` returns `"true"` or `"false"` (before 0.4.1 it was `"1"`/`"0"`).

These actions take no arguments and never introduce implicit conversion at a
typed boundary. A failed byte conversion is a runtime error.

### 5.1.1 Scalar casts and array casts `@T(...)`

Use `T(value)` for one primitive value and `@T(...)` for an immutable array.
The supported targets are `int`, `float`, `byte`, and `string`; a scalar
cast also has `char`:

```okkama
let label is string = string(101);        // "101"
let whole is int = int(-3.9);             // -3
let packet = @byte(122, 11, 22);           // @byte
let singleton = @byte(112);               // one-element @byte
let empty = @byte();                      // typed empty @byte
let labels = @string(101, byte(2), true);  // ["101", "2", "true"]
```

Numeric targets accept `int`, `byte`, `float`, and `rat`. Integer casts
truncate toward zero. `int` is arbitrary-precision, so `int(...)` of an
`int`, a `byte` or a `rat` is exact at any size:
`int(100000000000000000000000000000 / 3)` is
`33333333333333333333333333333`. Only a `float` source is checked against
the signed-64 range: `int(1e30)` fails (#309). `byte(...)` checks
`0..255`: `byte(255.9)` is 255 and `byte(-0.5)` is 0. Float casts round to
finite binary64 and can lose integer precision. String casts accept
numeric primitives, bool (`"true"`/`"false"`), char and string; rational text
is canonical. `char(value)` accepts an `int` code point or a `char`: `char(65)`
is `'A'`, and a value outside `0..0x10FFFF` or a surrogate is a runtime error.
There is no `@char(...)`; `'A'.code()` goes back to `int`.

An empty `@byte()` also provides exact `T = byte` evidence to a generic
constructor accepting `@T`; inference does not require a first element.

Scalar calls require exactly one positional argument. Array casts accept any
number, including zero, and retain the exact element type even without an
annotation. Neither form accepts named arguments. Array casts accept `name...`
from arrays and variadic bindings, including multiple spreads in any position:
`@byte(0, nums..., 255, other...)`. Scalar casts remain fixed-shape.
Call shape is checked before operands evaluate. Operands evaluate once,
left-to-right, followed by conversions in that order. A failed conversion
returns no partial array and suppresses the enclosing call; diagnostics name
the one-based argument index. Already performed operand effects are not rolled
back. Failures use the runtime type-error channel, not nominal `Error` values.

`int("101")` does not parse text; `@byte("abc")` does not encode text;
`@byte([1, 2])` does not spread arrays. Ranges are not expanded, `any` is not
unboxed, and object methods are not invoked. Existing cast methods share these
rules, including range checks; byte also supports `.float()`. Ordinary literals
and typed boundaries retain strict type checks without implicit casts.
Bare primitive calls take precedence over same-named locals; native declarations
cannot reuse these four names. Member methods retain ordinary action dispatch.
The two-argument `rat(numerator, denominator)` constructor is unchanged.

Run primitive-casts.ok (okkama-docs `examples/primitive-casts.ok`) for a complete example.
The [specification](okkama-spec-11072026.md#661-primitive-cast-calls-and-array-casts)
has the full conversion table; the compiler's behaviour described here is the
reference where they differ.

### 5.2 `rat` — an exact rational

`rat` is an immutable arbitrary-precision fraction. `rat(numerator,
denominator)` accepts exactly two `int`/`byte` operands, reduces them by their
greatest common divisor, keeps the denominator positive, and rejects zero
denominators. Thus `rat(2, 6)` and `rat(1, 3)` have one canonical value.

Integer division produces `rat`, so `(1 / 3 + 2 / 3).string()` is exactly
`"1"`. Arithmetic, equality and ordering combine `rat` only with `rat`:
`1 / 2 + 1`, `1 / 2 < 1` and `1 / 2 + 0.5` are errors until the other operand
is converted (`1.rat()`, `(1 / 2).float()`).

`rat.string()` returns canonical `n/d` text (or just `n` for denominator
one), `.int()` truncates toward zero, `.byte()` truncates and checks `0..255`,
and `.float()` is the explicit lossy boundary. `.numerator()` and
`.denominator()` return the parts of the canonical form as `int`s (the
denominator is positive); an `int` holds any of them exactly.

`int.rat()` and `byte.rat()` are exact conversions from integer categories.
`float.rat()` explicitly rationalizes the float's canonical decimal value
(`0.125.rat()` is `1/8`); it does not expose an IEEE-754 storage fraction.
These conversions are required when strict equality needs aligned categories:
`1 / 2 + 1 / 2 == 1.rat()`.

### 5.3 `byte` — a checked octet

`byte` is a distinct integer-like value whose range is exactly `0..255`. It
exists for binary data — file contents, network payloads, raw paths — and it
is deliberately *not* a small `int`:

```okkama
let zero is byte = byte(0);
let maximum is byte = byte(255);
let payload is @byte = @byte(0, 127, maximum);
```

- Explicit `byte(value)` accepts `int`, `byte`, `float`, and `rat`:
  truncate toward zero, then check `0..255`. An existing byte is preserved.
  `@byte(...)` constructs an immutable array with the same conversions.
- There is no implicit narrowing, modulo wrapping, saturation, or byte literal
  syntax. `byte(256)` fails.
- `byte` is a numeric category of its own: it does not satisfy `int`, and
  `int` does not satisfy `byte`. There is no `number` umbrella type that
  covers them all.
- Arithmetic takes two `byte` operands, and the *result* is never `byte`:
  `+ - * %` give `int` and `/` gives the exact `rat`; unary `-` gives `int`.
  So byte arithmetic can never silently overflow within `0..255`; the result
  simply becomes an ordinary number and must be re-checked with `byte(...)`
  if you want a byte back. Bitwise operators keep `byte` (5.4).
- Numeric categories never mix (#230): `byte(2) + 3`, `byte(2) / 2` and
  `byte(2) + 1.5` are compile errors. Convert one side explicitly:
  `byte(2).int() + 3`.
- Equality and ordering are exact-category too: `byte(1) == 1` and
  `byte(1) < 2` are compile errors; `byte(1) < byte(2)` is `true`.
- A `byte` is neither an array index nor a range bound — convert it:
  `xs[b.int()]`, `0..b.int()`. A `byte` is not a **map key** either
  (`%byte:V` is a compile error; decision D-007).

`@byte` is an ordinary immutable typed array of bytes — the language's raw
binary sequence. It is not a mutable buffer and not a second string type.

### 5.4 Bitwise operations and mask literals

`&`, `|`, `^`, `~`, `<<`, `>>`, and `>>>` operate on fixed-width words:
signed 64-bit `int` or unsigned 8-bit `byte`. Binary `& | ^` require matching
categories; all bitwise operators preserve the left operand's category.
Mixing `byte` and `int` requires explicit `byte(...)` or `.int()` conversion.
Other categories are rejected; ordinary arithmetic promotion does not apply.

A shift count must be `int`, in `0..63` for `int` or `0..7` for `byte`.
Out-of-range counts fail rather than wrapping or being masked. `>>` preserves
the sign of an `int`; `>>>` fills with zeros. Both right shifts fill with
zeros for `byte`. `<<` discards bits shifted out of the word. The result is
still signed for `int`: `-1 >>> 0` is `-1`, and `1 << 63` is
`-9223372036854775808`. `~0` is `int(-1)`; `~byte(0)` is `byte(255)`.

Literals `0b1010_0011` and `0xFF` have type `int`; either prefix accepts
uppercase letters too. They are nonnegative exact values of any width, like
decimal literals (`0x8000_0000_0000_0000` is 2^63); `_` is allowed only
between digits. Bitwise `int` operands must fit signed 64-bit range, so
`0x8000_0000_0000_0000 & 1` fails at run time. These rules do not redefine overflow for ordinary arithmetic.

```okkama
let enabled = 0b1010 | (1 << 2);        // 14
let cleared = enabled & ~(1 << 2);     // 10
let toggled = enabled ^ (1 << 2);      // 10
let present = (enabled & (1 << 2)) != 0;
let shifted = -1 >>> 1;                // 9223372036854775807
let rotated = byte(128).rotate_left(1); // byte(1)
```

The immutable `int`/`byte` methods `bit_count()`, `leading_zeros()`, and
`trailing_zeros()` return `int`. For zero, both zero counters return the word
width. `rotate_left(count)`, `rotate_right(count)`, `reverse_bits()`, and
`swap_bytes()` preserve the receiver's category. Rotations validate counts
like shifts. `swap_bytes()` reverses eight bytes for `int` and leaves `byte`
unchanged. Arguments are positional only; the receiver is never modified.

See Section 11.1 for precedence and evaluation, and the
[bitwise guide (Russian)](bitwise-guide.md) for the complete contract.

## Chapter 6. Strings and Characters

`string` is immutable Unicode text; `char` is a distinct single-character
value. They are separate categories: `'a' == "a"` is a compile-time error.

Strings concatenate with `+`, and only with other strings:

```okkama
"foo" + "bar";   // "foobar"
"n = " + 1;      // compile-time error: no implicit stringification
```

There is no string repetition operator (`"ab".repeat(3)` is an action) and
no interpolation in 1.0.

Portable builtin behaviors are available on every string (Chapter 10):

```okkama
"héllo".length();      // 5 — counts Unicode code points, not bytes
"hello".slice(1, 3);   // "el" — end-exclusive, code-point indexed
"a,b,".split(",");     // ["a", "b", ""]
"banana".replace("na", "NA");       // "baNANA"
"banana".replace_first("na", "NA"); // "baNAna"
["red", "green"].join(","); // "red,green"
"okkama.ok".ends_with(".ok");        // true; also contains, starts_with
"мир и мир".find_last("мир");        // Maybe.some(6): a code point index
"Straße".upper();                    // "STRASSE": full Unicode case, no locale
```

Case that depends on the language, such as the Turkish dotted and dotless i,
is `LocalizedCase(text:, locale:)` from `locale/case`, with `lower()`,
`upper()` and `title()`.

A `char` is one code point. `"Жук".characters()` is the `@char` of a string,
`letter.code()` its code point, `letter.string()` (or `string(letter)`) its
text, and `char(1046)` the character back — a value outside the Unicode scalar
values (above `0x10FFFF` or a surrogate) is a runtime error:

```okkama
for "Жук".characters() -> letter {
    out.writeln(letter.string() + " " + letter.code().string());
}
```

Text meets binary data only through explicit, fallible conversion at the
native boundary (for example `runtime/fs.path_encode(string) is @byte`);
nothing decodes bytes into text implicitly.

## Chapter 7. Booleans and the Absence of Null

`true` and `false` are the two `bool` values, represented distinctly at
runtime — `true == 1` is an error.

**There is no truthiness.** Every condition — `if`, `match` against bool
logic, `confirm`, the operands of `!`, `&&`, `||`, postfix `if` — requires an
actual `bool`. Numbers, strings, collections, ranges, and objects are never
implicitly converted.

**There is no null.** No `null`, no `nil`, no `?.` chaining and no value that
silently stands for "nothing". Absence is an explicit, typed decision:

- a value that may be absent has type `Maybe<T>` (`some(value)` or `none`);
  a field that may also be *missing* — "not sent" in a JSON PATCH — has type
  `Presence<T>` (`some`, `none`, `missing`). Both are ordinary enums
  (Chapter 24) and must be opened before use:
  `user.nickname() else "anonymous"`;
- a missing map key is a runtime error unless you write an `else` fallback:
  `prices["missing"] else 0;`
- a failed lookup or invalid state is expressed by throwing an error enum,
  caught by a typed `catch` (Chapter 14); `try?` turns a thrown
  error into `Maybe.none` where absence is the honest answer;
- "not yet computed" is modeled with objects and roles, not sentinel values.

An empty string, `0`, `false` and an empty collection are present values;
nothing converts to "absent" implicitly.

Some runtime operations may internally produce an *undefined* result (for
example an `if` without `else` whose condition is false). User code cannot
spell or store that value; it is not a language-level null.

## Chapter 8. Arrays, Maps, and Ranges

### 8.1 Arrays

```okkama
let xs = [1, 2, 3];
let typed is @int = [1, 2, 3,];   // trailing comma allowed
let empty = [];
```

- Arrays are immutable values.
- `@T` at a typed boundary validates every element recursively.
- Indexing uses brackets and `int` indexes (a `byte` is converted
  explicitly, `xs[b.int()]`):
  `[10, 20, 30][1]` is `20`. Out-of-bounds indexing is a runtime error unless
  an `else` fallback is present: `xs[9] else 0;`
- Ranges expand inside array literals: `[0, 2..=4, 9]` is `[0, 2, 3, 4, 9]`.

### 8.2 Maps

Map literals use **brackets**, not braces, and the keys are *expressions*:

```okkama
let prices is %string:int = ["apple": 120, "pear": 140];
let empty_map = [:];
```

- `[]` is always the empty array; `[:]` is always the empty map.
- `%K:V` means keys of type `K`, values of type `V`, validated recursively.
- **There is no implicit string-key shorthand.** `[name: "Alex"]` looks up
  the *variable* `name`; write `["name": "Alex"]` for a string key.
- Missing keys are runtime errors unless an `else` fallback is given:
  `prices["fig"] else 0;`
- A literal names each key once (#954). Keys the compiler can compute —
  literals, operators over them, `rat(…)`, constants — that are one map key
  are a compile-time error: `["a": 1, "a": 2]` and `[rat(1, 2): 1, 2 / 4: 2]`
  do not compile. Other keys are checked when the literal is built: all its
  keys and values are evaluated once, left to right, and then equal keys
  (by the map's own key equality, so `0.0` and `-0.0`, or two equal value
  objects, are one key) fail with `RuntimeError: Duplicate key in map literal`.
  An explicit `m + ["a": 2]` still replaces: that is an update, not a literal.
- Map keys are scalar values or value objects. Keys cannot be `any` or `byte`
  (decision D-007: `Map key type byte is not a scalar key type`). A `byte`
  may still be a field of a key object. Map *values* may be any type
  including `any`.
- A `rat` key is its exact, reduced value: `rat(1, 2)`, `rat(2, 4)` and
  `2 / 4` are one key, and `keys()` orders rat keys by value. Numeric
  categories never mix, so `%rat:int` takes no `int` key — write `1.rat()`
  (#296).
- A **value object** is a key when every field is a scalar (`byte`
  included), a plain enum or another such object, and it has no `destroy`
  block and no capabilities. A plain enum is one without payloads, type
  parameters or `is Error`; an enum with payloads cannot be a key, directly or
  as a field, even when the case in hand has no payload. Objects are immutable, so a key compares by its fields
  exactly like `==`, and `keys()` orders object keys field by field in
  declaration order:

  ```okkama
  object Card {
      has rank is int;
      has suit is Suit;
      Card(rank is int, suit is Suit) { self.rank = rank; self.suit = suit; }
  }

  let seen is %Card:int = [Card(10, Suit.hearts): 1];
  seen[Card(10, Suit.hearts)] else 0;   // 1: an equal Card is the same key
  ```

  A type that is not a key is named with its reason: `Map key type Tagged
  cannot be a key: field "tags" is @string`.
- A **type parameter** can be a key too. `%T:V` anywhere in a generic object
  (a field, a signature, a body) or a literal keyed by a `T` value makes `T` a
  *key parameter*: every specialization must pass a key type, and a parameter
  passed on to a key parameter (`Wrap<U> { has inner is Index<U>; }`) is one
  as well. The compiler checks it:

  ```okkama
  object Index<T> {
      has entries is %T:int;
      Index() { let empty is %T:int = [:]; entries = empty; }
  }

  let words is Index<string> = Index();   // a string is a key
  let lists is Index<@int> = Index();     // compile error
  ```

  The error names the parameter: `Generic parameter "T" for object "Index"
  is a map key: Map key type @int is not a scalar key type`. The standard
  library's `KeyedSet<T>` (`collections/set`) and `KeyedFrequencies<T>`
  (`collections/frequencies`) are built this way: logarithmic membership and
  counting, traversal in key order. `OrderedSet` and `Frequencies` take any
  `T` with equality, arrays included, and search linearly.

### 8.2a `+` and `-` on collections

Arrays and maps of exactly the same type combine with `+` and `-`:

```okkama
let all = [1, 2] + [3] + [4, 5];          // [1, 2, 3, 4, 5]
let rest = [1, 2, 3, 2] - [2];            // [1, 3]: every equal element goes
let merged = ["a": 1] + ["a": 2, "b": 3]; // ["a": 2, "b": 3]: the right value wins
let kept = merged - ["a": 0];             // ["b": 3]: keys of the right map go
```

- Both operands must have the same type: `@int + @@int`, `@int + %string:int`
  and `@int + @string` are compile errors. An untagged empty literal (`[]`,
  `[:]`) takes the other operand's type.
- `a + b + c` is one operation: the result is allocated once for the sum of
  the parts, never through intermediate arrays or maps. `(a - b) - c` removes
  the elements (or keys) of `b` and `c` in one pass; `a - (b - c)` keeps its
  grouping.
- `-` on arrays compares elements deeply (`==`), so arrays holding `any`
  cannot be subtracted. `-` on maps removes keys and ignores the right map's
  values.
- To append one element, concatenate a one-element array: `items + [item]`.

### 8.3 Typed collection identity

Every array and map has an exact element type, and the compiler knows it.
Once a collection crosses a declared `@T`/`%K:V` boundary, it carries that
type — and even an **empty** result of `slice`/`keys`/`values` keeps its true
element type: an empty slice of an `@int` is still an `@int` and cannot
become an `@string`. An untagged empty literal (`[]`, `[:]`) has no
contradictory evidence and may cross any compatible explicit boundary; that
first boundary establishes its type.

### 8.4 Ranges

```okkama
1..5     // exclusive: 1, 2, 3, 4
1..=5    // inclusive: 1, 2, 3, 4, 5
```

- Bounds must be `int`; a `byte` bound is converted explicitly
  (`0..b.int()`).
- `start` must be `<=` `end`.
- Chained ranges are forbidden.
- Ranges are first-class values: they compare by `start`, `end`, and
  `inclusive`; they serve as `for` sources, expand in array literals, and
  accept the functional operations of Chapter 13 (materializing arrays).

### 8.5 Equality of composites

- arrays compare deeply by length and element order;
- maps compare deeply by key set and value equality;
- ranges compare by `start`, `end`, `inclusive`;
- objects compare by concrete type and all declared fields, including
  private ones; the value a `once let` keeps is not a field and does not take
  part;
- runtime-owned effect capabilities compare by intrinsic state identity;
  detached BarrierState snapshots compare their four observed coordinates;
- Futures and action values compare by handle identity without running them.
  Aliases remain equal after completion; separate invocations, closures and
  independently obtained bound references are distinct;
- elements and fields compare exactly as they would on their own: a `float`
  numerically at any depth, so `[-0.0] == [0.0]` is `true`, as `-0.0 == 0.0`
  is. `contains`, `index_of` and array `-` use the same equality;
- operands of different types are a compile-time error (`Cannot compare
  @int and @float`), never `false`.

## Chapter 9. The Top Type `any`

`any` is the explicit top type — a transport boundary for heterogeneous APIs,
*not* a switch to dynamic typing:

```okkama
let value is any = 42;
let values is @any = [1, "two", 3.0];
let row is %string:any = ["id": 7, "name": "Ada"];
```

The rules:

- Any ordinary concrete value may cross into a declared `any` boundary; it is
  stored as an **opaque immutable box** that remembers its concrete category.
- `any` is *never* implicitly assignable back to a concrete type, even when
  the hidden value has exactly that type. (Explicit narrowing syntax is a
  future feature.)
- Okkama code may **pass, store, return, unpack, and iterate** boxed
  values — but may not *inspect* them: arithmetic, comparison, boolean logic,
  ranges, member access, calls, indexing, use as a map key, and `match` on an
  `any` value are all rejected.
- An `any` value cannot be thrown, and `any` is not a `catch` type: catch an
  error enum or `Error` (Chapter 14) before boxing a value for transport.
- Repeated `any` boundaries do not nest boxes.
- `@any` and `%K:any` preserve the same opacity per element. Map *keys*
  cannot be `any`.
- A heterogeneous literal (`[1, "two"]`, `["id": 7, "name": "Ada"]`) needs
  an explicit `any` boundary: a typed binding, a declared parameter or result,
  a typed constant, or a nested position under one. Without it the literal is
  a compile-time error that names the two element types; an untyped `let`
  does not box it (`let a = [1, "two"];` is rejected, `let a is @any = [1,
  "two"];` is accepted).
- Role and fake signatures must spell `any` exactly; it is not variance.
- Trusted native dispatch is the one place concrete payloads are visible: a
  native parameter declared exactly `any` (or `...any`) receives the unboxed
  logical value. Nested boxes inside `@any` stay opaque even there.

Use `any` sparingly: it is for rows, generic transports, format-style APIs —
places where heterogeneity is the point. Everywhere else, prefer concrete
types, roles, or generics.

## Chapter 10. Builtin Value Behavior

Built-in values — arrays, maps, strings, and exact numbers — are receivers
with a small portable set of immutable behaviors. This is language semantics
(a fixed table in the compiler), not host method lookup and not a native
provider.

Runtime-supported today:

```okkama
[1, 2, 3].size();            // 3
[1, 2, 3, 4].slice(1, 3);    // [2, 3]        end-exclusive
[10, 20, 30].replaced(1, 99); // [10, 99, 30]  a new array; the original stays
[10, 20, 30].removed_at(0);   // [20, 30]      by position; `-` removes by value
"héllo".length();            // 5             Unicode code points
"hello".slice(0, 2);         // "he"
"a,,b,".split(",");          // ["a", "", "b", ""]
let words is @string = ["red", "green"];
words.join(" / ");           // "red / green"
"banana".replace("na", "NA");       // "baNANA"
"banana".replace_first("na", "NA"); // "baNAna"
prices.size();               // number of entries
prices.has("apple");         // true
prices.keys();               // @K, sorted by key
prices.values();             // @V, same pairing order as keys()
1.less(2);                   // true
2.less_or_equal(2);          // true
3.greater(1);                // true
3.greater_or_equal(4);       // false
```

Rules:

- `slice` is end-exclusive; a negative index, `start > end`, or `end` beyond
  the length are hard errors — never clamped.
- `split`, `replace`, and `replace_first` use literal, left-to-right,
  non-overlapping matching — never regular expressions. `split` preserves
  empty fields at every edge and between adjacent separators.
- An empty separator splits into Unicode code points. An empty replacement
  target means code-point boundaries: `"ab".replace("", "-")` returns
  `"-a-b-"`; `replace_first("", "-")` prefixes once.
- `join` exists on exact `@string` values only, including typed empty arrays:
  `let empty is @string = []; empty.join(",")` returns `""`, and so does
  `[].join(",")`: `join` reads no element, so an untyped `[]` joins as an
  empty `@string` (#969). Removal is
  `text.replace(target, "")`, not a separate builtin.
- Every transformation is immutable: it returns a new string or array.
- The numeric comparisons `.less`, `.less_or_equal`, `.greater`,
  `.greater_or_equal` require the **exact same** numeric category on both
  sides: `1.less(2.0)` fails. The operators `<`, `<=`, `>`, `>=` follow the
  same rule (§11.3).
- `string.less(other)` and `string.less_or_equal(other)` follow
  `order(other)`: lexicographic by Unicode code point, a prefix before the
  longer string, no case folding — `"ab".less("b")` and `"Z".less("a")` are
  `true`. A string has one order, shared by `less`, `less_or_equal` and
  `order`, and an array of strings sorts by it with `ordering()`; compare
  lengths with `length()`. (Until 0.4.2 `less` and `less_or_equal`
  compared lengths, #281.)
- Builtin calls are positional-only and exact-arity.
- Builtin dispatch activates only for non-object receivers, so an object's
  own action named `size` or `less` is never shadowed and never shadows.
- `bool` has one builtin, `string()` (`"true"` or `"false"`). Receivers with no
  builtin support at all (`range`, `enum`, `any`) still report
  `Can only call actions on objects` when called.

Complete list (a test checks it against the compiler's table, `analysis/check/builtin.rs`).
`order(other)` answers the `Order` enum of the module `compare`, so a program
that calls it imports that enum first, `import "compare" take Order;`; without
the import the compiler says which import to add (#952).

| Receiver | Builtin actions |
|---|---|
| `@T` | `size()`, `slice(start, end)`, `item(index)`, `first()`, `last()`, `cursor()`, `ordering()` (elements that do `Comparing<T>`; needs `import "compare" take Comparing`), `join(separator)` on `@string`; `contains(value)`, `index_of(value)` (a `Maybe<int>`; equality as `==`), `reversed()`, `take(count)`, `drop(count)` (at most `count` elements; a negative count is an error), `replaced(index, value)` (a copy with element `index` replaced by `value`, an element of the array's type; the original is unchanged; an index outside the array is the error of indexing), `removed_at(index)` (a copy without element `index`, the others in order; an index outside the array is the error of indexing; `-` removes by value) |
| `%K:V` | `size()`, `has(key)`, `keys()`, `values()` |
| `string` | `length()`, `empty()`, `slice(start, end)`, `split(separator)`, `replace(from, to)`, `replace_first(from, to)`, `trim()`, `trim_start()`, `trim_end()`, `chomp()`, `string()`, `less(other)`, `less_or_equal(other)`, `order(other)`; `contains(part)`, `starts_with(part)`, `ends_with(part)`, `find(part)`, `find_last(part)` (a `Maybe<int>` code point index; an empty part is found at the start or the end), `lower()`, `upper()` (full Unicode case mapping, no locale), `repeat(count)` (a negative count is an error; at most 1 GiB), `characters()` (an `@char` of code points) |
| `int`, `float` | `abs()`, `sign()`, `pow(exponent)`, `sqrt()` (a `float`) — `int.pow(int)` is the exact `int` (a negative exponent is an error), `float.pow(float)` a `float` |
| `int`, `float` | `min(other)`, `max(other)` (the receiver when they are equal), `clamp(low, high)` (`low` above `high` is an error) — of the receiver's type |
| `float` | `floor()`, `ceil()`, `round()` (half away from zero), `trunc()`, `exp()`, `ln()`, `log2()`, `log10()`, `sin()`, `cos()`, `tan()`, `atan2(y)` (`x.atan2(y)` is the angle of the point (x, y)) — each a `float`, and a result that is not finite (`0.0.ln()`, `1000.0.exp()`) is an error, as for every float; `finite()`, `nan()` (a `bool`) |
| `rat` | `abs()`, `sign()`, `numerator()`, `denominator()` (`int`; the denominator is positive), `pow(exponent)` — the exact `rat`; a negative exponent inverts it |
| numbers, `byte` | `less`, `less_or_equal`, `greater`, `greater_or_equal`, `order` (needs `Order` imported) with the same category |
| `char` | `order(other)`, `code()` (the code point, an `int`), `string()`; `char(code)` and `code.char()` make one from an `int` (a Unicode scalar value, else an error) |
| `int`, `byte` | `bit_count()`, `leading_zeros()`, `trailing_zeros()`, `rotate_left(n)`, `rotate_right(n)`, `reverse_bits()`, `swap_bytes()` |
| scalars | conversions `int()`, `float()`, `rat()`, `byte()`, `string()` (Chapter 5); `char()` on `int` |
| `Future<T>` | `cancel()`, `done()`, `cancelled()` |

---

# Part III — Expressions and Statements

## Chapter 11. Expressions

### 11.1 Operator summary

In precedence order (loosest first), as parsed:

```text
else                   optional fallback (Maybe<T> else T, map[k] else v)
||                     boolean or        (bool operands only)
&&                     boolean and       (bool operands only)
<-                     stream write
==  !=                 equality          (strict same-category)
..  ..=                range construction
<  <=  >  >=           numeric ordering  (same category only)
|                      bitwise or
^                      bitwise exclusive or
&                      bitwise and
<<  >>  >>>             fixed-width shifts
+  -                   addition/concat, subtraction (also arrays and maps, 8.2a)
*  /  %                multiplication, division, modulo
!  -  ~                unary not, unary minus, bitwise complement
postfix                calls, member access, indexing, unpack `...`
```

`try?` and `try!` (Chapter 14.5) are prefix forms written without a space
after `try`; they cover the whole operand to their right up to `else`,
so `try? f() + 1 else 0` is `(try? (f() + 1)) else 0`.

Binary bitwise operators are left-associative. `flags & mask != 0` means
`(flags & mask) != 0`; `1 << 2 + 1` means `1 << (2 + 1)`.
Both operands evaluate exactly once, left to right, before type checks;
there is no short-circuiting. A failure or cancellation on the left prevents
evaluation on the right. These rules also apply to awaited operands.

Infix `^` is XOR; `is ^Type` and `^field = ...` retain their successor meaning:
`^bits = bits ^ mask;`. `xor` is an ordinary identifier. Compound assignments
such as `&=` and `<<=` are not supported. In type positions, adjacent `>>`
or `>>>` close nested generic types; in expressions they are shifts.

Stream writing uses `<-`; `<<` always means a shift. For example,
`writer <- (value << 2).string();` writes the shifted value as text.
`a<-b` is a write; comparison with a negative value requires `a < -b`.
Neither binary `~` nor `<<<` is a stream-write operator.

### 11.2 Arithmetic and concatenation

- `number + number` of one category adds; `string + string` concatenates;
  mixed string/number `+` is a compile-time error — convert explicitly with
  `.string()` or `string(...)`.
- `- * / %` require numeric operands.
- There is no string or scalar repetition via `*`, and no `**` power
  operator.

### 11.3 Equality vs ordering

Equality (`==`, `!=`) is strict per category (Chapter 4): `1 == 1.0` and
`byte(1) == 1` are errors, not `false`. Ordering (`<` etc.) needs the same
numeric category on both sides too: `1 < 2.5` is an error; write
`1.float() < 2.5`. Boolean operators require `bool` operands and never coerce;
`&&` and `||` evaluate their right operand only when the left one does not
decide the result.

### 11.4 Calls

```okkama
cash.total();
cash.add_bonus(10);
cash.add_bonus(bonus: 10);
```

- Positional and named arguments must not be mixed in one call.
- Duplicate named arguments, wrong arity, and unknown action names are
  errors.
- Receiver and arguments evaluate exactly once, left to right as written
  (named ones in the order the call writes them), in the *caller's* scope;
  left-out defaults evaluate after them, in declaration order.
- **Default values.** Trailing parameters of an object's action or
  constructor may declare one: `greet(name is string, mark is string = "!")`.
  A call may leave them out — positionally from the end, or by name in any
  combination — and each left-out parameter takes its value, evaluated at
  that call in the *declaring* module: it sees module names, not the caller's
  locals or `self`. In a generic object a default may name the object's type
  parameters, `pick(c is Maybe<T> = Maybe<T>.none)`: `T` is the call's type
  argument (#1294). A parameter after a defaulted one needs a default too;
  variadic actions, role signatures, natives and enum payloads have none.
- Anonymous actions are ordinary expression values and use the same call
  syntax; their grammar, lexical capture and explicit signatures are covered
  in Section 18.5.

### 11.5 Indexing with fallback

```okkama
xs[2];
prices["apple"];
prices["missing"] else "fallback";
prices[name] else throw Missing.item(name);
```

The `else` fallback expression is evaluated only when the index/key is
missing. Without it, a missing index/key is a runtime error. Like the fallback
of a `Maybe`, it may be `throw error` or `panic "…"` (#1267): the error is built
only on the missing path.

### 11.6 `if` and `match` as expressions

`if` is an expression when both branches are present; branches are blocks and
the branch's last statement is its value:

```okkama
let value = if ready { 1; } else { 0; };
let size = if n > 5 { "large" } else if n > 2 { "medium" } else { "small" };
```

An `else if` chain is an expression too: every link needs its `else`, and
all branches produce one type.

When each branch is a single expression, the compact form spells the same
`if` with colons:

```okkama
let x = if ready: 1 else: 0;
let label = if active: "Active" else: "Inactive";
let size = if n > 5: "large" else: if n > 2: "medium" else: "small";
let result = if condition:
    calculate()
else:
    fallback();
```

Both branches are required, each is one expression (not a block), and the two
forms do not mix (`if c: a else { b; }` is an error). An `else:` goes to the
nearest `if`, so `if a: if b: 1 else: 2 else: 3` reads as written;
parentheses group as anywhere else. `else:` never starts a fallback, so a
branch's own fallback takes parentheses: `if ready: (cache else 0) else: 1`.
Semantics are those of the block form: the condition is evaluated once and
only the chosen branch runs.

`match` may also be used in expression position with the same syntax as the
match statement (Chapter 12).

## Chapter 12. Statements and Control Flow

### 12.1 `let`

```okkama
let x = 10;           // inferred
let y is int = 10;    // checked against the declared type
```

- A `let` must have an initializer.
- Re-declaring a name in the *same* scope is an error; shadowing in a nested
  scope is allowed.
- A typed `let` is a full typed boundary: collections validate recursively,
  role types check conformance, `any` boxes.

### 12.1a Local rebinding

A bare `name = expr;` (no `let`) rebinds an existing local instead of
declaring a new one:

```okkama
let counter = Counter(value: 0);
counter = counter.increment();
```

This is legal only when `name` already denotes an existing local (otherwise:
`Undefined variable "name"`, exactly like reading it) *and* that local's
declared type is a concrete object declaring at least one **actual `^`-marked
successor action** whose return type is the type itself or a role it
implements (otherwise: `Cannot rebind variable "name": type "Type" has no
successor actions`). This is deliberately a hard rule, not an inferred one: a
*plain* (non-`^`) action that happens to return the same type does **not**
qualify, and neither does a role-typed declared local, even if some concrete
implementer of that role has a successor action of its own. A
persistent-structure method such as `List<T>.prepended(...)` — which returns
plain `List<T>`, because `EmptyList<T>.prepended` must return a *different*
concrete object (`LinkedList<T>`) that `^` cannot express, since `^` can only
stage a copy of the *same* receiver's own fields — does not make `List<T>`
rebind-eligible. Eligibility is an explicit per-action opt-in by the type's
author (`is ^Type`, Chapter 19), not something inferred from return-type
shape; see `docs/todo/local-rebinding-22072026.md` for the earlier, broader
rule that was tried and reverted. A plain scalar, array, map, or enum never
qualifies either way — `let n = 1; n = 2;` stays illegal; a value that must
change in synchronous code lives in a `Cell` (Section 19.1).

The new value must satisfy the same declared type as the existing binding,
using the same rules as `let`. A rebind always updates the scope that
actually declared the name, even from a nested scope — the motivating case
is accumulating across loop iterations, where each iteration runs in its own
fresh child scope:

```okkama
object Counter {
    has value is int;
    Counter(:value);
    increment() is ^Counter { ^value = value + 1; }
}

let counter = Counter(value: 0);
for 1..=3 -> n {
    counter = counter.increment();
}
```

The previous value is not eagerly destroyed; if it was scope-owned with a
`destroy` block, that block still runs at the eventual natural scope exit as
usual — rebinding changes only which value a name currently denotes, never
when destruction happens.

Inside a constructor body, `name = expr;` binds a declared field first when
`name` is one of the object's own fields (Chapter 17); it is a local rebind
for any other name, including a same-named constructor parameter or a
`let`-bound local that is not itself a field.

### 12.2 Blocks

A bare block is a statement, creates a nested environment, and its bindings
do not leak:

```okkama
{
    let local = 1;
}   // local is gone; objects owned here run destroy (Chapter 20)
```

### 12.3 `if` statements

```okkama
if a {
    1;
} else if b {
    2;
} else {
    3;
}
```

The condition must be `bool`. `else if` chains are supported.

### 12.4 `match`

```okkama
match status {
    case Status.ready {
        1;
    }
    case Status.failed, Status.done {
        2;
    }
    else {
        0;
    }
}
```

- Case values are expressions compared with ordinary (strict) equality; a
  case may list several values.
- `else` handles the unmatched remainder.
- Matching *on* an opaque `any` value is rejected.
- A `match` over a payload enum, an error enum, `Maybe` or `Presence` must
  cover every case or have `else`: `Non-exhaustive match: missing closed`.
  Branches of a value-producing `match` must produce the same type.
- A `match` over a payload-free enum keeps the older rule: a statement match
  may omit cases; `okkama lint` reports it as `non-exhaustive-match`.
- A case that can never be chosen is an error: an enum case listed twice
  (`Duplicate variant pattern`), a literal value listed twice
  (`Duplicate case pattern`), and an `else` after cases that already cover every
  value of an enum or `bool` (`Unreachable else: the cases already cover every
  value`).

### 12.5 `for`

```okkama
for users -> user {
    user.name();
}

for 1..=3 -> n {
    n;
}
```

The source may be an array, a range, a variadic unpack (`values...`, Chapter
18), or an object implementing the standard `Iterating<T>` role from
`collections/iteration`. The current runtime supports one binding. Iteration
order is source order. Both the source and `->` binding are mandatory; use
`loop`, not a source-less `for`, for an unbounded loop.

User-defined collections expose an immutable cursor. The two roles live in
`collections/iteration` (`import "collections/iteration" take Cursor,
Iterating;`):

```okkama
role Cursor<T> {
    available() is bool;
    item() is T;
    successor() is Cursor<T>;
}

role Iterating<T> {
    cursor() is Cursor<T>;
}
```

This is nominal, not duck typing: the collection must explicitly `does
Iterating<T>`. `for` asks for one cursor, checks `available()`, binds
`item()`, and replaces its private cursor reference with `successor()`.
Neither the collection nor an existing cursor changes. Normal completion and
`next` advance; `last` exits immediately without requesting another cursor.
A false `available()` is ordinary exhaustion, with no sentinel, null or
exception. Consumable I/O streams are deliberately a separate protocol.

A consumable source — a file, a socket, anything that is read as it goes —
does `Batching<T>` from the same module (#465):

```okkama
role Batching<T> {
    batch() is @T;      // the next batch; [] when the source is exhausted
}
```

`for source -> item { ... }` asks for a batch, walks it with the array loop,
and asks again until a batch is empty. `next`, `last`, `return` and `defer`
behave as in any `for`; `last` does not ask for another batch, and an empty
source runs no body. The protocol is nominal, like `Iterating<T>`, and a
source that does both is walked in batches. It exists for speed: a cursor costs
an object and three role calls per item, while a batch costs one call per batch
and the array loop per item, about ten times less. `file.text()`
hands out lines and `file.binary()` bytes this way, with the batch made by the
runtime.

A traversal owns what it walks (#483, #484):
- The source belongs to the scope around the loop, as with a `let`, so
  `for Resource().view() -> x` is as safe as the bound form.
- Each step owns its cursor. When `successor()` replaces it, the old cursor
  and what only it reached are destroyed once.
- A batch lives until the next one is requested.
- Nothing about past cursors is kept, so a loop over a resource-backed cursor
  runs in constant memory.

A `for` in the value position of a body — its last statement, where the
action's result is due — has a value: the body value of the last pass, or the
value of a `last value`. `value() is int { for [2, 3] -> n { n * 10; } }`
returns `30`. When the source may be empty the loop may have no value, and the
compiler warns: `For loop value is undefined when its source is empty: the body
may not run`. This does not make `for` an expression: `let x = for …` is not
accepted, and `for await` never has a value.

### Async streams: `for await`

Inside an async action, use `for await stream -> item { ... }` to consume
`async next() is Maybe<T>` sequentially. The source is evaluated once;
`.some(item)` runs the body and `.none` ends the loop. `next`, `last`, `return`
and `defer` keep their usual behavior. The loop does not implicitly close the
stream: register `defer stream.close()` when you own it. This is a statement,
not a value-producing loop. See [contract and examples](for-await.md).

### 12.6 `loop`

`loop` is an unbounded loop and an expression. Its result is supplied
explicitly by `last value`:

```okkama
integer() is int {
    loop {
        let text = input.prompt("Enter an integer:");
        try {
            last Number(text).int();
        }
        catch error is InvalidInteger {
            output.writeln("Not a valid integer");
        }
    }
}

let hundred = loop {
    last 100;
};
```

The ordinary tail value of the body is ignored, and each iteration gets a
fresh lexical scope. Bare `last;` exits without a public value: that is valid
when the loop result is discarded, but `let value = loop { last; };` is an
error because a variable cannot be initialized with no value.

### 12.7 `next` and `last`

```okkama
next;                  // skip to the next iteration
last;                  // exit the loop
next if should_skip;   // postfix form
last if done;
last result;           // exit and produce a loop result
last result if done;   // the result is lazy when the condition is false
```

Postfix `if` also works on ordinary expression statements, `return` and
`throw`:

```okkama
counter.bump() if enabled;
return found if done;          // leave the action with a value
return if done;                // a void action: the bare form
throw Failure.empty if items.size() == 0;
```

Right after `return`, `throw` or `last`, `if cond;` is the bare form with a
condition, while `return if a { 1; } else { 2; };` still returns an `if`
expression, and `last if a { 1; } else { 2; };` leaves the loop with one
(#303).

The postfix condition must be `bool`, like every condition. It is evaluated
before a `last`, `return` or `throw` payload; a false condition does not
evaluate that payload.
Control targets the nearest `for` or `loop`. A functional
`map`/`filter`/`reduce` block cannot control an enclosing loop directly, but a
nested explicit `loop` establishes its own boundary. Placement is checked
before execution: `next`/`last` outside any loop, or directly inside a
functional block, is a semantic error even in code that never runs.

## Chapter 13. Functional Collection Operations

Arrays, ranges, typed maps, and objects nominally implementing the standard
`Iterating<T>` or `Batching<T>` role support six **immutable** operations,
written with a dedicated block syntax. `map`, `filter` and `reduce` walk the
whole source eagerly; `any`, `all` and `find` stop early (below):

```okkama
let doubled = values.map() -> value {
    value * 2;
};

let selected = values.filter() -> value {
    value.greater(0);
};

let total = values.reduce(0) -> accumulator, value {
    accumulator + value;
};
```

They chain naturally:

```okkama
let total = values
    .filter() -> value { value.greater(0); }
    .map() -> value { value * 2; }
    .reduce(0) -> sum, value { sum + value; };
```

The `-> bindings { ... }` part belongs to its call like a further member
call, so a functional expression is an ordinary operand:

```okkama
let shipped = base + orders.reduce(0) -> sum, order { sum + order.count(); };
if names.filter() -> name { name == wanted; }.size() > 0 { ... }
```

Only at the top level of a `for` source does the arrow belong to the loop;
there, group the functional source in parentheses.

Semantics:

- **Bindings.** Arrays, ranges, and `Iterating<T>` objects bind one element.
  Typed maps bind `key, value` — and map `reduce` binds
  `accumulator, key, value`.
- **Result shapes.** Array/range/Iterating `map` and map `map` return a typed
  array. Array/range/Iterating `filter` returns a typed array; map `filter`
  preserves the typed map. Range and Iterating results are eagerly
  materialized arrays. An empty Iterating filter retains exact `T`.
- **`map` result type.** `map` has one output element type, checked before
  the program runs. A direct typed `@U` target can supply it; otherwise the
  compiler infers it from the block, so a typed empty source needs no target:
  `let xs is @int = []; xs.map() -> x { x.string(); }` is an empty `@string`.
  Only an untyped empty `[]` needs a typed target. `@any` output happens only
  with an explicit `@any` target.
- **`filter`** predicates must return exact `bool`.
- **`any`, `all`, `find` stop early.** With the same block syntax and
  bindings, `any` is `true` at the first item whose block is `true`, `all` is
  `false` at the first whose block is `false`, and `find` gives
  `Maybe.some(item)` for the first match (arrays, ranges and `Iterating`
  objects; not maps). Later items are not visited, so a block with effects
  stops with them; an empty source gives `false`, `true` and `Maybe.none`:

  ```okkama
  let late = orders.any() -> order { order.overdue(); };
  let first = users.find() -> user { user.admin(); };  // Maybe<User>
  ```
- **`reduce`** always takes one initial value. The accumulator keeps one
  exact type, supplied by a direct declared target or the initial value.
  Reducing an empty source returns the checked initial value without running
  the block.
- **Building with `reduce` is linear.** When the block uses an array or map
  accumulator only as its value — alone, or as the left end of `acc + ...` —
  the accumulator grows in place: `acc + [x]` is an append, amortized O(1),
  not a copy of everything gathered so far. Nothing else can see an
  intermediate accumulator, so the result is the same. Any other use (a read
  such as `acc.size()`, a call, a capture) keeps the copying `+`; a map
  accumulator grows in place from `[:]` by literal entries:

  ```okkama
  let squares = (1..=n).reduce(@int()) -> acc, i { acc + [i * i]; };
  let lengths is %string:int = words.reduce([:]) -> acc, w { acc + [w: w.length()]; };
  ```
- The receiver and the initial value evaluate exactly once; items are visited
  deterministically in source order (maps in sorted-key order); the first
  failing item stops the operation and propagates through ordinary typed
  throw handling.
- The operation block is **dedicated lexical syntax**, not an anonymous action
  value and not an ordinary call argument. It captures the surrounding lexical
  scope, receives fresh iteration bindings, and cannot use `next` or `last`.

Custom iteration is nominal, exactly as for `for`: matching `cursor()` methods
or a local role also named `Iterating` are insufficient. The operation obtains
one standard cursor and processes each item in `available()`, `item()`, body,
`successor()` order. A failing body does not advance that item. All cursor calls
cross their ordinary public action and generic return boundaries.

An identity map with a direct target is the general linear materialization
idiom for a custom collection:

```okkama
let materialized is @int = values.map() -> value { value; };
```

One grammar caveat: inside a `for` source, a top-level `->` belongs to the
`for` pattern — parenthesize a functional expression used as a loop source.

Keep the parentheses in `values.map() -> value { ... }`: this is the
dedicated functional collection form. Ordinary actions take anonymous values
inside their argument parentheses, as described in Section 18.5.

Not in this milestone: `grep`/`fold` aliases, lazy streams, parallelism,
map-entry transformation, and mutable accumulators.

## Chapter 14. Failure: `throw`, `panic`, `try`/`catch`

Okkama splits failure into two channels:

1. **Expected typed failures** — raised by `throw DbError.closed`,
   `confirm ... else throw ...`, and by normalized native failures. Every one
   is a value of an error enum (14.2); it satisfies the nominal `Error` role
   and can be caught by typed `catch`. An ordinary object cannot be thrown.
2. **Uncatchable failures** — `panic "message"`, a plain failed `confirm`,
   out-of-bounds indexing and other operations that fail on the value at
   hand. They unwind cleanup and then terminate. A bug is not a value.

Undefined names and type mismatches belong to neither channel: they are
compile-time errors, so the program never starts and there is nothing to
clean up.

### 14.1 `confirm`

```okkama
confirm condition;                             // uncatchable on failure
confirm condition else throw Invariant.broken; // expected typed failure (an error enum case)
confirm condition else panic "Invariant lost"; // uncatchable emergency
```

`confirm` asserts an invariant. The condition must be `bool`. Use the bare
form for internal invariants, `else throw` for failures a caller is expected
to handle, and `else panic` for an emergency with a deterministic string.

An `else` at the top level of the condition belongs to `confirm`, also when
the condition ends in an index: `confirm size >= pair[1] else panic "short";`
runs the panic (#521). An index or `Maybe` fallback inside the condition is
written in parentheses: `confirm size >= (pair[5] else 0) else throw …;`.

### 14.2 Error enums, `Error`, `throw`, and `panic`

The preferred way to declare errors is an **error enum**: an enum marked
`is Error` whose cases are the failures and whose payloads carry context.

```okkama
enum DbError is Error = (
    connection(host is string),
    query(sql is string, code is int),
    closed
);

enum RepoError is Error = (db(cause is DbError), missing(id is int));

throw DbError.query("select 1", 42);
```

- `is Error` is the only role an enum may declare; error enums are not
  generic. An error enum is always a variant enum, so a `match` over it is
  exhaustive even when no case has a payload.
- Payloads are values: `string`, `int`, `byte`, `float`, `rat`, `bool` and
  enums whose payloads follow the same rule — including other error enums,
  which is how a cause is attached (`RepoError.db(cause)`). Objects, roles,
  collections, `char`, actions and `any` are rejected.
- `text()` is generated from the case: `DbError.closed`,
  `DbError.query("select 1", 42)`, `RepoError.db(DbError.closed)`. Strings
  are written as Okkama string literals (#306): `\\`, `\"`, `\n`, `\t` and
  `\r` are escaped, other control characters become `\u{1b}`, printable
  Unicode stays as is — so `Ferr.text("a \"q\"\n").text()` is
  `Ferr.text("a \"q\"\n")`, a quote or comma inside a payload cannot pass for
  an argument boundary, and a newline cannot split an uncaught-error report.
  Numbers use `string()`, booleans are `true`/`false`, enum cases are
  `Enum.case`, nested error enums use the same rules. It is callable on the
  value and through `Error`.
- An error enum value converts to `Error`; uncaught, it reports
  `DbError: DbError.query("select 1", 42)`.

```okkama
throw DbError.closed;
throw;                  // rethrow — lexically inside a catch body only
panic "Unreachable";   // exact string, never catchable
```

`Error` is an automatically available nominal role requiring public
`text() is string`. Only error enums and the system failures (`NativeFailure`,
`Cancelled`) implement it. **An object cannot do `Error`**: `object X does
Error` is rejected (`Object "X" cannot do Error: errors are enums`), so objects
are never thrown or caught. `throw` accepts error enum values, `Error`
references (a caught error being rethrown) and `NativeFailure`. Bare `throw;`
preserves the active thrown value's identity and origin; it is a *lexical* capability of catch bodies, validated
before execution — an action called from a catch cannot rethrow implicitly.
`panic` accepts only an exact string; bare `panic;` is invalid and panic never
participates in catch matching.

### 14.3 `try` / `catch`

```okkama
let message is string = try {
    operation();
    "accepted";
}
catch error is InvalidValue {
    error.text();
};
```

Rules:

- `try` is dual-purpose, like `if`: it may stand as a block-level statement or
  yield the selected body value in an initializer, argument, grouping or
  another expression. Both forms require at least one typed catch clause.
  There is **no `finally`, no catch-all and no guards**.
- Only `Thrown` failures participate. Panic, programming errors,
  `next`/`last`, and normal completion never match a catch.
- Catch type references are validated before execution; the `Error` guarantee
  is enforced before the try body runs. A catch type must guarantee `Error`:
  `Error`, an error enum, or the system `NativeFailure` / `Cancelled`. Scalars, collections, other enums, `any`, and arbitrary
  roles are invalid catch boundaries.
- Valid clauses are examined in source order; the first compatible clause
  wins.
- A clause may list several types; the binding is then an `Error`:
  `catch e is DbError, NetError, Denied { log(e.text()); }`.
- Instead of a binding, a clause may list **patterns**: error enum cases and
  error types.

  ```okkama
  try { repo.find(id); }
  catch RepoError.missing(missing_id) { report(missing_id); }   // one case, payload bound
  catch DbError.closed, DbError.connection(_) { reconnect(); }  // several cases
  catch e is RepoError, DbError { log(e.text()); }              // the rest of both enums
  ```

  Payload bindings are positional, `_` ignores a field, and named bindings
  need a single pattern in the clause. A value of a matching type but another
  case continues with the next clause of the same `try` — it does not leave
  the `try`. A lone lowercase name (`catch e { }`) is still an error: there is
  no catch-all.
- A non-matching failure propagates unchanged.
- The try body and each catch body are separate lexical child scopes. The
  catch binding exists only in its own body; try locals are not visible in
  catches.
- **Cleanup ordering:** unrelated objects owned by the try scope are destroyed
  *before* catch selection, in reverse construction order. Owned Error payloads
  move into the matching catch scope instead. Catch-owned objects are
  destroyed before an expression yields. A body failure has precedence over
  a cleanup failure.

Design guidance, in the EO spirit: declare the failures of a component as one
error enum with context in its payloads, catch the cases you can handle, and
rethrow (`throw;` or `throw e;` from `catch e is Error`) when you cannot fully
handle a failure — the value keeps its enum type for outer clauses. Reserve
panic for broken invariants.

### 14.4 Adding context without losing an error

A new typed Error escaping a catch retains the handled failure as a runtime
cause, including its exact value, origin, stack and native details. This also
works after `await`. Bare `throw;` preserves the existing carrier. Cleanup
failures remain separate secondaries; panic and programming errors remain
uncatchable. A normally completed catch leaves no cause attached to later
throws. The link records an error during handling, even when it comes from a
helper rather than an explicit wrapper constructor.

For a cause that must travel as an ordinary application value, make it a
payload: an error enum may carry another error enum.

```okkama
enum InvoiceError is Error = (unpaid(id is string), storage(cause is DbError));

catch e is DbError { throw InvoiceError.storage(e); }   // text(): InvoiceError.storage(DbError.closed)
```

Plain cases have no such payload, so no null or sentinel is necessary. Host
diagnostics also keep the runtime cause chain and render `Caused by:` entries,
each with the place and source stack of its own raise. Rethrowing the caught
value itself (`throw e;`) is a rethrow: it keeps the failure's origin, stack and
causes and is reported once, not as its own cause.
Default CLI diagnostics show the concrete Error type, public message, optional
application context, causes, source stacks and secondary cleanup failures.
`OKKAMA_TRACE=off` prints the failure without the source line and the stack;
there is no separate trace flag.
The message is the error's generated `text()`. Control characters are escaped; long strings are marked as
truncated. Array bounds diagnostics also show `index` and `length`.
Programs that embed the runtime receive the same report as a structured
value (Rust: `sparrow_core::run_reported` and its `Uncaught` result); the
original failure and the `catch` rules do not change.

### 14.5 `try?` and `try!`

```okkama
let rows = try? db.query(sql) else 0;       // Maybe<int>, then a fallback
let text = match try? fetch(url) {
    case Maybe.some(body): body;
    case Maybe.none: "offline";
};
let config = try! Config.parse(source);     // "cannot fail" → panic if it does
```

- `try? value` has type `Maybe<T>`: `Maybe.some(value)`, or `Maybe<T>.none`
  when evaluating it throws any `Error`. A nested `Maybe` is kept, not
  flattened. A void call is rejected (there is no value to wrap; use
  `try`/`catch`), and so is a successor result (its must-use obligation would
  be lost).
- `T` is the type of the operand's successful paths; a branch that throws
  does not erase it, even when a literal condition selects that branch:
  `try? (if true { throw E.a; } else { 2; }) else 7` is `7`. When no path
  succeeds (every branch throws), `T` comes from the `Maybe<T>` boundary or
  from the fallback after `else`; without either it is a compile error. A
  caught error leaves `none`, so code after a `try?` is reachable.
- `try! value` keeps the value's type, including void and successor results.
  A thrown error becomes the panic `Unexpected error: <text()>` located at the
  `try!`.
- Both are written without a space after `try` and cover the whole operand to
  the right up to `else`. Both catch thrown errors only: panics and
  programming errors pass through, and cleanup runs as for `try`.

## Chapter 15. `defer`

```okkama
defer cleanup();
```

A reached `defer` runs exactly once when its **current lexical scope exits**,
on success or failure: normal completion, `throw`, `panic`, runtime error,
`next`, `last`, `return`, and async cancellation. It belongs to the current block,
not necessarily the entire action. Leaving an inner scope drains its own
stack before execution continues in the enclosing scope.

- Registration records the expression without evaluating it. The receiver
  and arguments are evaluated at scope exit, not at registration time.
- Only reached statements register cleanup; an unvisited branch registers none.
- Cleanup runs in **LIFO order**, with local values still alive, before
  automatic `destroy` of objects owned by that scope.
- Constructors, actions, `destroy`, try/catch bodies, and loop iterations
  follow the same lexical rule.
- Every remaining defer is attempted even if another defer fails. An existing
  body failure has priority; a pending return is cancelled by cleanup failure.
  Otherwise the first defer failure in
  LIFO execution order wins, followed by automatic destruction failures.
  A propagated typed throw is catchable; panic is not. An enclosing catch
  observes the failure after the exited scope has finished cleanup.
- Discarded-result rules still apply: `defer` cannot silently discard a
  must-use successor.

In an async action, cleanup may suspend: `defer await audit.finished();`.
Cancellation also unwinds registered defers; the Future does not finish until
cleanup completes. Requesting cancellation is not itself completion.
A deferred `await` is not shielded from that cancellation: if the task is
cancelled while the deferred action waits, the wait ends with `Cancelled` and
the rest of that action does not run. Cleanup that must finish whatever
happens belongs in an `async destroy`, which is shielded (§20.1.1).

For resource ownership use `destroy`; for additional scope-local work use
`defer`. Neither promises cleanup after forced process termination or when
execution never leaves the scope.

The conformance cases `conformance/cases/L07-errors-cleanup-and-lifetimes/defer.*`
and the cancellation cases under `L08-async-and-concurrency` pin this behaviour.
See also [async cleanup](async-guide.md).

---

# Part IV — Objects

## Chapter 16. Objects and Fields

### 16.1 Declaring an object

```okkama
object Cash {
    has digit is int;
    has cents is int = 0;
    has currency is string = "USD";

    Cash(digit is int, cents is int) {
        digit = digit;
        cents = cents;
    }

    total_cents() is int {
        digit * 100 + cents;
    }
}
```

Object names are type names (uppercase). Two objects with the same name in
one module are forbidden. Object headers take no parameters (state is never
declared in the header).

An object body may contain: `has` and `cap` declarations, constructors, at most one
`destroy` block, test blocks and actions; an action marked `hidden` is callable
only through `self`.

### 16.2 Fields (`has`)

`has` is the **only** way to declare object state:

```okkama
has digit is int;              // required: must be bound by construction
has cents is int = 0;          // optional: default value
has digit, cents is int;       // several names may share one declaration
has label = "cash";            // the type comes from the initializer: string
```

- A field without `is T` takes the static type of its initializer at compile
  time, and is then an ordinary typed field: constructors and successors are
  checked against that type. Only the initializer gives the type (never a
  constructor's assignment), so `has digit;` asks for the type, and an
  initializer that settles none (`[]`, `[:]`) needs it written.
- Field names must be unique within the object (across all `has`
  declarations).
- Field defaults are evaluated per construction, *before* the constructor
  body, and are type-checked. Defaults execute in **declaration scope**: they
  may use literals and globally resolved declarations (objects, enums,
  imports) but never see caller locals or sibling fields of the instance
  being built.
- **Fields are private through ordinary references.** `Cash(digit: 1).digit`
  is a compile-time error (`Field "digit" of object "Cash" is private; call an
  action instead`); peers call public owner behavior.
  Grants control field reads and never make hidden actions public. There is
  no setter syntax.
- Inside the object's own code, fields are read bare (`digit`) or explicitly
  (`self.digit`). A parameter or local may shadow a bare field name; the
  explicit `self.field` spelling always means the field.

This is Elegant Objects' "no getters" rule made mechanical: if a caller needs
something derived from state, the object exposes a *behavior* (`total_cents()`)
— never the raw state.

### 16.3 Object capabilities (`cap`)

An object may declare a named contract of synchronous computed fields:

```okkama
cap BusinessCard {
    full_name is string { given_name + " " + family_name; }
}
```

A cap may also be declared at module scope for an object owned by that module:

```okkama
cap Customer::BusinessCard {
    full_name is string { Customer::given_name + " " + Customer::family_name; }
}
```

The external body requires owner-type qualification for private fields.
`Customer::given_name` reads the selected instance; it does not expose a receiver,
owner methods or sibling caps. Internal declarations keep short field names.
Both forms share one nominal namespace, so duplicates are errors. Declaration
order is irrelevant, and linked files of the same module may differ; imports
resolve in the cap's defining file. Imported objects cannot be extended.
An external `cap Box::Public` inherits the parameters of `object Box<T>` and
uses `Box::item` in its body; consumers still use `Box<int>::Public`.

Inside `Customer`, this declares the nominal type `Customer::BusinessCard`.
Acquire it explicitly with `customer::BusinessCard`; read with `card::full_name`
or `customer::BusinessCard::full_name`. The owner expression runs once per
acquisition. Operand type resolves `::`; identifier case does not select the
operation. A full owner never converts implicitly. Caps cannot become owners,
sibling caps or roles, cannot be constructed directly, and cannot be acquired
by unwrapping a restricted role reference.

Bodies use ordinary Okkama blocks, local bindings, control flow, result checks
and error handling. Private fields of the immediate owner are readable by name.
A same-named computed field reads the owner field; locals may shadow it.
There is no `self`, including in nested closures, no implicit owner method
receiver or substitute owner binding, and no implicit sibling-field lookup.
Nested objects retain their privacy. Owner writes and successor writes are
forbidden. Each field has a synchronous context with no `await`; explicit
capabilities may still have effects. A field may explicitly return a Future.

Acquisition is lazy; every read recomputes its body, with no value/error cache.
Typed errors and panic retain their existing categories. A cap retains the
entire owner lifetime graph, including hidden resources, and remains bound to
its original immutable snapshot after a successor. Locals, parameters, returns,
object fields, collections, generics, closures and local async/Future transport
preserve the exact cap type. `any` remains opaque. Returned values keep their
own contracts, including restricted roles and explicitly broad object results.

Identity includes the defining owner, module/ABI major and owner type arguments
(`Box<int>::Public`). Existing imports and aliases apply. Version 0.0.1 permits
only unique computed fields: no methods, constructors, roles, `has`, lifecycle
blocks, nested caps or async fields. Ordinary dot access does not provide an
alternative API. Equality, ordering, hashing, automatic formatting,
serialization and owner reflection are unavailable; structural/dynamic paths
cannot unwrap the owner. Diagnostic formatting may safely name the cap type.
This is an interface boundary with no general secrecy, purity or revocation
promise. Other full references retain their capabilities.

Object views and `#projected` have been removed. Roles keep their
separate contracts. Objects and caps compile like everything else;
`okkama ir FILE.ok` shows how a cap is lowered. See the working example (okkama-docs `examples/object-caps.ok`) and
[full guide](object-caps-0.0.1-ru.md).

## Chapter 17. Constructors

### 17.1 Constructors are mandatory and explicit

Every object must declare at least one constructor. Constructors are never
generated from `has` fields — an object without one is a registration error
even if never constructed. A stateless object still writes one:

```okkama
object Marker {
    Marker() {}
}
```

Construction is call-based: `Cash(digit: 1, cents: 25)`. There is no
construction block: `Cash { digit = 1; }` is a syntax error.

### 17.2 Full constructors

A full constructor has typed parameters and a body of field binds:

```okkama
Cash(value is int) {
    self.digit = value;
    self.cents = 0;
}
```

- The constructor's name must equal the object's name.
- Calls use named **or** positional arguments — never mixed. Positional
  arguments bind to constructor *parameters* (never to field order).
- The body consists of ordinary statements plus **field bind statements**:
  `field = expr;` or `self.field = expr;`. Field binds are valid only in
  constructor bodies (and their lexical children); a bind anywhere else is a
  semantic error before execution. `other.field = expr` is not a thing; there
  is no general assignment in the language.
- By the end of construction every field must be initialized (bound or
  defaulted): `Object "Cash" field "cents" was not initialized` otherwise.
- Full constructors overload like actions (18.3): by arity and parameter
  types. Equally specific compatible signatures are ambiguous; declaration order never breaks ties; there is no
  fallback that derives a signature from `has` fields.

Keep constructors focused on binding, simple normalization and explicit
`confirm ... else throw` checks (17.5). Unrelated effects belong in actions.

### 17.3 Field shorthand constructors

An object may expose selected typed fields as a **named-only** construction
allow-list:

```okkama
object Member {
    has name is string;
    has id is int;
    has internal is int = 40;

    Member(:id, :name);
}

let member = Member(name: "Alice", id: 7);
```

- Each `:field` names an explicitly typed `has` field of the same object
  (declared before *or* after the constructor — validation happens after the
  whole body is collected).
- The list is a closed allow-list: unlisted fields cannot be supplied by the
  caller. Listed fields without defaults are required; with defaults,
  optional.
- Shorthand calls accept **named arguments only**, rejected before argument
  evaluation if positional.
- A bodyless shorthand is a declaration error if some *unlisted* field has no
  default (it could never produce complete state).
- A shorthand may also have a body: automatic bindings happen first, then the
  body runs and may initialize unlisted required fields or deliberately
  overwrite a bound one:

```okkama
Member(:id, :name) {
    self.internal = id + 1;
}
```

- `Marker();` is the zero-field shorthand — a distinct, valid form for
  stateless objects.
- Selection: full constructors match by arity and parameter types (18.3);
  shorthands match by named-field compatibility (all supplied names allowed,
  all required names present, values fit the field types). Equally specific
  signatures are ambiguous errors.

### 17.4 Variadic constructors

A full constructor may declare one variadic parameter as its unique final
parameter, exactly like a variadic action tail (Chapter 18):

```okkama
object Min<T> {
    has first is T;
    has rest is @T;

    Min(first is T, rest is ...T) {
        first = first;
        rest = rest...;
    }
}
```

- Calls are positional-only; named calls are rejected
  before evaluating arguments.
- The fixed prefix sets the minimum arity; each tail value is checked left to
  right against the element type.
- A variadic constructor overloads with other constructors. A fixed or
  shorthand constructor that fits the call wins, so `Bag()` next to
  `Bag(items is ...int)` takes the empty constructor, and `Bag(1, 2)` the
  variadic one.
- Inside the body the parameter is an opaque `varargs<T>`; unpack it with
  `rest...` as a `let` value, a complete field-bind value, or a `for` source.
- Exact generic inference runs across the fixed prefix and every tail value.

### 17.5 Constructor validation

```okkama
enum InvalidScore is Error = (negative(value is int));
object Score {
    has value is int;
    Score(value is int) {
        self.value = value;
        confirm value >= 0 else throw InvalidScore.negative(value);
    }
}
```

`confirm` is an ordinary constructor statement. It can read parameters, locals,
`self` and initialized fields. Each full or shorthand constructor explicitly
performs its checks. `else throw` raises a typed error and prevents construction
from returning or dispatching a projection. Constructor defers and owned-resource
cleanup run on failure. Successor actions validate their own transitions;
constructors are not implicitly invoked for successors.

A caller's expected construction type helps resolve generic parameters before
the body starts; it does not become the type of an internal `reduce`. Typed
locals and field bindings provide their own target types. For example, a bool
check inside a constructor stays bool even when the constructed object is
received as a role. The outer context is restored on success and failure.
Likewise, the bool result of a comparison does not retag its integer operands.

There is no separate post-constructor validation phase. A shorthand with
checks needs a body, for example `Score(:value) { confirm value >= 0 else
throw InvalidScore.negative(value); }`. Checks are explicit in each overload;
they are not inherited from another overload. A bare `confirm condition;`
panics on failure instead of raising a catchable typed error.

On constructor failure, registered defers run before owned-resource cleanup.
The unfinished receiver is not returned and its own `destroy` is not invoked
as though it were a completed object. Resources owned by the constructor,
including newly created field values, are released; borrowed caller-owned
resources remain the caller's responsibility. See Chapter 15 and the
conformance cases `L07-errors-cleanup-and-lifetimes/constructor-failure.no-destroy-of-unfinished`
and `L12-cross-feature-adversarial/constructor-nested-resource-failure`.

### 17.6 A plain call after the constructor

The `#projected` directives, their aliases and prefix projections have been
removed. Taking an object's result is an ordinary action call:

```okkama
object Celsius {
    has degrees is float;
    Celsius(:degrees);
    fahrenheit() is float { degrees * 9.0 / 5.0 + 32.0; }
}

// Inside an action:
let boiling = Celsius(degrees: 100.0).fahrenheit(); // 212.0
```

The constructor and its checks complete before the action is called. The
action's result type is explicit: `string`, `Maybe<string>` and
`Presence<string>` are different contracts, with no automatic wrapping or
unwrapping.

## Chapter 18. Actions

### 18.1 Public actions

Actions define behavior:

```okkama
total_cents() is int {
    digit * 100 + cents;
}
```

- Actions read fields directly (or as `self.field`) and call other actions
  through `self`, including hidden ones.
- Parameters are typed and checked; the result is checked against the
  declared return type. Names before one type share it, as fields do:
  `full(separator, suffix is string)`. The grouping works in every
  parameter list — constructors, actions, role signatures, natives, enum
  case payloads (`declined(id, line is int)`) and anonymous actions — but
  not for a variadic parameter, which takes its own type.
- A caller's contextual expected type stops at the action boundary; it cannot
  retag a nested expression inside the callee.
- A typed action returns its final statement's value or an explicit `return` value.

Every named action, role signature and native action requires an explicit
result declaration: `is <type>` or `is void`. The module entry point is
restricted to `main() is int` (optionally `async`); `is void` is forbidden
there. Omitting a result declaration is a syntax error.
`void` is a result marker, not a type or a value: it cannot be used for fields,
parameters, variables, array elements, map entries, and it cannot be written as
a generic argument. A type parameter that its object uses only as a result
(the argument of `Future<…>`, an action's result, or such a parameter of
another generic object) is inferred as `void` from a void future or a void
action, so `Within(origin: journal.flush(), …)` is a `Within<void>`; any other
use of the parameter makes that specialization an error (§25.2, #1295).
A synchronous void call, or an await of an async void call, may run for its
effects. Using its absent result as a value (including an initializer, argument,
operator operand, chained receiver or typed result) is a semantic error when
its result contract is statically known, and is also guarded at runtime.

The final expression of a void body is evaluated and discarded. Its value
is not transferred to the caller; owned temporary objects are cleaned up at
the normal scope boundary, including `destroy` and `defer` behavior.
An ordinary typed action validates its implicit or explicit result.
Returning the receiver requires an explicit result type and `self` expression;
successor actions retain their existing `^Type` rules.

Action types permit `(T) is void`; anonymous actions declare their own
result explicitly, for example `(value is T) is void { ... }`. `async ... is void` and `async (T) is void` are supported for named actions,
roles, native declarations and bound callbacks. `void` is a result marker,
not a type: there is no user-visible `Future<void>`, null or Unit value.
`await command.commit();` waits for completion without producing a value.
Capturing that await result, passing it as an argument, or placing it in a
collection or value-returning tail is invalid. Typed throws, panic, cancellation,
`defer` and local cleanup follow the ordinary async rules.
A call creates a lazy reusable completion handle: `let pending = command.commit();`
may be followed by `await pending;` more than once. Its inferred internal
completion contract has no source-level type spelling. `spawn` starts it eagerly.
Anonymous actions cannot be async; an action that awaits is a named `async` action.

Explicit receiver result:

```okkama
touch() is Cash {
    self;
}

Cash(digit: 1, cents: 25).touch().touch();
```


#### Explicit early return

`return expression;` evaluates exactly one expression and exits the current
named or anonymous action, including `main`. The expression may be a scalar,
array, map, object, or callable. `return 1, 2;` and `return args...;` are invalid;
return `[1, 2]` to return one array. The declared result type is still checked.
Implicit final-expression results remain supported. The module entry point
can return only an `int` in `0..255`; other actions follow their declared types.

```okkama
first_positive(values is @int) is int {
    for values -> value {
        if value > 0 { return value; }
    }
    return 0;
}
```

Blocks, loops, `if`, `match`, and `try`/`catch` do not form a return boundary.
A functional iteration block also returns from its enclosing action. An explicit
anonymous action forms its own boundary. `catch Error` cannot intercept return.
`return;` is valid in a `void` action; ordinary typed actions require a value.
In a successor action, bare `return;` finishes the staged fields and produces the
usual fresh successor; an explicit replacement expression is forbidden.
Return is invalid directly in constructors, `destroy`, module scope, or a test
body. An action declared inside such a body has its own return boundary.

The value is evaluated once **before cleanup**. All reached `defer` expressions
run from inner to outer scope, LIFO within each scope, before owned destruction.
Returned objects, including objects reached through collections and closure
captures, stay alive for the caller. Code after return does not run or register
defers. A cleanup error cancels a pending successful return; remaining cleanup
still runs and an abandoned owned result is destroyed. A deferred expression
cannot `return` (`` `return` cannot leave the action from a `defer`; … ``, #1246),
and its `next`/`last` cannot leave it for a loop outside it; calling an action
from `defer` only returns from that called action.

Async actions support `return await task;` and await deferred cleanup before
settling their Future. Cancellation while awaiting a return expression also
unwinds cleanup. Cancellation requested during deferred cleanup is delivered
after that cleanup completes, before any result escapes; the Future stays
pending meanwhile. See runnable example (okkama-docs `examples/return-defer.ok`) and the
implementation checklist.

### 18.2 Hidden actions

`hidden` before an action keeps it out of the object's public contract:

```okkama
object Cash {
    has digit is int;

    Cash(digit is int) { digit = digit; }

    reveal() is int {
        self.secret();
    }

    hidden secret() is int {
        digit;
    }
}
```

`hidden` means the same thing everywhere: not part of the public contract. A
hidden object, role, enum or const is not visible outside its module; a hidden
action is callable only through `self` from the same object's actions. Each
action is marked on its own, wherever it stands among the members, and
`hidden async` marks an async action. Only actions take `hidden` inside an
object: a constructor is how the object is made and is always public, and
fields, caps, `destroy` and tests are not part of the contract anyway, so
`hidden Cash(...)` and `hidden has ...` are syntax errors. An action may still
be named `hidden`: `hidden()` is an ordinary public action.

A constructor cannot call any action on its unfinished receiver,
public, hidden or async, including inside `confirm`. Aliases, role references,
bound actions and collaborators cannot bypass this rule. Constructors initialize
fields and validate invariants directly with `confirm`; they may read initialized
fields and inspect parameters or other completed objects. A captured callback
may invoke `self` after construction finishes. Hidden actions cannot be exported
as values: `Hidden action "secret" cannot be used as a value`.

The compiler rejects a direct `self.` call. A constructor may still hand `self`
to a collaborator, and every engine rejects an action called through it while
the constructor has not returned, including calls through a role or a bound
action. A direct call is rejected before its arguments are evaluated (#271):
`Action "describe" on object "Tree" was called before its construction completed`.
If the constructor fails after `self` escaped, the escaped object never
completes, and every later call on it fails the same way. Only objects whose
constructor uses `self` as a value pay for the check.
External calls fail *after* signature selection (so overload
resolution is uniform): `Action "secret" on object "Cash" is hidden`.

### 18.3 Typed action overloads

Actions overload by arity **and** parameter types. A variadic tail counts
as one parameter, and `...int` is a different type from `int`:

```okkama
print(value is int) is int { 1; }
print(value is string) is int { 2; }
print(value is any) is int { 3; }
```

Resolution:

1. Receiver and arguments evaluate exactly once, left to right.
2. Candidates filter by arity and named-parameter shape (a variadic one
   takes at least its fixed prefix); then argument types are checked against
   declared types.
   If a fixed candidate fits, variadic candidates are not considered.
3. Specificity: exact concrete/applied types beat role-compatible types, and
   both beat `any`; a concrete collection element type beats a shape
   containing `any`.
4. A candidate wins only when it is no less specific in **every** parameter
   position and strictly more specific in at least one (positional
   dominance). So `(int, any)` vs `(any, int)` is ambiguous for `(int, int)`.
5. Declaration order never breaks ties. Ambiguity and no-compatible-candidate
   have distinct diagnostics that include the actual argument types.
6. An opaque `any` value is *not* narrowed back to its stored concrete type
   during selection.
7. Named calls additionally filter by parameter names, so same-type
   signatures can be distinguished by name where a positional call cannot.
8. Overloads of one name and arity may declare different results when their
   parameter types differ (#215): the result of a call is that of the
   selected overload.
9. A variadic tail compares its element type with every tail value. A call
   with an empty tail is ambiguous between `f(xs is ...int)` and
   `f(xs is ...string)`; declare `f()` to give it a meaning.

```okkama
total(values is ...int) is int { 0; }
total(a is int) is int { a; }      // total(1) — this one; total(), total(1, 2) — the tail
```

Constructors use the same selection (17.2). Native functions do not overload.

### 18.4 Variadic actions

An action (or role signature) may declare one typed variadic tail after any
fixed prefix:

```okkama
format(pattern is string, values is ...any) is string {
    let materialized is @any = values...;
    pattern;
}
```

- The variadic parameter is unique, final, explicitly typed, and defaultless.
- Calls are positional-only and must supply the whole fixed prefix; the tail
  takes zero or more values, each deeply checked against the element type.
  `...any` boxes each heterogeneous tail value independently.
- Inside the body, the bare parameter is an opaque `varargs<Type>` binding —
  not an array, not usable in ordinary expressions.
- `values...` is a dedicated unpack. It is allowed as the complete RHS of a
  `let`, as the complete value of a constructor field bind, as a `for` source,
  or as the final positional argument of another variadic action or full
  constructor:

```okkama
let checked is @int = values...;

for values... -> value {
    value;
}

delegate(pattern is string, values is ...string) is string {
    Formatted(pattern, values...).string();
}
```

A `...string` tail also takes values that are not strings and turns each
into text with its own `string()`: `int`, `float`, `rat`, `byte`, `bool` and
`char`, and objects and role values whose type answers `string() is string`.
The conversion is static, and it is the last resort: a signature that fits the
call as written wins, so `kind(1, "a")` still picks `kind(values is ...any)`
over `kind(values is ...string)`. A value without `string()` is rejected. A
spread `values...` is not converted; its elements must already be strings, so
`delegate` above takes `...string`, not `...any`; a spread of another element
type is rejected at the spread: `Constructor "Formatted" takes ...string; a
spread of @any is not converted, so its elements must already be string`
(#970).

```okkama
out.writeln("count: ", 5, ", ready: ", true);       // count: 5, ready: true
out.writeln(Formatted("{} version {}", id, id.version()));
```

`name...` accepts an array or a real variadic binding and expands one level:

```okkama
let nums is @int = [1, 2, 3, 4, 5];
let bytes = @byte(nums...);
let framed = @byte(0, nums..., 255);
```

Ordinary actions and constructors require a variadic tail and the complete
explicit fixed prefix. They accept one final positional spread and check each
element strictly against the tail type. Array casts accept multiple spreads
in any position and explicitly convert each expanded element. No recursive
flattening or any unboxing occurs. Empty sources contribute zero arguments;
their retained element type still supplies generic constructor evidence.
An array-valued expression may be unpacked directly, for example
`@byte(@int(1, 2)...);`. It evaluates once. Named, array-literal and return
spread remain invalid.
On the right of a stream write, `out <- @string(1, 2, 3)... <- endl;`
writes `123` followed by a newline. The complete array expression evaluates
once, then each element uses ordinary stream-source validation. An empty
source makes no writes. Failure stops subsequent elements and chain sources;
completed writes are not rolled back. Use parentheses for an awaited array:
`out <- (await source.words())...;`. Postfix `...` already binds above `<-`.
The same expansion rules hold across `await`. See the
[array spread guide](array-spread.md) and runnable example (okkama-docs `examples/array-spread.ok`).

### 18.5 Anonymous actions and action-value types

An **anonymous action** uses the same declaration syntax as a named action,
with the action name omitted. Its parameters are explicitly typed, and its
result is mandatory, including `is void` for an effect-only action.

```okkama
let answer = () is int { 42; };
let double = (value is int) is int { value * 2; };
let add = (left is int, right is int) is int { left + right; };

answer();
double(10);
add(7, 8);
```

It is not a second global function model. Conceptually, the result is an
anonymous immutable object with one callable action. Internally the runtime
stores the parameter list, body, source position, and an immutable snapshot of
the visible bindings referenced freely in the body, including nested actions.

That environment makes anonymous actions lexical closures:

```okkama
let make_adder is (int) is (int) is int = (amount is int) is (int) is int {
    (value is int) is int { value + amount; };
};

let add_ten = make_adder(10);
add_ten(5); // 15, even after make_adder's call has ended
```

Parameters and local declarations shadow captured names. Each action captures
values and declared types at creation: later rebinding outside the action does
not change the snapshot, and declarations appearing later are not captured.
Rebinding a captured name inside the action is an error (`Cannot rebind
captured variable "counter" inside an anonymous action`): the capture is a
snapshot, and rebinding it would change nothing outside. To keep state across
calls, return the successor and let the caller hold it. The action's own
parameters and locals, including ones that shadow a captured name, stay
rebindable under the ordinary rules. Capturing an object preserves its
identity; it does not copy the object.

An escaping action transfers ownership of captured local resources through the
same rules as an object containing those resources. Unreferenced locals are
not retained. A reference to `self` or one of its fields or actions retains
that receiver. Access permissions from the declaring action remain in force
even when the receiver is not captured.

Anonymous actions use ordinary lexical scope. A local binding becomes visible
only after its initializer has been checked, so an anonymous action assigned to
a `let` cannot refer to itself through that binding: inside the initializer the
name is undefined, or it is an outer binding of the same name if one is
visible. Names declared later are not visible either. Anonymous actions capture
values declared before them; use named object actions for recursion.

The public type of an action value is its exact signature:

```okkama
() is int
(int) is int
(int, int) is int
((int) is int, (int) is int) is (int) is int
```

Each anonymous action declares its own immutable signature. A typed `let`,
an object or role action parameter, or a declared action result checks that
signature:

```okkama
object Apply {
    has input is int;
    Apply(:input);

    value(operation is (int) is int) is int {
        operation(input);
    }
}

let double is (int) is int = (value is int) is int { value * 2; };
Apply(input: 10).value(double); // 20
```

Signatures may nest and may contain collection, generic, object, and role
types. They participate in generic substitution, role conformance, action
results, and fixed overload selection. Compatibility is exact: an already
typed action value cannot be silently retyped. Explicit anonymous signatures
participate in overload selection; parameter/result variance is not added.

Pass anonymous actions as ordinary arguments, including named arguments:

```okkama
Apply(input: 21).value(operation: (value is int) is int { value * 2; });
```

Ordinary parentheses still group expressions: `(value)`, `(a + b)`, and
`(receiver.value())`. A parameter name followed by `is`, or an empty parameter
list, identifies an anonymous declaration; its result and block are required.
Callable types omit parameter names: `(int) is int`, `() is void`, and
`() is (User) is bool`. `void` is legal only in the result position.

Old `-> value { ... }` declarations, `(T) -> R` types, and trailing member-call
sugar are rejected. The arrows in `values.map() -> value { ... }` and
`for values -> value { ... }` belong to separate constructs and remain valid.

Current boundaries are intentionally narrow:

- action-value calls are positional and exact-arity; named calls are rejected;
- anonymous parameters require explicit types and cannot be variadic;
- a trailing comma in an anonymous parameter list is rejected;
- no implicit currying, partial application, or async anonymous actions;
- no recursion through the `let` that holds the action: the binding is not
  visible in its own initializer (use a named action);
- action values cannot cross `any` or the native ABI;
- there is no automatic conversion to an arbitrary user role;
- each call is a control boundary: `next`/`last` cannot escape into an outer
  loop, while `throw`, `catch`, and per-invocation `defer` follow ordinary
  action rules.

### 18.6 `once let`

`once let name = value;` keeps a value the object computes once. The first
time the statement runs, the value is computed and stored in a hidden slot of
`self`; every later run on the same object reads the slot (#491). Objects are
immutable, so a value that depends only on them stays right:

```okkama
object Stats {
    has source is Source;
    Stats(:source);

    maximum() is int {
        self.values().reduce(self.values()[0]) -> best, item { if item > best { item; } else { best; } };
    }

    // One kept value, shared by every action that calls it.
    hidden values() is @int {
        once let kept = source.items();
        kept;
    }
}
```

The rules keep the stored value right for every later call:

- `once let` stands among the statements of an object's action, not in a
  nested block, a constructor, a cap, a test or `main`.
- Its value reads only fields, `self`, constants and earlier `once let`s. A
  parameter or an ordinary local makes the value depend on the call:
  `once let cannot depend on "n"`.
- Its value has no effects. Natives that reach the clock, files, the
  network, processes, randomness or the environment are refused, and so are
  `Cell`, the `async` objects, `await` and `spawn`. The compiler follows
  calls into concrete objects' actions and constructors. Calls through a role
  or a function value are trusted: that the input answers the same each time
  is part of the contract.
- The value holds no resource (an object with `destroy`), because it would
  outlive the scope that releases it. A function value or a role value
  counts as a resource only if it can hold one in this program: a function
  type when some closure of that type captures a resource, a role when some
  object that does it is a resource. The compiler decides this over the
  whole program, so a generic library may keep a closure or a role value in
  a `once let` for every caller that passes plain ones (#520).

A slot is not part of the object's value. `==`, map keys and `Dumper` ignore
it, so an object compares equal before and after its first answer. A
successor (`^field = …`) starts with empty slots: its fields changed, so the
old answers no longer hold. When the value throws, the slot stays empty and
the next call computes again.

## Chapter 19. Successor Actions and Immutability

Objects are immutable after construction. The *only* way to express a state
change is a **successor action** — an action whose return type is `^Type`:

```okkama
object Bottle {
    has opened is bool = false;

    Bottle() {}

    open() is ^Bottle {
        confirm !opened else throw BottleAlreadyOpened();
        ^opened = true;
    }
}
```

Semantics:

- `^field = expr;` (**successor assignment**) stages a field update. It is
  valid *only* inside `is ^Type` actions — never in ordinary actions,
  constructors, `destroy`, or module code. Misplacement is a
  semantic error before execution.
- The staged field must exist and the value must match its declared type.
- When the action completes, the runtime builds a **new object**: current
  fields copied, staged updates applied. The original is untouched.
- The successor is a fresh identity with an independent lifetime (Chapter
  20).
- Locally owned objects retained by staged fields stay alive until the
  successor action finishes, including objects introduced in nested blocks.
  A caught failure in a nested block does not invalidate those fields.
  Successful completion transfers ownership of the final fields to the caller;
  the body's last expression does not determine which objects escape.
- If the action fails midway, no partial successor is produced and the
  staging context is cleared. Its owned resources are destroyed, including
  staged field objects; resources borrowed from the original remain borrowed.

**The result must be consumed.** Statically visible loss is a semantic error,
because the caller would silently keep operating on stale state:

```okkama
let bottle = Bottle();
bottle.open();               // error: successor result must be used
let opened = bottle.open();
let saved = [opened];        // storing in an aggregate consumes it
```

Successor actions chain, since each returns a real object:

```okkama
let closed = Bottle().open().close();
let saved = [closed];
```

A binding alone is not enough: `let unused = bottle.open();` fails if it dies
without use. A receiver call, argument, return, field binding, eligible rebind,
or aggregate storage consumes it. Aliases share the obligation; bare discarded
reads do not count. Every normal branch must consume the value. Loops cannot
prove use merely by mentioning it in a possibly unexecuted body.

Throw/panic may abandon pending values. Catches conservatively begin with the
try-entry obligations, so use only inside a try may need an additional use on
the handler path. A reached defer can consume a binding at its own scope exit,
after intervening rebinds. An early return from a nested scope conservatively
cannot rely on an enclosing defer.
Closure creation alone is not use. A closure carries the obligations of the
successors its body uses on every normal path (a body that uses a capture on
one branch only does not carry it, and the capture must be used elsewhere).
Binding the closure to a local or to aliases keeps them, and one obligation
shared by several closures or aliases stays one. Invoking the closure uses
them; returning it, passing it as an argument, or storing it in an aggregate or
a field transfers them. A transfer, like passing a successor value, does not
prove that the receiver ever calls it. A bound action (`later.count` without a
call) carries its successor receiver's obligation by the same rules, while a
direct call `later.count()`, and a chain such as `bottle.opened().is_open()`,
uses the receiver at once. An async successor's obligation moves into its
future, which must be awaited or handed on: await transfers the obligation to
its result; passing, returning or storing the future, or spawning it, transfers
the future itself. A successor future is accepted where its plain future is
expected, `Future<Counter>` for `Counter(n: 1).bumped()`: as an argument, a
field or a declared result, and that boundary is the use (#790). A typed local
(`let pending is Future<Counter> = …`) is not a handoff: the local keeps the
obligation until it is awaited or handed on. The conversion goes one way, the
result type stays the same, and there is no `Future<^C>` syntax or general
future covariance. The receiver awaits an ordinary `Future<Counter>`: like
passing a successor value, handing the future on does not prove the transition
is used. Reading `done()` or `cancelled()` does not. An explicit
`cancel()` discharges the obligation: the program decides, in its text, that
the transition will not happen. Runtime discard guards remain for dynamic cases.
These checks concern language-level consumption, not persistence or business
usefulness; they do not forbid using an already consumed object again.

```okkama
object Counter {
    has n is int;
    Counter(:n);
    async bumped() is ^Counter { ^n = n + 1; }
    n() is int { n; }
}

object Waiter {
    Waiter();
    async take(f is Future<Counter>) is int {
        let c = await f;
        c.n();
    }
}

async main() is int {
    let pending = Counter(n: 1).bumped();
    await Waiter().take(pending);   // the handoff uses `pending`
}
```

A successor names a real domain transition or its resulting state, such as
`opened()`, `advanced()`, or `enqueued(value)`. It is not a license to expose
one successor per field. Immutable copy-setters and stepwise configuration
builders still model public setters; use complete constructor state, composed
value objects, or decorators instead.

Two more rules keep a successor honest:

- On an object, a successor returns its own type: `open() is ^Bottle`.
  Declaring `is ^Package` on the object is a semantic error
  (`must return ^Bottle; declare ^Package in a role signature`); `^Role`
  results belong in role signatures and are implemented as `^Self`.
- The body's final expression is evaluated and discarded, as in a void
  action. Ending a successor with a value of its own type — `self;` or
  `Bottle();` — is rejected like `return value;`: it reads as a replacement
  result that would be silently ignored.

Successor types compose with roles: `^Bottle` satisfies `^Package` when
`Bottle does Package` (Chapter 22). A call through the role returns the new
object as a restricted `^Package`.

A successor may be hidden: an internal transition that only the object's own
actions call through `self`. It keeps the must-use obligation and cannot
implement a role action:

```okkama
object Door {
    has open is bool = false;
    Door();
    toggled() is Door { if open { self.shut(); } else { self.opened(); } }

    hidden opened() is ^Door { ^open = true; }
    hidden shut() is ^Door { ^open = false; }
}
```

This is the EO immutability discipline with runtime teeth: state transitions
are explicit in signatures (`is ^Type`), visible at call sites (`let opened =
bottle.open()`), and impossible to fake through hidden mutation.

### 19.1 `Cell`: a mutable value in synchronous code

Some state is genuinely a variable: a running total, a parser's position,
headers gathered while reading. `reduce` covers most accumulations; where it
reads badly, `cell::Cell` is the one explicit mutable container:

```okkama
import "cell" take Cell;

let total = Cell(0);
for items -> item { total.replace(total.value() + item.price()); }
total.value();
```

- `Cell(value: initial)`, `value()`, `replace(value)`. It is not a resource:
  no `close()`, nothing to destroy. Values read from it are ordinary immutable
  values; cells compare by identity.
- **A cell stays in synchronous code**, checked by the compiler: an async
  action cannot create, receive or use one (`A Cell cannot be used in an async
  action`), and an object's field cannot hold one. Synchronous code has no
  suspension point, so every read and write is whole with respect to tasks; a
  sync action that uses a cell may be called from async code.
- State shared between tasks is `async/atomic`'s `Atomic`, with
  `compare_and_replace` and an explicit `close()`.

## Chapter 20. Ownership, Scope, and `destroy`

### 20.1 `destroy` blocks

```okkama
object File {
    has path is string;

    File(path is string) {
        path = path;
    }

    destroy {
        // cleanup side effects go here
        path;
    }
}

main() is int {
    {
        let file = File(path: "data.txt");
    }   // file.destroy runs here
    return 0;
}
```

- At most one `destroy` per object. It is not callable; it runs automatically
  when the owning environment exits.
- It may read `self` and fields; it must not use successor assignment.
- Destruction is deterministic and tied to lexical scope — **not** to the
  host garbage collector.
- If a destroy block fails, the runtime reports it as a runtime error; a body
  failure that triggered the unwind takes precedence over cleanup failures.

### 20.1.1 `async destroy`

A resource whose cleanup must wait — flush a socket, let a server drain —
declares `async destroy` (#154). It is awaited where its owner's scope ends,
in the same reverse order, also on `return` and on a failure:

```okkama
object Connection {
    has socket is Socket;
    Connection(:socket);

    async destroy {
        await socket.flush();
        socket.close();
    }
}

object Server {
    Server();

    async serve(socket is Socket) is void {
        let connection = Connection(socket: socket);
        await connection.handle();
    }   // the destroy is awaited here, before serve's Future settles
}
```

- Such an object — or one holding it in a field, an array or a map — can be
  owned only in an async action (or a constructor of an object that has an
  async destroy itself). In synchronous code it is a compile error:
  `Connection has an async destroy; own it in an async action`. Borrowing it
  as an argument of a synchronous action is fine.
- A cancellation that arrives while the destroy awaits does not interrupt it:
  the task receives `Cancelled` at its next await, after the scope has closed.
- This replaces a `defer close` plus a `defer await settled` pair and helper
  objects that exist only to await in cleanup.

### 20.2 Ownership follows identity, not names

A lazy ordinary async call retains its receiver and evaluated arguments in the
ownership graph before it starts. An escaping Future transfers fresh owned
dependencies; borrowed outer resources retain their existing owner. Cancelling
before startup or never awaiting the Future still permits exactly-once cleanup
at the owning scope's exit. Once the action completes, the inputs its result
does not keep are destroyed before the Future publishes that result. Runtime
operations (channel sends and receives, collectors) keep their inputs until the
Future itself goes.

Fresh identities in one acquired aggregate register in creation order, so map
key sorting and closure capture enumeration cannot change reverse cleanup order.
Owned typed Error payloads move through unwind to the matching catch scope;
bare rethrow and automatic causes retain them. Other try locals are cleaned
before catch. Uncaught payloads are drained before native registry shutdown.

Objects bound with `let` are owned by the current environment. When the
environment exits, owned objects run `destroy` in **LIFO** (reverse
construction) order. The precise rules:

- Introducing another binding for an object *already reachable* from the
  current lexical environment creates a **borrowed alias**, not a second
  owner. No double destruction.
- Existing caller-owned receivers and parameters remain borrows. A fresh
  receiver or argument with no owner is adopted by the called action before
  bindings are defined; anonymous actions adopt fresh arguments as well.
- Arrays, map values, object fields, and `any` transport preserve the
  identities they contain; repeated references never duplicate ownership.
- Fresh object identities first introduced inside a newly bound aggregate are
  owned by that binding's environment.
- A lazy async action started by `await` transfers fresh result ownership to
  that awaiting lexical scope, even when a continuation resumes after suspension.
  Extracting and returning a child value does not keep its containing owner alive;
  the owner is destroyed at scope exit while the returned child escapes.
- Every owned identity enters destruction **at most once**, even if its
  destroy block fails, and aliasing `self` inside `destroy` cannot re-enter
  destruction.
- Successor objects have fresh identities and independent lifetimes.
- Unbound expression values receive a lexical owner. Fresh action inputs are
  cleaned at action exit unless they escape through the result. Standalone
  object expressions are cleaned when their lexical scope exits.
- Async continuations register expression results in their explicit lexical
  environment, including conditional tails and deferred expressions.
- Channel messages pin their actual resource graph until delivery and receiving
  scope completion. Returning a received value transfers that pin. Existing
  source aliases retain their owner; repeated messages never duplicate destroy.
  Closing preserves buffered values; cancellation releases undelivered pins.
  When all channel capabilities finish, unread messages are cleaned.

Completed resource constructors remain tracked until a binding or action takes
ownership. If a later argument, array element or operator fails, earlier fresh
resources are still cleaned at scope exit. Unfinished constructor self is never
published into this journal. VM-created successor identities and fresh Channel
endpoints use the same admission journal. An async successor fixes its result
owner at action startup; an unrelated action signalling its wait does not acquire
that result. A valued `last resource;` transfers the reachable
resource out of its loop; `last;` without a value keeps ordinary loop control.

The runtime can omit ownership walks for a completed immutable object only when
it has no destroy bodies or intrinsic state, and every actual field
is already proven resource-free. Its detached field table is frozen before that
proof is retained. Declared types alone are insufficient. Futures, actions,
capability-bearing fields and uncertified host objects keep conservative traversal.

A role or array cursor can retain this proof only for its entire certified
origin. Selecting safe fields does not hide a resource in other fields. The
wrapper metadata is fixed before retaining the proof; role access
boundaries remain unchanged.

The standard HTTP1 reader drains a separate supervision scope for each physical
read. Its memoized result and cancellation remain intact, and it does not close
the borrowed source. This bounds retained Future history; it does not establish
lower RSS or network latency.

### 20.3 Cleanup interaction summary

On every block exit, including return and failure, the runtime performs
deferred expressions (LIFO), then owned-object destruction (LIFO). Inside
`try`/`catch`, unrelated try-owned objects are destroyed before catch selection;
owned Error payloads move into the matching handler.

## Chapter 21. Lexical Scope Boundaries

Okkama is lexically scoped, strictly. A declaration body never closes over
the runtime environment of its caller. The boundaries:

- `main` executes in its own root environment.
- Receiver, action arguments, constructor arguments, and construction field
  expressions evaluate in **caller** scope, left to right.
- An action body sees only `self`, receiver fields, its declared parameters,
  and locals it (or its lexical children) introduces.
- A constructor body sees `self`, its parameters, its field bindings, and its
  own locals.
- `destroy` sees only `self`, receiver fields, and their own
  locals.
- Field defaults execute in declaration scope (Chapter 16).
- Nested blocks, branches, and loop iterations are lexical children of the
  body containing them.
- Imported declarations never capture locals of the importing module.
- An anonymous action is an explicit expression value, not a declaration
  body: it retains the enclosing locals, parameters, and `self` visible where
  it is created. A later caller's locals are never added to that capture.

So this fails — and that is the point:

```okkama
object Reader {
    Reader() {}

    read() is int {
        leaked;   // compile-time error: Undefined variable "leaked"
    }
}

main() is int {
    let leaked = 42;
    Reader().read();
}
```

Data crosses a declaration boundary only through explicit arguments,
construction fields, and receiver fields. Pass what you need:

```okkama
let amount = 42;
Sink().push(amount);
```

---

# Part V — Abstraction

## Chapter 22. Roles

Roles are Okkama's contracts — nominal, explicit, and behavioral:

```okkama
role Package {
    open() is ^Package;
    close() is ^Package;
}
```

An object implements a role explicitly with `does` (multiple roles are
comma-separated):

```okkama
object Bottle does Package {
    has opened is bool = false;

    Bottle() {}

    open() is ^Bottle {
        ^opened = true;
    }

    close() is ^Bottle {
        ^opened = false;
    }
}
```

Conformance is checked at registration:

- every required role action must exist on the object;
- parameter types and fixed/variadic shape must match **exactly**;
- return types must be *compatible* — in particular `^Bottle` satisfies
  `^Package` because `Bottle does Package`;
- a role may declare same-name/same-arity signatures when their complete
  parameter type vectors differ, and those overloads may declare different
  results (`value(n is int) is int` beside `value(s is string) is string`);
  the signature a call selects decides its result. Exact duplicates are
  errors.

Once an object conforms:

- concrete values are assignable to role-typed boundaries (`let p is Package
  = Bottle();`, role-typed fields, parameters, returns, catch clauses,
  collection elements);
- role-typed calls dispatch to the concrete object with the same typed
  overload rules;
- nominality matters: an object with the right shape but no `does` clause
  does **not** satisfy the role. Contracts are declared intent, not
  structural accident.

Roles are the backbone of composition (Chapter 30): depend on `Package`, not
on `Bottle`.

### 22.1 Access through a role

A role type restricts what its holder can do, not only what is checked at the
boundary:

```okkama
role Presentation { label() is string; }

object Customer does Presentation {
    has number is int;
    Customer(:number);
    label() is string { "customer " + number.string(); }
    id() is int { number; }
}

let shown is Presentation = Customer(number: 7);
shown.label();     // ok
shown.id();        // error: Role "Presentation" has no action "id"
```

The restricted reference points at the same object; nothing is copied, and the
implementation still runs on its full `self`. The restriction survives aliases,
parameters, fields, results, collections, bound actions, generic inference
(`T` becomes the role), `Maybe`/`Presence` and enum payloads, and boxing into
`any`. Named arguments use the role's parameter names. A covariant successor
result `^Customer` comes back as `^Presentation` when the role declares it,
and the must-use obligation stays.

An object becomes a role reference only where the role is already the
expected type: a typed `let`, a field, a parameter of an action or of a
builtin (`shapes.contains(Square(side: 2))` on a `@Shape`), a result, the
fallback of a `Maybe<Shape>` or of `find()`, and the branches of an `if`,
`match` or choice whose value has a declared role type. Elsewhere the static
types stay exact: `shape == Square(side: 2)` is rejected (compare through a
role-typed binding), and `if c { Rect(w: 1, h: 2); } else { Square(side: 2); }`
with no declared type does not look for a role the two share.

There is no way back: a role cannot be assigned to the concrete type
(`Cannot initialize variable "c" of type Customer with Presentation`), and
`any` never narrows. A role may cross into another role only if the original
object nominally does it and every target action is already exposed by the
current role — narrowing, never widening.

Exceptions do not reopen it either: objects cannot do `Error`, so a role
reference to an object can never be thrown, and no `catch` can name an object
type.

### 22.2 Roles as state views

Because a successor declared on a role returns the *next role*, roles can
describe the states of a protocol: each role exposes only what is valid in
that state, and an invalid transition does not type-check. Section 30.6 shows
the full pattern.

### 22.3 Operator roles

Module `operators` gives arithmetic operators a meaning for objects (#215).
Each operator has a role; the first type parameter is the right operand, the
second the result:

| Role | Action | Operator |
|---|---|---|
| `Adding<T, R>` | `plus(other is T) is R` | `a + b` |
| `Subtracting<T, R>` | `minus(other is T) is R` | `a - b` |
| `Multiplying<T, R>` | `times(other is T) is R` | `a * b` |
| `Dividing<T, R>` | `divided(other is T) is R` | `a / b` |
| `Remaindering<T, R>` | `remainder(other is T) is R` | `a % b` |
| `Negating<R>` | `negated() is R` | `-a` |

```okkama
import "operators" take Adding, Subtracting;
import "compare" take Comparing, Order;

object Money does Adding<Money, Money>, Subtracting<Money, Money>, Comparing<Money> {
    has cents is int;
    Money(:cents);
    cents() is int { cents; }
    plus(other is Money) is Money { Money(cents: cents + other.cents()); }
    minus(other is Money) is Money { Money(cents: cents - other.cents()); }
    order(other is Money) is Order { cents.order(other.cents()); }
}

let total = Money(cents: 250) + Money(cents: 75);   // total.plus(...)
total > Money(cents: 300);                           // order() == Order.greater
```

- With an object, a role reference or a role-bounded type parameter on the
  left, `a + b` is `a.plus(b)`. The type must declare the role: an action
  named `plus` without `does Adding<…>` gives no `+`
  (`Operator + cannot be applied to Plain and Plain: Plain does not do Adding`).
- The right operand is checked like any argument, with no implicit
  conversion, and the selected overload must be a role instance the type
  declares. One role may be declared several times with different
  arguments: `Instant` does `Subtracting<Duration, Instant>` and
  `Subtracting<Instant, Duration>`, so `later - minute` is an `Instant` and
  `later - start` a `Duration`.
- `<`, `<=`, `>`, `>=` go through `compare.Comparing<T>`: `a < b` is
  `a.order(b) == Order.less`. `==` stays structural.
- In std: `BigInt` (`+ - * / %`, `-a`, ordering; `/` truncates toward zero;
  `BigInt(7)` and `.int()`, since a BigInt holds an `int`, #189),
  `Duration` (`+ -`, `-a`, ordering), `Instant` and `MonotonicInstant`
  (`+ Duration`, `- Duration`, `- Instant`, ordering), `Decimal` (ordering).

Ordinary std integer quantities use arbitrary-precision `int` (#511):
`Json.integer()` and `Row.integer(name)` return `int`, their optional readers
return `Maybe<int>` or `Presence<int>`, and `Duration.nanoseconds()` returns
`int`. `Json.int()` and `Row.int(name)` still require the signed 64-bit range.
`Decimal.coefficient()`, `BigRational.numerator()` / `denominator()`, HTTP body
lengths, plist integers and UIDs, sizes and counters also use `int`. Domain
objects and the explicit `BigInt` numeric wrapper remain available.

Pass `7` where an ordinary API formerly needed `BigInt(7)`; use an integer
result directly instead of appending `.int()`. Integer quotient is explicitly
`(a / b).int()` (truncation toward zero); `%` keeps the dividend's sign.
For untrusted exponents use `BoundedPower(base: 10).int(exponent, 4096)` from
`numbers/bigint`; it checks the result-bit budget before an oversized product.

## Chapter 23. Role Fakes and Testing

Elegant Objects argues that an interface should ship its own fake so tests
never build ad-hoc mocks. Okkama builds that into the role:

```okkama
role Package {
    open() is ^Package;

    fake {
        has opened is bool = false;

        open() is ^Package {
            ^opened = true;
        }
    }
}
```

- A role may contain at most one `fake` block, registered as role metadata.
- `Role.fake()` constructs the fake — **only in explicit test mode**. In
  production mode the call is rejected.
- Fake `has` declarations define typed receiver state; every field must have
  a default, because fakes take no constructor parameters. Defaults evaluate
  per construction.
- Fake actions must satisfy the role contract exactly (name, fixed/variadic
  shape, parameter types, return type) and may read fields and stage
  successor updates through `^field`.

For mutable test-local values, use `Cell` from `cell`: `value()` reads the
value and `replace(value)` updates it. Use `Atomic` from `async/atomic` for
async code or state kept in object and fake fields; `Cell` cannot be stored in
fields. A fake field such as `has calls is Atomic<int> = Atomic(0);` gives each
construction its own state. Ordinary test objects use the same containers.

### 23.1 Test blocks

Test blocks are declared at module, object, or role level:

```okkama
test "open then close returns original" {
    let bottle = Bottle();
    test.is(bottle.open().close(), bottle);
}
```

Use explicit `async test` when the body needs `await`:

```okkama
object Worker {
    Worker();
    async value() is int { 7; }
}
async test "async result" {
    let result = await Worker().value();
    test.is(result, 7);
}
```

This declaration is available at module, object and role scope and uses the
same `-t` command. Ordinary tests remain synchronous. Async tests use the normal
scheduler and await/typed-failure machinery; assertions may contain await
directly, and the contextual `test` capability remains available to async
helpers. Repeated awaits follow the ordinary reusable-Future rules.

An async test completes without producing a value; its ordinary tail expression
is discarded, and `return` remains restricted to actions. The runner waits for
body completion and defer/destroy cleanup before recording pass/fail or starting
the next case. Pending spawned tasks are cancelled and drained under the normal
root-task policy; unobserved failures belong to that test. Throw, panic and
runtime failures fail the current case while subsequent cases still run.
There is no implicit test timeout. Async tests are pruned in production and
share discovery, naming and assertion rules with sync tests. No generated main
wrapper is needed.

Production parsing reads a test or fake header and skips its balanced body
without parsing it, so test-only inner grammar cannot affect production; the
declaration is then removed before the program is checked
(`okkama ast --mode production` still shows it, with a skipped body). Run tests with:

```text
okkama run -t path/to/module.ok
okkama run -t --filter parse path/to/module.ok
```

`--filter TEXT` runs only the tests whose names contain TEXT, literally and
case-sensitively; repeated, the tests that contain any of the texts.

`--report human|json|junit` picks how the run is reported. `human`, the
default, shows each test as it runs (`=== RUN`, then `--- PASS`, `--- FAIL`
with its failed checks, or `--- SKIP` with its reason) and the verdict. `json`
writes one JSON document and `junit` JUnit XML for CI; both own standard output,
and what the tests print goes to standard error. Every report lists the tests in
declaration order. `--seed N` (0 to 2^53 − 1) runs the selected tests in the
order the seed shuffles them to, the same order for the same seed; the human
report starts with `=== SEED  N`, and the JSON and JUnit reports name the seed
and, in JSON, when each test ran. Without `--seed` the tests run in declaration
order. The seed orders tests only: a property's generator keeps its own seed.
The tests run in this process. The exit status is 0 when no test failed, 1 when
one did (and, as before, when a filter selects none), 2 for a wrong command
line, and 4 when the run reached no verdict: a source error, no test to run, or
an engine error. TAP is not a report format yet.

`--workers N` runs each selected test in a process of its own instead, at most
N at a time. What a test prints is captured, each stream up to 64 KiB (more is
cut and marked), and reported with the test: under a failed test in the human
report, as `stdout`, `stderr` and `truncated` in JSON, as `system-out` and
`system-err` in JUnit. `--test-timeout SECS` (with `--workers` only) stops a
test's process after that many seconds of monotonic time and reports it as
timed out; a worker that dies without a result is reported as crashed. Both
fail the run. The report keeps declaration order whichever worker finishes
first. Workers share the terminal's process group, so Ctrl-C stops them too;
processes a test starts itself are not stopped with a timed-out worker.

The runner retains test/fake AST across imports but executes only tests of
the root module, in every file given on the command line; tests of imported
modules do not run. It does not run or require `main`. Object/role test names are
displayed as `Owner :: name`; this is namespacing only, with no implicit
`self` or hidden-access exception. A test may stand anywhere in an object's
body, also between hidden actions. Test names must be unique within the
module (per owner for object/role tests); duplicates are semantic errors
before any test runs.

Each test uses its declaring file's imports, including object/role-owned tests.
When several files form one module, their tests keep separate import scopes;
an import in one file does not become visible to a test in another file.

Every running test receives an automatic `test` binding—no import:

```okkama
test.ok(condition);
test.is(actual, expected);
test.isnt(actual, expected);
test.close(actual, expected, tolerance);
test.text(actual, expected);
test.bytes(actual, expected);
test.fail("explanation");
test.skip("reason");
```

`ok` requires exact bool; `is` and `isnt` use strict/deep Okkama equality;
`close` takes three floats and passes when the values are equal or no further
apart than the tolerance (a NaN is never close; a negative tolerance fails);
`text` compares two strings and reports where they part: the scalar, its line
and column in the expected text, and eight scalars around it; `bytes` compares
two `@byte` arrays and reports the first differing offset, or the sizes;
`fail` records its string. `skip` ends the test and reports it as skipped
(`--- SKIP: name` and the reason): the code after it does not run, no `catch`
takes it, and cleanup runs as for any failure. A skipped test does not fail the
run, unless an assertion failed before the skip. At this trusted assertion boundary, values carried
through `any` parameters can be compared recursively without becoming visible
or narrowed in source code. Ordinary `any` equality remains forbidden.

The binding follows the complete dynamic execution of one test, so an action
from an imported module can delegate to it. It is still contextual rather than
first-class, fresh for every case, and absent outside test execution. Failed
assertions do not abort the block. An uncaught throw, panic, runtime, defer, or
destroy failure ends only the current test, cleanup finishes, and the next test
runs. The Go-like reporter returns process status 0 when no test failed
(skipped tests do not fail) and 1 otherwise. There is no `test.panics`: panic is intentionally
uncatchable.

`test.throws(Type) { … }` asserts that a block throws: it fails the test
unless the block throws a `Type` (an error type, enum or role, as after
`catch e is`), and its value is the caught error, for further checks:

```okkama
let refused = test.throws(Refused) { Gate().check(0); };
test.is(refused, Refused.because("non-positive"));
```

It means exactly `try { …; panic "test.throws: the block did not throw Refused"; }
catch e is Refused { e; }`; another error still propagates and fails the test.

`test.case(name) { … }` gives one row of a table of cases its own name in the
report (#809):

```okkama
test "postage at every boundary" {
    for cases -> row {
        test.case(row.name()) {
            test.is(row.got(tariff), row.wanted());
        };
    }
}
```

Each sub-case is reported under its test as `Test/name`, with its own outcome:
a failed check or an error the block throws fails that sub-case, the sub-cases
after it still run, and the test fails when one of them failed. A name runs
once per test (a repeated one fails the test and its block does not run), and
sub-cases do not nest: `test.case` inside another ends the test with a failure
of the outer one. `test.skip` inside a sub-case skips it and, as always, ends
the test; sub-cases not reached have no result. A failure outside every
sub-case is the test's own. `--filter Test/name` runs the tests whose names
contain `Test`, and of their sub-cases only those whose names contain `name`;
the test's code around them runs, the other blocks do not. A test the filter
reaches but none of whose sub-cases match is skipped with that reason. The
totals count sub-cases, and a test with sub-cases only when it failed or
skipped outside them; JSON lists the sub-cases under their test with an `id`,
and JUnit has one test case per sub-case. The test stays the unit that runs.

Checks beyond `test.ok`, `test.is` and `test.isnt` are objects from
`testing/check`, each run with `.check()` inside a test:

```okkama
import "testing/check" take CloseTo, TextEquals;

test "total" {
    test.ok(true);
    test.is([1, 2], [1, 2]);
    test.isnt("draft", "paid");
    CloseTo(actual: 0.1 + 0.2, expected: 0.3, relative: 1e-9, absolute: 0.0).check();
    TextEquals(actual: rendered, expected: wanted).check();   // shows a diff
}
```

A failed check fails the running test with its message; `SequenceEquals`,
`MatchingRegex` and the async `Eventually` follow the same shape. A check
cannot run outside a running test.

## Chapter 24. Enums

```okkama
enum Status = (ready, failed, done);
```

- Enum names are type names; cases are lowercase identifiers.
- Cases are referenced with member syntax: `Status.ready`.
- Enum declarations register before `main` runs; duplicate enums and
  duplicate cases are errors.
- An enum value infers as its enum type, and typed boundaries accept only the
  matching enum type.
- Equality compares enum type and case — two different enums' cases never
  compare equal; they error like any mixed category.
- Enum values work directly in `match` cases:

```okkama
match status {
    case Status.ready  { "go"; }
    case Status.failed { "stop"; }
    else               { "wait"; }
}
```

Enums are values, not integers: there is no ordinal, no implicit numeric
conversion, and no case fall-through.

### 24.1 Variants with payloads

A case may carry typed payload fields, given positionally in declaration order
when constructing and matching:

```okkama
enum Reading<T> = (empty, value(item is T), pair(left is T, right is T));

let reading = Reading.pair(20, 22);
let total = match reading {
    case Reading.empty { 0; }
    case Reading.value(item) { item; }
    case Reading.pair(left, right) { left + right; }
};
```

`Reading<int>` is inferred from the arguments; a payload-free case without
context needs explicit arguments: `Reading<int>.empty`. Payload fields are
immutable and are read only through `match` patterns. The compiler checks that
every case is covered (or `else` is present), the number of bindings and
their types; `_` ignores a field. Equality compares the type, the case and the
active payload. A case may carry its own enum (`enum Expr = (num(value is int),
add(left is Expr, right is Expr))`), and a payload pattern may itself be a
variant pattern: `case Expr.add(Expr.num(a), right)`. The first case whose
whole pattern matches runs, and a missing value is named
(`Non-exhaustive match: missing Pair.both(Maybe.none, _)`). A payload
pattern may also be a literal — an int (decimal, hex or binary, with a
leading `-`), a string, a char, `true` or `false` — or a case of a
payload-free enum (`case Expr.bin(Op.add, l, r)`), matched by the scalar `==`
(#1241); a float is refused (`Float patterns are not supported; compare in
the case body`), and a name always binds. An int, string or char field is
covered only by `_` or a name (its gap is named `_`), a bool by `true` and
`false`. A case may end with a guard, `case P if cond` (#1242): `cond` is a
`bool` over the case's bindings, checked after a pattern matched; when it is
false, matching goes on with the next cases. A guarded case never counts
toward covering, may call actions and throw, and may not await. A variant is
a map key when every payload of every case is a key type (#289).

### 24.2 `Maybe` and `Presence`

Both are available without imports:

| Type | Cases | Meaning |
|---|---|---|
| `Maybe<T>` | `some(value)`, `none` | a value is present or absent |
| `Presence<T>` | `some(value)`, `none`, `missing` | also tells a missing field apart |

Cases are qualified by the type: `Maybe.some("Anton")`, `Maybe<string>.none`,
`Presence<string>.missing`. A type from a signature or annotation lets you
omit the argument: `let name is Maybe<string> = Maybe.none;`. An empty
string, zero, `false` and an empty collection are present values.

```okkama
object User {
    User();
    name() is Maybe<string> { Maybe.some("Anton"); }
}

let name = User().name() else "anonymous";
```

`else` unwraps `some` and evaluates the fallback only for `none`; the
fallback may be `else throw MyError.missing` or `else panic "Required"`.
Failures of the call on the left are not caught. Result types are written in
full; there is no automatic wrapping.

For a JSON adapter the convention is: an absent field is `Presence.missing`,
an explicit JSON null is `Presence.none`, a value (even empty) is
`Presence.some(value)` — "keep", "clear" and "set" in PATCH terms.

`Presence.fold()` returns a `Maybe`: `missing` and `none` both become
`Maybe.none`. A direct `else` on `Presence` is a compile error — losing the
distinction must be explicit: `patch.name().fold() else "anonymous"`.
`Maybe.as_presence()` keeps `some`/`none` and never creates `missing`. Nested
`Maybe` values are never collapsed.

### Optional semicolon before a closing brace

The last expression of a block may omit `;`:

```okkama
main() is int { if true { 1 } else { 0 }; }
```

`{ 1 }` and `{ 1; }` produce the same value. The rule applies to action bodies,
`match` arms and functional blocks. Between statements `;` is still required,
and `let`, `return`, `throw`, `defer` and assignments keep it even before `}`.
A statement-level `if`, `loop`, `match` or `try … catch` may take one
optional `;` (#302); two are an error, and the rule is not a general one for
expressions. The formatter keeps the chosen spelling.

### 24.3 Compact match cases

`match` is one construct with two forms of case body (#893). A block case runs
statements; a compact case gives one expression as the case's value:

```okkama
let message = match result {
    case Result.success(value): value;
    case Result.failure(code): "Error: " + code.string();
    case Result.timeout: "Timeout";
};

let value = match option { case Maybe.some(x): x; case Maybe.none: 0; };
```

Both forms mix in one `match`, and `case _` is the remainder, another spelling
of `else` (`case _: value;` or `case _ { … }`):

```okkama
let shown = match order.status() {
    case Status.paid(amount): "paid " + amount.string();
    case Status.refunded(amount) {
        audit.note(amount);
        "refunded";
    }
    case _: "not paid";
};
```

A compact case body may `throw`: `case Presence.missing: throw Missing.key;`.
Everything else is the ordinary `match`: the subject is evaluated once, only
the chosen case runs, bindings exist only in their case, patterns are written in
full (`Maybe.some(x)`, `Status.ready`), coverage and repeated cases are checked
as in Chapter 12.4, and the case values must have one type. A compact match nests
like any expression. For a two-way choice on a `bool`, use an `if` expression:
`if enabled { "on"; } else { "off"; }`.

The earlier `?? … !!` selection was removed; `??` is now a syntax error that
points to the compact form. Prefix `!!flag` keeps its meaning of double negation.

### 24.4 Error enums and exhaustiveness

An enum declared `is Error` (Chapter 14.2) is a variant enum even without
payloads, so every `match` over it is exhaustive. A payload-free enum without
`is Error` keeps the older rule: a statement `match` may omit cases, and
`okkama lint` reports that as `non-exhaustive-match`. Prefer a payload enum
whenever the cases model states you must handle.

Runnable programs: choices.ok (okkama-docs `examples/choices.ok`),
variants.ok (okkama-docs `examples/variants.ok`) and
examples/showcase/ (okkama-docs `examples/showcase/`).

## Chapter 25. Generic Type Parameters

Objects and roles may declare ordered type parameters:

```okkama
object Box<T> {
    has value is T;
    Box(:value);
    get() is T { value; }
}

role Echo<T> {
    echo(value is T) is T;
}
```

- Parameters are uppercase type names, unique within the declaration, and may
  not shadow the declaration's own name.
- Object parameter scope covers fields, constructors (full and shorthand),
  actions, successor actions, and `destroy`. Role parameter scope
  covers signatures and the fake block. Parameters never leak outside.

### 25.1 Exact concrete identity

The whole generic model rests on one rule: **one `T` is one concrete type per
specialization**.

- Repeated occurrences of `T` must resolve to the identical type.
- `int`, `float`, `rat`, and `byte` are distinct and never unify:
  `Min(1, 2, 3)`
  infers `T = int`; `Min(1, 2.0)` **fails** — no widening, no union, no
  fallback `any`.
- Object parameters may have one nominal role bound, for example
  `object Heap<T: Comparing<T>>`. After exact constructor inference, the
  inferred type must implement the substituted role before the constructor
  body runs. Bounds never widen values or supply missing inference evidence.
  A role argument satisfies a role bound when it narrows to it:
  `Audit<T: Identified>` accepts `T = Authorized` if `Authorized` exposes
  every `Identified` action, and callers get `T` back as `Authorized`.
  Role parameters, category bounds such as `T: number`, multiple bounds,
  variance, wildcards, defaults, and higher-kinded types are not supported.
  A parameter is a concrete type, so `T<int>` is invalid.
- Applied types take exactly the declared arity: `Pair<int>` is invalid for
  `Pair<K, V>`; a non-generic type takes no arguments.

### 25.2 Construction inference

There is no explicit `Box<int>(...)` call form — specialization is
**inferred** at construction from exact equations collected across direct
parameters, nested arrays, maps, and specialized objects (full and shorthand
constructors both participate; variadic constructors run inference across
prefix and tail):

```okkama
let box = Box(value: 7);                      // Box<int>
let bucket is Bucket<int> = Bucket(values: []); // target supplies T for []
```

Empty collections contribute no equation; a direct declared target may supply
the missing evidence — but expected types never *weaken* actual evidence: if
values contradict the target, construction fails before the body runs.
Calls that pass analysis evaluate arguments once, left to right, before
solving their runtime value-dependent equations.

The declared expected type also reaches constructor field assignments,
explicit returns, action tail results, and arguments with an unambiguous
parameter type. For example, `has states is Channel<int>;` allows
`states = Channel(capacity: 1);` in its constructor, without a temporary typed
local. A result declared as `Empty<int>` may use `return Empty();` or a tail
`Empty();`. This works in async actions too.

Nested construction uses only parameters already determined by the expected
type: `let x is Box<Empty<int>> = Box(item: Empty());` supplies `int` to the inner
constructor. The compiler keeps this context and checks the arguments against
it before the program runs. Conflicting numeric types, ambiguous role
specializations, and missing evidence remain errors. The compiler does not
look ahead to later uses or guess overloads to obtain a type. An untagged empty
collection adds no conflict to a known collection slot, such as `Box<@int>`.

The same rule applies recursively to array and map literals. If `Box` takes
`value is T`, then `let x is Box<@int> = Box(value: [1, 2, 3]);` supplies
`T=@int` and checks each element against `int`. An empty `[]` also works in
that context; without an expected type or other evidence it cannot determine
`T`. Nested arrays, map values and generic objects receive the corresponding
element types. Element conflicts are reported before the program runs.

Explicit role evidence remains a role specialization when a concrete
implementation arrives through another equation. With a role `Named` and an
object `Item does Named`, a `List<Named>` prepended with an `Item` therefore
stays `List<Named>`; it is not narrowed to `List<Item>`. This rule does not search for a common role between two
concrete values, so unrelated concrete equations remain an error.

Builtin arrays are `Iterating<T>`, `Sequencing<T>` and `Sizing`, and their
cursors are `Cursor<T>`, so a plain array is evidence for a role-typed
generic parameter: `Extremes([3, 9, 4])` infers `T = int` from the
element tag (or, for an untagged literal, from its elements). An untagged
empty literal still has no evidence.

A void future or a void action is evidence too, for a parameter the object
uses only as a result (#1295): `origin is Future<T>` met with `job.run()`,
declared `async run() is void`, gives `T = void`, and so does a field
`work is async () is T` met with a void action. Such a specialization is
valid only while no field, parameter, local, element, key, `Maybe<T>`, bound
or expression of type `T` in a body uses `T` as a value, including through
another generic object that `T` is passed to; otherwise construction fails
and the error names the parameter and that use. `void` itself is never
written as a type argument, and a variant's parameter is never `void`.

### 25.3 Specialization is identity

Each runtime object retains its specialization. `Box<int>` and `Box<float>`
are distinct types across fields, parameters, results, variadic tails,
successors, lifecycle bodies, typed variables, and imports.

Role conformance is exact and substituted:

```okkama
object EchoBox<T> does Echo<T> {
    EchoBox();
    echo(value is T) is T { value; }
}
```

`EchoBox<int>` is assignable to `Echo<int>` and not to `Echo<string>`, and
that assignability survives collections, catch clauses, fields, calls,
successors, and imports.

### 25.4 Generic fakes

A generic fake must conform *symbolically* — a fake written with `int` never
satisfies a signature written with `T`. Since a fake has no constructor
arguments to infer from, a declared target supplies the specialization:

```okkama
let echo is Echo<int> = Echo.fake();   // test mode only
```

Without a target, fake construction fails rather than guessing.

---

# Part VI — Programs in the Large

## Chapter 26. Modules and Imports

### 26.1 Import forms

```okkama
import "money";                         // a module money.ok of your own: money.Cash(...)
import "money" take Cash;               // the bare name Cash
import "io/stdout" as out take Stdout;  // only Stdout, under out: out.Stdout().writeln(...)
```

- Imports appear after the module declaration and before other declarations.
- No wildcard imports.
- Alias (`as`) imports replace the basename namespace with the chosen name.
  Combined `as ... take` exposes only selected directly owned declarations in
  that namespace; aliases do not create bare bindings.

### 26.2 Path resolution

Import paths are *source paths*, not module names. `import "money";`
resolves `money.ok`; `import "foo/bar";` resolves `foo/bar.ok` (explicit
`.ok` suffixes are accepted as-is). Lookup is local-first:

1. the importing file's own directory — the entry script's directory for its
   imports, and each loaded module's directory for that module's imports;
2. the root of the importing file's package — the nearest directory above it
   with `blade.toml` — when it has one;
3. system import directories (`OKKAMA_IMPORT_DIRS`);
4. the bundled Okkama standard library directory.

The working directory the program is started from plays no part, so a module
tree behaves identically wherever it is run from. Two modules that import the
same relative path from different directories load different files. A local
module shadows a bundled stdlib module with the same path for the program's
own imports; the standard library resolves its own imports only inside itself.

In a blade project, dependencies are installed in `pkg/<name>/` of the project
root and imported by that path: `import "pkg/web/src/router" take Router;`.
Only dependencies declared in `[dependencies]` of the importing package's
`blade.toml` can be imported this way. Module files of a project declare no
version (`module app;`): the version is set in `blade.toml` (spec §5.2.2).

A package is an ordinary git repository with its modules in `src/`. Its name
is the key it is declared under, and its version is its `vX.Y.Z` tag. It needs
a `blade.toml` only to declare dependencies of its own; a `[module]` there is
optional, and when present its `name` and `version` must agree with the key
and the tag. Blade checks only `src/**/*.ok`: syntax, module names `<name>` or
`<name>/…`, no module versions, no natives. Anything else (a licence, examples,
tests) is copied as it is and never executed, and links are refused. A package
without `blade.toml` is installed with a generated one (`[module] name` and
`version`), so the compiler knows its files belong to `pkg/<name>`.

### 26.2.1 Building and running a Blade project

`blade` manages a project:

- `blade new NAME` creates one (`blade.toml`, `src/main.ok`);
- `blade add NAME GIT [MIN]` declares a dependency on the package in git
  repository `GIT`, version `MIN` or later (by default its newest tag), and
  installs it into `pkg/`, recording it in `blade.lock`; adding it again with
  another `MIN` moves it;
- `blade sync` installs exactly what `blade.lock` records (offline when `pkg/`
  already matches it, otherwise by the locked commits);
- `blade update [NAME…]` resolves the named packages again, or all of them;
- `blade remove NAME` drops a dependency and what only it needed;
- `blade build` compiles the project and `blade run` runs it.

A dependency's `version` is a minimum: `"1.2.0"` means 1.2.0 or a later 1.x.
Blade installs the lowest version that meets every minimum in the project and
its dependencies, so a new release of a dependency changes nothing until some
`blade.toml` raises its minimum: `blade add json URL 1.5.0`. Every setting of
`blade build` and `blade run` lives in `blade.toml`; all keys are optional:

```toml
[build]
entry = "src/main.ok"      # or a list: the files of the root module
output = "target/app.spb"  # default target/<name>.spb

[run]
args = []                  # `blade run -- a b` appends a and b
env = {}                   # extra environment variables
```

`blade run` builds first unless the output was built from the sources as
they are (which `.ok` files, the bytes of each, `blade.toml`, `blade.lock`)
by the same `okkama` (its version, its binary and its std) with the same
`OKKAMA_IMPORT_DIRS` files and build variables (`OKKAMA_IR_PASSES`), as recorded in
`OUTPUT.blade-stamp`, then runs the `.spb` (`okkama exec`); the program's exit status is Blade's. Both commands refuse a
project whose dependencies are not installed. Blade uses the `okkama` next to
it, else the one on `PATH` (`BLADE_OKKAMA` names another).

A name is declared once in a module's scope: a `take` of a name the module
declares or another `take` already brought in, and an `as` namespace (or a
plain import's namespace) already bound to another module, are compile-time
errors naming both sources (`Object "Thing" is already declared by module
"lib/a"; this import takes another from module "lib/b"`). The files of a
multi-file module are taken in name order, so the order they are given in
changes nothing; a name declared in two of them is reported in both.

An import cycle is a compile-time error that names the chain
(`Import cycle detected: lib/a -> b -> a`). A program's import graph is bounded:
at most 1024 nested imports from the root, 16384 modules and 256 MiB of module
sources; past a bound, the import that crosses it is a compile-time error.

### 26.3 What an import exposes

- A **plain import** exposes declarations owned directly by the module only
  through a basename namespace derived from the final path component:
  `import "io/stdout";` permits
  `stdout.Stdout()`, and the same namespace resolves type annotations and
  applied generics (`shapes.Area`, `boxes.Box<int>`). The namespace only
  selects the declaration. Its internal nominal identity is qualified by the
  defining module and ABI major version (for example,
  `shapes#1::Area` or `boxes#1::Box<int>`); this internal prefix is omitted
  from ordinary language-facing output and diagnostics.
  Declarations brought into that module by its own imports are not re-exported.
- An **`as` import** replaces that basename namespace:
  `import "io/stdout" as io;` exposes `io.Stdout()` but not
  `stdout.Stdout()`.
- A **`take` import** resolves listed names only among directly owned
  declarations, exposes exactly those names as bare bindings, and creates no
  namespace. Missing `take` names are semantic errors, reported before
  execution. Contracts and implementation dependencies are retained privately,
  never as implicit consumer bindings.
- **Dependency closure:** selected declarations keep the transitive closure
  needed for registration and execution, but it creates no consumer bindings.
  Constructors, actions, defaults, lifecycle blocks, and role fakes resolve
  names in their defining module scope rather than the caller's scope.

### 26.3.1 Hidden declarations

```okkama
module payments v1.0.0;

role Created { id() is string; }

hidden enum Stage = (created, authorized);

hidden object Payment does Created {
    has key is string;
    has stage is Stage = Stage.created;
    Payment(:key);
    id() is string { key; }
}

object Payments {
    Payments();
    open(id is string) is Created { Payment(key: id); }
}
```

`hidden` before `object`, `role`, `enum` or `const` keeps a declaration inside its
module: it is visible in every file of the module, in its tests and fakes, and
in bodies defined there — and nowhere else. Before an action, the same word keeps
the action inside its object (18.2): one meaning, not part of the public contract.

- `take Payment` is rejected (`Import "payments" cannot take hidden
  declaration "Payment"`), and a namespace does not expose it
  (`Type "payments.Payment" is hidden in module "payments"`).
- Values of hidden types leave the module only under a public type — a role,
  `Error` or `any` — and a role never converts back (22.1). Outside code holds
  only the view.
- A public declaration cannot name a hidden type where other modules see it:
  parameters and results of public actions (including collections, `Maybe`,
  successors, async and action types), constructor parameters, role
  signatures, enum payloads, generic arguments and bounds, cap fields, and
  the type of a public constant, inferred or written (a hidden one needs
  `hidden const`). Hidden actions, fields and bodies may use hidden types.
- A public object cannot do a hidden role — the `does` list is part of its
  public contract. A hidden object may do public and hidden roles; that is how
  an implementation is hidden behind a contract.
- A hidden error enum may be thrown out of the module but can then be caught
  only as `Error`; `okkama lint` reports such throws from public actions
  (`hidden-error`).

`hidden` is a contextual keyword: `has hidden is int` is still a field, and
`hidden()` is still an action named `hidden`.

### 26.3.2 Module constants

```okkama
module settings v1.0.0;

const LANG = "en";
const MB = 1024 * 1024;
const NAME = "okkama-" + LANG;
const PRIMES is @int = [2, 3, 5, 7];
const LIMITS = ["upload": 10 * MB, "header": 64 * 1024];
hidden const SALT = "x";
```

`const NAME = value;` names a value the compiler computes (#153). It is made
of literals, payload-free enum cases, `rat(n, d)`, scalar casts, operators,
other constants (declared in any order) and arrays and maps of such values;
a call, a constructor, an object or a local is an error. The computation has
the semantics of the running program — a big integer stays exact, `1 / 2` is
a `rat` — and a failing one (`1 % 0`) or a cycle between constants is a
compile error. A constant is public like an object: `take LANG` or
`settings.LANG` reaches it, and `hidden const` keeps it in its module. A
scalar is a literal where it is used; an array or a map is built once per run
and shared without copies.

Constants are not a way to share objects: an expensive object (a compiled
regex, a database) is built once where the program starts and passed to the
objects that need it, so its lifetime and its users stay visible.

### 26.4 Hygiene rules

- Duplicate bare names introduced by `take` or by local declarations are
  semantic errors, reported before execution. Namespace-qualified and hidden
  declarations from different modules do not collide: their module-qualified
  nominal identities remain distinct even when their source names match.
  A narrow `take name` retains every same-name declaration candidate, so an
  invalid module cannot hide a duplicate by declaration order.
- Repeated imports of one module are idempotent.
- An imported module's `main()` never runs on import.
- Cyclic imports are rejected.

### 26.5 The standard library

The library is the root `std/` tree. In 0.5.4 it was reviewed module by
module (#352) against the [std principles](std-principles.md): objects are
mechanisms, not records; an object answers in the form people use; APIs are
flat; sequences are walked with `for`; and a computation names its answer.
Each area is described below. The guides for std's domains are in okkama-docs
(`docs/std/`), and its migration guide (`docs/std/stdlib-v4-migration.md`)
lists the removed APIs.

`json` is one immutable `Json` for a value, parsed by `ParsedJson(text).root()`
or built from `JsonField`s. Strict readers (`int("id")`, `get("customer")`)
throw; `maybe(name)` reads an absent or null member as a fallback
(`body.maybe("age").int() else 18`), and `presence(name)` tells absent from
null. Objects are walked by name, `for doc.names() -> name { doc.get(name) }`, and joined with `merged`. Everything
that goes wrong is one `JsonError`, whose reading cases carry the RFC 6901
pointer of the value: `catch JsonError.missing(pointer)`. The guide is
`docs/std/json.md` in okkama-docs.

`template/engine` is the one template engine, over `Json`:
`Template(source:, escaping:, partials:, limits:)` compiles once and answers
`string(data)` or `write(data, destination)`. The language is small:
`{{path}}`, `{{.}}`, sections `{{#list}}…{{/list}}` and inverted ones,
`{{>partial}}` from `TemplatePartials(["name": source])`, comments; no
expressions. `TemplateEscaping.html` escapes each value for where it lands —
HTML text, or a quoted ordinary attribute — and refuses every other place
before anything is written, also across sections and partials, which must leave
the HTML context as they found it. `TemplateLimits` bounds the source, nesting,
iterations, partials and output. `TextTemplate`, `SectionTemplate` and
`HtmlTemplate` remain as adapters; `examples/template/` renders an escaped list.

`fs/file` makes a file a resource read through two symmetric views; the first
one used picks the mode. `File(path: Path("notes.txt"))` opens for reading;
`for file.text() -> line` walks the lines in batches, `lines()` and
`content()` give the rest at once, and `writeln`, `write` and `rewrite`
write. `file.binary()` gives bytes: `for`, `byte()`, `bytes(n)`, `bytes()`,
`seek`, `truncate`. `replace(…)` on either view swaps the whole file in one
step: a temporary file beside it is synchronized and renamed over it, so a
reader or a crash finds the old file or the new one, never a part. `sync()`
makes written data durable; `flush()` only hands it to the system.
`file.lock(FileLockMode.exclusive)` is a `Maybe` — a lock
in the way is `Maybe.none` — and `file.locked(mode)` tells what holds the
file. Every fs failure is one `FileError` from `fs/error`; `FileEntry` (a
path on disk) lives in `fs/entry`. `examples/fs/file/` shows each task as a
program.

The rest of `fs` names a path and acts on it. `Path` is lexical and never
touches the disk: `Path("var").child("log")`, `parent()`, `absolute()`, and
`Path("etc", "app", "config.toml")` to join parts. The host's grammar is
part of its value (`path::Grammar::style`). A foreign one is named
explicitly, as in `Path("C:\\x", PathStyle.windows)`. A root is its own
parent, and the paths it makes are tidy: `.` and repeated separators go
away, and `..` stays. `FileEntry(path:)` answers `existence()`, `stat()`,
`move(to)` and `remove()`. A stat shows `stat::Shape::kind` and `::size`,
and its `mode()` and `times()` answer objects. `Directory(path:)` creates,
removes and moves one level. `DirectoryEntries(origin:)` walks one level
sorted by name, `Descendants(origin:)` walks a tree in preorder, and
`DirectoryTree(origin:).remove()` deletes one. A directory symlink is a
leaf: it is listed but never entered. `MatchingPaths(root:, pattern:)`
globs (`*`, `?`, classes, `**`). `SymbolicLink(path:)` and
`HardLink(source:, destination:)` are commands. `TemporaryFile` and
`TemporaryDirectory` delete themselves on `close()`. `FileWatch(path:)`
answers `await watch.event()` with a `FileEvent`, whose kind is in
`event::Change::kind`. `examples/fs/directory/` shows each task as a
program.

`os` runs programs and reads the system without a shell. `Command(program:,
environment:, directory:, arguments: = [])` keeps an explicit context, while
`InheritedCommand(program:, arguments: = [])` takes the process's own. Each
argument reaches the program as one exact string. `await
CommandCapture(origin:, limit:).completion()` collects the output: the text
of `done::Captured::output` and `::errors` (UTF-8), the exact bytes of
`done::Bytes::output` and `::errors`, and `done.exit()`, which answers
`success()`, `code()` and `exit::Status::kind`. `text:` or `input:` gives it
standard input. `PipelineCapture(commands:, …)` chains commands.
`Process(command:)` talks to a running program: `process.input().write("…")`,
`process.output().text(limit:)`, `errors()` and `signal()`.
`Environment()` is a snapshot, and `Environment(values:)` an isolated one.
Both answer `variable(name)`, `home()`, `addition()` and `difference()`;
`SearchPath(environment:)` walks PATH. `Platform()`, `Host()`, `User()`,
`Group(name:)`, `WorkingDirectory()` and `Storage(path:).usage()` answer
when asked. `examples/os/` shows each task as a program.

`toml` reads TOML 1.0. `ParsedToml(text).root()` is the document's
`TomlTable`, and `InvalidToml.located(offset, line, column, message)` names
what is wrong. A table answers `membership(name)` and `value(name)`, and a
value is read through a `TomlVisitor`: `text`, `integer`, `real`,
`boolean`, `elements`, `members` and the four date and time kinds. Those
keep what was written: `date::Calendar::year`, `time::Clock::second` (60
stays 60) and `offset::Offset::known` (`-00:00` is not UTC).
`examples/toml/` shows a whole document walked.

`plist` reads and writes Apple property lists, XML or binary.
`ParsedPlist(bytes).root()` is the root `PlistValue`, whose `kind()` tells
which value it is: `PlistString(…).string()`, `PlistInteger.integer()`
(an `int`), `PlistReal.float()`, `PlistBoolean.bool()`, `PlistData.bytes()`,
`PlistDate.instant()`, `PlistUid.number()`, `PlistArray.values()` and
`PlistDictionary.value(name)`. `EncodedPlist(origin:, format:).bytes()`
writes one.

`xml` builds XML 1.0 and writes it; it does not parse.
`XmlElement(name: XmlName(…), attributes: […], children: […])` takes
`XmlText`, `XmlComment`, `XmlProcessingInstruction` and other elements.
`XmlName(namespace:, local:, prefix:)` binds a namespace. A node refuses bad
names and characters when made, and an element writes itself on the first
`xml()`. `XmlDocument(root).xml()` adds the declaration. `html/events` reads
HTML as a stream of events (`for HtmlEvents(origin: page) -> event`), and
`event.dispatch(handler)` sends each to its `handle`. Text, comments and
declarations answer `text()`. `EscapedHtml` and `UnescapedHtml` cover the
character references.

`csv` reads and writes RFC 4180 text. `for CsvRows(text) -> row` walks the
rows (`@string`), checking the whole document on each walk.
`CsvString(rows).string()` writes rows back, and `CsvRecord(fields:)`
writes one. `CsvDialect(";", "'", "\n")` changes the separator, the quote
and the line ending. `CsvStream(reading).row()` reads one row at a time from
a byte source, until `EndOfCsv`. Every limit (input, field, rows, columns,
output) is a named argument, and `InvalidCsv.at(offset)` names the first
bad character. `examples/csv/` shows each task.

`archive` builds and reads TAR in memory. An entry is a value:
`ArchiveFile(path:, metadata:, data:)`, `ArchiveDirectory`, links and
devices. `TarArchive(entries).bytes()` writes, and `TarWriting(sink)`
streams. `ParsedTar(origin:, limits: ArchiveLimits(entries:, entry_size:,
total_size:, path_length:)).entries()` reads within limits, which show
through `limits::Limits`. `ArchivePath` refuses `..`, absolute and other
unsafe paths. `compression` wraps a `Compressing` or `Decompressing` codec as
a reading stream: `CompressedReading(origin:, compressor:)`.
`examples/archive/` shows a round trip.

`statistics` describes floats. `Sample(values:)` answers `mean()`,
`median()`, `median_low()`, `median_high()`, `geometric_mean()`,
`harmonic_mean()`, `variance()` and `deviation()` (n − 1), and
`quantiles(4)` or `quantiles(count:, method: QuantileMethod.inclusive)`.
`Population(values:)` answers `variance()` and `deviation()` divided by n.
`Pairs(left:, right:)` answers `covariance()`, `correlation()` and `line()`,
a `FittedLine` with `prediction(at:)` and `fit::Line::slope`. `Modes(values:)`
lists the most frequent values in first-seen order. Too few values throw
`StatisticsError`. `examples/statistics/` shows each.

`diff` compares two sequences of lines once. `Diff(left:, right:)` answers
`unified()` or `unified(context)`, `contextual()` (the older context format),
`ratio()` (0.0 to 1.0, as difflib computes it) and `edits()`. Each edit
shows `edit::Line::kind` (equal, removed or added), `::text`, and its index
on each side. `examples/diff/` shows each.

`uuid` makes UUIDs, and each maker is a `Uuid` that answers `string()`,
`bytes()`, `version()`, `variant()` and `order()`. `UuidText(origin:)`
reads canonical text strictly, and `UuidBytes(origin:)` reads sixteen bytes.
`Uuid3`/`Uuid5(namespace:, name:)` hash a name, `Uuid8(high:, middle:,
low:)` packs custom bits, and `Uuid4s(random:).sample()` draws a random one.
Compare two UUIDs by `bytes()` or `order()`. `examples/uuid/` shows each.

`calendar` lays out Gregorian months. `YearMonth(year:, month:)` shows
`month::Calendar::year` and `::month`. `MonthDates(origin:)` walks the month's
dates, and `CalendarMonth(origin:, first_weekday:)` walks whole seven-day rows
for a wall calendar. `IsoWeek(year:, week:)` refuses a week its year does not
have, shows `week::Calendar::week`, and answers `first()` and `last()`.
`Year(2028).leap()` tells a leap year. `examples/calendar/` prints a month.

`cli` declares a command line and reads it.
`CliCommand(name:, summary:, options: [Option(name: "name", short: "n", value:
"NAME", help: "…")], flags: [Flag(name: "help", short: "h")], operands:
[Operand(name: "FILE", count: OperandCount.repeated)], commands: [ … ])` is
data, with no callbacks. `command.invocation(ProcessArguments().strings())`
reads the arguments, and a bad one throws `CliFailure.detailed(index, token,
message)`. The `Invocation` answers by name:
- `call.text("name") else "world"` (absent is `Maybe.none`);
- `call.int("count")`, `float` and `bool`, where a malformed value throws a
  `CliFailure` that names the option;
- `call.texts("tag")`, `call.flag("help")` and `call.operands()`;
- `call.command()`, the selected subcommand, compared as the declared
  object: `if call.command() == add`.

`command.usage(program:)` and `command.completion(program:, shell:)` write
the help text and bash/zsh/fish completion. `call.settings()` layers the
command line over configuration. `examples/cli/` shows a tool with
subcommands.

`os/signal` lets a program stop cleanly. Without it, Ctrl-C (SIGINT) or
SIGTERM ends the process at once by the system's default action, and no
`defer` or `destroy` runs. `Interruption()` takes SIGINT and SIGTERM from
when it is made: `interruption.check()` throws `Interrupted.signal(signal)`
once one came, so a loop that checks at each step unwinds through its
cleanup like any failure, and `interruption.status()` is the conventional
exit status, 130 or 143. An asynchronous program awaits
`interruption.arrival()`. After the first signal a second one ends the
process at once. Tests raise signals with `ManualSignals` (`testing/signal`):
`Interruption(source: signals)`.

`digest` and `crypto` work on bytes, through the host's vetted
implementations.
- A digest is a running state: `Sha256(bytes).bytes()`, or
  `Sha256().state(part).state(part)`, which continues without changing the
  original. SHA-2, SHA-3, SHAKE, BLAKE2, MD5 and SHA-1 are there.
- Keys live in `SecretBytes`, which compares itself in constant time:
  `stored.matches(supplied)`. Entropy, nonces and trust are explicit values.
- `Hmac(hash:, key:, origin:)` answers `bytes()` and `matches(signature)`,
  in constant time.
- `PasswordHash(password:, policy: Argon2Policy(), entropy:)` stores a
  password, and `PasswordCheck(stored:, password:).matches()` checks it.
- An AEAD such as `ChaCha20Poly1305(key)` answers `sealed(nonce, header,
  text)` and `opened(…)`. The latter throws `AuthenticationFailed` on any
  change.
- `ParsedCertificate(der).certificate()` reads X.509, and the trust module
  verifies chains.

`examples/digest/` and `examples/crypto/` show each task.

`net` keeps addresses, names and transport apart. `IpAddress(text)` parses
strictly and classifies (`properties()`). `IpNetwork(address:, prefix:)`
tests membership. `IpEndpoint(address:, port:)` shows `::Parts::port`.
`FixedResolution`/`SystemResolution` resolve names. TCP and UDP sockets are
async:
- `await TcpListening(port: 0).listener()` listens, on loopback unless
  `address:` is given, and `listener::Local::port` is the port it got;
- `await TcpConnecting(host: "example.com", port: 443).connection()` resolves
  the name and races its addresses (RFC 8305), staggered on the system's
  clock unless `clock:` is given, and
  `TcpConnecting(address:, port:, no_delay:)` connects to one address;
- `UdpBinding(port:, broadcast:).socket()` binds a UDP socket;
- `input()`/`output()` stream bytes.

TLS connections show the agreed `details()::Session::protocol`.
`examples/net/` has an address tour and a loopback echo.

`logging` sends records through writers. `NamedLogging(name: "shop",
destination: logs)` logs with `log(LogLevel.info, "started")`. Its clock is
the system's unless `clock:` is given, and `fields:` adds fields to every
record. A call adds fields and a cause, and `child("db")` makes a child. A record
shows `record::Entry::level` and `::message`. Writers compose:
- `AllowedLogs(origin:, level: LogLevel.info, overrides: ["shop.db":
  LogLevel.debug])` filters by level per dotted name;
- `RedactedLogs(origin:, names: ["card"])` writes those fields as
  `"[redacted]"`;
- `TextStreamLogs(origin:)` (UTC unless `zone:`) and `JsonStreamLogs` write lines, and `BroadcastLogs`,
  `FallbackLogs`, `CollectedLogs` fan out, fall back and keep records;
- `QueuedLogs`, `LogFile`, `RotatingLogFile` and `SyslogLogs` queue, append,
  rotate and send RFC 5424 datagrams.

`config` layers settings. `Settings`, `IniSettings`, `JsonSettings`,
`TomlSettings`, `EnvironmentSettings` and `call.settings()` from `cli` are
layers. `LayeredSettings(defaults, file, environment, line)` lets a later
layer win key by key. Values are read by their dotted name:
`settings.int("server.port") else 8080`, `text`, `float` and `bool` answer a
`Maybe`, `texts("cors.origins")` a list, and `source(name)` where the value came
from. A value that is there but malformed throws `MalformedSetting` naming the
key.

`template` fills text. `TextTemplate("Hello, {{user.name}}").string(["user.name":
"Ada"])` takes texts by dotted path. `TemplateLibrary(["item": TextTemplate(…)])`
names templates. `SectionTemplate(source:, partials:)` walks JSON with `{{#list}}`, `{{^list}}`
and `{{>partial}}`. `HtmlTemplate` escapes each value for where it lands and
refuses event attributes.

`terminal` decides how many colors a terminal shows, from what it reports,
`NO_COLOR`, `TERM`, `COLORTERM` and a `ColorPolicy`. It shows the answer as
`capabilities::Support::colors`. `StyledText(origin:, style:)` renders for
that depth, and `DisplayWidth(text).columns()` measures text.

`db` talks to SQLite and PostgreSQL through one set of roles. `await
SqliteMemory().connection()` opens a database. `await db.execution(sql,
[DbInteger(7), DbText("Ada")])` runs SQL with bound values, and `db.query(sql, values)` answers
`one()`, `maybe()` or `all(limit)`; transactions do the same.
`row.int("id")` and `row.maybe("body").text()` read by column name, and
`Query(origin:, statement:).rows()` streams. `prepared()`, `transaction()`
with `TransactionOptions::Mode`, blobs, scripts and an online backup
(`SqliteBackup(…).report()`) complete it, and `DbPool` shares connections.

`locale` and `i18n` write values the way a language expects, from CLDR data.
- `LookedUpLocale(requested:, available:, fallback:).locale()` picks the
  locale.
- `LocalizedDecimal`, `LocalizedCurrency`, `LocalizedDate` and
  `LocalizedList` write numbers, money, dates and lists, and
  `LocalizedDecimalFromString` reads a number back. `LocalizedCase` changes
  case by the language's rules (Turkish, Azeri, Lithuanian).
- `PluralCategoryOf` picks the plural category. `MessageCatalog` answers
  messages by `MessageKey(context:, identity:)`, with plural forms, and
  `ParsedPo` reads gettext files.

`examples/logging/`, `config/`, `template/`, `terminal/`, `db/`, `locale/` and
`i18n/` show each area.

`http/client` sends requests with `HttpClient()`. By default it uses the system's DNS and trusted roots, reaches public endpoints only and speaks HTTP/1.1. Every other part is a named argument: `endpoints`, `protocols`, `timeouts`, `redirects: Redirects(limit: 5)` and `cookies: MemoryCookieJar()`. Every REST method has a shortcut: `get(url)`, `head`, `options`, `delete`, and `post(url:, body:)`, `put`, `patch` with a `Content` such as `JsonBody(json)`. Anything else is `client.response(request)`: a `Request` is a `RequestHead(method:, url:, headers:)` with a `Content` (`Request(head:, content:)`, which adds Content-Type and a known Content-Length) or any `BodyOpening` (`Request(head:, body:)`), or shorter `Request(url:, method:, content:)`; `FormBody(parameters)` sends a form, and `UrlParts.query_appended(parameters)` adds query parameters to the URL first. A reply shows its head through the cap `Head` (`page::Head::status`, `::class`, `::headers`) and reads its body with `await page.text()`, `bytes()`, `json()` or `reading()`. `Status` and `Method` are enums: `Status.ok`, `Status.not_found`, `Status.other(299)`, `Method.put`. `StatusCode` and `MethodName` turn them into wire numbers and tokens and back. `examples/http/client/` shows each task as a program.

`http/server` serves HTTP/1.1, or HTTP/2 by prior knowledge, on a listener.
A `Handling` object answers `handling(request, context)` with
`ResponseHandling(Response(status:, content: TextBody(text: "hi")))`, which
sets the body and its Content-Type, or with
`WebSocketHandlingResult(origin: WebSocketUpgrade(…), application:)` to switch
to WebSocket. `HttpServer(listener:, handling:, tls: TlsServerPolicy(identity: TlsIdentity(certificates:, key:)))`
speaks HTTPS, offering h2 and HTTP/1.1 by ALPN as its policy allows.
`HttpServer(listener:, handling:)` serves with `serve()` under
`ServerPolicy()` and the system clock unless `policy:` and `clock:` are given,
and `await server.drain(limit:)` stops accepting, lets requests in flight
finish and closes. A WebSocket server also takes `url:`, its own URL, to check
the `Origin` against. Over HTTP/1.1 and HTTP/2 alike, a handler reads
`request::Head::target.path()` and `query()`.

`web` puts routes on top: `WebRoutes(Scope("/api", Get(path: "/notes/:id",
endpoint: notes.one), Post(…)), Fallback(notes.missing))`. Without a
`Fallback`, a request no route matches gets a 404 problem. An endpoint gets a
`WebRequest` whose values read in the json style, a missing or malformed
one being a 400 that names it: `request.path().int("id")`,
`request.query().maybe("page").int() else 1`,
`request.header().maybe("X-Request-Id").text() else ""`,
`request.cookies().text("sid")`; the body is `await json(limit)` or
`await text(limit)`. It answers
anything `Responding`: a reply with defaults, `TextReply("hi")`, `HtmlReply(…)`,
`JsonReply(value)`, `CreatedReply(location:, value:)`, `RedirectReply("/notes")`,
`NoContentReply()`, `BytesReply(bytes:, media_type:)`, `StreamReply(body:, media_type:)`,
`EventsReply(channel.receiving())` for server-sent events or
`ProblemReply(status:, detail:)`, each taking `status:`
and `headers:` for what differs, or a `Response` built in full. Headers are
fields one by one: `Headers(Header(name: "Cache-Control", value: "no-store"),
SetCookie(name: "sid", value: token), ExpiredCookie("old"))`, where a
`SetCookie` defaults to Path=/, Secure, HttpOnly and SameSite=Lax.
`Files(path: "/assets", root:, cache:, tags:)` serves files under a path and
`FileReply(request:, root:, path:)` one file from an endpoint, both with ranges
and validators, dated on the system's clock unless `clock:` is given. `WebSocket(path:, application:)` routes a WebSocket, whose application walks
the connection with `for await connection -> message` and answers with
`send_text`, `send_bytes` or `send_json`.
`Resource("/notes", Get(notes.list), Post(notes.add))` writes a path once for
several methods; `Route(method: Method.options, path:, endpoint:)` routes any
one method and `Any(path:, endpoint:)` every method. A route takes `name:`,
and an endpoint builds its path with `request.link(name, RouteParameter(name:,
value:))`; `/notes/` is redirected to a declared `/notes`. When patterns overlap,
the most specific wins: `/notes/new` before `/notes/:id` before `/notes/*rest`.
`Around(AccessLog(Stdout()))` or `Around(BearerAuth(token: secret))` in a table,
a `Scope` or a `Resource` wraps its routes (`web/around`); an application's own
around-handler does `Surrounding`.
`Around(Compression())` gzips text and JSON replies for clients that accept it,
and `HttpClient` asks for gzip and decodes it by itself. `web/session` keeps sessions: `Sessions(key:, store: MemorySessions())`,
`await sessions.started(SessionValue(name:, value:))` and its `cookie()`,
`await sessions.session(request)` (401 without one), and
`Around(CsrfProtection(sessions))` for the token of `session.csrf()`.
`WebApplication(routes).listen(address, port)` serves it (`policy:` and
`clock:` when the defaults will not do), and with
`tls: TlsIdentity(certificates:, key:)` it serves HTTPS with HTTP/2 and
HTTP/1.1 by ALPN. On SIGTERM or SIGINT it stops accepting, gives the
requests in flight 10 seconds and returns; a second signal ends the
process at once. In tests
`await WebTestClient(routes).get("/notes/7")` sends a request through the
routes without a network and answers the `ClientResponse` a real client gets,
the server's 500 for an error that is not an `Exception` included (#1269).
Every method takes `headers:`, and `WebTestClient(routes: routes, cookies:
MemoryCookieJar())` keeps the cookies replies set and sends them back, so a
login and the requests after it are tested end to end.

`Caching(origin: client, cache: MemoryHttpCache(clock:, maximum:), clock:)`
answers fresh responses from memory, and `Proxied(proxy: ProxyPolicy(…), …)`
sends requests through a forward proxy. Both are `Exchanging`, like
`HttpClient`. `WebSocketConnecting(url:, …).connection()` opens a WebSocket
client, and `mime` parses and renders media types, multipart bodies and
encoded words. `examples/web/` and `examples/http/websocket/` show a JSON
service and a WebSocket echo.

`mail` composes, stores and reads e-mail. `MailMessage(from:, to: […],
subject:, text:)` adds the Date, a fresh Message-ID and the Content-Type, and
renders RFC 5322 bytes with `bytes()`. `ParsedMail(bytes).message()` reads them
back. `Maildir(path).created()` and `Mbox(path)` keep messages on disk.
`await SmtpConnecting(host:, credentials:).session()` opens an SMTP
submission session (STARTTLS by default, `SmtpSecurity.implicit_tls` on 465),
and `await session.submission(message:, sender:, recipients:)` sends: the
envelope is given apart from the headers, and the result tells which
recipients the server accepted. `ImapSession` selects mailboxes and
searches with `UnseenMail()`, `SinceMail(date)`, `AndMail` and `OrMail`. A
selected mailbox answers `await box.copied(uids, to:)`, `moved` and
`expunged`, the session answers `created`, `renamed`, `deleted` and
`appended`, and `MailboxEvents` follows changes. `PopSession().mailbox()`
downloads. `examples/mail/` composes a message, keeps it in a Maildir and
sends one.

`strings/parse` reads text as the type asked for: `Number("42").int()`,
`Number("ff").int(16)`, `Number("6/8").rat()`, `Number("3.0").float()`,
`Number("255").byte()` and `Truth("true").bool()`. Nothing is trimmed and a
leading `+` is refused; each failure (`InvalidInteger`, …) carries the exact
text.

`encoding` crosses between bytes and text explicitly.
`Utf8Encoded(origin: text).bytes()` and `Utf8Decoded(origin: bytes).string()`
convert UTF-8; UTF-16 and UTF-32 take a `ByteOrder`. Base64 (standard or
URL-safe), Base32, Base85, hex, quoted-printable, ASCII and Latin-1 follow the
same `…Encoded`/`…Decoded` shape. Decoders are strict and name the offset of
the first error: `catch InvalidBase64.at(offset)`. `Binary(bytes:, order:)`
reads `.int(signedness)` or `.float(width)`, and `IntegerBytes` and
`FloatBytes` write; host byte order is never used.

`collections` are persistent: a change returns a new value. A `Deque` reads
and changes its own ends (`first()`, `last()`, `prefix(x)`, `suffix(x)`,
`tail()`, `body()`), and a set answers `membership(x)`. `Sorted(xs)` and
`SortedBy(origin:, key:)` order stably; `LowerBound`, `UpperBound` and
`PositionOf` answer `index()`. Views (`Mapped`, `Filtered`, `Taken`,
`Chunked`, `Pairwise`, `Reversed`, `Sliced`, …) are lazy and walked with
`for`, and `Reduced(…).total()` folds.

`math`, `numbers` and `checksum`: `PI`, `TAU` and `E` are module constants;
`Extremes(xs).minimum()`, `Numbers(xs).sum()` and
`Vectors(left:, right:).dot()` aggregate. A `BigRational` computes with
`a.plus(b)`, `a.minus(b)`, `a.times(b)` and `a.divided(b)`, and
`ShortestFloat(x).decimal()` is the shortest decimal that reads back as the
same float. `Crc32(bytes).checksum()`, `Adler32` and `Crc16Ccitt` checksum.

`time` keeps durations, instants, dates and zones apart. A duration has one
constructor, exact rational seconds: `Duration(seconds: 90.rat())`, `Duration(seconds:
rat(250, 1000))`, `Duration(seconds: (5 * 60).rat())`; arithmetic is exact (`d.times(f)`). A date counts
its own days: `date.shifted(days)`, `release.days_until(deadline)`,
`date.day_number()` and `Date(day_number: n)`, and its months: `date.plus_months(n)` and
`date.plus_years(n)` keep the day where the target month has it and take its last day otherwise
(2024-01-31 plus one month is 2024-02-29). `Today(zone: berlin).date()` is the date there now, and
`Now().instant()` the instant; both take `clock:` for tests. Values write themselves:
`date.string()` and `local.string()` in ISO 8601, `instant.string()` in RFC
3339 UTC. Readers answer with what they read, and each formatter reads its own
text back: `IsoText(t).date()`, `Rfc3339(t).instant()`,
`FormattedDate(text:, pattern:).date()`. `Zone("Europe/Berlin")` uses the
bundled tzdata. `berlin.instant(local)` resolves a local time: a gap throws
`MissingLocalTime`, and a repeated hour takes the earlier instant unless
`fold: Fold.later` asks for the other. `ZonedDateTime(instant:, zone:)` shows
an instant there: `local_datetime()`, `offset()`, `abbreviation()`. The guide
is `docs/time-guide.md` in okkama-docs.

`async` composes futures: `await Within(origin:, limit:, clock:).outcome()`
and `Before(…)` bound one by time and throw `TimedOut`;
`AllFutures(origins:).results()`, `Raced(origins:).winner()`,
`FirstSuccessful(origins:).outcome()` and `FutureCompletions` combine several;
`FutureGroup` and `FutureScope(action:).outcome()` keep children inside one
lifetime. Channels, events, locks, semaphores, barriers and cancellation are
the other `async/*` modules.

`random` has one capability, `Randomizing`: `SecureRandom()` reads the
operating system's entropy, and `PcgRandom(seed)` is reproducible, with its
PCG32 sequence part of the contract. Distributions take the source by name and
answer `sample()`: `UniformIntegers(random:, start:, stop:)`,
`NormalDistribution`, `Choices`, `Samples`, `PermutationSamples`, …
Integer ranges are half-open.

`regex` is a portable dialect without backreferences or lookaround:
`FirstRegexMatch(origin: text, regex: Regex("\\d+")).text()`,
`for RegexMatches(origin: text, regex: pattern) -> found`, `RegexParts` to split, and
`RegexSubstitution` with `ExpandedRegexReplacement("${last}, ${first}")` to
replace. Offsets count Unicode scalars.

`io`, `text` and `unicode`: `Stdout().writeln(…)`, `Stdin().line()` and
`for Stdin() -> line` (#221);
`Indented`, `Dedented`, `Wrapped` and `Shortened` lay out text;
`Normalized(origin:, form:)` follows Unicode 18.0.0 and
`UnicodeCharacter(c).name()` Unicode 17.0.0.

### URL and cookie policy in the active v4 stdlib

The current std uses `url/value`, superseding the historical `net/url`
examples above. `ParsedUrl(source).parts()` parses a URL or a relative
reference into one `UrlParts`, whose cap `Parts` holds `scheme`, `userinfo`,
`host`, `port`, `path`, `query` and `fragment`. Optional parts are `Maybe`,
so an absent query is told apart from an empty one. `parts.absolute()` tells
whether it has a scheme, and `base.resolved(reference)` resolves by RFC 3986.
`host_kind()`, `host_name()` and `host_address()` read the host as DNS, IP or
IPvFuture, and `ParsedQuery(text).parameters()` reads a query. There is no
DNS or transport I/O.
HostName uses bounded UTS46/IDNA; PublicSuffixList represents pinned ICANN+PRIVATE
policy. Current URL contract (okkama-docs `docs/std/url-value.md`),
executable example (okkama-docs `examples/std-v4/url-resolution.ok`).


`UrlParts(scheme: "https", host: Maybe.some("api.example.org"))` constructs
an absolute URL from components. Omitted components default to empty scheme/path
and absent optional parts; `UrlParts()` is an empty relative reference.
Transformations return a new validated `UrlParts`, preserving unrelated
components and the original value. They reuse component validation without
serializing and reparsing the complete URL. `Parts` remains the component API.

```okkama
let base = UrlParts(scheme: "https", host: Maybe.some("api.example.org"));
let destination = base.joined("items", "tea/coffee").query_replaced(parameters:
    QueryParameters(QueryParameter(name: "q", value: "a+b & café")));
// https://api.example.org/items/tea%2Fcoffee?q=a%2Bb%20%26%20caf%C3%A9
```

Import `UrlParts` from `url/value`, and `QueryParameters` and `QueryParameter`
from `url/query`. Pass `destination.string()` to an HTTP client shortcut.
See [the executable construction example](../examples/http/client/build_url.ok).

- `path_replaced(path: "/a%2Fb")` accepts an encoded URI/IRI path. Existing
  escapes are canonicalized, not double-encoded; malformed escapes, literal
  spaces and structural delimiters fail with `InvalidUrl`.
- `joined("a", "b/c")` appends plain text segments. Slash, question mark and
  hash within a segment are escaped. Percent is plain data: `%2F` becomes
  `%252F`; escapes already in the base path stay intact. No arguments is an
  identity operation. One trailing slash of the base is reused; other slashes
  and empty segments are retained. An empty base path gains a leading slash
  when it has an authority, otherwise it starts relative. A colon in the first
  relative segment is escaped. Structural constraints still apply, including
  rejection of a path that would introduce an undeclared `//authority`.
- Neither path operation removes dot segments. Use `normalized()` explicitly;
  `resolved()` retains RFC 3986 reference-resolution semantics.
- `query_replaced(parameters: query)` uses ordered `QueryParameters` encoding,
  retaining repeated names, empty assignments and unassigned flags. Data cannot
  inject `&`, `=`, `#` or `+` semantics; `+` is encoded as `%2B`, never a space.
  Parsed parameter values can be passed back without double-encoding. An empty
  collection means a present empty query (`?`); `query_removed()` means no query.
- `port_replaced(port: Maybe.some(8443))` accepts 0..65535 and requires an
  authority. `Maybe<int>.none` removes the explicit port. Scheme defaults are
  never inferred. Userinfo and IPv6 brackets are retained.

All operations enforce the existing limits: 8192 source path characters,
1024 slash-separated path segments (empty segments count), and 8192 canonical
URL characters including encoded Unicode. Query construction keeps
`QueryParameters`' parameter limit (10000 by default, explicitly configurable).
Encoding URL paths does not provide filesystem traversal protection.

Cookie values remain immutable. CookieExpiry() means session, never an epoch
sentinel. Cookie/Attributes validate grammar, prefixes and Secure/SameSite/
Partitioned policy. string() deliberately projects wire data; diagnostic() redacts
payloads. Time, origin and browser-site context are supplied explicitly:

```okkama
module app v1.0.0;
import "http/cookie_jar" take MemoryCookieJar;
import "http/cookie_policy" take CookieContext;
import "http/header" take Header, HeaderName, Headers;
import "http/method" take Method;
import "url/value" take ParsedUrl;
import "time/clock" take SystemClock;
import "io/stdout" take Stdout;
main() is int {
    let jar=MemoryCookieJar(SystemClock());defer jar.close();
    let origin=ParsedUrl("https://example.com/a/b").parts();
    let context=CookieContext(site: origin,top_level: true,method: Method.get);
    jar.store(origin,Headers(Header(name: HeaderName("Set-Cookie"),value: "session=opaque; Secure; HttpOnly; SameSite=Lax; Path=/")),context);
    let cookies=jar.cookies(origin,context);confirm cookies.size()==1;
    Stdout().writeln(cookies.item(0).diagnostic());
    0;
}
```

CookieStoring exposes only cookies/store/clear to its receiver. The jar retains
state in Atomic, returns independent snapshots and applies PSL/domain/path,
expiry and explicit context rules. A role does not grant access to additional
concrete-object actions. This is an infrastructure effect owner, not a dependency
inside a domain Customer. SavedCookieJar(jar,file).result() and
LoadedCookieJar(file,clock).result() perform explicit filesystem effects: a
versioned private snapshot, exact deadlines/partition keys and session exclusion.
The file is a distinct protocol boundary, without arbitrary private-field reflection.

Cookie contract (okkama-docs `docs/std/http-cookie.md`),
persistence example (okkama-docs `examples/std-v4/http-cookie-persistence.ok`).
HTTP transport, pooled clients and HTTP/1.1 and HTTP/2 servers are
implemented (`http/client`, `http/server`); these examples exercise policy and
storage only and do not perform a network request.

HTTP/1 heads can now be read asynchronously with
`Http1ResponseHeadReading(stream).result()`. The result retains typed head(),
exact binary remainder() and consumed() count. The session owns the borrowed
stream; cancellation drains child Future cleanup. See the
contract (okkama-docs `docs/std/http1-framing.md`) and example (okkama-docs `examples/std-v4/http1-reading.ok`).


`Http1BodyReading(source, owner, plan, prefix, headers)` consumes the typed framing
plan and adopts an explicit Closing owner. Fixed/chunked/close-delimited payload
is bounded; trailers require clean EOF. `Http1IncomingBody(reader)` supplies the
one-shot BodyOpening role. The owner closes on EOF or abort; pool reuse requires
a separate lease. See contract (okkama-docs `docs/std/http1-body-reading.md`) and
stream example (okkama-docs `examples/std-v4/http1-body.ok`).


`Http1RequestWriting(output, request).result()` and
`Http1ResponseWriting(output, response, requestMethod).result()` emit complete
messages. Known body contradictions fail before any head byte. Constructors
leave body roles unobserved; started futures own opened-reader/sink cleanup.
These operate on supplied streams; network connection and pooling are separate.
Contract (okkama-docs `docs/std/http1-message-writing.md`),
example (okkama-docs `examples/std-v4/http1-message-writing.ok`).


`TcpListening(port: 0).listener()` acquires a listener with an actual
OS-selected port. `TcpConnecting(address: IpAddress("127.0.0.1"), port:
listener::Local::port).connection()` acquires a numeric connection without DNS. The Closing owner exposes async input/output;
closing output drains started writes and shuts down only that direction. Reads
may be short: accumulate the logical payload rather than expecting packet-sized
reads. Ownership contract (okkama-docs `docs/std/tcp-stream.md`),
loopback example (okkama-docs `examples/std-v4/tcp-stream.ok`).

`Resolving` separates name lookup from numeric connection. `FixedResolution`
snapshots typed HostAddresses/AddressName records; `SystemResolution` uses async
host-resolver workers. Both preserve first-occurrence address order and attach
the requested port. Cancelling a system lookup stops waiting and publishing;
a libc call already running in its worker may finish later.
Configured resolution (okkama-docs `docs/std/fixed-resolution.md`),
system resolution (okkama-docs `docs/std/system-resolution.md`).

`Http1Session(input, output, owner).exchange(request)` owns a supplied connection;
`limits:`, `continue_wait:` (1 second for a 100) and `clock:` default.
Its one-shot response body holds admission until verified EOF; early close or
cancellation discards the connection. An old completed reader cannot close a
later exchange. Empty responses release admission before publication.
Session contract (okkama-docs `docs/std/http1-session.md`),
two TCP exchanges (okkama-docs `examples/std-v4/http1-session.ok`).

With `Expect: 100-continue`, the session writes headers before opening the body.
A 100 reply permits upload; an early final reply leaves the source unopened and
discards reuse. One absolute waiting deadline spans intermediate replies;
timeout/cancellation drains reading. Contract (okkama-docs `docs/std/http1-continue.md`),
TCP handshake (okkama-docs `examples/std-v4/http1-continue.ok`).

Certificate metadata keeps exact wall-clock validity and distinguishes absent CA
path depth from present zero. Distinguished names keep ordered RDN groups and
repeated identifiers; a flat display/hash cannot replace those coordinates.
These values do not establish trust. Values (okkama-docs `docs/std/x509-values.md`),
grouped names (okkama-docs `docs/std/x509-name.md`).

`ParsedCertificate(bytes).certificate()` now reads a bounded DER envelope and asks the
host provider to decode the certificate/public key. Certificate retains exact
DER and exposes grouped subject/issuer names, wall-clock validity and PublicKey
as complete SPKI bytes. Repeated parsing preserves structural identity; host
pointers are freed before publication. Unsupported name encodings fail explicitly
when observed. Parsing establishes no signature, hostname or chain trust.
Contract (okkama-docs `docs/std/x509-certificate.md`), example (okkama-docs `examples/std-v4/x509-certificate.ok`).

CertificateNames projects SAN DNS strings and nominal IP addresses separately,
without CN fallback or matching. CertificateChain snapshots supplied untrusted
certificates; TrustedCertificates/PemTrustStore select explicit roots. Empty roots
mean no anchors and never select defaults. PEM cursor successors share a source
snapshot. Verification and system-root acquisition remain separate operations.
Contract (okkama-docs `docs/std/certificate-observers.md`), example (okkama-docs `examples/std-v4/certificate-observers.ok`).

CertificateExtensions decodes CA/depth, the nine named key-usage bits and EKU
purpose OIDs. Unknown extensions retain their identifier, critical flag and exact
payload; unknown purposes remain OID objects. Metadata observation grants no
verified permission. Contract (okkama-docs `docs/std/certificate-extensions.md`),
example (okkama-docs `examples/std-v4/certificate-extensions.ok`).

SystemTrustStore() creates a request; result() explicitly reads linked OpenSSL CA
sources and returns an immutable TrustStore. Keep that snapshot for the lifetime
of a client policy. Each acquisition reads actual sources again and reports typed
failures; it does not verify a peer. Contract (okkama-docs `docs/std/system-trust-store.md`),
example (okkama-docs `examples/std-v4/system-trust-store.ok`).

VerifiedCertificateChain snapshots explicit roots and takes a nominal certificate
identity, Instant and purpose. result() returns the verified leaf; path() returns the
selected leaf-to-anchor sequence. DNS uses DnsCertificateIdentity(HostName), IP
uses IpCertificateIdentity(IpAddress). Time is exact and inclusive; SAN matching,
signatures and path constraints are verified together. Path search is bounded
(1024 steps); ambiguous issuers past it raise CertificateLimitExceeded. Trust-anchor payload policy
stays separate from wire-certificate syntax. Contract (okkama-docs `docs/std/certificate-verification.md`),
example (okkama-docs `examples/std-v4/certificate-verification.ok`).

TlsClientPolicy keeps explicit root, TLS-version and ALPN preference snapshots.
Defaults enable TLS 1.2/1.3 and advertise nothing. Protocol names preserve opaque
8-bit values through Latin-1 strings; the policy never acquires roots or performs
a handshake. Contract (okkama-docs `docs/std/tls-client-policy.md`),
example (okkama-docs `examples/std-v4/tls-client-policy.ok`).

TlsClientHandshake consumes supplied managed TCP when its Future starts and
publishes a TlsConnection only after verifying the actual peer against explicit
roots, nominal DNS/IP reference and current clock instant. The connection owns
AsyncReading/AsyncWriting halves and immutable TLS metadata. Read cancellation
preserves the owner; cancelled partial output aborts it. Empty input requires
close_notify. close() aborts immediately; async shutdown() performs orderly TLS
closure and disposes the descriptor. Contract (okkama-docs `docs/std/tls-client-transport.md`),
actual HTTPS example (okkama-docs `examples/std-v4/https-session.ok`).

Http1TlsSession adopts verified TLS only for exact http/1.1 or absent ALPN.
h2 and other selections fail before HTTP bytes and retain caller ownership.
Successful exchange/body leases use the existing session contract.
Contract (okkama-docs `docs/std/http1-tls-session.md`).

HttpEndpointSelection validates an HTTP/HTTPS URL, resolves a name once and
checks every exact numeric endpoint through EndpointAllowing. Numeric hosts skip
DNS; selected ports cannot be replaced by the resolver. Explicit CIDR lists are
immutable; PublicEndpoints uses pinned affirmative global IP properties. The
result acquires no socket. Contract (okkama-docs `docs/std/http-endpoints.md`).

Http1Connecting opens a conversation using only a checked route's numeric
endpoints. HTTPS verifies that URL's DNS/IP reference and negotiated HTTP1 ALPN;
ready unclaimed and unpublished results are disposed. Bounded connection racing is implemented, and `HttpTransport` is the
connection pool under `HttpClient`.
Contract (okkama-docs `docs/std/http1-connecting.md`).

TcpRacing removes checked-address head-of-line waiting: it interleaves families,
staggers relative starts and advances after failure. It cancels pending attempts
and closes ready losers before handing out a connection. Http1Connecting now
uses it; DNS streaming and strict resolver policy remain separate.
Contract (okkama-docs `docs/std/tcp-racing.md`).

## Chapter 27. The Native Runtime Boundary (Overview)

Okkama's connection to the host system is deliberately thin, explicit, and
portable. This chapter is an overview; the full contracts live in the
`runtime/*` modules of the standard library and the native-functions tutorial
(okkama-docs `docs/native-functions-tutorial.md`).

### 27.1 Native declarations

A runtime substrate module declares required host functions with `native` —
module-scoped, explicitly typed, bodyless, semicolon-terminated:

```okkama
module runtime/time v1.0.0;

native wall_clock() is int;
native monotonic_clock() is int;
native async sleep_nanoseconds(duration is string) is bool;   // nanoseconds as decimal text
```

Each declaration has a canonical identity
`module/path@ABI_MAJOR::name/fixed_arity` (e.g.
`runtime/time@1::monotonic_clock/0`) that a host **provider** must implement.
A declaration without a matching provider is a runtime error — there is no
Okkama fallback body. A provider without a visible declaration creates no
callable name. Ordinary object actions can never be replaced by host code;
only these explicit bodyless declarations cross the boundary.

The ABI is positional, typed, and value-based: `int`, `float`, `bool`,
`string`, `char`, `byte`, enums, typed arrays/maps, `@byte` sequences, and
`any` cross; ordinary objects and interpreter internals never do. Results are
validated and materialized into fresh language storage.

### 27.2 `NativeFailure` — normalized errors

Expected host failures cross as a normalized value: a provider returns
`NativeFailure(domain, code, message)`; the runtime attaches the canonical
`operation` and raises it through the ordinary typed catchable channel:

```okkama
try {
    open(path, 1, 0);
}
catch failure is NativeFailure {
    failure.domain();      // e.g. "core.fs"
    failure.code();        // e.g. "not_found", "already_closed"
    failure.operation();   // canonical symbol
    failure.message();     // diagnostic text — never branch on this
}
```

Branch on stable `domain`/`code` only. Raw errno, host exceptions and file
descriptors are not public language values; unexpected host errors stay
uncatchable. Filesystem diagnostics retain the failed operation, exact path
operands and available native code/reason internally, including through cause
chains and cleanup failures. The canonical symbol remains `native_symbol` in
diagnostics and the result of public `operation()`. Host codes and localized OS
messages are diagnostic only. See filesystem errors (okkama-docs `docs/std/filesystem-errors.md`).

### 27.3 Opaque handles

`native object FileHandle;` declares an opaque nominal capability type.
Source code can use it only as a declared type — it cannot construct,
inspect, compare, reflect, or erase it through `any`. Provider-owned tables
validate type, authority, token, generation, and open/closed state on every
use. Close is idempotent; use-after-close is catchable `already_closed`; and
runtime shutdown finalizes every remaining handle exactly once, even after an
exceptional exit.

### 27.4 The bundled substrate modules

| Module | Provides |
|---|---|
| `runtime/time` | `wall_clock()` (Unix-epoch ns), `monotonic_clock()` (ordering-only ns), `clock_domain`, async `sleep_nanoseconds(text)` |
| `runtime/fs` | lexical path helpers; `@byte` paths with fallible `path_encode`/`path_decode`; binary `open/read/write/seek/flush/truncate/sync/close` and advisory shared/exclusive locks over `FileHandle`; metadata, directory and watch operations |
| `runtime/process` | `ProcessState` and `PipelineState`: explicit start, async exit and capture, stream I/O, signals and close; process arguments and id |
| `runtime/network` | nonblocking socket state, async TCP/UDP I/O, listeners and async DNS; readiness is handled inside the runtime |
| `runtime/net` | `ip_parse`, `ip_format` |
| `runtime/environment` | environment snapshots (`environment_snapshot`, add, diff) and raw get/set/remove/all |
| `runtime/system` | platform, architecture, byte order, host name, CPU count; `secure_random` and friends from the OS CSPRNG with no PRNG fallback |
| `runtime/debug` | `data_dump(any) is string` and `data_kind`, `data_type`, `data_size`, `data_leaf`, `data_names`, `data_keys`, `data_items`, backing `debug/dumper.Dumper` |
| `runtime/regex` | retained pattern, query, match, replacement and substitution states |
| `runtime/format` | `sprintf_values(pattern, values is @any)` |
| `runtime/crypto` | `digest(algorithm, bytes)` and constant-time `secure_equal` |
| `runtime/tls_transport` | TLS client and server state: async handshake, read, write and shutdown, peer authorization, negotiated version/cipher/protocol |
| `runtime/stdio` | stdin bytes and lines; stdout/stderr writes and flush |
| `runtime/buffer` | opaque byte and text buffers |
| `runtime/utf` | strict UTF-8/16/32 encode/decode and the valid-prefix length |

The table names the substrate modules a program meets first; `std/runtime/`
holds about sixty, one under each family of the standard library.

Usage looks like any other import:

```okkama
import "runtime/time" take monotonic_clock, sleep_nanoseconds;
import "io/stdout" take Stdout;

async main() is int {
    let started = monotonic_clock();
    await sleep_nanoseconds("1000000");     // one millisecond, as decimal text
    Stdout().writeln((monotonic_clock() - started).string());
    0;
}
```

Common design threads across all of them: raw bytes at the boundary (no
implicit text decoding), single-attempt I/O with visible partial progress
(empty read is EOF), idempotent close, no host constants or structures
leaking through, and runtime-owned resource lifecycles.

## Chapter 28. Debugging and Diagnostics

### 28.1 `Dumper`

`debug/dumper` shows any value for debugging: its type, its size and
everything inside, indented by nesting:

```okkama
import "debug/dumper" take Dumper;

let values is @int = [1..10];
Dumper(values).all();
// @int (9) [
//     [0] 1,
//     ...
// ]
```

`Dumper(value).all()` renders numbers, `byte`, `bool`, `char`, `string`,
enums, arrays and maps, and objects with all their fields, private ones
included. `type()`, `kind()`, `size()` and `fields()` answer single questions,
and `max_depth(n)` and `max_items(n)` return a dumper that stops deeper or
earlier. Actions, futures and native handles are not looked into. It is for
diagnostics, **not** serialization, and it adds no universal `.dump()` action
to values. The compact one-line form is the native
`std.runtime.debug.data_dump(value)` (`["a": 1]`), which covers scalars,
enums, arrays and maps.

### 28.2 Error formats

Diagnostics come from two phases. The compiler rejects everything decidable
from source alone — before any code runs, including code that would never
execute:

```text
FILE:LINE:COLUMN: semantic error: message
```

```text
Variable "leaked" uses undeclared type "T"
Undefined variable "missing"
Object "Box" has no action "missing"
Duplicate argument "digit"
Action "secret" on object "Cash" is hidden
Cannot rebind variable "n": type "int" has no successor actions
Successor assignment is not allowed inside destroy
Object "Cash" does role "Priced" but does not implement action "price"
Duplicate test "Box :: same"
Successor action result must be used
Non-exhaustive match: missing closed
Role "Created" has no action "capture"
Type "payments.Payment" is hidden in module "payments"
try? needs a value; a void call is handled with try/catch
```

Genuinely dynamic failures — those that depend on values — are reported by
Sparrow when they happen, with the source line and the call stack
(`OKKAMA_TRACE=off` prints the failure alone):

```text
RuntimeError: main() must return an int in 0..255, got 256
RuntimeError: Object "Cash" field "cents" was not initialized
RuntimeError: Division by zero
```

An uncaught typed error is reported by its type and `text()`, and a panic by
its message, in the same form.

### 28.3 `okkama lint`

`okkama lint FILE` (and the editor) reports correct code that is probably not
what was meant:

| Rule | Finding |
|---|---|
| `unused-import` | a `take` name or alias is never used |
| `unused-let` | a `let` value is never read (`_name` and objects with `destroy` are exempt) |
| `unused-hidden` | a hidden action is never called |
| `unreachable` | a statement after `return`, `throw`, `next`, `last` |
| `snake-case` | a local, parameter, field or action is not `snake_case` |
| `non-exhaustive-match` | a `match` over a payload-free enum misses cases |
| `hidden-error` | a public action throws a hidden error enum |
| `missing-docs` | a public declaration has no documentation |
| `doc-note` | a comment documents no declaration, or a module overview is on both sides of the imports |
| `unresolved-doc-link` | a `[Name]` link in documentation names nothing |
| `accessor` | a public action without parameters only returns a field of its object (style guide 1.2); a note |

A finding is a warning, except `accessor`, which is a note: a review aid that
lint prints and the editor shows as information, but that never makes lint's
exit status 1. Errors and warnings do. Lint also prints everything `okkama
check` reports for the file.

The editor (`okkama lsp`) shows the same findings, except the `missing-docs`
warning: it would flag every public declaration while it is being written
(#1382). Run `okkama lint` to see it; a completed std wave's `missing-docs`
error still shows in the editor.

A file of a module that spans several files is analysed with its other files,
as `okkama check` takes them (#1399): in a blade project, the files `[build]
entry` lists (a file it does not list is analysed alone); outside a project,
the files of the same directory that declare the same module and a name the
module's files use, unless two of them declare that name or one would bring a
second `main()`. An open file's unsaved text counts, and a sibling's error is
shown in that file.

### 28.4 `okkama man`

A module documents itself in ordinary `//` comments, and `okkama man` reads
them (#512):

```text
okkama man                          the index of std, by area
okkama man io/stdout                a module (std/io/stdout: std only)
okkama man io/stdout Stdout         one declaration
okkama man io/stdout Stdout.write   one action, every overload
okkama man ./src/app.ok             a file of your own
okkama man --format markdown json   the page as Markdown
```

A page has the sections NAME, VERSION, SYNOPSIS, DESCRIPTION, PUBLIC API,
ERRORS, ENGINE NOTES and SEE ALSO, each only when there is something to say.
Signatures come from the declarations themselves; hidden declarations, stored
fields and tests never appear. Public enum cases and computed cap fields are
part of the reference. Enums that are `Error` go under ERRORS.

Where a comment belongs:
- The comment right after the `module` line documents the module. An older
  overview after the imports counts too.
- The comment right above a declaration, with no blank line between,
  documents that declaration. This holds for the members of objects and roles
  as well.
- A comment that a blank line separates from everything documents nothing.

```okkama
module shop/cart v1.0.0;

// A shopping cart: lines of goods and their total.
//
//     let cart = Cart();
//     cart.added(sku: "tea", quantity: 2).total();

import "math/decimal" take Decimal;

// The lines so far; empty when made.
object Cart {
    // The total of all lines, exact.
    total() is Decimal { … }
}
```

The text of a comment is a CommonMark subset:
- paragraphs and headings;
- lists;
- inline code;
- fenced or indented code blocks;
- links and simple tables.

A heading named Synopsis, Errors, Engine notes or See also in a module overview
fills that section. Otherwise the first code block is the synopsis. On a
terminal the page is wrapped to its width, headings are bold unless `NO_COLOR`
is set, and `$PAGER` shows it when set. Through a pipe it is plain text.

Publishing uses the same public documentation model (#515):

```sh
okkama man io/stdout --format man | man -l -
okkama man io/stdout --format html > stdout.html
okkama man io/stdout --format json > stdout.json
okkama man --all --format html --output reference
okkama man --all --format man --output man3
okkama man --all --format json --output reference-json
```

HTML exports contain `index.html` and one flat module page (`io-stdout.html`),
with relative links and stable `okkama-doc:` identities in `data-okkama-target`.
They work offline and can be served below any site path; `make reference
DOC_OUTPUT=reference` builds this directory for okkama-docs. Raw HTML in comments
is escaped. JSON contains `schema_version: 1`, public declarations, source byte
spans and resolved links; a full export also writes `schema-v1.json` (JSON Schema
2020-12). No module version means JSON `null`, never an invented version.

System man pages are optional: `make install MAN_PAGES=1`, or `install.sh
--man-pages`, installs `io-stdout.3ok` and its peers into
`PREFIX/share/man/man3`. `make dist MAN_PAGES=1` / `tools/package.sh --man-pages`
includes them in archives and system packages. A cross package can use a matching
host compiler via `OKKAMA_DOC_GENERATOR`. Pages are generated from std at build
or install time; no second reference text is maintained.

### 28.5 Documentation examples and coverage

`okkama run -t FILE` checks examples in source doc comments before running
inline tests. Fenced `okkama` or `okkama,compile` blocks compile by default;
`okkama,ignore` marks illustrative code that is never checked. Indented,
untagged and other-language blocks are illustrative too. Unknown Okkama
metadata is an error, not a skipped check. A block containing `main()` does
not run unless it has the explicit `okkama,run` tag.

A runnable example needs an adjacent `output` fence with its exact stdout:

````okkama
module example;

// ```okkama,run
// import "io/stdout" take Stdout;
// Stdout().writeln("ready");
// ```
// ```output
// ready
// ```

main() is int { 0; }
````

Run `okkama run -t ./example.ok`. Expected output includes the final LF; an
empty `output` fence expects no stdout. Stderr must be empty and main must
return 0. Statements are wrapped in a generated main; snippets inherit the
source file's imports and the supplied module files' declarations. A complete
example with its own `module` uses its own imports and declarations.

Execution uses a temporary directory and a child with a cleared environment,
no filesystem/network/process/environment capabilities, a 3-second deadline,
64 MiB allocation-growth and 256 MiB RSS bounds, and a 64 KiB combined output
limit. Examples needing external files are compile-only. When isolation is
unavailable, including an unbounded inline-test profile, the result explicitly
says `compile-only: isolation unavailable`; it never runs unrestricted.
Test/fake bodies in compile-checked examples are checked in full. Failures
point back to the original source comment. `--filter doctest` selects the
example names, which contain `doctest FILE:LINE`.

`missing-docs` warns about undocumented public API in user modules. For std,
only completed migration waves are errors; there is no global error yet.
Coverage counts actual declarations, overloads, enum cases and computed cap
fields, excluding hidden API and implementation code. An inline enum case
can be documented in its enum comment with a list entry such as
``- `reading`: Opens an existing file for reading.``. The completed pilot wave
is `io/stdout`, `collections/sequence`, `fs/file` and `json`; see the
[Phase C record](std-docs-phase-c-514.md) for the baseline and policy details.

## Chapter 29. What Okkama Deliberately Leaves Out

Explicitly not part of Okkama 1.0 — these are decisions, not gaps:

- **null / nil** — no null in any spelling (Chapter 7); there is no bare
  `none` value. `Maybe.none` and `Presence.none` are enum cases, and an enum
  of your own may name a case `none` too, reached through its type.
- **Implicit optionals and `?.`** — absence is the explicit `Maybe<T>` /
  `Presence<T>` that must be opened (Chapter 24.2).
- **Catch-all `catch` and `finally`** — catches name types or error enum
  cases (Chapter 14.3).
- **Inheritance, `isa`, `super`, abstract/protected** — composition and roles
  instead (Chapter 30).
- **Mutable fields after construction** — successors instead (Chapter 19).
- **Truthiness** — conditions are `bool` (Chapter 7).
- **Implicit numeric conversions** — categories are exact (Chapters 4–5).
- **Implicit string keys in maps** — keys are expressions (Chapter 8).
- **A parallel global function model** — named behavior lives on objects.
  Okkama does have narrowly scoped anonymous action values (Section 18.5),
  modeled as immutable callable objects; it does not add `fn`/`function`
  declarations, mutable closure cells, or automatic role conversion.
- **Wildcard imports** — dependencies are named (Chapter 26).
- **Getters/setters and public fields** — behavior, not state (Chapter 16).

Alias imports and named construction are implemented. There is no decimal
literal; exact decimals are the library's `Decimal` (31.6). The test runner and `async`/`await`
are implemented; Appendix B records their current boundaries.

## Chapter 30. Design Patterns: Composition over Inheritance

Without inheritance, Okkama programs grow by **wrapping**. The idioms:

### 30.1 Decorator

Add behavior around an existing contract by holding it and re-exposing it:

```okkama
object StoredInvoice does PayableInvoice {
    has origin is PayableInvoice;
    has storage is InvoiceStorage;

    StoredInvoice(origin is PayableInvoice, storage is InvoiceStorage) {
        origin = origin;
        storage = storage;
    }

    payout() is ^StoredInvoice {
        let paid = origin.payout();
        storage.save(paid);
        ^origin = paid;
    }
}
```

`StoredInvoice` *is* a `PayableInvoice` (nominally, via `does`) and *has* a
`PayableInvoice`. Note how the successor pattern composes: the wrapped
object's successor becomes the wrapper's staged field update.

### 30.2 Composition with successor propagation

An outer object exposes a state change by delegating and staging:

```okkama
object Water {
    has bottle is Package = Bottle();

    Water() {}

    open() is ^Water {
        ^bottle = bottle.open();
    }

    close() is ^Water {
        ^bottle = bottle.close();
    }
}
```

### 30.3 Typed errors as enums

Declare the failures of a component as one error enum, put the context into
payloads, and catch the cases a caller can handle:

```okkama
enum CashError is Error = (invalid_cents(cents is int), negative(digit is int));

object Cash {
    has digit is int;
    has cents is int;
    Cash(:digit, :cents) {
        confirm self.digit >= 0 else throw CashError.negative(self.digit);
        confirm self.cents >= 0 && self.cents < 100 else throw CashError.invalid_cents(self.cents);
    }
    total() is int { digit * 100 + cents; }
}

let message = try {
    Cash(digit: 1, cents: 250).total().string();
}
catch CashError.invalid_cents(cents) { "bad cents: " + cents.string(); }
catch e is CashError { e.text(); };
```

Adding a case to `CashError` makes every `match` that lists the cases without
`else` or `case _` a compile error until the new case is handled — the enum is
the contract. A catch-all arm covers the new case silently, which is why
listing the cases is the safer habit.

### 30.4 Test with fakes, not mocks

Depend on roles, and let the role's own `fake` stand in during tests
(Chapter 23). Production code never knows the difference, because it only
ever sees the role.

### 30.5 Small objects, fail fast

- Constructors bind and validate; actions behave; successors
  transition; `destroy` cleans up. One job per construct.
- Prefer `confirm ... else throw TypedError(...)` at the earliest point an
  expected invalid input can be checked; use panic only for broken invariants.
- Let scope own resources: bind them with `let` in the narrowest block, and
  put cleanup in `destroy`.

### 30.6 State views: typestate with roles and successors

A protocol such as *created → authorized → captured → refunded* is usually
guarded by status checks at runtime. In Okkama roles, successors, enums and
`hidden` compose into a pattern where an invalid transition does not compile.

```okkama
// 1. One role per state: a state exposes only what is valid in it.
role Created    { id() is string; authorize(approve is bool) is Authorization; }
role Authorized { id() is string; capture() is ^Captured; }
role Captured   { id() is string; refund() is ^Refunded; }
role Refunded   { id() is string; }
role Declined   { id() is string; reason() is string; }

// 2. Alternative outcomes are an enum whose payloads are different views.
enum Authorization = (approved(payment is Authorized), declined(payment is Declined));

// 3. The real state: a private field of this enum, checked by every transition.
hidden enum Stage = (created, authorized, captured, refunded, declined(reason is string));
enum PaymentError is Error = (invalid_transition(action is string));

// 4. One immutable class implements every view; other modules cannot name it.
hidden object Payment does Created, Authorized, Captured, Refunded, Declined {
    has key is string;
    has stage is Stage = Stage.created;        // not in the constructor: unforgeable
    Payment(:key);

    capture() is ^Payment {                    // implements `capture() is ^Captured`
        confirm stage == Stage.authorized else throw PaymentError.invalid_transition("capture");
        ^stage = Stage.captured;
    }
    // ... authorize(), refund(), reason(), id()

    hidden approved() is ^Payment { ^stage = Stage.authorized; }
    hidden rejected(reason is string) is ^Payment { ^stage = Stage.declined(reason); }
}

// 5. Callers start from a view and only ever hold views.
object Payments {
    Payments();
    open(id is string) is Created { Payment(key: id); }
}

match Payments().open("p-1").authorize(true) {
    case Authorization.approved(payment) { payment.capture().refund().id(); }
    case Authorization.declined(payment) { payment.reason(); }
}
```

The role promises `capture() is ^Captured`; the class implements it as
`^Payment`; a call through the role returns a restricted `^Captured` view of
the new immutable object. What the compiler rejects:

| You write | The compiler says |
|---|---|
| `created.capture()` | `Role "Created" has no action "capture"` |
| `authorized.capture();` (result dropped) | `Successor action result must be used` |
| `let a is Authorized = created;` | `Cannot initialize variable "a" of type Authorized with Created` |
| a `match` without `declined` | `Non-exhaustive match: missing declined` |
| `payments.Payment(key: "x")` in another module | `Type "payments.Payment" is hidden in module "payments"` |
| `Payment(key: "x").approved()` | `Action "approved" on object "Payment" is hidden` |

What it deliberately does not do: an old immutable state stays valid, so
"authorize twice" is a job for durable state and idempotency, not for the type
system. Inside the defining module the class can still be named; the runtime
`confirm` in each transition is the second line of defence. The full program
is examples/showcase/state-views.ok (okkama-docs `examples/showcase/state-views.ok`); the
analysis behind it is in
[role-oriented typestate](research/role-oriented-typestate.md).

## Chapter 31. The Road Ahead: Designed and Planned Features

The development plan (`docs/TODO.md`) tracks the language milestone by
milestone. This chapter describes every feature that is designed or planned
but not yet (fully) implemented, so that a reader of this book knows both
what the language *is* and what it is *becoming*. None of the code shown in
this chapter should be relied on in current programs unless explicitly noted.

### 31.1 Exact collection type inference (implemented)

Untyped `let` retains exact scalar, nominal and homogeneous collection types.
Exact identity belongs to the computed value, so direct arguments and named
bindings give the same generic and native evidence. Runtime dispatch still uses
the `array`/`map` category; this does not erase exact collection tags.

```okkama
let ints = [1, 2, 3];                        // exact @int
let rows = [[1, 2], [3, 4]];                 // exact @@int
let names = ["first": "Ada", "last": "L"];   // exact %string:string
```

The fixed rules follow the language's existing philosophy:

- **Exactness, not widening.** Inference only recognizes one identical exact
  element type. `[1, 2.0]` has none — no `@number`, no union, no automatic
  `@any` — so without a boundary it is an error.
- **Heterogeneous collections need an explicit boundary.**
  `let mixed is @any = [1, "two", 3.0];` boxes each element and
  `let row is %string:any = ["id": 7, "name": "Ada"];` each value; without the
  declared type the compiler reports "Array elements have incompatible types
  int and string; declare an explicit @any boundary to allow heterogeneous
  values". `any` is never inferred.
- **Empty collections stay untagged without context.** `[]` and `[:]` still
  take their tag from the first explicit boundary; emptiness proves nothing.
- Inference is recursive through nesting, and the exact identity becomes
  available in direct expressions too (`Dumper([1, 2, 3]).type()` is `"@int"`, generic inference
  from literals, overload resolution).

Map keys preserve exact scalar or enum identity, including `char` and `bool`.
A same-spelled key of another type is distinct. Native/worker transport
retains these identities. Value objects are keys (§8.2); `byte`
values (D-007), handles and Any boxes are not.
An action's own declared `@U` return also supplies its `.map()` result target,
including empty, mixed concrete role implementations, branches and await paths.

### 31.2 Explicit `any` narrowing (future)

`any` values are fully opaque today (Chapter 9). Explicit scalar casts are
implemented as the builtin actions documented in Chapter 5, but they cannot
inspect an `any` box. Explicit narrowing remains the only planned path from
`any` to a concrete type. Inference never narrows or
casts automatically; no `any`-narrowing syntax is fixed yet.

### 31.3 Portable regular expressions (implemented)

Regular expressions follow a strict portability rule: the dialect is a
reviewed cross-runtime subset, *never* "whatever the host engine accepts". It
has literals, escapes, `.`, `^`, `$`, character classes, alternation,
capturing, non-capturing and named groups, and the usual quantifiers;
backreferences, lookaround and recursion are not part of it. Matching runs on
a bounded Thompson automaton, so no pattern can backtrack catastrophically.

Two layers implement it: the declaration-only `runtime/regex` module behind a
native provider, with patterns, queries and matches as opaque states — no
host engine objects and no capture globals visible to Okkama code — and the
`regex/*` modules written in Okkama over those primitives:

```okkama
import "regex/pattern" take Regex, RegexFlag;

let pattern = Regex("([a-z]+)");
pattern.found("okkama");                        // true
pattern.first("123okkama!");                    // Maybe<RegexMatch>: some, text() is "okkama"
pattern.all("one 2 two").map() -> found { found.text(); };   // ["one", "two"]
pattern.replaced(origin: "one two", by: "_");   // "_ _"
Regex(",\\s*").parts("a, b,,c");               // ["a", "b", "", "c"]
Regex("OK", [RegexFlag.ignore_case]).found("okkama");   // true
```

- Results are explicit immutable values: no "last match" state and no null
  for a failed match. `first` answers a `Maybe<RegexMatch>`; where a match is
  required, `FirstRegexMatch(origin:, regex:)` from `regex/search` throws
  `NoRegexMatch` instead.
- A match gives its `text()`, `range()`, numbered `capture(i)` and named
  `group(name)`. An optional group that did not take part answers
  `matched()` with `false`, and asking its `text()` throws
  `UnmatchedRegexCapture`.
- Offsets count code points, consistently with `string.length()` and
  `.slice()`.
- Flags are a closed enum, `RegexFlag` (`ascii`, `ignore_case`, `multiline`,
  `dot_all`, `verbose`). There is no regex literal.
- `replaced` is literal: `$1`, backslashes and braces are not expanded.
  Capture-expanding and computed replacements go through `RegexSubstitution`
  with a replacement policy (`ExpandedRegexReplacement`, or any object that
  does `ReplacingRegexMatch`), and `RegexParts` splits with a limit
  (`regex/replace`, `regex/split`).
- A malformed pattern throws `InvalidRegex` with the exact offset at the first
  action that needs the compiled pattern. Construction only keeps the
  expression and flags; the pattern compiles once, on first use, and is kept.
### 31.4 Private fields and owner operations

Only lexical owner fields and `self.field` read private state. Other objects,
role implementations and cap computations have no access grants. Move an
operation into the owner; adapters delegate and retain that owner for resource
lifetime. Return a deliberate typed value/resource rather than a private native
handle.

The former `allow` declaration is removed and rejected without a compatibility
mode. See [stdlib and application migration](allow-removal.md).

### 31.5 `async` / `await`

An async action declares its eventual result `T`, while a call returns a lazy
`Future<T>`:

```okkama
async loaded(service is Service) is string {
    let prefix = "loaded: ";
    let value = await service.load();
    prefix + value;
}
```

Calling `loaded(service)` does not start the body. First await starts it;
later awaits reuse the cached value or typed failure. There is no implicit
await, and await is valid only in async bodies: async actions (`async main`
included), async tests and `async destroy` blocks. Local variables and
ordinary lexical scopes remain available across suspension.

Async does not imply a thread or make CPU-bound work nonblocking. One
cooperative scheduler belongs to a run: `async main` drives it, a synchronous
main does not. Use `spawn` for the restricted process-parallel
contract. Future cancellation and the std `async/*` modules provide structured
cleanup and composition. Spawning an async action instead starts cooperative
work in the current runtime; it does not move that work to a process.

Await is structured (#147). Cancelling a task cancels the future it is
awaiting — a lazy future its `await` started, a task it spawned, a native
request — and the task resumes only once that future has settled, deferred
cleanup included; then its own `await` throws `Cancelled`. A future that
another task still awaits is left running: the cancelled awaiter only stops
waiting for it. A task whose `await` has already completed — its future
settled and it is ready to run on — is not interrupted: it runs on with that
result, and the cancellation reaches it at its next `await`, which throws
`Cancelled` before it starts anything (#546). One awaited child therefore
needs no group; `FutureGroup` and `FutureScope` are for real fan-out.

Scheduling is cooperative (#340). One task runs at a time, until it suspends
at an `await` of a future that has not settled, or until it ends. Waking a
task — a future that completes, `Event.set()`, `cancel()`, a value handed over
a channel, a returned permit — makes it ready. Ready tasks run in the order
they were woken, after the current task suspends or ends, never inside the
call that woke them, so the code of a task between two suspension points is
not interleaved with another task's code. `spawn` and the first `await` of a
cold future still run the body at once, until its first suspension; awaiting
a settled future does not suspend. `cancel()` does not run the cancelled
task's cleanup; awaiting that task observes it settled, cleanup done. This is
not a thread-safety or transaction guarantee: every suspension point lets
other tasks run.

### 31.5.1 Process-parallel `spawn`

`spawn` eagerly starts a synchronous object action in an isolated worker
process and returns `Future<T>`:

```okkama
async main() is int {
    let first is Future<int> =
        spawn Worker(seed: 7).work(input: 13);
    let second is Future<int> =
        spawn Worker(seed: 7).work(input: 15);

    let left = await first;
    let right = await second;
    left + right;
}
```

Both workers start before the first await, so CPU-bound or blocking work can
overlap. Await still caches success or failure; awaiting `first` twice does not
run `work` twice.

Process dispatch accepts `spawn Worker(...).action(...)` and a synchronous
object action selected through an exact action-type boundary, for example
`let work is (int) is int = Worker(seed: 7).work; spawn work(13);`.
The selected action's concrete result type is retained in the returned Future,
including when dispatch occurs inside a generic caller.
It does not accept arbitrary anonymous closures. Constructor and action
arguments are evaluated once in the parent. Transferable values are supported
primitive values plus recursively transferable
arrays and maps. Objects, Futures, closures and native handles cannot cross the
boundary. Workers have no shared mutable state.

Cancelling a process worker kills it. Its Future remains pending until the
child has exited, has been reaped and its streams have closed; only then does
await observe Cancelled, so the code after that await never runs beside the
worker. Repeated cancel requests are idempotent, and cancelling an already
settled result or failure leaves it unchanged. A worker cancelled before its
process started never starts. Structured groups and root shutdown await that
same completion. The kill is immediate (SIGKILL), so the worker's Okkama
defers and `destroy` blocks do not run. A worker leads its own process group on
Sparrow, and the whole group is killed, so processes the
worker started go with it (#359).

The worker is the same program run again by the same engine: Sparrow runs its
`.spb` (one compiled in memory is written to a temporary file first). It gets an explicit working directory; source filenames are made
absolute in the parent before the worker changes directory, so relative CLI
source paths work too. An embedder that runs programs which `spawn` must pass
Sparrow the worker command, and a `spawn` without one fails with
`process workers require an explicit worker command`. Arguments and results
cross as binary `OKW2` frames, an implementation detail rather than part of the
language. This is process isolation, not exposed POSIX `fork` semantics.

### 31.5.2 Bounded typed channels

`async/channel` exports invariant `Channel<T>`, `Sending<T>` and
`Receiving<T>`, and the errors `ChannelClosed` and `InvalidChannelCapacity`.
`Sending` and `Receiving` are narrow capabilities over one shared channel
state:

```okkama
import "async/channel" take Channel, Sending, Receiving;

let channel is Channel<int> = Channel(capacity: 16);
let sending is Sending<int> = channel.sending();
let receiving is Receiving<int> = channel.receiving();

await sending.send(42);
let answer = await receiving.item();
sending.close();
answer;
```

A positive capacity buffers that many values; capacity 0 is a rendezvous
without a buffer, where `send` completes only when a receiver takes the value;
a negative capacity throws `InvalidChannelCapacity`. Messages, blocked senders
and waiting receivers are served FIFO. `close()` is explicit, idempotent and
works through either endpoint: new and blocked sends throw `ChannelClosed`,
buffered messages stay receivable, and once they are drained `item()` throws
`ChannelClosed`. Cancelling a blocked operation removes it from the waiters; a
completed handoff is never undone or repeated.

`SelectedReceiving(receivers: [a.receiving(), b.receiving()])` waits for one
message from several channels of one element type: `await selected.item()`
gives a `SelectedItem<T>` with the zero-based `source()` of the winner and its
`value()`. The receivers must be non-empty and distinct, and one request may be
pending per selector at a time. A ready tie rotates from the index after the
previous winner; closed buffers are drained first, and `ChannelClosed` means
every source is exhausted. Cancelling before a message is committed withdraws
every alternative; a committed receive wins over a later cancellation, and
`Within`/`Before` compose with it for timeouts.

A state owner is one async task that alone owns a local, rebindable binding to
immutable state. Clients hold only a `Sending<Command>`, and request-response
puts a capacity-one reply channel in the command. A task's failure does not
close its channels: the owner registers `defer ...close()`, and callers use an
explicit stop protocol and await the owner's Future. Executable examples are
in `okkama-rs/examples/channels`.

### 31.6 Decimal and exact money

There is no decimal literal, no `DECIMAL` token and no decimal primitive type:
a literal with a decimal point or an exponent is a `float`. Exact decimal
arithmetic is the library object `Decimal` from `math/decimal`, made from
text or an integer, with explicit rounding from `math/rounding`:

```okkama
import "math/decimal" take Decimal;
import "math/rounding" take Rounding;

let subtotal = Decimal("12.99").plus(Decimal("7.00"));
let discounted = subtotal.times(Decimal("0.85")).rounded(scale: 2, rounding: Rounding.half_even);
let share = discounted.divided(by: Decimal(3), scale: 2, rounding: Rounding.half_even);
share.string();   // "5.66"
```

`plus`, `minus` and `times` keep every digit; `divided` and `rounded` take the
scale and the `Rounding` explicitly, so no rounding mode is a hidden default.
`string()` is the canonical spelling (`"1.699e1"`), for storage and
comparison; showing an amount to people goes through a locale
(`locale/currency`'s `Currency` and `LocalizedCurrency`). There is no money
module: an application states its own monetary invariants and allocation
policy on top of `Decimal`, and no `float` needs to enter the arithmetic.

### 31.7 The standard library

The early "minimum library" plan is long superseded. The standard library now
covers the domains listed in Chapter 26.5 — collections, text, time, JSON and
other formats, files and processes, HTTP clients and servers, databases,
testing — and runs on Sparrow. Intrinsic assertions are `test.is`,
`test.isnt`, `test.ok`, `test.close`, `test.text`, `test.bytes` and
`test.fail`; reusable check objects live in `testing/*` (Chapter 23).

### 31.8 Test runner (implemented)

`okkama run -t file.ok` provides production-pruned/test-retained parsing,
root-module discovery, intrinsic assertions, per-test lexical state, failure
isolation, cleanup ordering and deterministic reporting. Its exit status is 0
when every test passed and 1 when one failed; 2 is an invalid command line, 3
an input/output error, and 4 a run that reached no verdict (no test to run, a
source error or an engine error). Imported tests are not executed, while
imported fakes remain available. See Chapter 23.

### 31.9 Match completeness and static semantics (implemented)

The compiler's semantic checker runs before any code: besides declarations,
field-bind placement, successor-assignment context, `next`/`last` and bare
`throw;` placement, variadic-unpack positions, undeclared types, duplicate
names, role conformance and import validity, it checks types at every
boundary, selects overloads and infers generic arguments — all as `semantic
error` diagnostics (28.2). Run time keeps only the failures that depend on
values: panics, bounds, a constructor path that leaves a field unbound, a
`main` result outside 0..255.

Match completeness is complete as well. Matches and compact cases over payload
enums, error enums, `Maybe` and `Presence` must cover every case; payload-free
enums keep the older statement rule with a lint warning; case values are
checked against the subject's type (`case "x"` over an `int` is `Cannot
compare int and string`); and a value-producing `match` needs `else` or
`case _` unless its cases provably cover every value (all enum cases, or both
`bool` values). The same analysis guards action results: a tail
`if condition { 1; }` without `else` cannot supply an `int` result (`Action
"value" must produce a return value of type int.`).

### 31.10 CLI and runner modes

`okkama run FILE.ok` runs a program on Sparrow; `okkama run -t FILE.ok` runs
its tests. Several `.ok` files given together form one module. `main` returns
an exit code in 0..255. There is no `-d` and no `--engine` option. `tokens`,
`ast`, `check`, `ir`, `fmt`, `lint`, `man` and `repl` are available too. The
test runner takes `--filter`, `--report human|json|junit`, `--seed`,
`--workers` and `--test-timeout` (with workers); a worker's captured output is
bounded at 64 KiB per stream. See `okkama --help` and Chapter 23.

### 31.11 Functional collections, next steps

The eager `map`/`filter`/`reduce` operations and the early-stopping
`any`/`all`/`find` are complete (Chapter 13). Lazy views (`Mapped`,
`Filtered` and others from `collections/views`), line iteration over files
and standard input (`FileText` and `Stdin` are `Batching<string>` sources) and
bounded parallel mapping in worker processes (`ParallelMapped` from
`parallel/map`) are in the standard library. The built-in operations stay
eager, and there is no hidden mutable accumulator.

### 31.12 Alias imports

Alias imports use the same qualified lookup as basename namespaces:

- `import "db/pool" as db_pool;` exposes the module-owned surface through
  `db_pool` instead of `pool`;
- combining `as` with `take` limits that alias namespace to the selected
  directly owned declarations;
- aliases never create bare bindings.

---

# Appendices

## Appendix A. Reserved and Removed Words

Removed words and symbols (parse errors, never valid):

```text
null nil none isa super abstract protected with finally ? ?? ?. **
```

`none` is not a value. It is allowed only as an enum case name: `Maybe.none`
and `Presence.none` are built-in cases, and an enum of your own may declare a
case named `none` too, reached through its own type. Words such as `var`,
`mutable`, `optional` and `setters` are ordinary identifiers. A single `?` is an error, `??` is a removed selection syntax
(use a compact `match`, Chapter 24.3), and `try?` / `try!` are prefix forms
written without a space.

Keyword inventory in active use: `module`, `import`, `as`, `take`, `object`,
`role`, `enum`, `has`, `is`, `does`, `self`, `let`, `if`, `else`, `match`,
`case`, `for`, `loop`, `next`, `last`, `return`, `confirm`, `throw`, `panic`, `try`, `catch`, `defer`,
`test`, `fake`, `destroy`, `native`, `async`,
`await`, `spawn`, `const`, `true`, `false`, `main` (contextually), `hidden`
(contextually, before `object`, `role`, `enum`, `const` or an action).

Keyword-shaped names are accepted where a member or label is expected:
module path segments such as `test` in `module test/more`, declared action
labels such as `is` and `has`, `fake` in `Role.fake()` and assertion names in
`test.ok(...)`. `cap`, `once` (before `let`) and `void` (after `is`) are
contextual words, not reserved ones. Builtin action names such as `size`,
`slice`, `length`, `trim`, `keys`, `values`, `less` and `greater` are ordinary
identifiers that have a builtin meaning on particular receivers.

## Appendix B. Implementation Status

Supported by the Rust compiler and the Sparrow runtime, with executable
conformance cases under `conformance/cases/` and implementation tests under
`okkama-rs/crates/`:

- modules, `main`, imports (plain/`take`/basename namespaces, dependency
  closure), local-first resolution;
- all literals, escapes, arithmetic, comparison, strict equality, boolean
  operators, ranges;
- arrays, maps, indexing with `else` fallback, typed collection identity;
- `let` (typed/untyped), block scope, shadowing, `if`, `match`, `for`, `loop`,
  `next`/`last`, postfix `if`;
- `confirm`, valued/bare `throw`, string-only `panic`, typed `try`/`catch`;
- optional single-value `return` from the current action;
- `defer` (LIFO on normal, return, failure and loop-control exits);
- mandatory explicit constructors: full (typed parameters with optional
  trailing defaults), field shorthand (named-only) and variadic; field
  defaults; construction by explicit calls;
- actions: typed parameters with optional trailing defaults, named arguments,
  a mandatory result (`is T`, `is void`, or `is Type { self; }` to return the
  receiver), return checks, hidden actions, typed overload resolution with
  specificity dominance, variadic tails with `values...` unpack;
- anonymous action expressions, lexical capture, action-value calls, exact
  `(T, ...) is R` signatures, explicit parameter/result declarations, and
  ordinary argument passing;
- successor actions with must-use results;
- ownership by identity and automatic `destroy` on scope exit;
- strict lexical scope boundaries;
- enums, payload enums with exhaustive patterns, `Maybe` / `Presence` with
  `else` and `fold()`, compact `match` cases;
- error enums (`enum E is Error`), catch patterns and type lists, `try?` /
  `try!`;
- hidden successor actions; `hidden` declarations with the public-signature
  leak check;
- enums; roles, conformance, role-typed dispatch; role fakes in test mode;
- exact generics on objects and roles, construction inference, generic
  fakes with declared targets, and explicit role evidence retained across
  concrete implementers;
- `byte`, `@byte`, `any` boxing and opacity;
- builtin value behavior (`size`/`slice`/`length`/`trim`/`chomp`/`split`/
  `join`/`replace`/`replace_first`/`keys`/`values`/`has`, exact numeric
  comparisons);
- functional `map`/`filter`/`reduce`/`any`/`all`/`find` on arrays, ranges,
  typed maps, and nominal standard `Iterating<T>` and `Batching<T>` sources
  (Chapter 13);
- native declarations, canonical providers, `NativeFailure`, opaque handles,
  and the bundled `runtime/*` modules (Chapter 27), with `debug/dumper`'s
  `Dumper` and `regex/pattern`'s `Regex` above them;
- exact `json` values, strict parsing and writing in the runtime, readers
  with RFC 6901 pointers and one `JsonError`.

There is no decimal literal; exact decimals are `math/decimal`'s `Decimal`
(31.6).

Alias (`as`) imports are checked against module boundaries.
Private fields are accessible only to their owner.

The static semantic pass, match completeness over arbitrary values and
builtin scalar casts are implemented. Casts do not inspect an `any` box. Still
planned: explicit `any` narrowing and `throws` in signatures (on hold).
Parse/AST-print modes and the REPL exist in the Rust toolchain (`okkama ast`,
`okkama repl`). Production and test runner modes work; there is no debug
mode. Active stdlib scope
and remaining work are tracked in the v4 roadmap (okkama-docs `docs/std/stdlib-roadmap-v4.md`),
not the historical MVP milestone.

## Appendix C. Quick Reference Card

```okkama
// ---- module shape ----
module app v1.0.0;
import "io/stdout" take Stdout;

// ---- object ----
object Cash {
    has digit is int;                 // private field, required
    has cents is int = 0;             // private field, defaulted

    Cash(digit is int, cents is int) {  // full ctor: positional or named
        digit = digit;
        cents = cents;
        confirm self.digit >= 0;
    }
    Cash(:digit) {                    // shorthand ctor: named-only
        confirm self.digit >= 0;
    }

    total() is int { digit * 100 + cents; }
    touch() is Cash { self; }                 // explicit receiver result

    spend() is ^Cash {                // successor: immutable transition
        ^cents = 0;
    }

    destroy { digit; }                // deterministic scope cleanup

    hidden fee() is int { 10; }       // self.fee() only
}

// ---- contracts ----
role Wallet { total() is int; }
object Purse does Wallet { ... }

enum Status = (ready, failed, done);
enum Shape = (circle(radius is float), point);          // payload enum
enum DbError is Error = (closed, query(code is int));  // error enum

hidden object Ledger { Ledger(); }                      // module-only

// ---- main ----
main() is int {
    let cash is Cash = Cash(digit: 7, cents: 65);
    let prices is %string:int = ["apple": 120];
    let bytes is @byte = [byte(0), byte(255)];
    let boxed is any = 42;

    let spent = cash.spend();          // must consume successor
    spent.total();

    for 1..=3 -> n { n; }

    let doubled = [1, 2, 3].map() -> v { v * 2; };

    let add_one is (int) is int = (value is int) is int { value + 1; };
    add_one(41);

    try { throw DbError.query(42); }
    catch DbError.query(code) { code; }
    catch e is Error { e.text(); }

    let n = try? risky() else 0;       // Maybe<int>, then fallback
    let nick = user.nickname() else "anon";   // Maybe<string>
    let label = if n > 0 { "some"; } else { "none"; };
    let area = match Shape.circle(1.0) { case Shape.circle(r): r * r; case Shape.point: 0.0; };

    prices["fig"] else 0;              // explicit fallback, no null
    return 0;
}
```

> The delivery notes below record successive implementation stages. Their test
> counts and open limitations describe those stages. Use the linked module docs
> and current bug register for current status.

## Shared infrastructure snapshots with Atomic

`async/atomic` provides an initialized `Atomic<T>` capability:
`Atomic(value: initial)`. `value()` observes, `replace(value)` publishes and
returns void, `compare_and_replace(expected, revised)` publishes conditionally
and returns bool. Each synchronous operation is atomic among tasks sharing one
interpreter. A sequence of calls, especially with await between them, is not a
transaction. No cross-process synchronization is provided.

CAS uses ordinary equality: mismatch returns false; incomparable values fail
before publication. Atomic capabilities themselves compare by cell identity,
including inside ordinary objects and collections. Value CAS permits ABA; an
application requiring monotonicity stores and validates its own revision.

`closed`/`close` implement Closing. Closing is idempotent and shared by aliases;
subsequent reads and writes throw AtomicClosed. Dropping an alias never closes
the cell. Stored resource capabilities remain borrowed and retain their
original owner/defer/destroy lifetime. Prefer immutable snapshots. See the
invoice adapter.

### Explicit HTTP client policy

HttpLimits, ClientTimeouts and ClientPolicy collect bounded reusable inputs without opening sockets. Each timeout is independent: negative rejects, zero disables. The HTTP1 protocol adapter rejects H2-only/mixed policies and incompatible ALPN before acquisition. See contract (okkama-docs `docs/std/http-client-policy.md`). Enforcement belongs to the consuming client.

### A direct HTTP client owns response lifetimes

HttpClient sends an absolute HTTP(S) Request through checked numeric endpoints and returns ClientResponse at final headers. HttpDirectRequest derives origin-form and Host, and frames a body its fields leave unframed (Content-Length when its length is known, chunked otherwise) without reading it. Read a nonempty body to verified EOF to enable reuse; closing or dropping it discards transport. Empty responses release admission immediately. An explicit async owner retains idle sessions across caller scopes: borrowed Atomic storage alone cannot do this. Client close cancels queued requests before releasing permits. Independent deadlines cover connection acquisition, exchange through headers, and each body read; zero disables a stage. Contract and executable HTTPS example (okkama-docs `docs/std/http-client.md`), example (okkama-docs `examples/std-v4/http-client.ok`).

### Redirects are an explicit exchange capability

Wrap HttpClient with `Redirecting(client, Redirects())` from `http/redirect` (in
earlier stages the policy was named `RedirectPolicy`), or write
`HttpClient(redirects: Redirects(limit: 5))`, to enable bounded follows. 303 changes POST to GET; 307/308 require a replayable preserved body. Each Location resolves against the effective URL; cross-origin credentials are removed and every new route is checked, even on an idle connection. Intermediate bodies are closed and their metadata appears in history; the final body remains owned by the caller. Contract (okkama-docs `docs/std/http-redirect.md`), real loopback example (okkama-docs `examples/std-v4/http-redirect.ok`).

### Cookie policy is an explicit adapter

Use Redirecting(CookieExchanging(client,jar,FirstPartyCookies()),policy) for fresh cookies on each redirect hop. FirstPartyCookies deliberately chooses top-level first-party context for the current method. A caller Cookie is rejected by default; preserve/replace are explicit policies, and duplicates never merge. Capture context once, store each Set-Cookie separately, and keep generated jar headers internal to the hop. On storage failure, dispose the acquired response body. The jar remains caller-owned. Contract (okkama-docs `docs/std/http-cookie-client.md`), real loopback example (okkama-docs `examples/std-v4/http-cookie-client.ok`).

### Secret capabilities and scoped HTTP auth

SecretBytes owns opaque native memory and exposes size/close metadata. ExportedSecret explicitly copies bytes and retains its owner across scopes. Ordinary byte/text/equality observations are unavailable. Basic/Bearer restrict preemptive credentials to verified HTTPS consumers and normalized origin/path. Redirecting belongs outside the auth adapter. Secret contract (okkama-docs `docs/std/secret-bytes.md`), auth profile (okkama-docs `docs/std/http-auth.md`). Full frozen-source provider regression: 672 files / 12185 assertions PASS.

### HTTP2 starts at a bounded wire boundary

Http2Settings describes local advertised table/window/frame/stream capacities; zero window/table/streams is meaningful. Internal framing checks a nine-byte header before requesting payload. Connection faults abort immediately; stream faults consume their bounded payload so the following frame remains aligned. A memoized frame reader borrows transport and drains cancelled reads with one group at a time. Contract (okkama-docs `docs/std/http2-wire-foundation.md`). The negotiated H2 engine and HPACK remain open.

### HTTP2 preface and peer settings

Client preface and peer SETTINGS (okkama-docs `docs/std/http2-preface.md`) verified with lazy exact wire emission, sequential peer observations, ACK, cancellation cleanup and one real loopback TCP example. Focused 477/478/479: six/ten/three assertions. Std-only; no repeat full regression. Public H2 exchanges, live streams/HPACK/flow and outgoing settings ACK tracking remain open.

### HPACK bounded wire primitives

Integer/string/Huffman primitives (okkama-docs `docs/std/hpack-primitives.md`) verified with all RFC octet codes and provider bounds: 480/runtime53 eight/thirteen assertions, inline/example PASS. Measured slow per-bit std decoding moved to a narrow native bulk provider (PERF-22). Full regression PASS: 680 files / 12,266 assertions / 1084 seconds; table/block/header semantics remain the next slice.

### HPACK tables and compression contexts

Bounded tables and blocks (okkama-docs `docs/std/hpack-blocks.md`) verified: complete static/dynamic decoding, exact context across RFC request/response sequences, minimum table shrink and conservative never-indexed encoder. 481/482 four/ten assertions; combined compatibility thirty-five PASS, inline/example PASS. Std-only after native full gate; no repeat full run. Live H2 transport remains open.

### HTTP2 HEADERS and typed field metadata

Block and field mapping (okkama-docs `docs/std/http2-headers.md`) verified: exact continuation sequence, cancellation, preflighted fragmentation, pseudo-field validation and normalized Host/authority agreement on input/output without body observations. 483/484/485 nine/nine/three assertions; combined 480..485 six files / forty-three PASS, inline/real TCP example PASS. Std-only; no repeat full gate. Live flow/streams/ALPN remain open.

### HTTP2 flow accounting

Signed window/DATA accounting (okkama-docs `docs/std/http2-flow.md`) verified: padded payload charge, negative SETTINGS credit, scoped overflow, dual-window send preflight and retained connection charge on stream error. 486 eight cases; compatibility twenty-one PASS, inline/example PASS. Std-only, no full rerun. Async credit/scheduler/deadlock prevention remain open.

### HTTP2 control values

Reset/PING/GOAWAY metadata (okkama-docs `docs/std/http2-controls.md`) verified: exact unknown codes, no ACK echo loop, monotone admission stop and explicitly opaque diagnostics. 487 five cases; compatibility twelve PASS, inline/example PASS. Std-only, no full rerun. Live stream/connection effects and retry remain open.

### HTTP wire byte serialization

Bounded internal bulk joins (okkama-docs `docs/std/http-wire-bytes.md`) replace per-byte maps through the existing buffer provider; exact 16 KiB DATA/HPACK payloads verified. PERF-23 records about 2.59x fixture improvement with residual VM traversal open. Std-only; no full rerun.

### HTTP2 stream lifecycle

Half-close/reset/ID state (okkama-docs `docs/std/http2-stream-life.md`) verified: independent stream states, final accepted payload distinction, minimal late-frame processing and odd uint31 exhaustion. 489 five cases; compatibility ten PASS, inline/example PASS. Std-only, no full rerun. Actual multiplexing/sibling physical reset remains open.

### HTTP2 consuming connection reader

Internal input loop (okkama-docs `docs/std/http2-input.md`) routes complete fields/DATA/control frames, retains HPACK before stream validation, tracks initial local ACK and queues replies without blocking on output. 490 eight plus 483 nine assertions PASS; nested continuation cancellation settles. Std-only, no full rerun. Owning writer/flow/public H2 client remain open.

### HTTP2 connection writer

Bounded output and tickets (okkama-docs `docs/std/http2-output.md`) serialize whole header blocks and isolate producer cancellation from physical writes. 491 eight cases; 483/490/491 compatibility 25 PASS after common preflight refactor. Std-only, no full rerun. Fair DATA/flow scheduling and physical session integration remain open.

HTTP2 duplex: `examples/std-v4/http2-duplex.ok` verifies concurrent reader/writer, sibling responses in reverse order, padded DATA and PING ACK on one real socket. 492 three assertions PASS; live body/flow/public client still follow.

### HTTP2 outbound DATA

Sender scheduler (okkama-docs `docs/std/http2-sending.md`) separates reservation/wire debit, waits outside the writer, queues one frame per producer, handles SETTINGS/credit notifications and retires closed slots. 493 eleven cases; flow/writer/actual TCP compatibility 30 PASS after cleanup refactor. Std-only, no full rerun. Incoming body flow and public session remain open.

### HTTP2 incoming body buffer

Body storage/reading (okkama-docs `docs/std/http2-body.md`) bounds storage, credits padding/consumption separately, preserves final DATA and validates length/trailers. 494 eleven PASS; shared trailer refactor compatibility 76 PASS. No runtime changes/full rerun. Aggregate receiver/session ownership follow. Fresh probe startup measured separately in PERF-24.

### HTTP2 aggregate incoming flow

Receive ledger (okkama-docs `docs/std/http2-receiving.md`) preserves connection debit on stream failure, credits discard once, separates request registration/response attachment and retires body storage at application EOF. 494/495/496: 22 PASS, including real TCP WINDOW_UPDATE after app reads. Std-only, no full rerun; full owned session/client/ALPN remain open.


### Owned HTTP2 session

Owned session (okkama-docs `docs/std/http2-session.md`): `Http2Session(input,output,owner,local,peer,limits)` performs typed exchanges on one previously selected H2 transport. Supervised stream holders preserve native bodies across reverse response arrival, per-stream cancellation/reset, GOAWAY and physical close. Completed buffered bodies remain readable until application EOF/close/drop. Final compatibility: nine files / 79 assertions PASS, including actual multiplexed TCP with PING and exact consumption credit. Interpreter cancellation races have independent red/green evidence; the required frozen-source full regression passed: 699 files / 12455 assertions, 1125 seconds, unchanged 1324-file source inventory. H2 HTTPS/opening/client policy and the remaining HTTP roadmap are still open.


### Ownership after an async continuation

An owned result created by a nested if/match/try/functional block after await transfers to its lexical caller. A synchronous signal which resumes the await does not acquire ownership of that result. Direct lifetime/owning-scope compatibility: 15 assertions PASS; full regression: 700 files / 12465 assertions PASS. Investigation.


### HTTP2 verified HTTPS and shared client pool

Opening (okkama-docs `docs/std/http2-connecting.md`) verifies URL-derived certificate identity/SNI and actual h2 ALPN before preface. An explicit H2 policy in the normal HttpClient (okkama-docs `docs/std/http2-client.md`) enables shared physical owners, multiplexed leases, stream-local abandonment/body deadlines, checked-peer reuse and GOAWAY replacement. Final root H2 ten files /83 assertions PASS; unchanged H1 client/decorator compatibility eleven files /89 PASS. Interpreter ownership correction full gate: 700/12465 PASS; std-only client changes use focused gates. Mixed ALPN, replay-safe retry and remaining HTTP modules stay open. The recorded PERF-25 warnings were later fixed by the completion trampoline.


### Mixed HTTP1/H2 ALPN and shared conversation admission

Negotiation contract (okkama-docs `docs/std/http-alpn.md`): HttpClientProtocols validates exact enabled/advertised agreement; HttpSelectedConnecting adopts one checked verified transport according to actual ALPN. HttpClient supports a mixed H1.1/H2 policy; absent ALPN selects enabled H1, ordinary cleartext uses H1, H2-only remains explicit prior knowledge. The common physical pool serializes actual H1 body leases and multiplexes H2. Unsent queued requests are re-admitted after conversation retirement; emitted requests are not replayed. Whole admission tasks are supervised so client close cancels queues before releasing references. Final H1/H2/decorator/mixed compatibility: 28 files /240 assertions PASS. Std-only; the last interpreter full gate stays 700/12465 PASS. Replay-safe stale retry and remaining HTTP modules follow.


### Replay-safe stale HTTP1 retry

Optional Retrying (okkama-docs `docs/std/http-retry.md`) performs at most one replacement exchange for
an idempotent request with a replayable body after zero-response-byte failure on
a reused H1 conversation. Partial/1xx bytes, fresh errors, POST, one-shot bodies,
timeout/cancellation and broad TLS failures do not qualify. Direct session errors
remain compatible. Real TCP, mixed H1 and verified close_notify TLS are covered;
affected H1/H2/decorator compatibility: 33 files /295 assertions PASS. Std-only,
no repeated full regression. H2 unprocessed replay and other HTTP modules remain
open.


### Scoped Digest SHA-256

Digest profile (okkama-docs `docs/std/http-digest.md`) supports SHA-256/SHA-256-sess, qop=auth, userhash,
fresh secure cnonce, atomic bounded nonce counts, direct HTTPS scope, one bounded
stale refresh and optional header/trailer rspauth verification. Generic received
challenge parsing handles combined schemes, token68, quoted commas and bounded
empty list members. Final client/decorator/secret/Digest compatibility: 18 files
/144 assertions PASS; inline and independent actual HTTPS CLI PASS. No interpreter
or provider code changed, so no full regression repeated. SHA-512/256, NFC
credentials, auth-int and preemptive nonce caching remain open.


### Digest SHA-512/256 and UTF-8/NFC

Modern Digest profile (okkama-docs `docs/std/http-digest.md`) adds SHA-512-256/-sess, explicit UTF-8
credential NFC normalization, userhash/username* and exact UTF-8 realm wire
handling. Existing ASCII profiles remain covered. Correct algorithm vectors
agree with independent OpenSSL; RFC7616's truncated-SHA-512 example has a
reported erratum and is documented. Final focused 3/35 PASS; required native
full gate 727 files /12773 assertions PASS, unchanged 2079-file inventory.
Auth-int and preemptive nonce caching remain open. Proxy work is separate.

### WebSocket frame foundation

The internal reader consumes one exact frame and borrows its input. It rejects
invalid RSV/mask/opcode/control prefixes before reading extended length, bounds
payloads, and drains pending reads on cancellation. Connection ownership and
handshake follow separately. Evidence and performance finding.

### WebSocket handshake and Origin

Handshake validation binds the nonce/accept and offered subprotocol. Server
Origin approval precedes 101; compare against a trusted configured destination,
not the caller's Host. Fragmented text is decoded only at message completion.
Protocol contracts (okkama-docs `docs/std/websocket.md`); actual owned connection follows.

### Owned WebSocket connections

WebSocketConnecting (okkama-docs `docs/std/websocket.md`) opens checked direct ws/wss with explicit
resolver, endpoint access, trust and deadlines. Await every send/close. A single
writer preserves fragment ordering; close releases receive backpressure, waits
for actual wire close and peer reply, then drains tasks before socket disposal.
Server Upgrade authorizes Origin before 101. Actual TCP/TLS examples and 13/70
focused checks pass. Compression, H2 CONNECT and complete server remain open.

### Server handling capabilities

Server contexts and handling results (okkama-docs `docs/std/http-server.md`) preserve observed peer/
TLS facts and restricted cancellation. Routing parameters are successors. A
normal response and a WebSocket upgrade/application are distinct result variants.
Zero disables a deadline, while connection/range budgets must remain positive.
Concrete server lifetime follows these configuration contracts.

### Serving and draining HTTP1.1

HttpServer (okkama-docs `docs/std/http-server.md`) adopts a plaintext listener, validates request
framing and preserves pipeline order. Header/body-idle/keep-alive/application
deadlines are independent. close cancels; ServerDrain closes idle peers while
finishing active responses, then cancels at its deadline. Never drain an unsent
body after deciding to close. Trusted WebSocket origin is configured explicitly.
7files/26assertions and independent CLI pass; TLS/H2 server profiles remain open.


The internal H2 server preface now verifies exact client magic/SETTINGS and acknowledges without consuming the next frame. The direction-aware reader can await owned body acquisition before DATA; foundation tests pass 35 assertions. This foundation alone does not provide a server session.


Http2ServerSession (okkama-docs `docs/std/http2-server.md`) now owns independent H2 request tasks, body buffers and shared flow control. RST/EOF cancel handlers; streaming response trailers retain END_STREAM ordering. An independent TCP peer verified SETTINGS, HPACK and exact DATA. The listener/TLS/full timeout profile remains separate work.


`HttpServer` now also composes an explicit H2-only plaintext listener with `ServerDrain`; 14 listener/H1 compatibility checks pass. TLS/mixed selection and full H2 idle policy remain open.


H2 server supervision now covers shared HEADERS/CONTINUATION deadlines, physical DATA idle budgets, inactivity after the last handler, bounded protocol GOAWAY and unexpected task failures. 11 files /47 checks pass. Normal zero-disabled deadlines remain independent; failure GOAWAY cleanup has a separate one-second bound.


Immutable Routes (okkama-docs `docs/std/http-routing.md`) compile literal/named/final-wildcard patterns into a segment tree and send a request to the most specific pattern: segment by segment a literal before a parameter before a wildcard (#103). Only two routes of one method with the same shape are refused; finding a route costs one step per segment, whatever the number of routes (#104). HEAD goes through GET, and a known path with another method gets 405 with Allow. Raw segments decode once; encoded slash remains a parameter coordinate. Successor contexts preserve transport/cancellation facts. Actual H1/H2 HEAD tests verify body suppression.


`runtime/collections.string_map_snapshot`: required native-change full gate 779files /13,120checks PASS; frozen2172inputs and root runtime are byte-verified. Later std-only changes use separate focused gates.


HTTP forms (okkama-docs `docs/std/http-form.md`) own an HTTP-delimited body and expose one streaming part at a time. Read to EOF before advancing; early close aborts and settled joins cancellation. UTF-8 metadata uses HTTP octet headers. Text projection, bounded URL-encoded decoding and caller-selected temporary spooling are explicit; filenames never choose paths.


SSE (okkama-docs `docs/std/http-sse.md`) uses one-shot EventBody over a bounded channel and owned ServerEvents parsing. Keepalive comments are explicit; incomplete EOF blocks are discarded. UTF-8 replacement, CRLF/CR/LF and persistent id/retry are tested on real H1. Metadata/size limits are explicit; reconnect remains client policy.


Routing validation also partitions larger families on later common literal
positions, retaining exact pair checks when no safe separator exists. An explicit
worklist handles maximum depth; separate name sorting preserves capture grammar
and original parts. These validation indexes do not reorder request dispatch.

Robots policy (okkama-docs `docs/std/http-robots.md`) compiles bounded groups and wildcard rules, preserves reserved percent escapes and chooses allow on a specificity tie. Lazy FetchedRobots owns response reading and cancellation; redirect/cache behavior belongs to the supplied exchange. Crawl-delay is explicit coordination, never authorization.

RobotsPolicy.allowed() selects indexed rule ranges for each chosen agent group; repeated selected ids do not repeat rule matching. The public selected() result keeps its original records, and wildcard budgets remain unchanged. Each agent record is scored once per selection; parsed Crawl-delay values and indexed group ranges are reused while preserving zero, maximum-delay and absence behavior. Wildcard rules use a bounded scalar star primitive with byte cursors, preserving exact retries and the original logical-step quota; literal matching retains its cached prefix/equality path.


XML-RPC (okkama-docs `docs/std/http-xmlrpc.md`) passes typed values through a one-event printing capability, preserving role confinement. Immutable member sequences, typed faults, strict XML1/Base64 and explicit budgets/nil compose with supplied HTTP exchange/handler. Parsed doubles preserve decimal wire values; bodies are bounded snapshots. Real H1 and cancellation checks pass.

Rooted filesystem access (okkama-docs `docs/std/fs-root.md`) starts from an explicitly acquired directory descriptor. Each decoded coordinate is opened relative to the retained parent without following symlinks; regular-file entries own independent descriptors. This closes the path-validation/open race for static HTTP files. A descriptor remains valid after root closure, but it does not freeze mutable file contents.

Static HTTP files (okkama-docs `docs/std/http-static.md`) borrow a descriptor root and hand each response its own one-shot reader. Preconditions and HEAD decide from metadata before content reads; byte ranges have exact framing. Listing and precompressed artifacts require explicit policy. The metadata ETag is weak and file contents can still change in place.

Portable database values (okkama-docs `docs/std/db-values.md`) print exactly one typed event through a confined role. NULL stays distinct; Statement snapshots bindings separately from SQL and leaves parsing to the backend. Ordered Row observations preserve duplicate names and fail ambiguous lookup. Captured printers are sealed before publishing; the owned SQLite layer (okkama-docs `docs/std/db-sqlite.md`) supplies asynchronous readers, transactions, prepared statements, BLOB, scripts and backup. DbPool (okkama-docs `docs/std/db-pool.md`) supplies FIFO leases and asynchronous reset/shutdown. Domain objects need no embedded infrastructure dependency.


### Owned database work

Use an explicit connector at the application boundary. Bind immutable values
rather than exposing a domain object's private fields to SQL. A receiver passed
DbConnection sees only its portable role; SQLite preparation/BLOB/script/backup
are separate capabilities available on concrete acquisitions.

```okkama
let transaction=await connection.transaction(TransactionOptions());
await transaction.execution("INSERT INTO customers VALUES(?,?)",[DbInteger(7),DbText("Ada")]);
await transaction.commit();
```

Bind values with the typed objects from `db/value` (#188): `DbInteger(7)`,
`DbText("Ada")`, `DbBoolean`, `DbFloating`, `DbDecimal`, `DbBytes` and
`DbNull()`; each also takes a `Maybe`, whose `none` binds NULL. `Query` from
`db/query` accepts either `(origin: connection, statement: Statement(...))` or `(prepared:, values:)`;
`one()`, `maybe()`, `all(limit)` and `rows()` share the same result contract.
Read columns directly with `row.text(name)` or `row.maybe(name).text() else fallback`.
`Execution.affected()` returns `Maybe<int>`: unknown is distinct from zero.
The query closes its cursor, while the caller owns preparation and the connection.



Confirmed commit/rollback is terminal. A lost or cancelled COMMIT acknowledgment
is indeterminate, so the connection closes and the body is not retried. Readers
own a bounded live cursor and return immutable Row copies; close them before
another incompatible operation. For pooled work, lease close revokes readers,
rolls back an active transaction and releases its FIFO slot after reset. Explicit
close schedules cleanup; settled joins it. The complete
database example (okkama-docs `examples/std-v4/database-stack.ok`) also demonstrates native
prepared reuse, incremental BLOB, script parsing and a bounded online backup.

### Application arguments, settings and terminals

The application/CLI contract (okkama-docs `docs/std/application-cli.md`) keeps application policy
in std objects. `ProcessArguments()` observes the runner's exact remaining argv,
and `strings()` decodes each argument separately, without interpreting shell
text. `command.invocation(arguments)` reads them against an explicit
`CliCommand` tree and returns an `Invocation`. It never prints help or exits:
the application handles `CliFailure` and its declared help/version flags
itself. Executable example (okkama-docs `examples/std-v4/application-cli.ok`).

Settings retains an index of actual segment keys for binary lookup. keys() keeps
source order and DuplicateSetting keeps the earliest original repeated key.
Child command validation sorts auxiliary names while retaining children order.
Layering finds and copies one balanced index path in a single traversal per update and publishes original
insertion order once. CLI reads this validated overlay directly for value
options. Maximum cardinality is not a latency guarantee; CliCommand prepares exact alias and segment-key indexes while retaining
first-error priority. Parser alias queries use binary lookup and return original
positions; options, flags and operands keep declaration order.

Settings use exact nonempty key segments. Later sources replace a complete entry,
including its source; they preserve the key's first position. Scalar fallbacks
apply only to absence. Environment mappings and JSON/TOML/INI adapters are explicit.
These objects represent configuration entities; they do not inspect domain fields.

```okkama
let key=SettingKey("greeting","name");
let defaults=Settings(SettingEntry(key: key,values: ["world"],
    source: SettingSource(kind: SettingSourceKind.defaults,name: "application")));
let settings=LayeredSettings(defaults,invocation.settings());
let name=settings.text("greeting.name") else "world";
```

An async terminal acquisition returns one owned session. Its child input/output,
mode and resize capabilities are revoked on parent closure. TerminalOutput retains
Stage07 write/writeln/flush and `<-`; StyledText renders plain when policy disables
color. Interactivity of selected input and output is independent. A controlling
terminal is opened independently of redirection, and secret prompts require it.

```okkama
let session=await OpenedStandardTerminal(
    output: TerminalOutputKind.standard_output,policy: ColorPolicy.automatic).session();
defer session.close();
session.output().writeln("Hello, ",name,"!");
```

Consumers can accept only `TerminalModeApplying`, `TerminalScreenApplying` or
`TerminalResizeOpening`; unrelated session actions remain outside their role.
Mode leases are nested and restore preceding modes. Cancellation, errors and
panic restore outstanding host state. Screen control remains typed and requires
interactive VT output, even with forced color. DisplayWidth and TruncatedDisplay
use a deterministic Unicode16 grapheme profile; actual terminal rendering can vary.
POSIX behavior has live PTY coverage; Windows console behavior has fake API
coverage and a separate Windows-only live test. Performance/platform limits are
recorded in the delivery audit.

### Explicit logging capabilities (stdlib v4)

Accept `Logging` in collaborators and build NamedLogging at the composition root.
Names are exact segments, fields are ordered immutable JsonValue snapshots, and
call fields override context in place. No global manager or ambient task context
is installed. A destination receives one LogRecord and propagates failures;
BestEffort and Fallback make loss/alternate delivery explicit.

```okkama
let logger=NamedLogging(name: "service",destination: JsonStreamLogs(Stdout()));
logger.log(LogLevel.info,"started");
```

Place RedactedLogs before any broadcast, queue or persistence boundary. A JSON
line contains reserved metadata and nested application fields; terminal styling
uses explicit LogStyle entries and ColorPolicy. Files append lazily and have
explicit close/reopen; one record is never divided by rotation. Only one process
may own rotation of a path. Fallback can duplicate a partially delivered record.
See the complete contract (okkama-docs `docs/std/logging.md`),
example (okkama-docs `examples/std-v4/logging-stack.ok`) and
measured limitations.

QueuedLogs keeps a bounded persistent FIFO and starts one worker in a supplied
Supervising<int>. Capacity applies to waiting records, with one extra in flight.
Call `await queue.drain(); queue.close();` before waiting for the scope. Close
cancels only its pending delivery, not the scope or unrelated children. Overflow
is reject/drop_newest/drop_oldest with an int loss count. An eager scope/Event
can run formatting or synchronous I/O in write(); the queue promises no capacity
wait, not a caller latency bound. SyslogLogs borrows a connected UDP owner and
reuses this lifecycle. Successful drain is local send completion, not delivery
acknowledgment. See logging queue and syslog (okkama-docs `docs/std/logging.md`).

### Locales and message catalogs

Pass locale policy explicitly. `FilteredLocales` and `LookedUpLocale` choose
only from supplied candidates; CLDR data fallback and `LikelyLocale` are separate
operations. Selection prepares immutable prefix keys: filtering preserves the
first preference, lookup preserves the first original available representative,
and repeated lookup reuses candidate normalization. Small sets use cached-key
scans; large lookup intervals retain original-position minima. Index preparation
has its own CPU/memory cost and introduces no host locale or CLDR policy.
`PluralNumber("1.0")` preserves visible precision that `Decimal`
canonicalizes. Catalogs distinguish singular/plural entries, require an `other`
form, and throw a typed error for an absent key.

```scss
import "locale/tag" take Locale;
import "i18n/plural" take PluralNumber, PluralCategory;
import "i18n/catalog" take MessageKey, PluralForm, PluralMessage, MessageCatalog;
let key = MessageKey("", "files");
let catalog = MessageCatalog(Locale("en"), [
    PluralMessage(key, [
        PluralForm(PluralCategory.one, "file"),
        PluralForm(PluralCategory.other, "files"),
    ]),
]);
catalog.plural(key, PluralNumber("1.0")); // "files"
```

Contract and pinned-data evidence (okkama-docs `docs/std/locale-i18n.md`).

`LocalizedList(values,locale,ListKind.conjunction,ListStyle.long).string()`
formats literal items through pinned CLDR list patterns. Choose disjunction/unit
and short/narrow explicitly; regional patterns and root fallback are deterministic.
Contract and bounds (okkama-docs `docs/std/locale-list.md`).


### Checks, manual time and properties

`testing/*` uses the current test context; checkers and mutable testing owners
throw `MissingTestContext` outside it. `Eventually` receives its clock explicitly.
`ManualClock.advance()` wakes waits without sleeping or reading host time.
`RecordedCalls` preserves call snapshots and `Stub.next()` supplies configured
values. Generated values carry reproduction text and reductions; `Property`
uses a private seeded PCG and shrinks the first counterexample.

```scss
import "testing/check" take TextEquals;
import "testing/generation" take IntegerGeneration;
import "testing/property" take Property;
test "integer bounds" {
    TextEquals("same", "same").check();
    let property is Property<int> = Property(
        IntegerGeneration(-10, 11), 42, 100, 10, 64,
        (value is int) is bool { value >= -10 && value <= 10; },
    );
    property.check();
}
```


`SequenceGeneration<T>(generation,minimum,maximum)` generates immutable sequences
with inclusive length bounds. Size controls length growth; elements share the
explicit random stream in order. Reductions shorten prefixes and simplify one
element at a time, retaining reproduction text. Candidate sequences are built
only when requested; use `Property<Sequencing<T>>` for sequence invariants.

Contracts, result models and TAP/JSON reports (okkama-docs `docs/std/testing.md`).


`JUnitTestReport(report,suite).string()` writes JUnit XML and preserves exact
nanosecond durations, case order, seed and byte captures (Base64). Timeout/crash
are errors; failed assertions are failures. The documented JUnit dialect (okkama-docs `docs/std/testing.md`)
uses suite/case properties. XML values (okkama-docs `docs/std/xml-values.md`) also preserve mixed
content and namespace coordinates; source XML parsing remains a separate task.


Locale now supports complete bounded BCP 47 syntax and pinned IANA preferred
values: Locale("iw-IL").string() is "he-IL". LocaleExtensions exposes Unicode
attributes/keywords, transformed and private-use coordinates without discarding
identity. CLDR fallback removes the suffix; LikelyLocale preserves it.
Complete tag contract (okkama-docs `docs/std/locale-tag-guide.md`).


When Decimal must retain a float's binary64 identity, use
ShortestFloat(value).decimal() from numbers/float; the builtin float.string() does
not guarantee that roundtrip. negative() retains negative zero separately.
Exact conversion contract (okkama-docs `docs/std/shortest-float.md`).


Localized numeric text represents a value together with an explicit Locale and
NumberFormat. LocalizedDecimal rounds exactly before CLDR grouping and digit
substitution; LocalizedFloat uses verified ShortestFloat and retains negative zero.
Scientific, engineering, compact and percent representations share precision/sign
policies. LocalizedDecimalFromString and LocalizedIntegerFromString are strict
bounded inverses for ordinary/scientific values; compact text has no inverse.
Contract and example (okkama-docs `docs/std/locale-number.md`).


Currency("USD") identifies an explicit pinned ISO currency; Locale never chooses
it. LocalizedCurrency(amount,currency,locale,CurrencyFormat(...)) rounds Decimal
exactly and applies CLDR symbols, names, plural rules and accounting. Undefined
ISO minor units are typed; explicit precision can still format those identities.
Currency contract and example (okkama-docs `docs/std/locale-currency.md`).


LocalizedDate/LocalizedTime/LocalizedLocalDateTime select pinned Gregorian CLDR
styles for immutable wall values. LocalizedInstant additionally requires an
explicit TimeZone; Locale never supplies one. Unsupported calendars fail rather
than changing years. Wall full/long time omits zone fields; instant output uses
compatible localized names or localized GMT, preserving offset seconds.
Date/time contract and example (okkama-docs `docs/std/locale-date-time.md`).


Localized ordering is explicit: wrap each string in CollatedString with Locale
and CollationOptions, then use its Comparing role. Numeric ordering can place
file2 before file10 while builtin string order remains locale-independent.
Keys compare only within the same locale, policy and pinned ICU data version;
they are ephemeral representations, not persisted identities.
Collation contract and example (okkama-docs `docs/std/locale-collation.md`).


GNU catalogs select indexed plural forms through their own parsed formula.
GettextCatalog receives MO bytes and an explicit locale; GettextTranslation
adapts it to Translating. ParsedPo and PoString represent ordered active source
without installing global translation functions. MessageKey("",id,true) keeps
an explicit empty context distinct from absence. Contract/example (okkama-docs `docs/std/gettext.md`).


### Test execution and snapshots

`test.skip("reason")` ends a test and reports it as skipped; `okkama run -t
--filter TEXT` runs only the tests whose names contain TEXT. Tests run in
declaration order, in the process of the run, and print `=== RUN`, then
`--- PASS`, `--- FAIL` or `--- SKIP`; the run exits 1 when a test failed.
That was the runner of this stage. Today `okkama run -t` also takes
`--report human|json|junit`, `--seed`, `--workers` and `--test-timeout` (with
workers); see Chapter 23.1.

```sh
okkama run -t --filter snapshot path/to/module.ok
```

Snapshot checking and updating are separate commands:

```okkama
import "testing/snapshot" take SnapshotFile, TextSnapshot, Snapshot, SnapshotUpdate;
// directory is an explicit DirectoryLocating capability.
let expected = SnapshotFile(directory, "invoice.txt");
let actual = TextSnapshot("invoice\r\n");
Snapshot(actual, expected, 4096).check();
// Use only when intentionally accepting new expected data:
SnapshotUpdate(actual, expected, 4096).update();
```

TextSnapshot chooses UTF-8/LF normalization; RawSnapshot keeps exact bytes and
JsonSnapshot prints explicit ordered JSON values. A check never creates a
missing file: it fails the test.

### Keep a parsed MIME result for navigation

Retain an explicit result when a consumer needs the MIME tree:

```okkama
import "mime/part" take ParsedMime;
let parsed=ParsedMime(wire).result();
let part=parsed.part();
let children=parsed.children(); // direct multipart children; [] for a leaf
```

children() observes already parsed immutable nodes in wire order without
serializing or parsing bodies. Each new ParsedMime.result() call parses again;
the existing part() delegates to result().part(). The result retains parser
nodes()/decoded() accounting and checked limits. SMTP DATA walks this tree for
8bit/binary CTE inspection; MimeBody still exposes bytes()/validate().
See the MIME contract (okkama-docs `docs/std/mime-part.md`) for limits and navigation boundaries.

### Separate work guards from elapsed-time measurements

The interpreter CSV/TOML regression fixtures check exact results, recursion
warnings, interpreter call counts and depth. In the former Perl implementation a separate sequential job,
`perl script/check-parser-performance.pl`, kept the original 10/25-second
budgets using one warmup and five fresh-VM samples and their median; that
script is not part of the current repository, and current measurements need a
Sparrow harness and their own recorded baseline.
Measurements include parsing/imports/execution. Use an idle fixed machine for
comparative baselines; ordinary parallel regression retains structural guards.
See the testing contract (okkama-docs `docs/std/testing.md`).

### Grant structured MIME rendering explicitly

A complete MultipartBody can supply its tree explicitly:

```okkama
let body=MultipartBody("mixed","boundary",children);
let part=body.part(headers,limits);
let message=MailMessage(part);
```

MimeBody still exposes only bytes()/validate(); legacy MimePart constructors
retain representation checks. The explicit part() factory and ParsedMime result
retain the separately granted concrete capability. Known nested multipart
rendering reuses checked structure, while leaves/opaque bodies retain bounded
charset/default validation. ParsedMail and DeliveredMail preserve the part when
replacing public headers immutably.

Compact byte arrays retain fresh immutable wrappers across any boxing and strict
array equality without reconstructing every Byte. Any remains opaque; explicit
elements()/iteration may still materialize data. See the MIME contract (okkama-docs `docs/std/mime-part.md`).
