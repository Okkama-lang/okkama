# Changelog

## 0.16.0

- Debug Okkama programs (#1871): breakpoints, steps, the stack and the variables. F5 runs the file in the editor, its tests, or the
  Blade project it belongs to; **Run and Debug** lists the apps of a project. Needs an Okkama with `okkama debug`.
- Breakpoints take conditions, hit counts, log messages and names of actions; Watch, hovers and the Debug Console work out expressions
  without running the program (#1873, #1874).
- Call Stack shows each async task with the actions that wait for each other (#1876).
- Attach to a program that runs: start it with `okkama debug --listen`, and use an `attach` configuration (#1877).
- **Step Back** and **Reverse** look at what the program has passed, with the variables it had (#1879). `history` says how many statements are kept.

## 0.15.6

- Highlight backtick strings, nested expressions and format specifications (#1811).

## 0.15.5

- Highlight contextual `shows` and offer object and module capability snippets (#1807).

## 0.15.4

- Highlight contextual `by` for individual and grouped action delegation (#1794, #1800).

## 0.15.3

- Highlight collection metaoperators in brackets (`[+] xs`, `[<=] xs`), which replace `@+ xs` (#1661).

## 0.15.2

- Highlight `% filter name = …` declarations in `.tok` templates (#1647).

## 0.15.1

- Highlight all Mojo::Template forms in `.tok`: raw and line expressions, escaped percent lines, whitespace trimming and backslash continuation (#1626).

## 0.15.0

- Highlight `.tok` templates with HTML and embedded Okkama, template headers, wrappers and comments (#1624).
- Start the language server for `.tok` files, with diagnostics, hover, completion, signature help, definitions and symbols through the generated module.

## 0.14.1

- Highlight collection metaoperators in prefix form (`@+ xs`, `@<= xs`).

## 0.14.0

- Highlighted regexes (#1546): `=~` and `!~`, `m/…/`, `s/…/…/` and `qr/…/`,
  also in braces and over several lines with the flag `x`, with their groups,
  classes, quantifiers, flags and the `$1` and `${name}` of a replacement.
- An error that shows a replacement offers it as a quick fix, with
  Okkama 0.12 or a nightly of 0.11 (#1546).
- An action called `is`, as in `t.is(a, b)`, no longer takes the colours of a
  type annotation (#1562).
- Highlighted word lists (#1566): `qw/GET POST/` and `qw{…}`, over several
  lines too, with their escapes.
- A regex case, `case m/^#/` or `case m{^/users/(?<id>\d+)$}`, is highlighted
  as a regex with its groups (#1580).
- A case written by its match subject, `case .north` or
  `.received(.cash(amount))`, has the colour of an enum case (#1607); with
  Okkama 0.12 the language server completes the cases after `case .`, and
  hover and go-to-definition work on both spellings.

## 0.13.1

- The extension is `Okkama-lang.okkama-vscode` wherever it comes from: the
  Marketplace, an Okkama release, or a source install. Copies from a release or
  from source were `local.okkama-vscode` before, which VS Code treats as another
  extension and does not update from the Marketplace (#1540).
- If that older copy is still installed, it keeps running, and this one offers
  to uninstall it.

## 0.13.0

- Highlighted the `...` statement stub (#1402) as a keyword-like statement,
  distinct from the `..` and `..=` range operators and from variadic `...T`.

## 0.12.0

- Highlighted `test.case(name) { … }`, a named sub-case of a test, as a test
  action instead of a `match` case (#809, #1398).
- Released as an installable VSIX with each Okkama release; the extension keeps
  its own version (#1398).
- The package states its licence (GPL-3.0-only) and carries the licence texts
  of the bundled language-client libraries.
- The README lists which diagnostics the editor shows; the `missing-docs`
  warning is left to `okkama lint` (#1382).

## 0.11.1

- Show the Okkama logo in the extension listing.
- Use English for extension settings, startup errors, and bundled documentation.
- No changes to highlighting, diagnostics, or language-server behavior.

## 0.11.0

- Added tokenization tests for compact conditionals (`if c: a else: b`),
  distinguishing the branch separator from the fallback in `value else other` (#921).

## 0.10.0

- Marked the removed `?? … !!` operator as obsolete and removed the former
  leading-dot branch rule. Compact `match` branches use the regular rules (#893).

## 0.9.0

- Highlighted `test.close`, `test.text`, `test.bytes`, and `test.throws` as assertions (#187).

## 0.8.0

- Highlighted float literals with exponents (#57), contextual `hidden` modifiers
  before constants and actions (#153, #365), and `once let` (#491).
- Removed `private` from keyword highlighting; completion suggests `hidden`.
- Added local extension updates to the source install workflows when VS Code and
  npm are present. Grammar tests now check standard library modules.

## 0.7.0

- Highlighted enum variants, built-in `Maybe`, `Presence`, and `Error`, and the
  `try?` / `try!` forms.
- Highlighted contextual `hidden` before objects, roles, and enums.
- Added the `non-exhaustive-match` and `hidden-error` lint rules to editor diagnostics.

## 0.6.0

- Added completion, signature help, reference search, occurrence highlighting,
  and renaming for locals and parameters.
- Included lint warnings in editor diagnostics.

## 0.5.0

- Added formatting through the language server. It changes whitespace only
  and leaves files with syntax errors unchanged.

## 0.4.0

- Added the language server client, with diagnostics, hover, definition
  navigation, Outline, and the server-restart command.

## 0.3.0

- Extended highlighting for caps, async syntax, numeric literals, and successors.
- Added tests using the TextMate tokenizer.
