# Okkama for Visual Studio Code

Syntax highlighting and language tooling for Okkama (`.ok` files) and typed HTML templates (`.tok` files).

## Getting started

Install [Okkama](https://okkama-lang.github.io/) and open an `.ok` or `.tok` file. Highlighting
works out of the box. For diagnostics, completion, navigation, and formatting,
the extension starts the language server included in the Okkama CLI
(`okkama lsp`). The extension does not include Okkama itself, and the Okkama
installers (`.pkg`, `.deb`, `.rpm`, `.tar.gz`) do not install the extension or
change VS Code settings. The legacy Perl launcher does not provide `okkama lsp`.

If VS Code cannot find Okkama, set `okkama.serverPath` to the executable's
absolute path in the environment where the extension runs. In a Dev Container,
use a path inside the container. Run **Okkama: Restart Language Server** from the
Command Palette after changing these settings or replacing the executable.

## Installing

Install **Okkama** (`Okkama-lang.okkama-vscode`) from the
[Visual Studio Marketplace](https://marketplace.visualstudio.com/items?itemName=Okkama-lang.okkama-vscode),
or run:

```sh
code --install-extension Okkama-lang.okkama-vscode
```

VS Code then keeps it up to date.

Where the Marketplace is not available, use a release: each Okkama release on
GitHub carries `okkama-vscode-<Okkama version>.vsix` and its `.sha256`. In VS
Code, run **Extensions: Install from VSIX…** and pick the
file, or run:

```sh
code --install-extension okkama-vscode-<Okkama version>.vsix --force
```

The same command updates an earlier copy; your settings stay. Run
**Developer: Reload Window** afterwards. The extension has its own version,
independent of Okkama's; the release notes say which Okkama version the VSIX was
tested with.

## Which Okkama runs the server

When `okkama.serverPath` is unset, the extension uses the first Okkama CLI it
finds: a workspace build (`okkama-rs/target/release/okkama`), then
`~/.local/bin/okkama`, `/usr/local/bin/okkama`, `/opt/homebrew/bin/okkama`, and
`okkama` on `PATH`. To use an installed release while a local build comes
first, set `okkama.serverPath` to that release's executable, for example
`/usr/local/bin/okkama` after the macOS `.pkg` or `/usr/bin/okkama` after the
`.deb` or `.rpm`.

## Editor features

- Quick fixes: where an error shows what to write instead, the editor writes it.
- Diagnostics as you edit: analysis errors and warnings, and the lint rules of
  `okkama lint` (`unused-import`, `unused-let`, `unused-hidden`,
  `unreachable`, `snake-case`, `hidden-error`, `non-exhaustive-match`,
  `doc-note`, `unresolved-doc-link`, and the note `accessor`). The
  `missing-docs` warning for an undocumented public declaration is left out
  while editing; `okkama lint` still reports it. A file of a module split over
  several files is checked together with the module's other files: in a blade
  project with the files listed in `[build] entry`, outside a project with the
  files of the same directory and `module` that it needs; open files are read
  from their unsaved text.
- Completion and signature help, including members after `.` and names in
  `take` clauses.
- Hover with types, signatures, and documentation from source comments.
- Go to Definition, Find References, local and parameter renaming, and Outline.
- **Format Document** via the language server. To format on save, add
  `"[okkama]": { "editor.formatOnSave": true }` to VS Code settings.

## Typed HTML templates

`.tok` files combine HTML highlighting with Okkama in `%` lines, `<% … %>`
and `<%= … %>`. Template comments, headers, layouts and wrapper keywords are
highlighted too. With a CLI that supports template editor services (#1624),
the server checks the generated module and maps diagnostics, hover, completion,
signature help and definitions back to the template; Outline lists the template
and its parameters. Generation uses the unsaved buffer and does not overwrite
the generated `.ok` beside the template.

## Settings

| Setting | What it controls |
| --- | --- |
| `okkama.serverPath` | Okkama executable. When unset, the extension checks for a workspace build, then common installation paths and `PATH`. |
| `okkama.stdlibPath` | Standard library directory. When unset, the extension uses a workspace `std/` if found, otherwise leaves discovery to the server. |
| `okkama.importDirs` | Additional directories to search for imports. |

## Building from source

From the [Okkama repository](https://github.com/Okkama-lang/okkama) root, run
`make vscode` to build and install the local extension (Node.js 22.12 or later
and npm; the packages come from the lockfiles). It replaces an installed
Marketplace copy, and removes `local.okkama-vscode`, the name of release and
source copies up to 0.13.0. After an update, run **Developer: Reload Window** if needed.

To test the grammar from the extension directory:

```sh
npm ci
npm test
npm run test:tokens
```

The first test command runs Perl grammar checks. The second exercises real
TextMate tokenization with `vscode-textmate` and `vscode-oniguruma`, which
`npm ci` installs as development dependencies; the installed extension does
not need them.

## License

GPL-3.0-only, as Okkama (see `LICENSE`). The bundled language-client libraries
keep their own licences, included with them.
