# Typed blog templates

With the current `blade`, `okkama` and standard library on the toolchain path:

```sh
blade run
```

Blade generates `views/**/*.ok` from the `.tok` sources before checking and
building `main.ok`. The checked-in generated modules also allow
`okkama run examples/blog-template2/main.ok` and `examples/check.py` to run the
example directly. `main.expected` is the expected page, including whitespace.

`Post::Card` exposes the domain's title and URL. `PostsPage` uses `Main` as a
layout, `Panel` as a wrapper and `Card` as a partial. Strings are escaped;
complete URL attributes are checked before their contents are written.

`okkama run examples/blog-template2/benchmark.ok` measures 1000 complete
renders to `Html` after one warmup, excluding compilation and startup.
