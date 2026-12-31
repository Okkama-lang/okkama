<div align="center">

# 🧿 Okkama

**Build backends that know the rules.**

[![CI](https://github.com/Okkama-lang/okkama/actions/workflows/ci.yml/badge.svg?branch=develop)](https://github.com/Okkama-lang/okkama/actions/workflows/ci.yml)
[![Packages](https://github.com/Okkama-lang/okkama/actions/workflows/packages.yml/badge.svg?branch=develop)](https://github.com/Okkama-lang/okkama/actions/workflows/packages.yml)
[![Release](https://img.shields.io/github/v/release/Okkama-lang/okkama?include_prereleases&label=release)](https://github.com/Okkama-lang/okkama/releases)
[![Conformance](https://img.shields.io/badge/conformance-2119%2F2119-brightgreen)](conformance/)
[![License](https://img.shields.io/github/license/Okkama-lang/okkama)](LICENSE)

**[▶ Try it in the Playground](https://okkama-lang.github.io/playground/)** ·
**[Get started](#get-started)** ·
**[Website](https://okkama-lang.github.io/)** ·
**[The Book](docs/OkkamaBook.md)** ·
**[The Bible](docs/OkkamaBible/OkkamaBible.pdf)**

</div>

---

Okkama is a general-purpose, statically typed programming language built for backend systems.
A queued job can start. Only a running job can finish. In Okkama, you can put that rule in the types, so
skipping a step won't compile.

## Try finishing a job that hasn't started

```typescript
role Queued {
    status() is string;
    start() is ^Running;
}

role Running {
    status() is string;
    complete() is ^Completed;
}
```

```typescript
let queued = Jobs().enqueue();
let running = queued.start();
let completed = running.complete();
```

`running.complete()` compiles. `queued.complete()` doesn't: that action isn't available on a queued job, and
the compiler says so:

```
semantic error: Role "Queued" has no action "complete"
```

The rule is in the model, not in a comment you have to remember. The whole program is
[examples/jobs/lifecycle.ok](examples/jobs/lifecycle.ok). The model checks the order of calls; a real queue
still needs to handle retries and concurrent workers.

## Objects that own their rules

- **Put the next step in the type.** Each state gives callers only the actions that make sense at that point.
- **Keep the object, change what callers see.** A role gives a caller the actions it needs; an object shows a
  named view of its data. Neither exposes the object's private fields.
- **Leave fewer cases to guesswork.** "Not found" and "couldn't look it up" are different outcomes. Name them
  separately, and the compiler checks that a `match` handles every case.

The standard library covers HTTP, PostgreSQL and SQLite, JSON, XML, CSV and TOML, cryptography, regular
expressions, async tasks and tests written next to the code. Its reference is
[on the website](https://okkama-lang.github.io/man/) and in the terminal as `okkama man`.

## Say it the short way

Strict types don't have to mean long code. Here is part of a small access-log reader:

```typescript
route() is string {
    match path {
        case [] if method in qw/GET HEAD/: "home";
        case ["users", id] if id =~ m/^\d+$/: "user " + id;
        case ["assets", file...]: "asset " + file.join("/");
        else { "unknown"; }
    };
}

family() is string {
    match status {
        case 200..300: "ok";
        case 400..500: "client error";
        else { "server error"; }
    };
}
```

```typescript
let requests = lines.filter($ =~ m/^[A-Z]+ /).map(Request($));
for requests -> request if !request.sent(qw/OPTIONS HEAD/) {
    out.writeln(request.summary());
}
let times = requests.map($.millis());
let total = [+] times else 0;
let count = times.size();
out.writeln(Totals(:total, :count).text());
out.writeln("first and last: ", times[0, #].map($.string()).join(" and "));
```

- **Match the shape of the data:** `case ["assets", file...]` takes an array apart, `case 200..300` is a range of
  numbers, and a guard such as `if id =~ m/^\d+$/` tests a regex; a regex can also be a case of its own, with its
  named groups as variables.
- **Ask a collection directly:** `method in qw/GET HEAD/` checks membership, `[+] times` adds up the elements,
  `times[0, #]` picks the first and the last, and `$` stands for the current element.
- **Filter where you loop:** `for requests -> request if …` runs the body only for the elements that pass.
- **Pass a variable by its name:** `Totals(:total, :count)` means `Totals(total: total, count: count)`, for
  constructors and actions alike.

Regular expressions are part of the language, so the compiler checks a pattern before the program runs and gives
the types of its groups. A missing case in a `match` is a compile error. The whole program is
[examples/syntax/requests.ok](examples/syntax/requests.ok).

## Bring the Rust code you already trust

Keep your domain logic in Okkama. Wrap the Rust functions you need with the
[`okkama-ext`](https://crates.io/crates/okkama-ext) SDK, and Blade can package the adapter alongside your app.
See [docs/extensions.md](docs/extensions.md) and [examples/extensions](examples/extensions/README.md).

## Try it

- **[Playground](https://okkama-lang.github.io/playground/)**: write and run Okkama in the browser.
- **[Dev Stack](https://okkama-lang.github.io/dev-stack/)**: a local stack with Docker Compose and a Dev
  Container.

## Get started

Download a package for macOS or Linux (x86_64 and arm64) from [Releases](https://github.com/Okkama-lang/okkama/releases);
the [install guide](docs/install.md) covers every platform and building from source. Then:

```sh
blade new hello && cd hello
okkama src/main.ok
```

Pairing with a coding agent? Run `okkama agents` for a language guide from your installed toolchain.

## Learn more

- [A tour of Okkama](docs/tour.md): the main constructs in short examples.
- [The Okkama Book](docs/OkkamaBook.md) ([на русском](docs/OkkamaBook-RU.md)): the language from first
  principles.
- [The Okkama Bible](docs/OkkamaBible/OkkamaBible.pdf) ([на русском](docs/OkkamaBible/OkkamaBible-RU.pdf)):
  every rule with its reason and its cost.
- [Standard library reference](https://okkama-lang.github.io/man/), also as `okkama man`.
- [The website](https://okkama-lang.github.io/), with the tutorial.

## Status

Okkama 0.12 is the current stable line. See the [release notes](CHANGELOG.md) before upgrading. The
[conformance suite](conformance/README.md) runs on both engines, the JIT and the interpreter.

[Contributing](CONTRIBUTING.md) · [Trust model](docs/security-model.md) ·
[Guide for LLM agents](docs/LLM-GUIDE.md) · [The Sparrow Book](docs/SparrowBook/SparrowBook.md)

## License

[GPL-3.0](LICENSE) © Alexander Ponomarev. The Rust extension SDK crates (`okkama-ext`, `okkama-ext-macros`,
`okkama-ext-abi`) are MIT OR Apache-2.0; see [docs/extensions.md](docs/extensions.md#rust-sdk).
