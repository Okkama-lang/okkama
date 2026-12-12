<div align="center">

# 🧿 Okkama

**A general-purpose language that is great for writing backends, because it follows the standards of modern object-oriented programming.**

[![CI](https://github.com/Okkama-lang/okkama/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/Okkama-lang/okkama/actions/workflows/ci.yml)
[![Packages](https://github.com/Okkama-lang/okkama/actions/workflows/packages.yml/badge.svg?branch=develop)](https://github.com/Okkama-lang/okkama/actions/workflows/packages.yml)
[![Release](https://img.shields.io/github/v/release/Okkama-lang/okkama?include_prereleases&label=release)](https://github.com/Okkama-lang/okkama/releases)
[![Conformance](https://img.shields.io/badge/conformance-1820%2F1820-brightgreen)](conformance/)
[![License](https://img.shields.io/github/license/Okkama-lang/okkama)](LICENSE)

**[▶ Try it in the Playground](https://okkama-lang.github.io/playground/)** ·
**[Get started](#get-started)** ·
**[Website](https://okkama-lang.github.io/)** ·
**[The Book](docs/OkkamaBook.md)** ·
**[The Bible](docs/OkkamaBible/OkkamaBible.pdf)**

</div>

---

Okkama is a general-purpose, statically typed language. It takes the practices and idioms of modern
object-oriented programming and makes them the rules of the language: OOP at its best. That is what makes it
great for backends, where most code is domain code (accounts, orders, payments, documents, and the rules
about how they may change): in Okkama those rules live in the types, and the compiler holds every part of the
program to them.

It rests on one idea: **give every part of a program the narrowest contract that is sufficient for its job**.
A report that needs a balance gets a balance, not the account. An audit that may read gets no way to write.
A change to an object is a new object that says what happened, and an object that could be invalid is never
built at all.

<br>

## What that looks like

```typescript
// What an audit may do with an account: read the balance, and nothing else.
role Audited { balance() is int; }

object Account does Audited {
    has owner is string;
    has cents is int = 0;

    // Valid by construction: an account without an owner never exists.
    Account(:owner) { confirm owner != "" else throw Refused.no_owner; }

    // Successors say what happened to the account. The old value stays as it was.
    deposited(amount is int) is ^Account { ^cents = cents + amount; }
    withdrawn(amount is int) is ^Account {
        confirm amount <= cents else throw Refused.overdrawn(cents, amount);
        ^cents = cents - amount;
    }

    balance() is int { cents; }

    // What a statement may show: a named view, not the account's fields.
    cap Statement { holder is string { owner; } }
}
```

```typescript
let opened = Account(owner: "Ada");
let account = opened.deposited(500).withdrawn(200);   // account: 300, opened: still 0
Audit().passes(account);                              // sees only balance()
account::Statement::holder;                           // "Ada", and nothing else
```

The whole program is [examples/bank/account.ok](examples/bank/account.ok).

<br>

## What the compiler refuses

Each line below is a mistake that type-checks in most languages. Here the program does not compile, and these
are the compiler's own messages:

| You write | The compiler says |
|---|---|
| `opened.deposited(500);` (result dropped) | `Successor action result must be used` |
| `account.withdrawn(1)` inside the audit | `Role "Audited" has no action "withdrawn"` |
| `account::Statement::cents` | `Cap has no computed field "cents"` |
| `Account(owner: "Ada", cents: 1000000)` | `No constructor of "Account" accepts (owner: string, cents: int)` |

A `match` that forgets a case of an enum does not compile either, and absence is a type (`Maybe<T>`) that has
to be opened before use. The compiler checks the structure you declared. Rules that depend on data, like
"no overdraft", you still state with `confirm` and test.

<br>

## The pieces

- **Roles** narrow behaviour: a consumer gets only the actions its job needs.
- **Caps** narrow representation: a consumer sees a named view, never the fields.
- **Successors** are how state changes: immutable objects, and a new value that says what happened.
- **Objects are valid by construction**: their invariants hold from the first moment, checked with `confirm`.
- **Composition, not inheritance.** No null and no free functions; mutable state lives only in an explicit `Cell`.

The design draws on *Elegant Objects*, typestate and algebraic data types. The [tour](docs/tour.md) shows each
piece in a few lines.

<br>

## Batteries included

The standard library covers what a backend needs, in one consistent style:

- **HTTP** server and client, with routing and sessions; **PostgreSQL** and **SQLite**;
- **JSON, XML, CSV, TOML, CBOR**, templates, and email (SMTP, IMAP, POP3);
- **cryptography**, digests, UUIDs, compression and archives;
- **regular expressions** with Unicode properties, text, locales, calendars and time zones;
- **async** tasks, channels and cancellation; files, processes, logging;
- **tests** written next to the code and run with `okkama -t`.

Its reference is at [okkama-lang.github.io/man](https://okkama-lang.github.io/man/) and in the terminal as
`okkama man`.

<br>

## Bring your Rust libraries

When the standard library is not enough, wrap a Rust crate in a small adapter built with the
[extension SDK](docs/extensions.md). Here the Rust `image` crate decodes a PNG off the VM thread:

```rust
#[native(blocking)]
fn decode(bytes: &[u8]) -> Result<Image, Failure> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map(Image).map_err(|error| Failure::new("bad_format", error.to_string()))
}
```

Okkama declares the native once, wraps it in ordinary objects, and awaits it like any other action:

```typescript
native async decode(bytes is @byte) is Image;

let picture = await Png(bytes: File(source).binary().bytes()).picture();
let small = await picture.resized(width: 8, height: 8);
```

The working example is in [examples/extensions](examples/extensions/README.md). The path is always an
adapter crate built with the SDK, through a stable C ABI; there is no inline Rust, and no direct import of an
arbitrary crate.

<br>

## Try it

- **[Playground](https://okkama-lang.github.io/playground/)**: write and run Okkama in the browser, with
  nothing to install.
- **[Dev Stack Builder](https://okkama-lang.github.io/dev-stack/)**: generate a Docker Compose file and a
  Dev Container configuration for local development.
- **[okkama-lang.github.io](https://okkama-lang.github.io/)**: the website, with the tutorial and articles.

## Get started

Download a package for macOS (12+, Apple Silicon and Intel) or Linux x86_64 from
[Releases](https://github.com/Okkama-lang/okkama/releases). The [install guide](docs/install.md) covers every
platform, building from source, and editor support. Then:

```sh
blade new hello && cd hello
okkama src/main.ok
```

```typescript
module hello v1.0.0;

import "io/stdout" take Stdout;

main() is int {
    Stdout().writeln("Hello, Okkama!");
    0;
}
```

## Learn more

- **[A tour of Okkama](docs/tour.md)**: the main constructs and the typestate pattern, in short examples.
- **[The Okkama Book](docs/OkkamaBook.md)** ([на русском](docs/OkkamaBook-RU.md)): the textbook, every
  construct from first principles.
- **[The Okkama Bible](docs/OkkamaBible/OkkamaBible.pdf)** ([на русском](docs/OkkamaBible/OkkamaBible-RU.pdf)):
  every rule with its reason and its cost.
- **[Standard library reference](https://okkama-lang.github.io/man/)**, also as `okkama man`.
- **[Native extensions](docs/extensions.md)**: the C ABI, the Rust SDK, and Blade packaging.

## Using Okkama with AI agents

Okkama is new, so an agent cannot know it from its training. The toolchain teaches it: `okkama help` points to
`okkama agents`, which prints an entry page, the language reference with a checked example per rule
(`okkama agents language`), the style guide (`okkama agents style`), the workflow and the std map. In a project,
`okkama agents init` writes an AGENTS.md (and `--claude` a CLAUDE.md) that sends any agent there first.

## Status

Okkama is **early-stage**: the language and standard library still change, so check the
[release notes](CHANGELOG.md) before upgrading. The implementation runs the whole language and standard
library, and the [conformance suite](conformance/README.md) passes all 1820 cases on both engines, the JIT
and the interpreter. Try it on a small program first.

[Contributing](CONTRIBUTING.md) · [Trust model](docs/security-model.md) ·
[Guide for LLM agents](docs/LLM-GUIDE.md) · [The Sparrow Book](docs/SparrowBook/SparrowBook.md)

## License

[GPL-3.0](LICENSE) © Alexander Ponomarev. The Rust extension SDK crates (`okkama-ext`, `okkama-ext-macros`,
`okkama-ext-abi`) are MIT OR Apache-2.0; see [docs/extensions.md](docs/extensions.md#rust-sdk).
