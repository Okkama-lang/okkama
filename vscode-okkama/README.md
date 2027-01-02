# Okkama for Visual Studio Code

Syntax highlighting, a debugger and language tooling for Okkama (`.ok` files) and typed HTML templates (`.tok` files).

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

## Debugging

Set a breakpoint beside a line of an `.ok` file and press **F5**. Without a `launch.json` the file in the editor decides what
runs: its `main()`, its tests when it has no `main()`, or the Blade project of a file that has neither. The arrow menu at the top right of
the editor runs the file, debugs it, or debugs its tests; **Run and Debug** lists the programs of a Blade project.

While the program is stopped, the editor shows the stack and the variables of each action, and steps over, into and out of actions.
What the program prints appears in the Debug Console. The program's own code runs on the interpreter without optimizations: its
loops and calls are 20 to 190 times slower than with `okkama run`. Most of the standard library is as fast as there, except with
**Every Error** on. **Run Without Debugging** runs at full speed.

For arguments, variables or an input file, add a configuration to `.vscode/launch.json`:

```json
{
  "type": "okkama",
  "request": "launch",
  "name": "Import orders",
  "program": "${workspaceFolder}/src/import.ok",
  "args": ["--dry-run"],
  "env": { "LOG_LEVEL": "debug" },
  "input": "${workspaceFolder}/orders.csv"
}
```

| Attribute | What it says |
| --- | --- |
| `program` | The file to run, or a list: the files of one module. |
| `project` | The directory of a Blade project. Its generated modules, packages and native libraries are made ready. Found from `program` when unset; without `program` the project's own entry runs, with its `args` and `env`. |
| `app` | Which app of the project, when it has several. |
| `args`, `env`, `cwd` | The program's arguments, more variables for its environment (`null` removes one), and its directory. |
| `input` | A file to read standard input from. Without it the input is empty; the Debug Console takes no input. |
| `tests`, `filter` | `true` runs the tests of `program`; `filter` keeps those whose names contain one of its texts. |
| `stopOnEntry` | `true` stops before the first statement. |
| `history` | How many of the last statements are kept to look back at, 10000 when unset; `0` keeps none. |

To debug a program that runs in a terminal of its own, or serves already, start it with `okkama debug --listen FILE` and attach to it:

```json
{
  "type": "okkama",
  "request": "attach",
  "name": "Attach to Okkama Program"
}
```

The editor offers the programs that wait for a debugger when there are several; `process` names one by its number, and `"stopOnAttach": true`
stops it at once. Its input and output stay in its terminal. **Disconnect** leaves the program, which goes on without breakpoints, and another
debugger may come; **Stop** ends it. `okkama debug --listen --wait FILE` starts the program when the debugger has come. Only programs of your own user on
the same machine can be attached to.

**Edit Breakpoint** gives a breakpoint a condition (`n > 3`), a hit count (`5`, `>= 5`, `% 5` for each fifth time) or a log message:
`n is {n}` is written to the Debug Console and the program goes on. **Add Function Breakpoint** takes an action by the name the stack
gives it: `main`, `Order.total`, `Order.new` for the constructors. **Watch**, hovers and the Debug Console work out names, constants,
fields, items, literals, operators, `size()`, `length()` and number conversions, and call no action of the program.

**Step Back** goes to the line before, **Reverse** to the breakpoint before, or to the earliest statement that is kept. The program does not run
backwards: the editor shows the stack and the variables as they were, nothing is undone, and what was printed stays. Steps and **Continue** go
forward again through what is kept, then the program runs on from where it stands. On the way a breakpoint stops each time, whatever its hit
count, and one with a log message does not write it again. After an uncaught error a step back shows the variables. Keeping the statements
about doubles the time of short loops: `"history": 0` turns it off.

The debugger is part of the Okkama CLI (`okkama debug`) and uses the same executable, standard library and import directories as the
language server. Over Remote SSH and in a Dev Container it runs beside the program. **Breakpoints** has two filters for errors.
Uncaught Errors, on at first, stops when the program or a test ends with one: the stack is the way the error took, and the variables are
gone. Every Error stops where an error arises, with the variables, also when it is caught later. The condition of
a filter is the types of errors it is for: `Missing, NativeFailure`, or `!Missing` for all others. Each task of the
program is a thread of **Call Stack**, `main` or `task 2: Shop.total`, with the actions that wait for each other. All of them stop together,
and a step stays in its task. A program that only waits, for a timer or a request, can be paused too. Actions that run in another
process are not debugged, and a debugged web server serves from one process (`Prefork` with more is refused).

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
npm run test:debug
```

The first test command runs Perl grammar checks. The second exercises real
TextMate tokenization with `vscode-textmate` and `vscode-oniguruma`, which
`npm ci` installs as development dependencies; the installed extension does
not need them.

## License

GPL-3.0-only, as Okkama (see `LICENSE`). The bundled language-client libraries
keep their own licences, included with them.
