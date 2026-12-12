<div align="center">

# 🧿 Okkama

**A statically typed, general-purpose language for backend software and long-lived business logic.**

**[▶ Try it in the Playground](https://okkama-lang.github.io/playground/)** ·
**[Get started](#get-started)** ·
**[Website](https://okkama-lang.github.io/)**

</div>

---

Okkama lets you write business rules as code the compiler checks. A job that is still queued
cannot be completed, a `match` that forgets a case does not compile, and missing data is a type you
have to open. When you need a library from the Rust ecosystem, you wrap it in a small adapter and
call it from Okkama like any other code.

<br>

## Business rules up front

Each stage of a job is a role that has only the actions that make sense in that stage. You can read
the business transition before learning any of the language's names for it.

```mermaid
stateDiagram-v2
    direction LR
    Queued --> Running: start()
    Running --> Completed: complete()
```

```okkama
role Queued    { status() is string; start() is ^Running; }
role Running   { status() is string; complete() is ^Completed; }
role Completed { status() is string; }

main() is int {
    let queued = Jobs().enqueue();
    let running = queued.start();
    let completed = running.complete();
    Stdout().writeln(completed.status());   // completed
    0;
}
```

This is abridged. The full program, with the object behind the roles, is
[job-lifecycle.ok](https://okkama-lang.github.io/examples/job-lifecycle.ok); run it with
`okkama job-lifecycle.ok`.

<br>

## Mistakes caught before the program runs

Ask a queued job to complete, and the program does not compile:

```okkama
let completed = queued.complete();
```

```text
job.ok:53:28: semantic error: Role "Queued" has no action "complete"
```

Forget a case, and the compiler names it:

```text
job.ok:27:9: semantic error: match over enum `Stage` does not cover completed, so it has no value
here; add the cases or an `else` branch
```

Both messages are the compiler's own, from the full example. The compiler checks the structure you
wrote: which actions each stage has, and which cases a `match` covers. It does not prove arbitrary
business invariants; those you still state with checks such as `confirm`, and test.

<br>

## Bring your Rust libraries

A native extension is an ordinary Rust crate built with the
[extension SDK](docs/extensions.md). Here the Rust `image` crate decodes a PNG off the VM thread:

```rust
#[native(blocking)]
fn decode(bytes: &[u8]) -> Result<Image, Failure> {
    image::load_from_memory_with_format(bytes, ImageFormat::Png)
        .map(Image).map_err(|error| Failure::new("bad_format", error.to_string()))
}
```

Okkama declares the native once, wraps it in ordinary objects, and awaits it like any other action:

```okkama
native async decode(bytes is @byte) is Image;

let picture = await Png(bytes: File(source).binary().bytes()).picture();
let small = await picture.resized(width: 8, height: 8);
```

The working example is in [examples/extensions](examples/extensions/README.md): a Blade package with its
Rust adapter. The path is always an adapter crate built with the SDK, through a stable C ABI; there is
no inline Rust, and no direct import of an arbitrary crate.

<br>

## Try it in the browser or start a local project

- **[Playground](https://okkama-lang.github.io/playground/)**: write and run Okkama in the browser, with
  nothing to install.
- **[Dev Stack Builder](https://okkama-lang.github.io/dev-stack/)**: generate a Docker Compose file and a
  Dev Container configuration for local development.
- **[okkama-lang.github.io](https://okkama-lang.github.io/)**: the website, with the tutorial and articles.

<br>

## Get started

Download a package for macOS (12+, Apple Silicon and Intel) or Linux x86_64 from
[Releases](https://github.com/Okkama-lang/okkama/releases). The [install guide](docs/install.md) covers every
platform, building from source, and editor support. Then:

```sh
blade new hello && cd hello
okkama src/main.ok
```

```okkama
module hello v1.0.0;

import "io/stdout" take Stdout;

main() is int {
    Stdout().writeln("Hello, Okkama!");
    0;
}
```

<br>

## Learn more

- **[A tour of Okkama](docs/tour.md)**: enums, `match`, `Maybe`, errors, successors, the typestate pattern,
  and the runtime.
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
