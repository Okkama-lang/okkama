# Chapter 19. Modules, imports, packages and blade

A program of any size is several files, and every language has to answer the
same questions about them. What is the unit? How does one unit name another?
What crosses the boundary between them, and what stays inside? Where is an
imported file found, and how is a library from somebody else put next to the
program? Okkama's answers are short. A file is a module. An import names
another file by its path and lists what it takes. Only what a module declares
itself crosses its boundary, and only if it is not `hidden`. Nothing runs
because something was imported.

Here is a program made of three files. The first is a module that keeps an
amount of money in cents:

{{example:shop/money}}

The second keeps a basket of prices. It sits in the same directory and
imports the first by its file name:

{{example:shop/basket}}

The program imports both:

{{example:19-shop}}

- `import "shop/money" take Money, CURRENCY;` brings two names into the
  file as they are: `Money(cents: 1250)` and `CURRENCY`.
- `import "shop/basket";` brings no bare name. It makes a namespace named
  after the last component of the path, and `basket.Basket(…)` reaches the
  declaration through it.
- `import "shop/money" as cash;` makes a namespace under a chosen name, and
  `cash.Money` and `cash.CENTS` are reached through it. The module was
  already imported by the first line; importing it again costs nothing and
  creates nothing twice.
- The basket's `Money` and the program's `Money` are one type. `basket.ok`
  imports `"money"`, which is found beside it, and that is the same file as
  the program's `"shop/money"`. One file is one module however its path is
  spelled.
- `money.ok` has a `main()` that prints `money: main`. The output does not
  contain it: an imported module's `main()` never runs.
- `Rounding` is `hidden`. `Money` uses it, and nothing outside `money.ok` can
  name it.

This chapter covers what a module is, the three forms of import, where an
import is found, what crosses a module's boundary and what does not, hidden
declarations, module constants, packages and the `blade` tool, where these
ideas came from, how they compare with other languages, and what the design
costs.

## 19.1 A module is a file

Every Okkama source file begins with a module declaration:

```typescript okkama
module app v1.0.0;
module money/cash v1.0.0;
module money/cash;
```

The name is one or more lower-case identifiers separated by `/`. The version
is optional; when present it is `vMAJOR.MINOR.PATCH`, and a module without
one has major version 0. The declaration must be the first thing in the file,
before the imports, and the imports must come before every other
declaration. That order is fixed so that a reader learns what a file is and
what it depends on from its first lines.

An import names a file, such as `shop/money.ok`; its declaration names the module and major version. These usually agree but need not. Type identity follows the declared module, major version and type name (19.4), not the path used to find the file.

### What a version means

Only the major part of a version reaches the language. `v1.4.2` and `v1.5.0`
of `shop/money` declare the same types: a program built against one can be
rebuilt against the other, and every `Money` stays a `Money`. `v2.0.0`
declares new ones. `shop/money#2::Money` is not `shop/money#1::Money`, so
code that passes a value of the old major where the new one is expected
fails to compile, at the exact place where the two meet. That is the
compiler's reading of Semantic Versioning [@semver]: a major version is a
promise broken on purpose, and the type system makes the breakage visible
instead of letting it surface as a missing method at run time. The minor and
patch parts are for people and for `blade` (19.7), which uses them to choose
among releases.

A module's `main()` is the program's entry point when the module is the one
being run, and it is nothing at all when the module is imported. A module
without `main()` is one that is only imported: `okkama check` accepts it, and
`okkama run` refuses it before anything runs, with the semantic error
"Program requires main() declaration". There is no
`if __name__ == "__main__"` test to write, because importing never runs
anything: not `main()`, not a static initializer, not the top level of a
file, because a file has no executable top level. The only things a module
contains are declarations. That is the first and most important difference
from scripting languages, where importing a module runs its code: an import
in Okkama is a fact about names, and adding one cannot change what a program
does.

### Multi-file modules

A module can span several files. `okkama run main.ok part.ok` (or `okkama
build` with several files) combines them into one declaration space, under
three rules.
- **One name, one version.** Every file declares the same module name and the
  same version, or every file no version; a mismatch is an error.
- **Imports stay with their file.** Each file keeps its own imports: a name
  that `part.ok` takes is not visible in `main.ok`, even though their
  declarations are visible to each other. A file states its own dependencies
  and reads correctly on its own.
- **No order.** The files are taken in name order, so the order they are given
  in changes nothing. A name declared in two of them is an error reported in
  both, and the combined module has at most one `main()`.

There is no directory-as-module rule, as in Go: the files of a module are the
files the command names, or the files `blade.toml` lists (19.7).

## 19.2 Three forms of import

An import line has one of three forms, or the last two combined.

| Form | What it brings into the file |
|---|---|
| `import "shop/basket";` | a namespace `basket`: `basket.Basket(…)`, `basket.Basket` as a type |
| `import "shop/money" as cash;` | a namespace `cash` instead of `money` |
| `import "shop/money" take Money, CURRENCY;` | the bare names `Money` and `CURRENCY`, and no namespace |
| `import "io/stdout" as out take Stdout;` | a namespace `out` that contains only `Stdout` |

A namespace works in expressions and in types alike: `basket.Basket(prices:
…)` constructs, and `amount is shop.Money` declares a parameter. Generic
types are applied through it too: `boxes.Box<int>`.

There is no form that brings bare names without listing them: no `import
"shop/money" take *`, no Python `from money import *`, no Haskell or OCaml
`open`. The reason is the reader. In an Okkama file every bare name is
declared in that file or listed on an import line, so the origin of a name is
always on the same page as its use. An unlisted bare name moves that
knowledge into another file.

The cost of the rule is long `take` lists in files that use many
declarations of one module. The usual answer is the namespace form: one
import line, and `cash.Money` at each use.

### A folder as one module

A path that ends in `/*` imports a folder: the public declarations of all the
`.ok` files directly in it, as if they were one module (since 0.10.0, #1534).

{{example:19-folder}}

All four forms take a folder. `import "io/*";` makes the namespace `io`,
`as` renames it, and `take` lists bare names as ever. One law explains the
rest: **a name of `"DIR/*"` means exactly what it would mean if the one file
that declares it were imported.** Replacing the star by that file's name never
changes a program. Several rules follow.

- **Only the files directly in the folder.** `"db/*"` does not see
  `db/schema/users.ok`; `"db/schema/*"` does. The star is the whole last part
  of the path, after a folder: `"*"`, `"db/p*"` and `"*/pool"` are errors.
- **A folder is looked up everywhere a file is** (19.3), and the files of all
  the places are seen together. A project with a `db/` of its own still finds
  the library's `db` modules through `"db/*"`. When both have a file of one
  name, it is the one an exact import finds: the local one.
- **A name that two files declare is an error where it is used**, and the error
  names both files. Import the one you mean. While nobody uses the name, it
  disturbs nobody.
- **A file that imports its own folder is not part of what it imports.**
- **Only the files whose names are used join the program.** The others do not
  have to compile, and they cannot close a cycle of imports.

The price is paid by the reader and by the future. `shop.Money` says the
folder and not the file; an editor shows it, a printout does not. And a new
file in the folder can declare a name that another file already has, so that a
program which used the name stops compiling. It never silently starts to mean
something else. Where that matters, in a library above all, name the files.

### One name, one source

A bare name is declared once in a file's scope. Taking the same name from two
modules is an error that names both:

```typescript okkama
import "shop/money" take Money;
import "bank/money" take Money;
```

```text
semantic error: Object "Money" is already declared by module "shop/money";
this import takes another from module "bank/money"
```

The same holds for a `take` against a declaration of the file itself, and
for a namespace name bound twice. Namespaces are how two same-named
declarations live in one file: `import "shop/money" as shop;` and `import
"bank/money" as bank;` give `shop.Money` and `bank.Money`.

Importing the same module twice is not a collision. The second import
shares the first one's module: nothing is loaded or registered twice, and a
module reached through two different paths of the import graph, a
*diamond*, is still one module.

### Standard library paths

A declaration of the standard library can also be named in place, without
an import, by a path starting with the reserved word `std`:

{{example:19-std-path}}

The segments up to the first capitalized one are the module path
(`std.io.stdout.Stdout` is `Stdout` from `io/stdout`); a path of lower-case
segments only names a native action and must be called
(`std.runtime.debug.data_dump(order)`). Such a path behaves exactly like a
namespace import of that module made by the same file, and resolves only in
the bundled standard library. It is meant for the one-off use. A file that
writes `std.io.stdout.Stdout()` in five places is better off with an import
line, so its dependencies are listed where a reader looks for them. Because
the word is reserved, `let std = 1;` is an error:

```text
semantic error: "std" is reserved for standard library paths (std.io.stdout.Stdout)
```

### Naming a module

Because a plain import names its namespace after the last component of the
path, a module's file name is read at every use: `stdout.Stdout()`,
`basket.Basket(…)`, `path.Path("/tmp")`. Three conventions follow from that,
and the standard library keeps them.
- **Paths group by area, files name the thing.** `io/stdout`, `fs/path`,
  `fs/watch`, `math/decimal`, `http/client`. The directories say where to look,
  and the file name is the noun a namespace reads as.
- **One noun per module.** A module named after what it holds reads well as a
  namespace (`path.Path`, `json.Json`). A module named `utils` or `helpers`
  reads as nothing, and gathers whatever has no better home.
- **`take` for the main noun, the namespace for the rest.** A file that builds
  paths all day writes `import "fs/path" take Path;` and `Path(…)`. A file that
  touches a module once writes the namespace, or a `std.` path, and leaves its
  bare names to its own declarations.

The doubled names that result (`stdout.Stdout`, `basket.Basket`) are the
price of a namespace derived from the path. `as` shortens them where it
matters: `import "io/stdout" as out;` and `out.Stdout()`.

The module name in the declaration should match the path it is imported by.
Nothing checks it, and a mismatch is legal: the declaration decides the
types' identity, the path decides where the file is found. But a reader who
sees `import "shop/money"` expects `module shop/money`, and a module that
declares another name surprises everyone who greps for it.

## 19.3 Where an import is found

An import path is a source path, not a module name: `"money"` is `money.ok`,
`"foo/bar"` is `foo/bar.ok`, and an explicit `.ok` is accepted as written.
The file is looked up in four places, in order:


1. the directory of the importing file;
2. the root of the importing file's package, the nearest directory above it
   that holds a `blade.toml` (19.7), when there is one;
3. the directories in `OKKAMA_IMPORT_DIRS`;
4. the bundled standard library.

The directory the program is started from plays no part. A module tree
behaves the same wherever it is run from, and two modules that import the
same relative path from different directories load different files. This is
why `basket.ok` can write `import "money"`: it finds its sibling, whoever
imports the basket and from wherever.

The lookup is *local-first*. A local `json.ok` shadows the standard
library's `json` for the program's own imports, so a program can replace a
library module without editing the files that import it. The standard
library is protected in the other direction: its own imports resolve only
inside the standard library, so a local file named `io/stdout.ok` cannot
change what the library's modules see. A program that shadows a library
module cannot also name it by a `std.` path. One program has one file for one
module path.

An import that only the tests of a file need costs the program nothing.
`okkama run` and `okkama build` leave out a module whose names stand in
`test` blocks alone; `okkama check` and `okkama run -t` load it, so a wrong
import is still found.

The import graph is bounded: at most 1,024 nested imports from the root,
16,384 modules and 256 MiB of module sources. An import that crosses a bound
is an error at that import. The bounds exist because compiling an untrusted
tree must end, and no real program comes near them.

### No cycles

Two modules that import each other are rejected:

{{example:cycle/orders}}

{{example:cycle/customers}}

{{example:19-cycle-rejected}}

The diagnostic names the chain. Some languages allow cycles and pay for it
in other ways. Python gives the second module a half-initialized first one,
which fails at a distance with an attribute error. JavaScript modules hand
out live bindings that are in a temporal dead zone until the cycle unwinds.
Java allows cycles between classes and packages, though not between its
newer modules. Go and OCaml forbid them, as Okkama does.

In a language whose modules contain only declarations, a cycle has no
initialization problem to cause, so the rule is not forced by the
implementation. It is a design rule. Two modules that need each other are one
module split in two, or two modules missing a third. A cycle-free import
graph is also a graph that can be read bottom-up, which is how a newcomer
reads a code base.

### Breaking a cycle with a contract module

Here the third module is the missing piece. An `Order` needs to know who
buys, and a `Customer` needs to know what was bought, but neither needs the
other's object: each needs a role. Those roles go into a module of their own,
which imports nothing:

{{example:trade/parties}}

{{example:trade/orders}}

{{example:trade/customers}}

{{example:19-contracts}}

`orders` and `customers` both import `parties`, and neither imports the
other. The graph is a V instead of a loop: `parties` at the bottom, the two
object modules above it, the program on top.

The roles say exactly what each side uses of the other: a buyer's name, a
purchase's total. That is less than the objects offer, and it is all the
modules may rely on. A third kind of buyer, a company rather than a person,
can join without touching `orders`. The cycle was a symptom: two modules
that knew each other's objects instead of each other's contracts.

The standard library is layered the same way at its bottom.
- `compare` declares `Order` and `Comparing`, imports nothing, and 84 of the
  library's modules import it.
- `collections/iteration` declares `Cursor` and `Iterating`, also imports
  nothing, and 42 modules import it.

{{figure:std-layers|Figure 19.1. The layers of the standard library: two contract modules at the bottom import nothing.}}

A contract module is cheap: a few roles, no state, no imports. It turns a
tangle into layers.

## 19.4 What crosses the boundary

A module exports what it declares itself, and nothing else. Its imports are
its own business:

{{example:19-reexport-rejected}}

`shop/basket` imports `Money`, and its `Basket` depends on it. But `Money` is
not declared in `basket.ok`, so `take Money` from `"shop/basket"` finds
nothing. The same holds for namespaces: `basket.Money` is not a name. There
is no re-export, no Rust `pub use`, no JavaScript `export * from`, no
OCaml `include`. A program that needs `Money` imports the module that
declares it.

Selected declarations still bring everything they need to run. `Basket`
works in the program although the program never imported `Money` through it:
constructors, actions, defaults, lifecycle blocks and role fakes resolve
names in the module that declares them, not in the module that calls them.
That *dependency closure* is private. It makes the code run, and it puts no
name in the importer's scope.

### Two names, two types

Because a type's identity includes its module, two declarations with the
same name in two modules are two types, even when they are written the same
way:

{{example:bank/money}}

{{example:19-identity-rejected}}

`bank.Money` has a field `cents` and an action `cents()`, like
`shop.Money`, and the call is still rejected: Okkama types are nominal
(Chapter 4), and the name a type is nominal over is
`module#major::Name`. The same is true of two major versions of one module:
`shop/money#1::Money` and `shop/money#2::Money` would be different types,
which is what a major version is for.

The diagnostic names the two types apart. A type whose name another
declaration of the program also has is written the way the file of the
diagnostic can name it: `bank.Money` through the namespace its reader wrote,
`Money` when that is the `Money` in scope, otherwise `Money from
"bank/money"`, and the same inside composite types (`@bank.Money`,
`Box<shop.Money>`). A call that fits no candidate then lists the candidates
it had, up to four, so the line under the error shows which `Money` the
action wanted. Every other name stays short: in a program whose type names
are all different, nothing changes. Until 0.5.3 the module was left out of
every message, and this one read "`Money` does not accept `Money`"
(issue #338).

This is information hiding in Parnas's sense [@parnas1972]: a module is
the unit of a design decision, and what it exposes is a promise. A
re-export makes a module promise what it does not own. When the owner
changes, every module that re-exported the name changes its promise without
changing a line. Okkama keeps each promise in the module that can keep it.

## 19.5 Hidden declarations

Everything a module declares is public unless it says otherwise. `hidden`
before `object`, `role`, `enum` or `const` keeps a declaration inside its
module:

{{example:19-hidden-rejected}}

`Rounding` is visible in every file of `shop/money`, in its tests and its
fakes, and in every body defined in the module. Outside, `take Rounding` is
rejected, and a namespace does not reveal it either (`Type
"money.Rounding" is hidden in module "shop/money"`).

Hiding is enforced at the boundary, not only at the import line. The rules:
- **Values leave only as public types.** A value of a hidden type crosses
  only under a public one: a role it does, `Error`, or `any`. A role never
  converts back (Chapter 14), so outside code holds only the view.
- **Public signatures cannot name hidden types.** Parameters and results of
  public actions, constructor parameters, role signatures, enum payloads,
  generic arguments and bounds, view fields and the types of public constants
  are all public. Any of them that names or holds a hidden type is an error
  at the declaration: `const DEFAULT = [Secret.a];` must be `hidden const`
  (`Public constant "DEFAULT" exposes hidden type "Secret"`, #1435). Hidden actions,
  fields and bodies may use hidden types freely.
- **A public object cannot do a hidden role.** Its `does` list is part of its
  public contract. A hidden object may do public and hidden roles, which is
  how an implementation is hidden behind a contract: a public role, a hidden
  object that does it, and a public action that returns the role.
- **A hidden error enum stays out of reach.** It can be thrown out of the
  module, but it can then be caught only as `Error`, and `okkama lint`
  reports such throws from public actions (`hidden-error`).

### A contract and a hidden implementation

The rules support one pattern above all: a public role, a hidden object that
does it, and a public entry that hands out the role.

{{example:billing/payments}}

{{example:19-payments}}

The program sees `Payments`, `Payment`, and the four actions
of the role. It does not see `CardPayment`, its constructor, its fields or
the `Stage` enum. `authorized()` returns a new `Payment`, and the old one
stays `created`, as every value does (Chapter 13).

Everything the module hides it can change without telling anyone:
- split `CardPayment` into one object per stage;
- add a `Stage.refunded`;
- keep the amount as a `rat`;
- store the state in a map.

None of these changes reaches a caller, because a caller cannot have named
what changed. The compiler enforces the boundary from both sides. If
`open` were declared to return `CardPayment`, the declaration itself would
be an error, because a public action cannot name a hidden type. If the
program wrote `take CardPayment`, the import would be. The module's public
surface is exactly the role and the factory, and it cannot grow by accident.

This is the shape Chapter 14 recommends for roles in general, enforced at
the scale of a module. A role names what callers may rely on; `hidden`
makes sure they cannot rely on anything else.

`hidden` is a contextual keyword: `has hidden is int` is still a field
named `hidden`. The same word before an action keeps that action inside its
object (§12.7): in both places it means *not part of the public contract*.

Okkama's default is the opposite of Go's capitalization rule, Rust's
private-by-default and Java's package-private. Those languages make the
writer opt in to exposure. Okkama makes the writer opt out, on the grounds
that most declarations of a module are its reason to exist, and a
`hidden` marks the few that are not. Whether that is the right default is a
question of style. A module of twenty declarations with three helpers reads
better with three `hidden`s than with seventeen `pub`s. A module with one
public entry and twenty internals reads worse.

## 19.6 Module constants

A module can name values the compiler computes (issue #153):

{{example:19-constants}}

`const NAME = value;` is made of literals, payload-free enum cases,
`rat(n, d)`, scalar casts, operators, other constants, and arrays and maps of
such values. The constants of a module may be declared in any order (`MB`
uses `KB`, declared after it). The computation has the semantics of the
running program, not of a separate constant language: `1 / 2` is the `rat`
1/2, and 2⁹⁶ is an exact integer that would overflow any machine word. A
failing computation (`1 % 0`) and a cycle between constants are compile
errors, and so is anything that would run code:

{{example:19-const-call-rejected}}

A constant is public like an object: `take LANG` or `settings.LANG` reaches it, and `hidden const` keeps it in its module.

Constants are not a way to share objects. There is no module-level `let`,
no static field and no singleton: an expensive object such as a compiled
regular expression or a database connection is built once where the program
starts, in `main()`, and passed to the objects that need it. Its lifetime and
its users stay visible in the code, and a test can pass another one. That is
the same rule Chapter 12 states for objects: what an object needs, it gets
through its constructor.

## 19.7 Packages and blade

`blade` is Okkama's package tool. Through 0.5.1 it was the youngest part of
the toolchain, a working core with large gaps; 0.5.3 rebuilt it around three
decisions this section explains: a package is an ordinary git repository,
the version a project gets is the *lowest* one that satisfies everyone, and
nothing blade does may lose work a programmer did by hand. Nothing in this
section is run as an example, because installing a package runs `git`, and
the book's examples run in a cage without processes.

### A project

A directory that holds a `blade.toml` is a *package root*. A file belongs to
the package of the nearest such directory above it, and a *project* is a
package that is not installed inside another project. `blade new demo`
creates one in a new directory `demo` (it refuses a name that exists already
or that is not a package name, such as `my-app`):

```toml
[module]
name = "demo"
version = "1.0.0"

[build]
entry = "src/main.ok"
output = "target/demo.spb"

[run]
args = []
env = {}

[dependencies]
```

```typescript okkama
module demo;

import "io/stdout" take Stdout;

main() is int {
    Stdout().writeln("hello from okkama");
    0;
}
```

The module declares no version. In a package the version lives in one place,
and a module file that declares one is an error at the version. The
package's files import one another as in 19.3: beside the importing file,
then from the package root. `blade build` compiles the project as `[build]`
says; `blade run` builds unless the output was built from the sources as they
are now, then runs it as `[run]` says, and the program's exit status is
blade's. "The sources as they are" means which `.ok` files there are (the
dependencies' in `pkg/` included), the bytes of each file the program was
built from (the build's map beside the output lists them), `blade.toml` and
`blade.lock`, and the compiler that builds them: the `okkama` version, the
bytes of the `okkama` binary and of the std it compiles against
(`OKKAMA_STDLIB_DIR` or the one it was installed with), the files of each
directory in `OKKAMA_IMPORT_DIRS`, in search order, and the variables that
change what it builds (`OKKAMA_IR_PASSES`), all as `okkama env` names them.
All of it is recorded beside the output in `target/demo.spb.blade-stamp`.
Times play no part: a deleted module, or one replaced by an older copy
(`cp -p`, an unpacked archive), builds again exactly as an edit does, and so
does a new `okkama`, an edited std or import directory or another
`OKKAMA_IR_PASSES`, while a variable that changes nothing in the build does
not, so
`blade run` never runs a program that `blade build` would no longer make.

### Code generation before compilation

Declare trusted Okkama generators at project level, including in a project
with `[apps]`:

```toml
[[generate]]
inputs = ["data/**/*.txt"]
generator = "generate.ok"        # or "std:MODULE" (MODULE.ok in toolchain std)
```

`inputs` is an array of package-relative globs: `*`, `?`, character classes
and `**` as a whole directory segment. Absolute paths and `..` are errors;
unknown keys are refused. A local generator is a relative `.ok` path and
may live under `pkg/`. Steps run in declaration order. They are trusted
build code, with no sandbox.

`blade generate` runs only generation; `blade build`, `blade run`,
`blade test` and `blade check` generate first. Check accepts an app name or
`--all`, like build; test runs the tests of the whole project (§15.1).
The compiler and LSP see the outputs as ordinary source modules.
Dependencies' hooks are not run: published packages ship generated files.

For each input, replace the extension with `.ok`: `data/value.txt` produces
`target/generated/data/value.ok`. Import it as `"data/value"`: the compiler
and LSP search the project's generated tree, like project packages in `pkg/`.
A real `data/value.ok` conflicts with its generated module. These are build
artifacts; ignore `target/` in git. Blade creates the output directories.
Its first line must be exactly:

```text
// Generated by generate.ok from data/value.txt. Do not edit.
```

The generator writes that line. Blade checks it after success and refuses
to overwrite an existing output without it, naming input and output. When
an input or step disappears, Blade deletes its old output only if its header
still matches and no current step claims it. This history is shared across
apps and build output locations. The generation record stays in `target/blade-generate.json`.
Blade refuses symlink outputs and symlink directories on their paths.
Output paths must be distinct even when compared without case. Discovered
input paths must follow the same portable path rules as the input globs;
a file whose name has a backslash or a colon, or is not valid UTF-8, is never an input.

Blade runs the toolchain's `okkama` in the package root:

```sh
okkama run GENERATOR -- PACKAGE_ROOT INPUT1 OUTPUT1 INPUT2 OUTPUT2
```

For `std:MODULE`, GENERATOR here is the resolved module file. PACKAGE_ROOT
is absolute; input/output pairs are relative, sorted and deduplicated.
Generators write diagnostics such as `FILE:LINE:COL: message` to stderr;
Blade passes stderr through and stops on nonzero status with
`generate: GENERATOR failed`. No matching inputs means no invocation.

Blade remembers what each step was generated from: the contents of its
inputs, the generator with the modules it imports and the toolchain, as a build
does. A step where none of them changed is skipped; a missing output is generated again.
Hidden directories, `target/` and `pkg/` are never searched for inputs.

### Several programs in one project

A project can hold several programs that share its modules, such as a web
server and a command-line tool over one domain model. Each is an app, named
by a project-relative path, and the manifest has `[apps]` instead of
`[build]` and `[run]`:

```toml
[apps."cmd/web"]
entry = "src/cmd/web.ok"         # the default: src/NAME.ok
output = "target/cmd/web.spb"    # the default: target/NAME.spb
args = ["--port", "8080"]

[apps."cmd/cli"]

[apps."cmd/web".dependencies]
httpkit = "2.0.0"
```

`blade build cmd/web` and `blade run cmd/web -- ARGS` act on one app, named
exactly as declared: `web` is not `cmd/web`. With several apps and no name,
Blade asks for one instead of guessing. Each app compiles only its entry and
what it imports, so a broken file of the web app does not stop the tool from
building, and an edit rebuilds the apps that read the file and no others.
`blade build --all` builds every app, each on its own. On Unix, `blade run --all`
builds every app first, starts none if one fails to build, then runs them
together: their output lines are marked `[cmd/web]`, an app that ends with
status 0 ends alone, and one that fails stops the others, and its status is
the one Blade returns. Ctrl-C stops and waits for all of them. Arguments after `--`
go to one app only; with `--all` they are refused, and each app takes its own
from `args` in its `[apps."NAME"]`. An app's own dependencies join the project's:
one `pkg/` and one version of each package for the whole project, so a
package declared in two places must be declared alike. An app's table says what
Blade installs for it, not what it may import: every app of the project sees
every package the project has. A build of one app looks only at the packages
its own program reads, so a package missing or broken for the web app does not
stop the tool either.

### A package is a repository

A package is a git repository with its modules in `src/`:

```
json/
  src/json.ok           module json;
  src/json/parser.ok    module json/parser;
  blade.toml            only if json has dependencies of its own
  LICENSE, examples/, tests/ …
```

Its *name* is the key a project declares it under, and its *version* is its
`vX.Y.Z` tag. Neither has to be written inside the package: a repository
that has never heard of blade, but keeps Okkama modules in `src/`, is
already a package. A `blade.toml` is needed only to declare dependencies of
its own; a `[module]` in it is optional, and when present its name and
version must agree with the key and the tag, which catches a release made
from the wrong commit. A package without `blade.toml` is installed with a
generated one, the same bytes every time, so that the compiler knows its
files belong to the package and not to the project.

Blade checks only `src/**/*.ok`, and refuses a package, naming it and its
tag, whose modules do not parse, declare a version, or are named outside
`<name>` and `<name>/…`. Native declarations are refused in ordinary packages;
a native extension package declares `[native] crate` and requires the root
project's explicit `[native] allow` consent (Section 21.5.4).
Everything else in the repository, examples
and tests included, is copied as it is and never executed, and symbolic
links are refused anywhere. Installing a package therefore runs none of its
code: the first line of the package's that executes is one the project
calls.

`blade add NAME GIT [MIN]` declares a dependency and installs it:

```
blade add json https://example.org/okkama/json 1.4.0
```

writes

```toml
[dependencies]
json = { git = "https://example.org/okkama/json", version = "1.4.0" }
```

Without `MIN` the minimum is the repository's newest tag, so a new
dependency starts current and the manifest says which version that was.
A local directory is declared by hand,
`tools = { path = "../tools", version = "1.0.0" }`, and its version is the
one in its `blade.toml`, since a directory has no tags. Its files are live:
`blade sync` and `blade update` copy them again when they change and say
`~ tools 1.0.0 (files changed)`, while a new version in its `blade.toml`
stops `blade sync` until `blade update tools` takes it. The lock records the directory by its path
from the project, `path+../tools`, so a project moved or cloned together
with its local packages syncs as it is.

Dependencies land in `pkg/<name>/` of the project root, and the project
imports them by that path, `src/` included:

```typescript okkama
import "pkg/json/src/json/parser" take Parser;
```

An import path that starts with `pkg/` resolves against the project root
only. It must name a dependency declared in the `[dependencies]` of the
importing file's own package. Transitive dependencies are not importable:
if `web` depends on `json`, the project cannot `import "pkg/json/…"` until
it declares `json` itself. This is 19.4's no-re-export rule at the scale of
packages. What a program uses, it lists. The rule is about the file, not the
spelling: `"../pkg/json/…"` reaches the same module and gets the same answer.

### The lowest version that satisfies everyone

A requirement is a minimum within its major. `version = "1.4.0"` means
1.4.0 or any later 1.x. Major zero follows the same rule: `"0.3.1"` admits
0.4.0 as well as later 0.3.x versions. The version a project gets is the *lowest available* one that meets every
minimum anyone in the project states for that package, and this is the whole
rule. It is Go's *minimal version selection* [@cox2018], and it has three
consequences that the other common rule, "the highest version that
satisfies all requirements", does not have.

Minimal version selection has three consequences. An upstream release does not by itself change an installed selection. Each selection is the lowest available version that meets the greatest required minimum (including locked versions retained during a partial update); it may exceed a minimum for which no tag exists. Only dependencies reachable through the selected versions are installed; dependencies unique to a version not selected cannot cause an error, and neither can a minimum of such a version that no release meets.

The price is the one Go pays. An upgrade is a decision somebody makes:
`blade add json URL 1.5.0` raises the minimum, and `blade update json`
resolves `json` again while every other package keeps its locked version
unless the new one forces it up. And one version of each package per
project is still the rule, so two majors of one package are an error that
shows how each was reached:

```
no single major of "json":
  app → http 2.1.0 → json ≥ 1.2.0
  app → next 1.0.0 → json ≥ 2.0.0
```

One version per package matches the nominal identity of 19.4. Every module
of the program sees the same `json` module, so a `Json` value made by one
dependency is the `Json` type another dependency expects. The diamond across
majors is the cost: two dependencies that need different majors of one
package cannot both be installed, although the language could tell their
types apart. npm makes the opposite choice and installs a copy per
dependent, so a program can hold two incompatible `Money` types without
knowing it; Cargo allows several semver-incompatible versions of one crate
in a build and unifies compatible ones.

Two commands show what was chosen. `blade tree` prints each package under
those that ask for it, for the whole project or, with a name, for one app;
`blade why NAME` prints who asks for a package, and for which version:

```
$ blade tree
shop
├── cart 1.0.0 (https://example.org/cart)
│   └── tax 1.0.0 (https://example.org/tax)
│       └── money 1.2.0 (https://example.org/money)
└── ledger 1.0.0 (https://example.org/ledger)
    └── money 1.2.0 (above)
$ blade why money
money 1.2.0 (https://example.org/money)
  shop → cart 1.0.0 → tax 1.0.0 → money ≥ 1.0.0
  shop → ledger 1.0.0 → money ≥ 1.2.0
```

Here `ledger` is what holds `money` at 1.2.0. When nothing holds it there any
more, `blade why` says that too: the lock keeps the version until
`blade update money`.

That is the way down. The way up starts with what there is: `blade outdated`
asks the repositories for their tags and changes nothing.

```
$ blade outdated
money 1.2.0 → 1.5.0, 2.0.0 (another major)
```

`blade update` takes none of these, because 1.2.0 still meets every minimum;
`blade add money URL 1.5.0` raises the minimum and does.

### The lock and sync

`blade.lock` records each installed package: version, source, the git commit
the tag pointed at, and a SHA-256 of its files. Manifests state minimum
requirements; the lock pins the selected versions, commits and file bytes,
making installation reproducible, *verifiable* and *offline* when the locked
packages are already present. `blade sync`
installs exactly what the lock records, and is how a fresh clone gets its
dependencies:

- a package already in `pkg/` with its locked checksum stays as it is, so a
  project that commits `pkg/` syncs with no network and no git;
- any other is fetched by its **locked commit**, not by its tag, so a tag
  deleted or moved upstream changes nothing; its files must have the locked
  checksum, and a commit that is gone is an error that names it;
- what the lock does not have leaves `pkg/`.

With a lock present, sync never picks a new version. Without a lock it
resolves the initial installation and writes one. When an existing lock
does not match the manifests,
it changes nothing and says which command does:

```
blade.lock does not match blade.toml:
  json: blade.toml wants ≥ 1.5.0, blade.lock has 1.4.2 — run `blade update json`
  util: no longer required — run `blade update`
```

`blade check`, `build`, `run` and `test` do not fetch package repositories or
resolve new versions. They first compare the manifests, the lock and `pkg/`
for everything the program depends on, and stop when these disagree, even if
an earlier build is still there to run: a minimum the lock does not meet
points to `blade update NAME`, a package that is missing from `pkg/` or is
there in another version than the lock has to `blade sync`:

```
pkg/ does not match blade.lock:
  json: pkg/json is 1.4.2, blade.lock has 1.5.0 — run `blade sync`
```

`blade sync --check` answers the same question for the whole project and for
every file: is everything as `blade sync` would leave it? It exits with 0, or
with 2 and the list of what differs, which also has what a build lets pass: a
file changed in `pkg/`, a directory newer than its copy, a package that nothing
asks for. It writes nothing, fetches nothing and runs no generator, so a project
that commits `pkg/` is checked in CI with this one command and no network. A
project that does not commit it restores it there from the lock, and then checks
that the lock was complete:

```sh
blade sync
test -z "$(git status --porcelain blade.lock)"
```

Building a native extension may separately fetch its Cargo dependencies
(Section 21.5.4). The commands that fetch
new versions are the ones that say so, `add` and `update`, and even they stop
when a tag now points at a different commit than the lock remembers, until
`blade update NAME` accepts the new state. A moved tag is how a supply
chain is attacked, and blade will not follow one silently. The update names
the commits, and a change only the lock sees, because `pkg/` already holds
the new commit (a `blade.lock` checked out from before, say), ends with
`in blade.lock`:

```
~ json 1.0.0 (tag moved: b91931b56b -> 479dd466b6)
~ json 1.0.0 (tag moved: b91931b56b -> 479dd466b6) in blade.lock
```

`dependencies are up to date` means that neither `pkg/` nor the lock changed.

### Work done by hand is never lost

Programmers patch dependencies: a `print` in a parser to see what it gets, a
fix that has not been released yet. A package manager that reinstalls over
such a change destroys work without asking, and the next run of the program
behaves as if the fix had never been made. Blade records what it installed
in `pkg/.blade-installed` and compares before it touches anything:

- a package whose files differ from the record (a changed file, an added
  one, a removed one) stops any command that would replace or remove it,
  `blade sync` included, before anything changes:

  ```
  pkg/json has local changes (src/parser.ok differs from blade.lock);
  move them away or delete pkg/json, then run the command again
  ```

- an entry of `pkg/` that blade did not install (`pkg/notes`) is never
  deleted: every install stops and names it.

Until then the change is used. `blade check`, `build`, `run` and `test` take
the files of `pkg/` as they are and say so each time, as do the commands that
install something else:

```
blade: pkg/json (src/parser.ok was changed) is not as it was installed; it is used as it is
```

To keep the change, move the package out of `pkg/` and declare it with
`path = "DIR"`.

There is no `--force`. Deleting `pkg/json` is how one accepts a reinstall,
and that is a decision the programmer makes with the file in front of them.
A pulled `blade.lock` with new versions is not a local change: the record
tells an old version from an edited one, so `blade sync` installs the new
versions. The files an operating system leaves in folders it shows, Finder's
`.DS_Store` and Windows' `Thumbs.db`, are neither: they stay and change
nothing.

Installation is all or nothing. The packages that change are assembled in
`pkg.blade-new/` and moved into `pkg/` only when every one was fetched and
checked; an interrupted blade is finished or undone by the next one, and
packages that do not change keep their files untouched.

### What a package consists of

A package from git is its commit, with every file in it. A package from a
directory is what somebody works in, so blade leaves out what the tools have
made there: `target/`, its own `pkg/` and `blade.lock`, the `target/` of its
native crate, and the files an operating system leaves in folders. The modules
that its `[[generate]]` steps wrote to `target/generated/` belong to it, because
other modules import them. Everything else counts, a licence and a data file as
much as a source, and a change in any of them is a change of the package.

A package from a directory is copied like any other, so that what runs is what
the lock records. When the directory has changed since, a build goes on with the
copy and says so:

```
blade: ../util (src/util.ok was changed) is not what pkg/util was made from; run `blade sync` to take it over
```

### What blade does not do

- **No registry.** Packages come from git URLs and paths, and there is no
  index, search or `blade publish`.
- **No workspaces.** Several packages developed together each have their
  own `pkg/`.
- **Diamonds across majors fail**, as above.
- **Shallow tooling around the lock.** No `blade tree` or `blade why`.
- **No build profiles or features**, and no conditional dependencies.

Section 27.3 discusses them as the tools' road ahead. The design decisions are
the ones described above: a version in one place, packages as plain
repositories whose code does not run at install, imports by explicit `pkg/`
paths, one version per package, the lowest version that satisfies everyone,
and no command that overwrites what a programmer wrote.

## 19.8 A program and its dependencies

Imports are resolved before execution, following the lookup rules of 19.3. A missing file or name, a hidden declaration, a cycle or a crossed bound rejects the program before it starts. A valid program has found every module it will use.

## 19.9 Where modules came from

The word *module* in its modern sense comes from David Parnas's 1972 paper
on decomposition [@parnas1972]. Parnas compared two ways of splitting the
same program. The first gave a module to each step of the processing. The
second gave a module to each design decision likely to change, and hid
that decision behind an interface. The second survived changes that broke
the first. Everything since is a mechanism for that idea: a boundary, a
list of what crosses it, and a promise that the rest may change.

Niklaus Wirth's Modula-2 [@wirth1982] gave the mechanism the shape most
languages still use. Its *definition module* stated what a module exports,
and a separate *implementation module* kept the rest. Its import lists, `FROM
InOut IMPORT WriteString, WriteLn;`, named exactly what a client took,
much like Okkama's `take`. Standard ML went further [@macqueen1984]: modules
(structures) are checked against interfaces (signatures) and can be
parameterized by other modules (functors). OCaml inherited that, and its
`open` and `include` are the unlisted bare names and the re-export Okkama
leaves out.

The languages most programmers use took simpler paths. Java organized
classes into packages with a directory each, added `import p.*`, and in Java
9 added modules on top of packages [@gosling2023]. Python and JavaScript made
a module an object built by running a file, which is why importing runs
code and cycles produce half-built modules. Go made a directory a package,
exported names by capitalization, and forbade cycles. Rust made a module
tree inside each crate, with private-by-default items and `pub use`
re-exports.

Okkama's module system is closest to Modula-2's import lists and Go's
discipline: a file of declarations, explicit lists of what is taken, no
cycles, no effects on import. It differs from both in two places: names are
public unless `hidden`, and identity includes the module and its major
version.

## 19.10 Okkama among other languages

| | Unit | Default visibility | Wildcard import | Re-export | Import runs code | Import cycles | Versions per program |
|---|---|---|---|---|---|---|---|
| **Okkama** | file (or listed files) | public; `hidden` | `"DIR/*"` (a folder; namespace or `take` list) | no | no | rejected | one per package |
| Go | directory | capitalized names | `import .` (discouraged) | no (aliases only) | `init()` | rejected | one per major |
| Rust | module in a crate | private; `pub` | `use m::*` | `pub use` | no | allowed in a crate | several per crate |
| Java | class in a package; modules | package-private | `import p.*` | no (modules: `requires transitive`) | static initializers | allowed | one on the class path |
| Python | file | public; `_` by convention | `from m import *` | any imported name | the whole file | allowed, half-built | one per environment |
| JavaScript | file | private; `export` | `import * as` (namespace only) | `export * from` | the whole file | allowed, live bindings | duplicates in `node_modules` |
| OCaml | file plus signature | per signature | `open M` | `include M` | top-level effects | rejected | one per build |

Two columns separate Okkama from most of the list: imports that run no code,
and boundaries that pass nothing on. Both come from the same principle as the
rest of the language. An import line is a statement about names that a
reader can trust without opening the imported file.

## 19.11 Limits

- **No re-export.** A library that wants to present one front module for many
  internal ones must wrap them: declare objects that delegate, or roles that
  its internals implement. There is no `pub use`.
- **No conditional or dynamic import.** Which modules a program uses is fixed
  when it is compiled; a plug-in system is built from roles and values passed
  in, not from loading files at run time.
- **The version lives in two places.** Outside a package, in the module line;
  inside one, never in a module: in `blade.toml` for a project or a local
  package, in the `vX.Y.Z` tag for a package from git. A module moved into a
  package must lose its version; outside a package a module version is optional.
- **Multi-file modules are listed, not discovered.** A module's files are the
  ones the command line or `blade.toml` names; a forgotten file is a missing
  declaration, not a smaller module.
- **A shadowed library module cannot be named with `std.`.** One module path,
  one file, per program.
- **blade's ecosystem is young.** No registry, no workspaces, no two majors of
  one package in one project (19.7).

## 19.12 What this design costs

Every rule in this chapter removes an option that other languages offer,
and each removal has a price.

No unlisted bare names means long import lines. A file that uses fifteen
declarations of one module either lists fifteen names or writes a prefix
fifteen times. Okkama accepts the length: the alternative is a file whose
names have no visible origin. No re-export means libraries cannot build a
front module that renames their internals. They must wrap, which is more
code and one more call. No cycles means that two modules that grew together
must be pulled apart before they can be imported, sometimes at an
inconvenient moment. Identity by module and major version means that two
libraries which each declare `Money` cannot pass their values to each other.
They must convert, explicitly, at the boundary between them.

What the rules buy is the same thing four times over: a reader who can
trust an import line. It says exactly which names a file uses and where they
come from. It runs nothing, so a file can be imported to read its
declarations. It brings nothing the imported file does not own, so a change
in a third file cannot add a name to it. And a type it brings is the type
the imported file declares, not another type with the same name. Chapter 1
called that the razor applied to software: no entity that does not have to
exist, and no name whose origin is not in front of the reader.
