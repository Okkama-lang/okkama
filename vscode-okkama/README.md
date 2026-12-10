# Okkama for Visual Studio Code

Syntax highlighting and language tooling for Okkama (`.ok` files).

## Getting started

Install [Okkama](https://okkama-lang.github.io/) and open an `.ok` file. Highlighting
works out of the box. For diagnostics, completion, navigation, and formatting,
the extension starts the language server included in the Okkama CLI
(`okkama lsp`). The legacy Perl launcher does not provide this command.

If VS Code cannot find Okkama, set `okkama.serverPath` to the executable's
absolute path in the environment where the extension runs. In a Dev Container,
use a path inside the container. Run **Okkama: Restart Language Server** from the
Command Palette after changing these settings or replacing the executable.

## Editor features

- Diagnostics and lint warnings as you edit. A file of a module split over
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

## Settings

| Setting | What it controls |
| --- | --- |
| `okkama.serverPath` | Okkama executable. When unset, the extension checks for a workspace build, then common installation paths and `PATH`. |
| `okkama.stdlibPath` | Standard library directory. When unset, the extension uses a workspace `std/` if found, otherwise leaves discovery to the server. |
| `okkama.importDirs` | Additional directories to search for imports. |

## Building from source

From the [Okkama repository](https://github.com/Okkama-lang/okkama) root, run
`make vscode` to build and install the local extension. If you already use the
Marketplace extension, avoid enabling both copies in the same VS Code
environment. After an update, run **Developer: Reload Window** if needed.

To test the grammar from the extension directory:

```sh
npm test
npm run test:tokens
```

The first command runs Perl grammar checks. The second exercises real TextMate
tokenization and requires `vscode-textmate` and `vscode-oniguruma` to be
available to Node.js, for example through `NODE_PATH`. These two libraries are
needed for the tests, not by the installed extension.
