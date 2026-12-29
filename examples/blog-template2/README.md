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
layout, `panel` as a wrapper and `card` as a partial. Strings are HTML-escaped,
including both quotes, in every context. URLs are written as supplied: this example builds them in application code. For a complete
URL supplied by a user, write `href="<%= link | safe_url %>"` to replace unsafe
schemes with `about:invalid#unsafe` explicitly.

Filters run left to right, then `<%= %>` escapes HTML; `<%== %>` writes the result
raw. The built-ins `html`, `url`, `json`, `js` and `safe_url` come from
`template/filter`. Parenthesize bitwise OR: `<%= (flags | mask) %>`.

Custom filters are explicit: `% import "app/filters" as filters;` followed by
`% filter slug = filters.Slug();` before the body. The factory must implement
`TemplateFilter`. Built-in arguments are validated during generation; custom
arguments are validated on the first rendering, before the body (including calls
in branches that are not selected). Validation is cached for subsequent renders
of the same page. Only
strings and scalars (`int`, `float`, `rat`, `bool`, `char`) can enter a filter;
`Html` and `HtmlRendering` produce a compile error.

After `blade generate`, `okkama run examples/blog-template2/benchmark.ok` measures 1000 complete
renders to `Html` after one warmup, excluding compilation and startup.
