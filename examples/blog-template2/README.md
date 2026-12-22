# Typed blog templates

With the current `blade`, `okkama` and standard library on the toolchain path:

```sh
blade run
```

Blade generates `target/generated/views/**/*.ok` from the `.tok` sources before
checking and building `main.ok`. Generated modules are build artifacts ignored
by `target/`; imports keep their source-relative names, such as `views/card`.
Use `blade check` to check the example. `main.expected` is the expected page,
including whitespace.

`Template2().render(=> "posts", :posts)` selects the generated keyed action at
compile time. Unknown keys and invalid arguments are compiler errors. Each `.tok`
has its own signature, including defaults; edit templates, never generated files.

`Post::Card` exposes the domain's title and URL. `posts` uses `layouts/main` as a
layout, `panel` as a wrapper and `card` as a partial. Strings are escaped;
complete URL attributes are checked before their contents are written.

After `blade generate`, `okkama run examples/blog-template2/benchmark.ok` measures 1000 complete
renders to `Html` after one warmup, excluding compilation and startup.
