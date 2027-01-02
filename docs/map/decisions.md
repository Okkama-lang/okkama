# Decisions and rulings (do not relitigate; extend when a decision is made)

## What installing costs (#1966, 2027-01-02; settled by me)

- Local repositories, a package of one file each, macOS arm64, medians of five: 24 packages are installed in 1.2 s, 50 ms each, nearly all of it three calls of git;
  a sync with nothing to do takes 14 ms, `sync --check` 7. One package of 500 files: 0.6 s, 61 and 13 ms.
- The redundant work was cloning what is installed already, and it is gone. No cache shared by projects and no parallel clones: a first install is rare, and nothing
  measured over a network asks for them. `blade outdated` does ask several repositories at a time, because it only waits.

## No Okkama version in `blade.toml` for now (#1959, #1960, 2027-01-02; settled by me)

- okkama-sql-migrate 0.2.0 works with Okkama 0.12.9 and not with develop: `cap` is `shows`, `db/connection` is in `db`. A lowest version in its manifest would not have
  said so: an author knows the Okkama a package was tried with, not the one that will break it. An upper bound would refuse packages that work.
- So nothing is declared. What does not parse is refused at install with the compiler's message and the chain to the package (#1958); a missing module of std is
  named in the package's file by `blade check`. A lowest version comes up again when std is stable and packages start to need something new in it.

## `blade tree` and `blade why` show what is installed (#1961, #1962, 2027-01-02; settled by me)

- They answer only for a project whose `blade.toml`, `blade.lock` and `pkg/` agree, and otherwise say what to run, as a build does: a tree of a stale lock would
  look like the truth. So they need no network, and a fresh clone needs `blade sync` first.
- A package stands in full where it is met first, `(above)` after that; `why` has one line for each manifest that asks, by the shortest way to it. Both are
  bounded by the number of dependencies, and packages that ask for each other end.
- `why` does not guess how the lock came to a version above what is asked: it names the two ways there are. The lock keeps no history for it.
- No JSON, filters or depth limit until somebody needs them.
- `blade outdated` (#1963) is the one command that asks the network and changes nothing. `update` keeps its meaning, the lowest versions that fit; only `add` raises
  a minimum. Packages from directories have one version and are not listed.

## What files a package has (#1953, #1954, 2027-01-02)

| | From git | From a directory |
|---|---|---|
| sources, resources, licences, `blade.toml`, tests, examples, hidden files, `Cargo.toml` and `Cargo.lock` of a native crate | yes | yes |
| `.git`, its own `pkg/`, `pkg.blade-*` | no | no |
| `target/generated/` | yes | yes |
| the rest of `target/`, `target/` of the native crate, `blade.lock`, `.DS_Store` and the like | as committed | no |
| a symbolic link | an error | an error |

- A commit is taken whole: no lock of a git package changes its checksum, and what is in a commit was put there on purpose.
- `.gitignore` is not asked. It says what an author does not commit, often what a program needs (generated data), and a directory need not be a repository.
- No key in `blade.toml` for more or less. The list is short because it holds only what the tools themselves make.

## A package from a directory stays a copy (#1955, 2027-01-02)

A build with an outdated copy goes on and says which file changed. It does not copy by itself: that would change `blade.lock` in a `blade run`, and
a broken edit in the library would stop the app before its author asked for it. The strict form is #1957.

## The program is linked to libSystem and libiconv only on macOS (#1914, 2027-01-02)

A framework costs every start, also of programs that never use it. What needs one opens it with `dlopen` at the first use: `collation.rs`, `roots.rs`.

## `blade sync --check` is the check for CI (#1957, 2027-01-02; settled by me)

- A flag of the command whose result it checks, as `okkama fmt --check`, and not a command `blade verify` nor a strict mode of builds: one question, "would
  `blade sync` change anything?". It reads the project alone: no network, no writes, no generator, no native build. 0, or 2 as for every refusal of Blade.
- The measure is `blade.lock`: files that Blade's record calls unchanged and the lock does not are still an error. A missing record alone is none.
- A directory that is not there is none either (a project carries its copies). A clean restore is `blade sync` and a look whether `blade.lock` changed.
- Builds stay as they were decided in #1950 and #1955: they tell of a changed file and use it.

## What Blade does when `pkg/` is not what it installed (#1949, #1950, 2027-01-02)

- Another version than the lock has, or none: no build. What would run is not what the project says, and nobody chose that.
- Changed by hand: the build goes on and says it, every time. Patching a dependency to look at something is ordinary work (Bible 19.7), and a refusal
  would only teach people to delete the record. The strict form is for CI and belongs to #1957.
- A package in the lock that nothing asks for any more changes no build: only `blade sync` speaks of it.
- A `path` dependency whose directory is not there is not compared with the lock: a project that carries its `pkg/` must build without it.

## Minimums of versions that are not selected (#1948, 2027-01-02; extends #347)

One that some release meets stays raised, as decided in #347: dropping it would make the answer depend on the order of the walk. One that no release meets leads
to no version, so it raises nothing. A minimum from `blade.lock` always counts: a locked version whose tag is gone is an error, not a quiet step down.

## Who may import a file is decided by the file (#1951, 2027-01-02)

The owner of a file is its nearest `blade.toml`. A file in `pkg/` may be imported by its own package and by one that declares it, whatever the path looks
like: `..`, a folder import, a link, an import directory. Files outside `pkg/` are not asked about.

## An unstable version names the build (the owner, 2027-01-02; #1971)

`0.13-20270102-1`: the line, the day of the build, its number on that day. No `dev` and no `.0`. Nightlies and the builds of a machine are counted
apart, and `--version` names the commit of each. A release keeps `X.Y.Z`, which a tag must match.

## A connection that broke off is no failure of the listener (#1940, #1941; 0.12.9)

The runtime leaves such a connection out instead of reporting it: no caller of `accept` can do anything else, and one that forgets to
ends with it. Running out of files is reported, because a program may want to close something; the HTTP server waits and tries again, as
nginx and Go's server do.

## A lost failure is told while the program runs (#1943, the owner, 2027-01-02)

- The program goes on and its exit status stays 1. Ending it at once was refused: one browser that leaves would stop a server.
- Lost is a failed task that no object of the program reaches, when no other failure that is reached carries its own (#1320). Only a collection knows that.
- It is written between two turns of the scheduler, because the text of an error is an action of the program.
- The first lost task in spawn order is kept, so how a run ends does not depend on when the collector ran. What was lost later than the last turn is not written.
- One kind is the type of the error and the eight innermost actions. A test says nothing of this: it ends soon, with the first.

## The root keeps a finished task only for what its close still does (#1939, 2027-01-01)

A task that outlived its scope belongs to the root (#817). Once it has ended, the root has two things left to do with it: report a failure
nobody took and destroy what its result holds. Without either it leaves the root's list, and the collector decides. It is not closed: a
Future in an `Atomic` can still be awaited. This is done at a collection, not when the task ends: the end of a task is a hot path, and
only the collector can tell that nobody holds it.

## The runtime's objects are std's files, not std's names (#1935, 2027-01-01)

A project may have a module with the path of a std module, and then the module's own code runs, always. A loader that finds no std file of
that name leaves the name to std. The roles of the language (`compare`, `collections/iteration`, `size`) are still found by name.

## The main file is built as any other module is: what `main` reaches (#1933, 2027-01-01)

Errors that only lowering finds (a field without a value, endless recursion, a resource in `once let`) are reported for the whole file by
every command, so the rest is lowered too and then dropped. A file without `main`, a test build and the REPL keep everything.

## The plan of the debugger (#1859, #1860, the owner, 2027-01-01)

- The accepted plan stands at the top of `docs/debugger/roadmap.md`: lines and variables, then VS Code, then async, errors and the gate. The owner started it on
  the same day: a ticket moves to the milestone v0.13 when the one before it is done.
- A debug build turns off the passes and the sharing of registers, and runs on the interpreter. A normal run has no check for the debugger.
- Under a debugger only what it cannot show is compiled (#1878): functions from which no way leads to a shown action. Machine code is never turned back into an interpreted
  action; what that would take, and when to look at it again, is in `docs/debugger/optimized.md`. While `Every Error` is on nothing is compiled: such a stop shows std too.
- A statement is a place to stop, an expression is not yet (#1863). The line of a constructor without statements is one, and so is `by field`. A
  constructor nobody wrote, a field's default, a parameter's default and the guard of a `case` have none.
- A place to stop is an instruction of its own. Two statements never share one, even when the first computes nothing (`let b = a;`).
- The compiler writes down what a place sees while it makes the code (#1864); nothing is worked out from ranges afterwards. A name is left out where its
  value is not there on every way, such as in the cleanup after a failure. Names the compiler makes are not shown, `$` of a short action is.
- `self` in a constructor is the fields bound so far. In a successor it is the old object, and the new fields stand beside it.
- `InstKind::Scope` does not count as a use of the values it names: `futures.rs` and the ownership steps would decide differently.
- One `okkama` with both loops, no second build for the debugger (#1865): it costs 52 KB.
- Only the VM thread reads the runtime, and only while it is stopped. An order names the stop it speaks of; one for another stop is refused.
- A debugger that goes away ends the run, as an interrupt does.
- Steps go by lines (#1866). A breakpoint on a line is at the first statement that begins there, in every function made from it; a line
  where nothing begins gives its breakpoint to the next statement of the same block, and to no other action.
- A step that leaves an action stops in the middle of the caller's line only when the program still says something there (`does_something`): a `let`
  does not. What the action left behind is destroyed without a stop, unless the step goes into it.
- A debugger runs nothing of the program to show a value (#1868). The views of an object are its parts after the fields, and their fields are
  `<not evaluated>`. A role and `any` show the object they hold, with its own type. A closure is `<action>`: what it holds is seen inside it.
- A source that is not shown (std) has no stops. A step over the last line of an action called back by one ends at the next call of it.
- The program runs in the adapter's process (#1870) and its streams are pipes, so what a native library or a started process writes is output too. A launch
  has a file or nothing for standard input.
- A launch names a `program`, a Blade `project`, or both: a file, with its tests too, and the packages of its project. Without `program` the project's own entry
  runs, with the arguments and variables of its manifest. `noDebug` runs as `okkama run` does.
- F5 without a `launch.json` runs the `main()` of the file in the editor, else its tests, else the program of its Blade project (#1871). A file that an
  app begins with runs as that app. A launch without a `project` gets the one its program lies in.
- A program that is told to end has one second. Then the client is told it is over, and the process ends with it.
- A breakpoint in std is refused: std is in the stack, and a debugger does not stop there. A launch whose program is a file of std shows that file.
- A task is what `spawn` made, or the program itself (#1876). Who spawned it is not in its stack, even while it runs its beginning: nobody there waits for it. What
  std runs in between (drivers in Rust) is left out. A program whose tasks all wait stops in `main`.
- Only a program that was started with `okkama debug --listen` can be attached to (#1877): code of `okkama run` has no stops. It is found by a Unix socket in a directory
  only its user may enter, and each side asks the system who the other is. There is no network socket and no option for one: from another machine, `ssh`.
- A debugger that leaves, or is gone, lets the program go on without breakpoints; only `terminateDebuggee` or `terminate` ends it. One debugger at a time. One that does not
  read for 5 seconds has left. What the program writes stays in its own terminal.
- All tasks stop together, and one cannot be held while others go on: they share one thread of execution, so a held one would only change the order of
  events. A step stays in its task; past the task's end it goes on where the task is awaited, and when nobody waits, at the next place of any task.
- Time and sockets go on while a program is stopped, so a timer that was due fires when it goes on.
- A pause of a program about to go on finds it at a place: the scheduler asks the debugger after its wait, not before. Inside a native call a pause stays
  pending, and no stop is reported before the call returns.
- A debugged program has one process: `Prefork` with more is refused with that reason. Worker processes run as usual and are not debugged.
- An error that arises stops the run once (#1869): in the first action on its way that is shown, so an error of a file or a number stops at the call of std
  and one that std catches itself does not stop. `throw error` in a `catch` is another error. A cancelled task and a skipped test are none.
- Its text is the value, `Bad.low(3)`: `Error.text` is an action of the program and does not run while it is stopped. At the end it has run, and its text is shown.
- An expression of a debugger runs nothing of the program (#1873): `Term` has no form for an action, a view, a native or a constructor, so there is
  nothing to check later. `size()`, `length()` and number conversions are the only calls, and an object with a `size()` of its own is refused. It makes
  nothing in the program's heap and has no loop, so its work is bounded by the values it reads and it has no time limit.
- Its operators keep the rules of the language: two operands of one type, `1 / 2` is a `rat`, a chain `0 < n < 9`, `&&` stops early. A name is what the
  place sees; hidden fields are read, as the variables show them.
- A breakpoint's condition comes before its count (#1874): only the times it is true are counted. A condition without an answer stops the program
  and says why in the console, because a breakpoint that never stops would say nothing. In a message such an expression is `<why>`.
- The debugger in a terminal is a client of the adapter (#1875), not a second user of the session API as the ticket said: what an editor can do it can, a
  program that dies does not take it along, and the program starts again in a fresh process. The program has no terminal: input is a file, as in an
  editor. The adapter stands in a process group of its own, so Ctrl-C reaches the debugger only, which asks for a pause; the second ends the program.
- A breakpoint that cannot be read is unverified with the reason when it is set. One that a client sends again unchanged keeps its number and its count.
- A breakpoint on an action goes by the name in the stack, in all types of a generic object; `Order.new` is every constructor.
- An uncaught error stops the run after its end, when everything is destroyed: with the stack of the report, and no variables. Causes and failures of a
  cleanup are in the report, which comes with the exit, the same as of `okkama run`. On by default; the filter for every error is off.
- Looking back (#1879) shows remembered statements and replays nothing: a replay needs every effect recorded, and values that never change make the registers enough. In the
  past a breakpoint stops each time and a log message is not written again; the same steps go forward to where the run stands. 10,000 statements by default.
- P0 keeps the metadata in memory. Tasks, attach, optimized code and recording (#1876–#1879) come after it, in v0.13 (the owner, 2027-01-02).

## `run` and `build` leave out the imports of tests (#1934, 2027-01-01)

- Left out is an import whose names occur in `test` bodies and nowhere else. One that occurs nowhere is loaded, so a wrong one is an error as before.
- The rule reads words, not meanings: a field of the same name keeps the import. That only costs time.
- `compare` and `collections/iteration` always stay: `ordering()`, `order()` and `cursor()` need them loaded and name nothing of theirs.
- `check` and `run -t` load everything. A `fake` is code of every build (#1494), so its imports stay.

## A `reduce` owns what its steps make (#1852, 2027-01-01)

- The start of a map accumulator belongs to whoever gave it; every later value to the `reduce` alone. So the builder begins with the entries of the
  start and only the first write beside a shared node copies. An array and a text had this already.
- The same for a `Cell` needs knowledge at run time that no one holds the value, which a collected heap does not have. Write such a loop as a `reduce`.

## Sort keys come from the body of `order` (#1932, 2027-01-01)

- The compiler recognises two bodies, a field against the same field of the other object and the two-key form of `Keys.order`, and records
  the fields. The runtime knows no object of std by its name for this, and an object of a program gets the same speed.
- A body that is not one of these is called for every comparison. An optimisation that depends on the name of an object or of a hidden field
  is not allowed: a project may have a module with the path of a std one, and a rename switches the optimisation off without a failing test.

## A duration is a number times a unit (#1930, the owner, 2027-01-01)

- `time` has the constants `Nanosecond` … `Day`, whole nanoseconds, and `Duration(nanoseconds)` takes an int or a rat. The constants are ints because `int * rat` is
  no operation, while `int / int` is an exact rat: `Duration(3 * Hour / 2)`.
- `Duration(seconds:)` is gone: a rat in seconds and a rat in nanoseconds cannot be told apart. Old code stops to compile and does not change its meaning.
- Known and accepted: `Duration(30)` is 30 nanoseconds.

## An XML element keeps the prefixes that its own values use (#1931, 2027-01-01)

Names carry their namespace, values do not, so a prefix in a value is found by its word before a colon among the prefixes in scope. Keeping every
declaration would make elements that say the same unequal. A word that is no declared prefix means nothing, and a declaration that is kept for a value
which only looks like a name does no harm.

## One name for one thing (#1892, 2027-01-01)

- `malformed` is a text that is not of its format, `wrong_value` a value that is not what was asked for, `wrong_kind` a value of another kind of the format.
- A bound of a reader is `maximum_depth`, `maximum_items`, `maximum_size`; of one read `limit`. Bytes are counted as `size`. A word of the domain wins over the common name.

## A raw head is read and kept as bytes (#1887, 2027-01-01)

- Lenient in reading, strict in writing: a value beyond ASCII can come only in bytes. It is shown as UTF-8, else in the charset of the message, else as Latin-1,
  and never lost: the field is sent on as it came.

## One `FormPart` for both sides (#1891, 2027-01-01)

- What a server reads and what a client sends are the same object, so a part can be sent on. `MultipartBody` is a `Content` like `JsonBody` and `FormBody`.
- `FileBody` is in `http/form` and not in `http`, which does not know files.

## A request awaits its own work (#1890, 2027-01-01)

- The pool keeps no group of tasks for a request. The request awaits the reservation and the answer itself; `cancel()` names them. A group is for work that
  runs beside the one who started it.

## A password is hashed only with `await` (#1889, 2027-01-01)

- There is no sync form beside it: in a server it would stop every other request for 15 ms.
- The natives of `runtime/password` are async and pure: they reach nothing but the processors, so they need no permission.

## A TLS policy is what connections share (#1888, 2027-01-01)

- Sessions, ticket keys and the authorities live in a `TlsClientPolicy` or `TlsServerPolicy` and not in the process: two policies never mix theirs.
- A resumed session is no proof of the certificate: authority, name and time are checked at every connection. No early data.

## The suite belongs to the project (#1676, 2027-01-01)

- `blade test` needs no app and no list: modules are found as the build finds them. A file that cannot be parsed is run, so it fails instead of vanishing.
- A file that nothing imports joins the module it declares in its directory; an import through a folder (`"DIR/*"`) does not make a file a module of its own.
- An app narrows the suite to the modules it reaches, and to the modules no app reaches that import one of them. `okkama run -t` keeps its scope: the named files.

## The name of a charset means what it says (#1886, 2027-01-01)

- `iso-8859-1` is not read as windows-1252, nor `iso-8859-9` as windows-1254, although the web does it. The other tables follow the Encoding Standard.
- The charsets of Chinese, Japanese and Korean wait for #1893: their tables are too large for the playground.

## An XML element is a value read by name (#1880, 2027-01-01)

- Readers take the name of a child, or `@` and that of an attribute; a name is as written (`dc:title`) or by namespace (`{uri}title`). `text()` covers descendants.
- Namespaces are declared once, in the outermost element written. The reader is Okkama code (#13), knows no DTD, and is bounded by depth, items and size.

## `web` is one module, and a mistake in a form is a 422 (#1858, 2027-01-01)

- Values of a path, query, header, cookies and form are `RequestValues`. What is wrong in a body is 422 (a form, JSON), elsewhere 400.
- A body has a limit of 1 MiB unless told. `listen(port)` serves the loopback address unless told.
- `WebRouting` is `routes(prefix, chain)` and `extras()`. A chain is built with the table. The order of #1503 and #1512 stands.

## A UUID is one value that holds its text (#1857, 2027-01-01)

- `Uuid` has a constructor for text, bytes, a namespace, a name in a namespace, and bits of one's own. Equality is of the bits. No role and no object for each
  version: two equal UUIDs of different types did not compare.
- `RandomUuids` (version 4) and `OrderedUuids` (version 7) are `Distribution<Uuid>`. An `OrderedUuids` never goes back; its state is one `Atomic<int>`.
- Nothing makes versions 1 and 6.

## A URL is one value, `Url(text)` (#1854, 2027-01-01)

It is checked when it is made; every change gives another `Url`. The transformations keep the semantics of #133, in a shorter form: `url + parameter`,
`url - "name"`, `port_replaced(int)`, `port_removed()`. The bound of 8192 characters is on reading a text, and the reader may raise it; what a program
builds from its own values has none, and the limit of 1024 segments is gone. The query is `UrlQuery`, since `db` has a `Query`. Details in
docs/std-revision-log.md.

## `Normalized(text)` is NFC (#1853, 2027-01-01)

Another form is named. A character without a number has none (`Maybe<rat>`), which is no error. Details in docs/std-revision-log.md.

## TOML has the words of `json` and the dates of `time` (#1851, 2027-01-01)

One value, one error, `kind()` in place of a visitor. What `time` does not have (year 0000, second 60, an unknown offset) is not read. TOML 1.1, all in Okkama.
Details in docs/std-revision-log.md.

## A value of `time` reads and writes its own text (#1850, 2027-01-01)

ISO 8601 by itself, a pattern when told; no readers, writers or formatters beside the values. A duration is a number times a unit, `Duration(30 * Second)`
(#1930), or a text, `Duration("1h30m")`. Times that clocks skip are an error. Details in docs/std-revision-log.md.

## Laid out text keeps its paragraphs (#1849, 2027-01-01)

`Wrapped` lays words out anew and keeps the empty line between paragraphs; `Shortened` divides only a first word that has no room. A no-break space never
breaks. Widths in `text` are characters, in `terminal/width` columns. Details in docs/std-revision-log.md.

## A property has a fixed seed and sizes from 0 to 100 (#1847, 2027-01-01)

The size is a share of the range, so the whole range is reached. A generated value makes its simpler ones itself. `testing/report` has the forms of the
runner and no others. What std modules import for their tests must be light: programs read it too. Details in docs/std-revision-log.md.

## One `Terminal`, which opens itself (#1846, 2027-01-01)

Writing, colours and size take nothing from the program; reading, modes and the screen take hold of the terminal until `close()`. A colour is the enum
`Color`, a style is named arguments. A control character in a text to show is `DisplayError.control(index)`. Details in docs/std-revision-log.md.

## Generated templates are written without a sync (#1844, 2027-01-01)

They are made again from their `.tok`, so `File.write` is enough. Nothing is written when one template of the project is wrong.

## A template error names the source, the line and the column (#1843, 2027-01-01)

The three come first in every variant that has a place, as plain values. The source of an include is the way to it, `page > menu`. A filter without
arguments is a `TextFilter`; the role `TemplateFilter` stays for those with arguments, which are checked when the template is read.

## What a float prints, `Number` reads, and a text past the range is the nearest float (#1842, #1841, 2027-01-01)

`Number(text).float()` takes `42`, `-42.5` and `1e+20`, and never a leading `+`. Past the largest float every spelling gives the largest one (#986). TOML and
plist refuse such a number: their documents say so. All failures of `strings` are `StringsError`; a wrong base is `InvalidArgument`.

## A sample is some of the values, a population is all of them (#1840, 2027-01-01)

That alone decides n − 1 or n and exclusive or inclusive quantiles; there is no enum for the method. Statistics take arrays. A mean is the nearest
float to the exact one. Part of the std revision: details in docs/std-revision-log.md.

## A representation has one module and one error, and JSON is written in one pass (#1838, 2027-01-01)

The protocol of #1644 stays. Fields and sequences take arrays of scalars. The JSON writer checks descriptions itself; `CheckedRepresentation` is
for readers that keep children. Part of the std revision: details in docs/std-revision-log.md.

## A regex does everything itself, and no match is `Maybe.none` (#1837, 2027-01-01)

`Regex` has `found`, `first`, `prefix`, `entire`, `all`, `parts`, `replaced` and `expanded`; a part of the text is two numbers, never an object.
`replaced` is literal, `expanded` reads a template. One `RegexError`. A whole text is one native call. Part of the std revision: details in
docs/std-revision-log.md.

## What draws takes its source last, and the default is the system's (#1836, 2027-01-01)

`Choices(colors)`, `NormalDistribution(0.0, 1.0, random)`. The numbers of a seed are a contract; the order of samples and shuffles changed once,
with the algorithm. Part of the std revision: details in docs/std-revision-log.md.

## A property list is one value, like `Json` and `Cbor` (#1834, 2027-01-01)

`Plist` has the reads of `Json` plus `bytes`, `date` and `uid`; no null, no conversion between integers and floats. It writes `xml()` as Apple's
tools do and `binary()`; there is no enum of formats. Its XML reader is its own, not the one of `xml`. Part of the std revision: details in
docs/std-revision-log.md.

## A parallel map hands out one item at a time, and a worker reads its program once (#1833, 2027-01-01)

No batches and no chunks: a free worker takes the next item. A pool worker decodes and checks the program once and runs all its items on one
VM thread; a heap, globals, the receiver and the host session stay one per item, and no machine code is shared. This extends #946 below. Part
of the std revision: details in docs/std-revision-log.md.

## An environment is a collection of variables (#1830, 2027-01-01)

`"A" in env`, `env + ["A": "1"]`, `env - "A"`, as with the other collections of std. What is absent is `EnvironmentError.missing` and says
which variable, the home directory included. `env.program(name)` and the start of a command find a program in one and the same way. Part of
the std revision: details in docs/std-revision-log.md.

## One command, one process, one signal (#1829, 2027-01-01)

A command is described once and asked for what is wanted of it: its text, its completion, its exit, a process to talk to. A pipeline is a
command too. Streams of a process are asynchronous only. `Exit` and `Signal` are enums with payloads, so errors carry them. A process goes with
its last owner. Part of the std revision: details in docs/std-revision-log.md.

## One integer and one fraction (#1828, 2027-01-01)

`int` has any size and `rat` is exact, so std has no wrapper of either. What the language does not say about an int is `Integer` of
`math/integer`, and its answers are ints. Part of the std revision: details in docs/std-revision-log.md.

## A connection reads and writes itself, and the network has one error (#1827, 2027-01-01)

`TcpConnection`, `TlsConnection` and `UnixConnection` are `AsyncReading`, `AsyncWriting` and `Closing`; there is no `input()`/`output()` and
no role for "a connection". A failure of the network is `NetworkError` also under TLS; `TlsError` is only what TLS itself refuses. Options
are named arguments of the constructors. Part of the std revision: details in docs/std-revision-log.md.

## Name servers that do not answer are `DnsError.unavailable` (#1826, 2027-01-01)

`DnsError` tells a name nobody has (`unknown`) from servers that did not answer (`unavailable`), because only the second is worth another
try. It replaces `UnknownHost`, `UnknownAddress` and `DnsFailure` of older entries. Part of the std revision: details in
docs/std-revision-log.md.

## An address answers questions, a network is a collection (#1825, 2027-01-01)

`IpAddress` has an action for each question, and `global()` means global and nothing else. `IpNetwork` holds its addresses: `in` and `for`.
Whatever `string()` writes, a constructor reads. A public suffix has no registrable domain: that is `none`, not a failure. Part of the std
revision: details in docs/std-revision-log.md.

## A message on an IMAP server is known by its mailbox, validity and number (#1821, 2027-01-01)

`ImapUid` has all three, so it can be kept between runs and is refused in a wrong mailbox. What a server cannot do in one step (MOVE, UID
EXPUNGE) is an error, not something that is nearly the same. `timeout` of mail is the silence of a server. Part of the std revision:
details in docs/std-revision-log.md.

## Taking mail begins in TLS (#1820, 2027-01-01)

POP3 (and IMAP after it) connects to the port of implicit TLS by default, as RFC 8314 asks; SMTP stays on 587 with STARTTLS. Explicit
plaintext lets a password go for taking mail, not for sending. Part of the std revision: details in docs/std-revision-log.md.

## A mailbox on disk is what other mail programs made of it (#1819, 2027-01-01)

A Maildir and an mbox are read as other programs write them, and what is not understood stays in the file. No limits, no lock files of our
own. The box acts on a `KeptMail`. Part of the std revision: details in docs/std-revision-log.md.

## The envelope comes from the message, and one login serves all of mail (#1816, 2026-12-31)

`submission(message)` sends to everyone the message names; other people are given with it as text with commas. SMTP, IMAP and POP3
share `mail/login` and `mail/internal/link`, not a role of transports each. Replies of servers are read leniently, what is sent is strict.

## A mail answers with values, not with fields (#1815, 2026-12-31)

`MailMessage` decodes what people ask of a mail (subject, addresses, date, text, files); `headers()` has the fields as they came.
Reading is lenient and writing is strict, as in `mime` (#1793). Part of the std revision: details in docs/std-revision-log.md.

## One lexer says when an input is unfinished (#1813, 2026-12-31)

Whether more text may complete an input is a question of tokens, so only the lexer answers it (`LexOutput::unfinished`).
A second scanner in a tool falls behind with each new literal, as the REPL's did with backtick strings.

## Compact expression layout (#1812, 2026-12-31)

Share the short-body rule from #1806 with functional calls and braced arms.
Measure a statement in one pass with nested candidates inline. The enclosing
line fit can still open the body for trailing punctuation. Pack call arguments
before splitting chains. Cache widths separately for each layout mode.
Keep the std whitespace update in its own commit for review (#1006).

The newest entries are at the top of each section. Each one gives its date, who decided, and where the details
are. Working rules (testing, CI, roles) are in LLM-GUIDE §1 and are not repeated here. Seeded 2026-11-20 from
the session's memory; older rulings live in the commits and tickets named.

## View declarations (#1807, owner, 2026-12-29)

`shows` is contextual in objects and at module scope. Reject `cap` declarations with a migration
diagnostic. An object shows a view. Keep view semantics, `::`, IR and Sparrow assembly unchanged.

## Language batch for 0.13 (owner, 2026-12-29)

#1795 reuses shorthand constructor binding only in the absence of explicit declarations.
#1797 resolves bare `^Self` only on object successors. #1798 reads the original receiver before staging.
#1800 expands a group into explicit signatures. #1803 acquires one view and binds selected reads in source order.
#1805 checks a positional prefix independently for each candidate and preserves source evaluation order.
Run release CI once for the batch because hosted macOS capacity is limited.

## Delegation after the signature (#1794, owner, 2026-12-29)

`by field;` replaces `uses field;` on ordinary object actions. Both names remain contextual.
Keep #1586's signature and forwarding rules. The IDE indexes the two characters of `by`.

## A claim about authority names its path and its promise (#1789, 2026-12-27; owner's texts)

- The three guides are the owner's texts, taken byte for byte from the ticket. What we add goes into the tests, not into them.
- A reference is judged by what it permits, used or not. Creating another object is an independent path; it counts only when the
  promise covers it, for example reserved creation. Evaluation 0.3.0 keeps the criteria, scales and denominators of 0.2.
- The contrasts in code (a view and a wider result, open and reserved creation, a file split and an export, one owner and a copied
  rule) are tests in `okkama-cli/tests/agents.rs`. The owner's calibration cases, keys and model logs never enter the repository.

## A part of a mail is bytes, read when asked and written as they came (#1793, 2026-12-27)

- `MimePart` chooses the charset, the transfer encoding and the boundary; a body object and a header that repeats it are gone.
- Reading is lenient and lazy, writing is strict. A part that was read is written byte for byte, so signatures hold.
- `mime/media_type` and the `MediaType` of `http` have the same actions and stay two objects: RFC 2231 is of mail only.
- A file name that no table knows has no type: `MediaIdentifying.type` is a `Maybe`, and who asks says what to do.

## A field of a mail is asked by its name, and is ASCII (#1792, 2026-12-27)

- `message/header` has the words of `Headers` of `http`: `text`, `has`, `maybe`, `items`, `+`, `-`, `replaced`. No object for a name.
- A value beyond ASCII is an error that names `EncodedWord`; nothing is encoded silently. A head is read with CRLF or LF.

## A decimal is two integers, written as JSON writes it (#1791, 2026-12-27)

`Decimal` keeps a coefficient without zeros at its end and an exponent. `string()` is the plain spelling, with an exponent only past the
thresholds of JSON; `string(places)` fills with zeros and never rounds. `divided` and `rounded` always name their `Rounding`, and there is
no `/`. `mail` is revised after `message` and `mime`, on which it is built.

## One logger, and fields are JSON (#1785, 2026-12-27)

`Logger` is the only logger: `log + JsonField(…)` and `log.child(name)` make others that share its destination. Fields are a `Json` object,
a name is text, and the later of two equal fields counts. Every line is made by one native, `log_line`. A destination that failed once is
asked again for the next record. Destinations still wrap each other; flat logging (#1219) stays in the backlog.

## Texts are sorted by an order of a language (#1784, 2026-12-27)

`LocaleSorting` of `locale/sorting` sorts texts itself and gives a `SortKey` for `SortedBy`. The strengths are named by what counts. ICU 76.1
stays optional: without it the actions are `LocaleError.unavailable`. `LocaleLists` and `LocaleCase` are objects of a language too.

## A writer of dates belongs to a language and two styles (#1783, 2026-12-27)

`LocaleDates(locale, date, time)` of `locale/date` writes every value of `time` and gives the names; an instant comes with its zone as a
`ZonedDateTime`. One `DateStyle` for dates and times. The keyword `ca` is passed over: the calendar is Gregorian.

## A writer of numbers belongs to a language and a format (#1781, 2026-12-27)

`LocaleNumbers(locale, format)` and `LocaleMoney(locale, currency)` of `locale/number` take the data once and write many numbers; the format has
defaults. Reading needs no format, takes any space, apostrophe and minus, and refuses groups in the wrong place. `locale/currency` is gone.

## A locale answers for itself, and a choice has no fallback of its own (#1780, 2026-12-27)

`Locale` of `locale` has the extensions, the likely form and the fallbacks as actions; a part that is not there is `""`. `Locales.best` is a
`Maybe<Locale>`, so the fallback is the `else` of the caller. `SystemLocales` is empty under `C`. One `LocaleError`.

## A JSON integer is an `int` of up to 4096 bits, and a document is changed by operators (#1778, 2026-12-27)

`integer()` is gone from `json` and `web/request`: `int()` reads up to 4096 bits (a million digits of a request take seconds), `number()` is the exact `Decimal`, `float()` the nearest float.
`json + JsonField(…)` and `json - "name"` give a changed copy, as with `Headers`. Arrays of scalars are taken as they are, in `cbor` too.

## The end of an input is `none`, and a buffer is a stream itself (#1777, 2026-12-27)

`line()` of every text source is a `Maybe<string>` and `text()` is empty at the end; nothing throws for the end of an input. `ByteBuffer`
does `Reading` and `Writing`. `io/stream` has the roles and `IoError`, `io` all that is made of them. A wrapper does not close its source.

## A message is asked by its id, and the later translation wins (#1776, 2026-12-27)

`Translations` of `i18n` is the one object that a program asks; its layers do `Translating`, and `GettextCatalog` is one of them. A fuzzy
or empty translation of gettext counts as missing. The plural rules of CLDR are generated as comparisons of ints
(`std/locale/internal/plurals.ok`), those of gettext are closures made by `GettextFormula`.

## An HTTP/2 connection is one object for both sides (#1775, 2026-12-27)

`Http2Connection` has the frames, the streams and the windows; what a head means is for its side (`Http2Side`): `Http2Conversation` of the
client, `Http2ServerSession` of the server. What comes is taken without waiting. What goes out is one queue with one task that writes.
A stream of the client has no task unless its body is too long to be queued at once. `FailureStatus` is the one table from an error to a
status, for HTTP/1.1, HTTP/2 and the log of requests. Older entries about `http2_reading`, `http2_sending`, `http2_receiving`,
`Http2StreamHolding` and `Http2FailureStatus` are history.

## An HTTP/1.1 connection has one buffered input, and an await needs no group (#1771, 2026-12-27)

`http/internal/http1_*` is the client's and the server's. `Http1Input` keeps what was read past a head or a body, `Http1Body` tells once
whether it was read whole, and only then the connection goes on. One awaited child is awaited plainly: its cancellation is structured
(the Book, 31.5). A response that cannot have a body ends with its head, whatever its fields say.

## An XML-RPC fault is an error, a value reads as Json (#1768, 2026-12-27)

`XmlRpcValue` is one object with the reads of `Json`. A service throws `XmlRpcError.fault` and its client throws it again; a parameter
that the service reads and does not find, or finds of another kind, is the fault -32602. `nil` and `i8` are written when a program
makes them and always read.

## robots.txt is read for one crawler, and always read (#1767, 2026-12-27)

`RobotsPolicy(text:, agent:)` keeps the rules of the groups that name the agent, or of `*`. Names are compared whole (RFC 9309), a
`User-agent` line begins a group whatever its name is, and `Crawl-delay` ends the names. Nothing in a file is an error: a crawler
goes by the lines it understands. `Redirecting` has no memory of URLs, only the limit.

## A stream of events has a heartbeat (#1764, 2026-12-27)

`EventStream` of `http/sse` sends an empty comment after 15 quiet seconds. Without it a server learns that a client has gone only
with the next event, and proxies cut the connection. It waits with `Within` over `SelectedReceiving.item()`: that one withdraws
without losing a value, `Receiving.item()` does not promise it. The end of a stream is none and not an error; the errors are
`ServerEventsError`.

## A WebSocket has one task that writes, and one error (#1761, 2026-12-27)

The session of `http/internal/websocket_session` runs two tasks, one that reads and one that writes; `send` puts its message into a
channel and waits. Not a task per message: a `FutureGroup` keeps finished children until it closes, and a `DiscardingFutureGroup`
keeps those that somebody awaited. A sender that is cancelled before its turn sends nothing, one whose message has begun does not
stop it. `WebSocketError` has a variant for each thing a program can do something about: `closed`, `violation`, `refused`,
`handshake`, `binary`. A request that opens no connection gets an HTTP answer.

## A form is a stream of parts, and its errors are those of a message (#1759, 2026-12-27)

`MultipartForm` has `next()`, so `for await` walks it, and there is no error for "the end". A part left unread is skipped: the
form owns the body, and a part is only a view of it for as long as the form stands there. The module has no error of its own:
what a client sent is an `HttpError`, what the program did wrong `InvalidState` or `InvalidArgument`. The segments of a route
are hidden; `RoutePattern.path` is what `web` needs them for.

## What a handler answers is a value the server owns (#1757, 2026-12-27)

A handler returns `Answering`: a `Response`, or a `WebSocketUpgrade`, which holds the application of the connection. An
upgrade noted on the context instead would have let handlers return `Response` alone, but then the application would belong
to the handler and end with it. `ServerPolicy` allows both protocols by default: HTTP/1.1 in the clear, ALPN over TLS.

## A cache store only stores (#1756, 2026-12-27)

- `CacheStoring` has `kept(url)`, `store(response)`, `forget(url)`; `Caching` decides what may be kept and what may answer. A
  POST marks the requests on their way to its URL as old. No revision numbers, no admission slots, no exceptions for "none".
- The rules of RFC 9111 are `http/internal/cache_rules`, over fields and times only, so they are tested without a client.
- A response is kept only when it can be used again.

## A request's conditions are asked with the version that the server has (#1755, 2026-12-27)

- `Preconditions(request).status(…)` is the one place with the rules of RFC 9110 13.2.2; `StaticFiles` uses it. It gives a status
  or none and never throws: a field that cannot be read matches nothing.
- Text of a client is `HttpError.field`, a wrong argument of the program `InvalidArgument`. No limits beside those of `Headers`,
  except the number of ranges.

## A jar is asked with a request, a cookie with a name (#1747, 2026-12-27)

- `CookieContext` is the whole question to a jar: the URL, the method and the page of another site, if there is one. A role of a
  jar takes it alone. A program's own request is first-party without a look at the public suffix list.
- What is received may hold anything but controls; what `SetCookie` writes keeps the grammar of a server.
- A field value has a character for each byte: trim its pieces with `http/internal/optional_space`, never with `trim()`.
- A saved jar is a text. Cookies that newer rules refuse are left out, a damaged text is `CookieError.saved` with the line.
- A wave is merged when its conclusion is `success`, not when the waiter has ended (part 4 was merged on a red one).

## An authorization sends the request; a proxy is a part of the client (#1745, 2026-12-27)

- `Authorizing(client, scope, authorization)` is the one decorator for credentials; `Authorization` has
  `response(request, origin)`. New schemes are objects with that role, not new clients.
- Digest keeps one challenge with its count and answers with it at once. No list of old nonces.
- `HttpClient(proxy: Proxying)`: `Proxy`, `EnvironmentProxy`, `NoProxy` (the default). The environment is never read unasked.
- `endpoints` guards the target of a request. The proxy's address is the program's choice and is not checked.

## One HTTP client, one pool, one error (#1742, 2026-12-26)

- The transport repeats a request on `ClientError.stale` when the method is idempotent and the body can be read again. It is
  under cookies, redirects and decoding. A POST goes out again only when an HTTP/2 server said that it did not read it.
- `ClientError` is what the client itself says; errors of `net`, `tls` and `http` pass unchanged. A closed client is
  `InvalidState`, a wrong policy `InvalidArgument`.
- `HttpClient(exchanging)` gives the verbs to any decorator and does not own it. Decorators stay `Exchanging` with one action.
- A policy of std has a default for every argument and one cap of its values; no all-or-none constructors.
- What a connection is made of (`http/internal/…`) is not public. `HttpTransport` is, for a TLS policy of one's own or a proxy.

## What a client accepts is asked in strings (#1741, 2026-12-26)

- `AcceptedMediaTypes`, `AcceptedCodings`, `AcceptedLanguages`, `AcceptedCharsets` have one set of actions: `quality(name)`,
  `accepts(name)`, `preferred(...names) is Maybe<string>`, `items()`, `string()`. No object for a name, no exception for "none".
- Of equal names the one named more exactly wins, then the program's order; for languages the client's order.
- An unreadable field is the client's mistake: a handler that can do without it goes on (`Compression`), one that cannot answers
  400 (`http/static`).

## The words of HTTP are one module (#1739, 2026-12-26)

- `http` has the messages and their parts; #120 stays: a head and a `Content` or a `BodyOpening` make a request, no builder.
- A field is named by a string everywhere; `HttpError` is the error of everything in the module, and a call in the wrong state is
  `InvalidState`.
- A server answers 400 to `HttpError.message` and `web` answers 413 to `HttpError.body_limit`; every other case is the handler's
  mistake, a 500. Catch the case, not the enum.
- Parts of a URL already read are passed on as parts: `RequestTarget(url: parts)`, not its text again.

## HTML is what the standard's tokenizer makes of it (#1737, 2026-12-26)

- `html` follows WHATWG 13.2.5; a difference from a browser is a bug, except in `svg` and `math`. No tree is built. The judge is
  the tokenizer part of html5lib-tests, run by hand (its files are not in the repository).
- `EscapedHtml(text)` is safe between tags and in a quoted attribute; leaving the quotes is what has to be said.
- A large constant table that few programs use is not a map: a map of 2231 names cost 5 ms at every start.

## A file is one object, named by its path (#1725, 2026-12-26)

- `File` and `Directory` of `fs` only name a place; every action opens what it needs and closes it. What stays open is an
  `OpenFile`, and only it has to be closed. No separate object for an entry, a view as text or a view as bytes.
- A path is a string or a `Path` everywhere in std where a path is asked for.
- Every failure is a `FileError` with the path. `FileFailure` makes it from a native failure; a module of std that calls the
  file natives uses it, never a message of its own.
- `File.exists()` asks what is at the path itself, so a link to nothing exists. `Directory.exists()` follows a link, because a
  link to a directory serves as one.
- `fs/path`, `fs/root` and `fs/watch` stay modules: a path needs no disk, the other two are for few programs.

## A codec reads once, and all of them refuse with one error (#1721, 2026-12-26)

- `EncodingError` of `encoding/error` is the error of every codec, with the name of the encoding and the offset. A module over
  a codec gives its own error only when it says more than that.
- Codecs in Rust are `okkama-runtime-core/src/codec.rs`; a second Base64, hex or UTF-16 is not written. The place of a fault is
  computed only after a refusal.
- Decoders are strict; `Utf8Decoded.lenient()` is the one exception, asked for by name.
- The modules of `encoding` stay apart: a program that needs UTF-8 must not load them all.

## A digest is computed by the runtime, in one module (#1720, 2026-12-26)

- `digest` has one object for an algorithm, and every state is `Hasher` of `okkama-native`: no algorithm in Okkama itself.
- Whatever takes a key belongs to `crypto` (`crypto/hmac`, `crypto/blake2`) and can check a tag; `digest` knows no secrets.

## One comparison of lines for std and the tools (#1719, 2026-12-26)

- `okkama-runtime-core/src/lines.rs` compares lines for `diff` and for `okkama fmt --check`. A second one is not written.
- A diff is a shortest one up to 1024 changes in one stretch, then a good one: time is to grow with the change, not with its
  square. No limits on the size of a text.
- The output is what `git apply` takes; where a block can stand in several places, the least indent decides.

## A value is shown by one walk of the runtime (#1717, 2026-12-26)

- `Dump` asks for the whole text at once. The walk reads the core's words in place and no more of them than it shows; parts
  of a value never travel to Okkama as `any`.
- One rule of layout: what fits in 80 columns is on one line. `string()` and `line()` differ in nothing else.
- `data_dump` stays the primitive of #965: literals of scalars, enums, arrays and maps; an object is refused and the message
  names `Dump`. An enum with data is an enum: it is shown when what it carries can be.
- Test reports keep their own form (`Point(x: 1)`, as the source writes it, #756).

## Database rows belong to who reads them (#1715, 2026-12-26)

- `Query.rows()` is `async`: the statement runs at the call, and `DbRows` keeps its cursor in a field. An `Atomic` names and
  does not own (#1665), so a cursor opened later inside `DbRows` closed with the scope that opened it.
- One task reads the rows: another that asks meanwhile gets `DbError.busy` and does not close them.
- The page of rows (`db/internal/page.ok`) is the one form in which a driver hands rows over; `Row` reads it in place.
- One `DbError` for every database. What the database refuses is `failed`; Okkama's own rule, one user of a connection, is
  `busy`.

## CSV is parsed by the runtime again (#1714, 2026-12-25)

One parser in `sparrow-core/src/csv.rs` serves texts, bytes and streams; a table holds the text and the bounds of its fields.
It replaces the Okkama scanners of #13 (2026-11-22 below), which were within 1.5× of the native code of the time and take five
times as long as this parser; the fastest form found in Okkama since is 2.7× of it on quoted fields. The owner confirmed the
native parser on 2026-12-25; the 1.5× rule of #13 stands for the other formats. Numbers and the API:
[the std revision log](../std-revision-log.md).

## A certificate is its bytes (#1712, 2026-12-25)

- No decoded record travels between Okkama and the runtime: every question gives the DER and the runtime reads it again,
  about 1.5 µs. The JSON snapshot that did travel took 6 µs to read back at each question.
- A check of a chain reads of a root only its subject until some certificate names it. A root that nobody names cannot change
  the path or the reason of a refusal; the test `unrelated_roots_do_not_change_the_answer` holds it.
- `runtime/x509` has one native with an effect, `system_certificates`; the others compute, and `once let` may keep them
  (`analysis/once.rs` `EFFECTFUL_NATIVES`).
- `CertificateError.invalid_chain(rule)` carries the rule of #1299 itself, so a program can print it.

## A cipher keeps its nonce, a key its algorithm (#1711, 2026-12-25)

- `AesGcm(key)` draws a nonce for every message and puts it in front; `AesGcm(key, nonce)` is for protocols and adds nothing.
- `JwtKey` derives the algorithm from the key, so neither a token nor the caller can contradict it.
- One `SecureHash`, one `CryptoError`, one `JwtError`; wrong arguments are `InvalidArgument`, a closed secret `InvalidState`.

## A setting is a dotted name and its source a string (#1709, 2026-12-25)

- `Settings` layers any `SettingSource`, the later wins with all values of a key. The plain read requires, `maybe(name)` does
  not: the words of `json` and `toml` (`int`, `text`, `boolean`, `list`, `get`, `maybe`).
- No kinds of sources, no key objects, no limits on a program's own configuration. JSON `null` is no setting.

## Inflating is zlib-rs, deflating miniz_oxide; a codec's phase is the runtime's (#1708, 2026-12-25)

- `okkama-runtime-core/src/native/compression.rs`. zlib-rs inflates 1.5 to 3 times as fast; at level 6 it deflates as fast as
  miniz_oxide and writes a fifth more. Both keep their engines in a pool for the thread (#943).
- The output of a step is one byte past the limit at most, so a bomb is refused without being unpacked.
- `Coded { codec, phase }` answers `invalid_state` after `finish` or a failure, for every format; std only translates it.
- `Stage::Between` (gzip) and `between` (zstd) wait for a next stream; bytes too few to tell are held and go to the
  remainder at the end.

## A patch follows the documentation, and does not change a type (#1845, #1881; 0.12.8)

- `TerminalSession.move` counts from 1, as it always said; 0 stays the first row and column.
- A missing field of a form stays a 500 in 0.12. `form()` answers a plain `QueryParameters`, and telling the client's mistake from the
  service's needs another type: that is 0.13 (#1858).

## What a peer sends is read, what we send is strict (#1774, #1817, #1818, #1822; 0.12.7)

- A 1xx, 204 or 304 response ends with its head whatever its fields say, and the writer still refuses to send a framing field
  on 1xx and 204 (`Http1OutgoingFraming`).
- SMTP, IMAP, Maildir and mbox: what other programs write is read; what Okkama writes did not change. Letters that Okkama does not
  know stay where they are.

## A log goes on after a failure (#1786, #1787; 0.12.7)

A failed write is an error of that write. `RotatingLogFile` keeps no failure; `LogQueueState` counts the record as dropped and
keeps the first failure for the next `drain()`, which throws it once. Only a cancelled worker closes the queue.

## A computed operand has an owner until the instruction that takes it (#1753, 2026-12-27; 0.12.6)

- An operand that a call made is free: the callee adopts it, and dies with it. While later operands were computed nobody
  owned it, so one that read it from an `Atomic` adopted it and destroyed it. `BodyLowerer::waiting`, `wait` and `wait_over`
  (lowering/body/calls.rs) give it a region of its own, whose close keeps the value and sets it free just before the call.
  The time of its end does not change.
- Only where it can matter: a temporary of a type that may own something, before an operand that calls something. A
  constructor or a native without arguments reaches nothing. In the bench programs 1 of 14 changes.
- `Cleanup::argument` marks the region: call results and temporaries of the later operands belong to the scope around it.

## The framing of a chunked body is bounded by its data (#1772, 2026-12-27; 0.12.6)

A chunk may cost 16 bytes and twice its data; what is over that adds up to `head_bytes` at most (the rule of Go's `net/http`).
A sum over the whole body ended every long stream. The writer has no bound: its chunk lines are its own.

## A scope owns its result while its defers run (#1752, 2026-12-27; 0.12.5)

- `return made();` binds nothing, so its value was only tracked (free) while the defers of the scope ran. A deferred call
  that reached it through an `Atomic` adopted it and destroyed it. `exit_from` (lowering/body/scopes.rs) now adopts the
  payload into the scope's region before the first defer, as a `let` would; the close keeps it and sets it free, and the
  next scope out adopts it again if it has defers. It is the lowering's half of #1253, which covers the destroys of a close.
- `Caching` (#1749): one flight for a request, and whoever needs the body reads it on, in a spawned step that a cancelled
  waiter does not cancel (it waits for an `Event`, not for the step). A `FutureGroup` kept for the steps would hold each
  finished one until it closes; `spawn` does not.

## The roots of macOS come from the system itself (#1713, 2026-12-26)

- `SSL_CERT_FILE` and `SSL_CERT_DIR` first, then `SecTrustCopyAnchorCertificates`, then the files. The keychain file is read
  five times faster, but it holds one certificate more than the system gives as trusted.
- The answer is kept for the process: the system takes about 50 ms to give it. A program sees a root added later when it starts
  again.
- Roots added by the user or an administrator, and distrust settings, are not read.

## A group is for work that runs beside its caller (#1684, 2026-12-25)

A future that is only awaited is awaited, not started in a `FutureGroup` first. The group makes it a task: if it fails
in the turn its awaiter is cancelled, nobody takes the failure and the run ends with it. A plain `await` cancels and
drains what it waits for.

## Sets and counts: map keys by default, `Linear…` for the rest (#1702, 2026-12-25)

- `OrderedSet` and `Frequencies` need a T that can be a map key; `LinearSet` and `LinearFrequencies` take any T with
  equality. A quietly linear set was the slowest thing in `collections`.
- A view takes each position of its source once and never reads past the last item it gives (#1700, #1704).
- The runtime compares the natural keys of `Ranked`, `Descending` and `Keys` itself (#1707), nested in any way up to eight of them
  (`key_parts` in `intrinsics.rs`). One key with an `order` of its own, and the actions run. Since #1932 no name is part of that.

## A slice of a buffer is a view from a quarter of its room (#1703, 2026-12-25)

- A new buffer has two to four times the room of what it holds. With the rule of the half the first `drop(1)` after a copy
  copied again, and so did the next `+`: a queue was quadratic. A slice of a flat array keeps the rule of the half.
- The price: a slice of a buffer may keep alive up to four times what it holds.

## A map builder answers reads until it grows (#1698, 2026-12-25)

- `map.get`, `map.has`, `map.len` and `map.lookup` take an `mbuilder`: any number of them before the one use that grows
  it, none after (`check_builders`). `keys()`, `values()`, a capture, a `defer` or a `spawn` keep the copying `+`.
- The entries of a step are all computed before the first is put. Values that may hold a resource are not read in place.
- A literal of several entries stays in a builder only with constant keys: a repeated key must fail (#954, #1697).

## A packed byte array may be a view (#1690, 2026-12-25)

- `PACKED | SHARED`: word 1 is the address of the first byte, word 2 the storage, which is a flat byte array or a byte
  buffer (`PACKED | BUFFER`), never a view. Read bytes through `Heap::bytes`; `array + 8` is right only for an array just
  made flat.
- Buffers follow the rules of strings (from 256 bytes, the added part at most half, the mark spent); slices those of arrays
  (at least half of the storage, a quarter of a buffer's room since #1703) from 64 bytes. No room in front: prepending bytes copies.
- The price is one bit tested at each byte read: 0.07 ns in the tightest loop. Accepted; arrays pay the same.
- `pin_bytes` pins the block of the storage.

## A reader that names a place finds it only when asked (#1687, #1689, 2026-12-25)

- The pointer of a `Json` or a `Cbor` is a search of the document. Reads keep the root and the names and never search;
  errors and `pointer()` do.
- `cbor` has the names of `json`: `missing`, `duplicate_key` and `duplicate_key_at`, `list`, reads by key.

## Whole division is `(a / b).int()`, and the compiler makes it one operation (#1686, 2026-12-25)

- No new operator: the spelling says what it does. Since #1909 a quotient with a name that is only asked for its whole part is the same one
  operation (`ir/quotients.rs`); anything else that reads it keeps the `rat`.
- A zero divisor is the `Division by zero` of `rat.new`, at the division.

## A calendar unit is one object that is found by date and walks its parts (#1685, 2026-12-25)

- `Year`, `Month`, `Week`, `IsoWeek`; no separate object for the dates or the rows of a month. Their only error is
  `InvalidDate` of `time/date`. Everything else: `docs/std-revision-log.md`.

## Errors of the async constructors, and futures one by one (#1679, 2026-12-25)

- The runtime throws std's `InvalidArgument.because(reason)` and `InvalidState.because(reason)` where no program tells the
  cases apart; an enum of its own stays for what programs catch (`ChannelClosed`, `NoFutures`, `TimedOut`).
- Collectors take `...Future<T>` or a named `Sequencing`; `AllFutures.results()` is `@T`, without an adapter object.
- Everything else: `docs/std-revision-log.md`.

## An idiom is quoted, not retold (#1730, 2026-12-26)

- The accepted text of an idiom is kept byte for byte under its hash. What we add (trigger, question, limit, example) stands
  before it and is marked as derived. The catalogue is changed in its own repository, then refreshed here.
- The catalogue is MIT, this repository GPL-3.0-only: the notice stays with the records and in `THIRD-PARTY-NOTICES`.
- `init --check` compares the whole generated text, not only the version, because builds of one version differ.

## A long guide of `okkama agents` is read in steps; a review is read-only (#1736, 2026-12-26; owner's decision)

- No implicit paging and no second copy: `okkama agents NAME` still prints the whole guide, and the index, the sections
  and the steps are cut out of the same text by its headings (those in code fences are not headings). A heading without a
  printed number has its place as the number; section 0 is everything before section 1. A number is not a checklist ID:
  `design 2` is a section, `design AD-02` the section that holds the checklist. Names and IDs stay the usual commands.
- A step prints at most 24 KiB with its navigation, because common tools show 30 000 bytes; a section is never cut, one
  that is too long goes by its parts, evenly.
- A request to review, explain, compare or evaluate never permits edits or running the project. `check`, `lint` and
  `fmt --check` only read; `blade check` and `blade test` run `[[generate]]` steps first, so they are not for a review.
- `accessor` is a question. Lint sees a returned field; whether a client has taken over a rule shows only at the call. No
  list of permitted names, no automatic rewrite. Exit statuses did not change.
- The evaluation keeps version 0.2 and its scales; a clarification raises the revision (0.2.1), named in the results and
  in the JSON.

## What `okkama agents` says is checked against the toolchain and the accepted idioms (#1680, 2026-12-25)

- The guides describe the toolchain of this build. Where an accepted idiom (okkama-idioms) and the draft style guide
  differ, the idiom wins; the style guide stays a draft until the owner reviews it.
- Checklists are read out of the guides' Markdown (`### Checklist ID · Title`, one per `## ` section); there is no
  second list of IDs.

## Spins under a CPU quota take what the work leaves (#1672, 2026-12-25)

- `sparrow-core/src/spin.rs` is the one rule of when and how a thread spins, for the scheduler (`wait_tokio`) and the
  SQLite worker (`next_job`, `spin_for`). `Mode`: never with one CPU (#1666), freely without a quota (#1669), and
  `Within(Quota)` when `available_parallelism` is below the affinity, which is how a cgroup's `cpu.max` shows itself.
- `Quota`: in each 100 ms spins may take 0.9 of the process's share less the work of the period before. Work is the
  process's CPU time without its spins. A share is the quota divided by the processes of a `Prefork` (`OKKAMA_WORKERS`).
- Measured with a quota of 2 CPUs on 4 cores, a blog page with SQLite, requests/s for the rule, a free spin and no spin:
  one connection 4000-4600, 4000-4120, 2100-2360; 8 connections 4230-4280, 3540-3630, 3610; 60 connections 3600-3690,
  2960-3060, 3220. Throttled periods in a run: 1, 62-65, 0. Not measured: `Prefork` under a quota.
- Rejected: no spin under a quota (half the speed for one client).

## Lint reads what was written, in a module's files, as far as they parse (#1640, #1641, #1642, 2026-12-25)

- A default value that a call leaves out is expanded into the call's THIR, and the call marks it (`defaulted`). Whoever
  asks about the source, lint rules and editor symbols, skips marked arguments; whoever asks about the program
  (lowering, flow, ownership) sees them. The default itself is a body of `Registry.param_defaults`, checked once.
- A file with syntax errors keeps the findings of the declarations without damage: lint rules, `missing-docs` and
  check's warnings. Analysis errors stay hidden, since a missing declaration causes false ones, and nothing that counts
  uses reports a name that the damaged part may use. The file is still not `parsed`: no symbols are given for it.
- `okkama lint` finds a module's files with the language server's `source_set`, so both see the same module.

## A project's own generator is built, and its map says what it was read from (#1625, 2026-12-25)

- Blade builds it to `target/blade-generator-N.spb` and runs that; the digest of the files in `.spb.map` is part of the
  step's signature, as for a build. A std generator still runs from source: its modules are the toolchain's part.

## Bytecode limits are errors (#1630, 2026-12-25)

- Codegen checks every table and span against its index width once, after `ir::verify` (`check_limits`), instead of a
  check at each `as u32`: a program past a limit is refused with the table's name, never cut.

## A server in several processes: `Prefork` of `std/web/app` (#1670, 2026-12-25; the owner)

- The owner's decision: how many processes serve is a setting of the application, given to `WebApplication` beside its
  routes. The command is the language's, and neither its options nor its help know about server processes. An earlier
  form, `okkama exec --processes N` (2026-12-24, never released), was removed for that reason.
- `listen()` in the first process calls `prefork_supervise`, which starts this process's own command line again N times
  (`prefork::enter` notes it, for `okkama run`, `okkama exec` and `sparrow`; a test run cannot start workers). Not
  `fork(2)`: the JIT, Tokio and SQLite have threads. A worker is known by `OKKAMA_WORKER` and by being the child of
  `OKKAMA_SUPERVISOR`, so nothing on the command line differs. `sparrow-core/src/prefork.rs`.
- The signals are the program's (`AppStopping`): the first one ends as `prefork_stop`, a second one ends the first process,
  and workers that were already told to finish then end at once.
- The supervisor is a thread of the first process. It binds each address once, accepts, and passes each connection (`SCM_RIGHTS`) to the
  worker with the fewest open; at most two wait in a worker until its program takes them, and those of a worker that ends
  first go to another. Rejected: whoever has asked for the longest (just after the start the one warm worker asks again
  before the others and gets most of a burst). Rejected with numbers: every worker accepts from the shared listener (4
  workers, 8 kept connections: one worker took all, 4450 requests/s against 11160); `SO_REUSEPORT` (uneven with few
  connections, not balanced on macOS, loses a dead worker's queue; the same speed at 60 connections).
- A worker's stdin is its socket to the supervisor, so no descriptor needs unsafe code and none is inherited further.
  Its end is how a worker learns of the supervisor's death, SIGKILL included.
- Bounds: at most 4 processes per CPU; a place starts its next process after the last one is reaped; a process with
  `OKKAMA_WORKER` in its environment cannot start workers; 10 young deaths of a place in a row stop everything; 30 s to stop.
- In a worker a second SIGTERM does not end the process (`signal::keep`): systemd signals the whole group, and the
  supervisor signals too. stderr is written in pieces of whole lines up to 4096 bytes (`log::share_destination`).
- Not Go's scheduler: tasks on several cores over one heap contradict ASYNC.COOPERATIVE-WAKE, and `Atomic`, handles, the
  collector and the JIT assume one thread. Next step, if memory matters: isolated VM threads that share the code.

## A spin offers its CPU (#1669, 2026-12-24)

- `Spin` (`spin.rs` since #1672) is the one spin of the scheduler (`wait_tokio`) and the SQLite worker (`next_job`, `spin_for`): still at most
  50 µs, and every 64 turns `sched_yield`. On a free CPU it returns at once; on a busy one the thread with work runs.
  When to spin at all stayed as #1666 left it; since #1672 see above.
- Measured in a container: a blog page with SQLite, 4 CPUs, 60 connections. Four processes 6200 -> 16500 requests/s, two
  6800 -> 8300, one process and one connection unchanged within noise. No spin at all: 13100, and half the speed for one
  connection.
- Rejected with numbers: the worker spins only when the scheduler was waiting as it answered, or only for a lone request
  (13000 and 13000 for four processes, 5-15% slower for one process with 4 or more connections); end the spin when the
  yield took 5 µs or more (no better than the plain yield).
- Left as it is: a spin still uses a CPU nobody else wants. Under a CPU quota that was not free: #1672.

## A busy scheduler gives sockets and timers their turn (#1667, 2026-12-24)

- `schedule_until` calls `Runtime::look` between frames: when the reactor has not been turned for `REACTOR_AT_LEAST`
  (1 ms), turn it once without blocking and fire the due timers. Before, only `wait_external` did, when nothing was ready.
- `io::Looks` decides how many frames pass between two looks at the clock: up to 64 while frames are short, one while
  they are long. A frame is never interrupted, so the bound is 1 ms and a frame, or up to 64 frames once when they
  turn long.
- Frames woken by a look go to the back of `ready`: the order of ready frames is unchanged. The end of the program
  keeps its rule (#1391, #1411): a given-up task's frame that a timer wakes is skipped as before.
- All builds. Without the host there is only the timers' part; on wasm32 a look never skips time.

## A pool's connection belongs to a task of the pool (#1665, 2026-12-24)

- Each connection of `DbPoolState` has a `DbKeeper`: a task in the pool's `DiscardingFutureGroup` that receives the
  acquisition through a channel (a fresh message moves into its frame), keeps it, runs the lease's `reset()` after
  `close()` and closes the connection. Before, `records` and `idle`, both `Atomic`, only named the connections
  (Bible 11), and the lease carried them to the caller's scope.
- Nothing that outlives a lease's scope is started for it: the reset ran as a detached task, which took the whole lease
  to the root until the program ended (Bible 20.9, unchanged). That is also what kept SQLite's connections open.
- The keeper reaches only its own state and the connection, never the pool, the connector or the clock (as #1309, #1313):
  the request's task opens the connection, the pool reads the keeper's state and passes it times.
- `close()` of a lease gives its permit back at once. The maximum still holds: a request that finds every connection
  made and none idle waits for one that is being reset or closed.
- Public API unchanged for `DbPool`, `DbPreparedPool`, `PoolOptions`, `PoolSnapshot`, `DbChecking` and the lease. Gone
  from `DbPoolState` ("used inside db/pool"): `forget`, `discard`, `join`, `retire`, `recycle`, `close_physical`.
  `PooledConnection.reset()` now only resets; its answer decides whether the connection is used again.

## No spin with one CPU (#1666, 2026-12-24)

- One rule (`io::spins()`, since #1672 `spin.rs` `Mode`) for the scheduler and the SQLite worker: spin only
  when the process may use more than one CPU. It narrows #1447's and #7's "keep both 50 µs spins" to those machines,
  where they stay as they were (with four CPUs a query is about 2.5 times faster with them); worker-first stands.
- 0.12.3 counts the CPUs of the process's affinity, not of its cgroup quota (2026-12-25, found by the release A/B): under
  `docker --cpus 1` on several CPUs the two threads do run at once, and a query without the spin took 1.55 times as
  long. Develop gives such a quota the budget of #1672 (`Mode::Within`, #1706).
- `SPARROW_CORE_SPIN` overrides it for measurements and tests.

## The VM thread takes the largest stack the system grants (#1664, 2026-12-24)

- `vm_thread::spawn` asks for `STACK_BYTES` and, refused, for a half of it, down to 16 MiB. Linux's heuristic overcommit
  refuses a private writable mapping larger than RAM and swap together, so 1 GiB stopped every program on a small server.
- Every run takes its limit from `stack_bytes()`, the size its thread has: "Stack overflow" stays a failure of the
  program at a smaller depth. `STACK_BYTES` is only the size asked for first; on a thread `spawn` did not start,
  `stack_bytes()` is `STACK_BYTES`, as before.
- Not `MAP_NORESERVE` on a stack of our own: it needs a raw pthread instead of std's thread, strict overcommit ignores
  it, and a machine that refuses 1 GiB cannot fill it: deep recursion would meet the OOM killer, not the limit.

## A full-stack web framework is a separate package, never std (owner 2026-12-23)

A framework of Laravel's class (models, validation, auth, queues, scheduler, CLI generator) lives in its own
package repository. std keeps the foundation (`web/*`, `http/*`, `db/*`, `template2`, `representation`) and gains
only missing primitives, each by ticket. The model to follow (Elegant Objects/DDD lineage versus Laravel) is
still open; the 2026-12-23 survey is in the session report, not here.

## A keyed variant's key lives in its internal name (#1643, 2026-12-20, Claude)

Stack traces and lowering diagnostics show only function symbols, also from a built `.spb` without its map.
The key as written is encoded into the symbol (`at$key$N$KEY`, restricted to `[A-Za-z0-9_$]`) and decoded by
`failure::frame_name`, instead of a display-name field in the bytecode: no format change, and every renderer
already goes through `frame_name`. The index stays in the name, so variants are distinct whatever their keys read.
A key longer than 60 characters is shortened in the name (the index keeps it unique). Developer dumps
(`SPARROW_CORE_STATS`, compile and register profiles, `okkama ir`) keep the raw symbol: they are
machine-read, tab- or `key=value`-separated, and must match the IR.

## Idiom lint: notes only, idiom pages from one table, generated files skipped (#1632, 2026-12-20, Claude)

Heuristic idiom rules are notes (exit status 0) until held-out evidence and the owner say otherwise; their
thresholds are sampling choices, not language rules. A rule's idiom page comes from `ide::rule_doc`, shared by
CLI and LSP. Generated files are recognised by Blade's whole first-line mark only (no knowledge of template2)
and get no lint finding; their errors still show. keyed-forwarding targets only ordinary public actions of
public objects, through a field or an argument-less construction, with transparent coercions only.

## Generated-module lookup stays outside std (#1628 review, 2026-12-20)

FileLoader skips generated-module lookup for std importers and candidates. Each compilation or LSP snapshot
caches package roots by directory (including misses), generated-directory existence by package, and canonical
paths. Only packages with `target/generated` participate; virtual editor modules also make that directory
available for their snapshot. The LSP constructs a fresh loader after collecting overlays, so filesystem
lookup caches do not survive editor updates. Canonicalize std once when configuring the loader.

## Two template engines in std: `template` (Mustache) and `template2` (generated) (owner 2026-12-20)

Templates must not take Json built by hand in a controller. `template2` is a generator, run by Blade build hooks
(#1621), that turns templates in the syntax of Mojolicious (`%` lines and `<%= %>`) with Okkama code and expressions
into ordinary Okkama modules, so the compiler checks them; the compiler knows nothing about templates (#1622). No raw
output syntax: a value of type `Html` is written as it is, a string is always escaped by context. `template` keeps its
Mustache syntax and is fixed for ordinary pages (#1623). Both stay for now; one may be removed later.

## Found bugs are 0.12.x hotfixes from main (owner 2026-12-23)

Every found bug whose fix changes neither the language nor the public std API goes from main into the current 0.12.x
patch (an unreleased patch branch takes it; otherwise the next patch), then main merges into develop. A fix that needs
a new parameter, type or language rule is not a hotfix: it goes to the minor line, and to the owner when a contract
changes. First applied to #1650–#1652 in 0.12.2.

## Recursive checker frames stay small (2026-12-19, Claude)

- A chain as deep as the tree budget (128 links) must pass every phase on a 2 MiB stack in a debug build
  (parser_robustness). The recursive path of a node keeps only the call on its child; the rest goes out of line
  with `#[inline(never)]`: `Checker::index` → `index_checked`, and the heavy arms of `Flow::expr_inner`
  (`flow_if`, `flow_match`, `flow_try`, `flow_loop`, `flow_for`, `flow_functional`, `flow_call`, `flow_index`).
  New arms of a recursive `match` follow the same rule; the parser did it in #1614.

## `in` asks the right operand; builtins are expanded in analysis (#1568, 2026-12-19)

- Arrays, int ranges and maps are expanded in analysis into `contains`, two bound comparisons and `has`, so lowering
  has no membership path; a range is never iterated or built, and a constant array literal on the right is compared
  element by element without an array.
- Objects answer only through a declared `Membership<T>`: no iteration fallback, no structural match. `Set<T>` does not
  include `Membership<T>` (the design keeps roles without inheritance), so a `Set<T>` reference gets a hint instead.
- `in` is contextual, only in operator position, so existing names `in` keep working; there is no `not in`.
- A reversed range keeps failing at construction, as before; membership adds no new range rule.

## Brackets in match patterns always describe structure (#1601, 2026-12-19)

Owner's accepted design (2026-12-18, spec in the ticket's scratchpad): lookup must never decide whether `[x, y]`
compares or binds. The breaking change is explicit: compare an existing array through `case expected`, or use an
explicit `==` guard at that point in arm order. Unsupported computations carry both migration forms. Rest is one
contiguous span, not a search; at most one per array level. There is no per-item `let`.

Implementation choices: reuse payload-pattern checking and array slice semantics, with a separate parser boundary;
keep structural rows on the original subject so both array-in-variant and variant-in-array preserve their tests.
Coverage partitions lengths at `2 * greatest fixed width + 1`, beyond prefix/suffix overlap, and keeps item tests
rather than inferring coverage from lengths alone; expansion is bounded by the existing complexity check. Ignored
and unused rests do not materialize; used rests share one extraction and cleanup scope across guard and body.
#1572 alternatives and #1591 aliases are not introduced by this change; their existing restrictions remain.

## Array selection checks precede construction (#1599, 2026-12-19)

Accepted owner design (2026-12-18): arrays only, preserve order, repetitions and element types; one range or a list
always returns an array. `#` binds lexically to the nearest subscript receiver, including through anonymous actions,
but the selection's own fallback is outside its scope. No negative indexing or string/map extension.
Both explicit bounds of a range run before checking that selector; the first miss skips later selectors. This fixes
the observable side-effect boundary without rolling anything back. Fallback handles bounds only, never unrelated
throws, arithmetic or allocation failures. All checks precede building, so no partial result escapes. Inclusive ends
are validated before adding one; total output size is checked against 4,294,967,295 before allocation.
Flat guarded statements avoid stack growth from nested checks and add no loop around user expressions (`last`/`next`
keep their written targets). A single range reuses `ArraySlice`; multiple selectors share the existing builder,
without materialized indices, temporary segment arrays or concatenations. This does not promise one heap allocation.

## `$` shorthand is scoped to resolved collection `map`/`filter` (#1570, 2026-12-19)

Owner decision of 2026-12-18 supersedes the provisional `_` syntax and wider operation list. Each body must use its
own element; a nested shorthand binds only inside its argument, leaving its receiver in the outer scope. Name the
outer parameter when both levels are needed. Real user methods take priority even on `Iterating<T>`, so spelling
alone cannot introduce a scope. Typed maps keep two explicit bindings; no implicit key, value or pair is selected.
The hidden binding is named `$`, which source identifiers cannot spell, and is resolved through the existing
functional checker before lowering. This preserves eager shapes, type rules and runtime work without an optimizer.
Standalone `_` is deliberately no longer a variable/parameter name; migrate to a named binding, retaining patterns
and `_name`. Regex dollars keep their lexical meaning. `$` is a primary expression, so operator precedence is unchanged.

## Collection metaoperators are written in brackets: `[+] xs` (#1661, owner 2026-12-24)

Raku-style bracketed prefix notation, final: `[+] [-] [*] [/] [%] [&] [|] [^] [<] [<=] [>] [>=]`. Supersedes the
spelling of #1619 (`@+ xs`, next entry); the semantics of #1571, precedence, the lazy `else` and the AST
(`ExprKind::Reduce`) stay. No alias, flag or deprecation period: `@+ xs` and `xs[+]` are errors with a quick fix. Not
Raku's full reduction: no new operators, operator values, implicit identities or other spellings.

- The parser decides by three tokens at `unary()`, where a prefix expression may begin: `[`, an operator alone, `]`
  (four for a split `[< =]`, only to refuse it). No program was valid with such brackets, so nothing is reinterpreted:
  `[-1]`, `[-x]`, `[in]`, patterns, maps, indexing and selections never reach that rule. The lexer is unchanged; `[/]`
  is no regex, because a regex needs its letter (`m/…/`) or `=~` before it.
- The brackets and the operator are one unit: a space, line break or comment inside is an error.
- The fix of `@+` replaces only the operator. The fix of `xs[+]` keeps comments and adds parentheses only before a
  further postfix form. No fix where it would be a guess: `a [+] b` (something is missing before the brackets) or a
  comment inside them.
- `op_span` stays the operator token inside the brackets, so runtime error positions keep their meaning.

## Collection operators are prefix metaoperators: `@+ xs` (#1619, owner 2026-12-19)

Superseded in spelling by the entry above (#1661); kept as history.

Supersedes the postfix syntax of the next entry; its semantics stay. Owner's final design: `@+ @- @* @/ @% @& @|
@^ @< @<= @> @>=` are unary prefix operators (`@` and the operator adjacent, one unit), postfix forms bind tighter,
`else` applies to the reduction. `xs[op]` is a parse error with a quick fix, no alias. Released as 0.12.1, which
replaces 0.12.0. The parser builds the same `ExprKind::Reduce`; analysis and lowering are unchanged. At the operand's
top level the parser sets `confirm_condition`, so an index fallback does not take the reduction's `else`.

## Postfix folds seed from the first element, comparisons retain the previous one (#1571, 2026-12-19)

Owner's approved #1571 design: postfix `[op]` only; an explicit seed keeps `.reduce(seed) -> …`, and operators do
not become values. Flat arrays and integer ranges only; maps require a projection, nesting requires explicit
row-wise processing. The unseeded result is `Maybe<T>`, never an invented identity. Each ordinary binary operator
must close over the element type, so integer division is refused rather than promoting the accumulator to `rat`.
Ordering uses adjacent pairs and a strict bool, vacuously true for zero pairs, stopping at the first failed pair.

Implementation choice in the existing follow-up: `ReduceFirst`/`AllAdjacent` share collection traversal but seed
before its loop. This avoids wrapping/unwrapping `Maybe` at every step, needs no dummy value of the element type,
and leaves empty/singleton behavior explicit. Lowering checks emptiness before reading the seed, returns none/true
for empty input and wraps the completed fold once. The source is evaluated once and ranges remain bounds-based;
side effects and error propagation follow the ordinary operator path. An `else` is a Maybe fallback after a fold,
not an index fallback and not an operator-error handler. Type checks still run for empty/singleton inputs.

## Two gc-stress files get a timeout scale, not smaller data (#1613, 2026-12-19)

`t/op/split-while.ok` check 17 (a 99 999-element prefix: "a loop, not a deep stack") and `t/lang/recursive-keys.ok`
checks 12–13 spend over 98% of their time in full collections at every safepoint under `sparrow-gc-stress`; doubling
the data doubles the collections and quadruples the GC reads, and without stress they finish in 0.04–0.11 s. Debug
stress takes 426 s and 90 s, release 35 s and 11 s. The data size is what the checks prove, so `tools/t/run.py` scales
the stress timeout for these two files (×20, ×5) instead of shrinking them. Measurements: `tools/t/1613.md`.

## `uses` delegation becomes an ordinary body in analysis (#1586, 2026-12-19)

- Desugared in analysis into an ordinary body, not a lowering path: parity with the handwritten forward is by
  construction, no optimizer pass involved.
- Builtin targets are allowed (`size() is int uses items;` over `@T`): the design limits the receiver to a direct field,
  not to object types. Builtin actions have no parameter names, so only types, order, result and `async` are compared.
- "No action with this name" is reported as a signature mismatch with `actual no action with this name`, so the one
  message shape covers missing, inaccessible and mismatched targets.
- fmt keeps consecutive delegations in one group, as in the design's examples; a body or another member kind starts a
  new group.

## `[E...]` is expanded in analysis, payload-free enums only (#1602, 2026-12-19)

Owner's spec (comment on #1602) and word (2026-12-18, «только там», «не переборщи»): only payload-free enums, only
inside an array literal, nothing more. My choices within it: error enums count (their cases carry no payloads); the
cases join as they are, as any spread (#1600), so `@any` needs them written out; a guarded spread lowers through the
existing guarded builder with the cases pushed in its branch (a spread of a literal array is appended part by part),
not one guard per case and not an intermediate array.

## Interval patterns compare constant bounds; coverage is symbolic (#1603, 2026-12-19)

Owner's accepted design (comment on #1603): five forms on int, char and byte; constant bounds of the exact type; empty
and reversed intervals refused; overlaps legal; full coverage and missing witnesses. My choices within it: a closed
range is an interval only over an int, char or byte subject, elsewhere it keeps `==`; open forms parse only in a case
pattern; a bound is evaluated by the module `const` evaluator, so whatever a `const` may hold is a bound; constant
scalar value patterns are folded as well, so `case byte(127)` counts toward coverage beside intervals; the missing
value is named only for matches with intervals, the older "cannot cover every value" stays for plain literal matches.
After Codex's review: an `if` right after `a..` in a case pattern starts the guard, so an `if` expression as the
upper bound of a range value needs parentheses (a range subject with such a bound is the only form that changed);
`byte(0)` and other constant scalars are accepted in payload fields; an unreachable interval or literal names the
earlier unguarded cases that overlap it, in the message (diagnostics carry no related spans).

## A spread in an array literal adds elements as they are (#1600, 2026-12-18)

Spec of #1600: the elements of an array or variadic binding, one level, each source once, a guard over the whole
spread. My choices within it: no conversion at a spread, as for a variadic argument (#970), so an `@int` spread into
an `@float` or `@any` literal is an error rather than a boxing; a string is not iterable here and the error writes
`s.characters()...`; a map literal still takes no spread. The literal is one builder (`BuilderAppend`), never a
concatenation.

## A regex case is a guarded wildcard built in analysis (#1580, 2026-12-18)

Owner's spec (comment on #1580): `case m/P/ if g` is `case _ if subject =~ m/P/ && g` over the subject evaluated once,
resolved by the end of analysis. My choices within it: the lexer starts a regex only at `m/` or `m{` right after `case`
(a name `m` divided there needs a space, as `qw` does); the regex stands alone in its case (no lists, so no ambiguity
about which groups exist); a name subject is read again as an explicit guard would read it, any other subject goes
into a hidden local; an unnamed group is refused rather than ignored.

## A let exit ends only a whole `let`; any other `else` stays a value (#1605, 2026-12-18)

An exit after `else` belongs to the `let` statement, not to the expression: the parser accepts it only at the depth of
the `let`'s value, so `(m else return 0) + 1`, `f(m else next)`, `[m else next]` and a rebind keep the value-only
fallback rule (`throw`/`panic` still work everywhere). A source of a `let` exit is a `Maybe`, or an index or key read
as the whole value; the exit is checked as the standalone statement and lowered as the `none` arm of the same match, so
nested `Maybe`s unwrap one layer and the IR equals the explicit match. Decided by me (ticket without an owner comment).

## `.case` is parsed only in match patterns and resolved only from the expected type (#1607, 2026-12-18)

The owner's phase 1 limits the shorthand to match patterns, so the parser accepts `.name` only while it reads a
case's patterns; every other place is a syntax error with the qualified spelling as the fix, which keeps phase 2
open. Resolution never searches: the enum is the subject's type or the payload field's after substitution, and
the resolved pattern is the qualified one, so coverage, duplicates and the IR are shared.

## `if let` is a match built in analysis (#1604, 2026-12-18)

The accepted design asks for front-end sugar with no new lowering. The checker synthesizes the AST of
`match source { case Maybe.some(name) { … } case Maybe.none { … } }` and checks it with `variant_match`, so binding,
shadowing, coverage and ownership are the match's own and the THIR and IR are identical. `Maybe` cannot be redeclared
("the name of a system enum"), so the synthesized `Maybe.…` patterns always resolve. The printer shows `binding=` only
on an `if let`, keeping every other tree unchanged.

## A runs cursor hands its lookahead to the next cursor (#1590, 2026-12-18)

Finishing a run must read the first item of the next one. `GroupedRunsCursor` carries that item and its key into its
successor instead of keeping a back reference or re-reading the source: every item is read and keyed once per walk,
an early stop reads one item past the last run, and a cursor holds only its run and one item, never the runs before.

## `SplitWhile` searches with a loop and a successor, not views (#1587, 2026-12-18)

`TakenWhile` over `CursorSteps` would call `successor()` on the failing item (a step holds the next cursor) and read
each item twice. The search keeps a `SplitWhileScan` (cursor, prefix) rebound in a `loop`: one `item()` and one
condition call per inspected item, no step past the boundary, a flat stack for long prefixes.

## An empty separator is refused by `SplitFirst` / `SplitLast` (#1589, 2026-12-18)

The spec proposed it and it stays: `find("")` answers 0, so an empty separator would split before the first character
with `SplitFirst` and at the end with `SplitLast`, a result nobody asks for on purpose. The constructor throws
`InvalidArgument.because("separator must not be empty")`, documented in the module header.

## `ExtremesBy` keeps no result between calls (#1583, 2026-12-18)

Each of `minimum()` and `maximum()` walks the source by itself; calling both walks twice. A cached pair would make one
call pay for the other and hold the items alive. The fold reuses `Ranked` from `collections/ordering` as the carried
item and key, so no new hidden object is needed.

## Guards in literals: a builder per guarded literal, a strict map put (#1569, 2026-12-18)

A literal with a guarded part is built by a builder that branches around each guarded part, not by concatenating
singleton arrays. A map with guards needs `mbuilder.insert`, a put that refuses a repeated key, so the rule of #954
holds for the entries that are kept (SPB 21). A conditional value before a guard must be parenthesized:
`[if a: x else: y if c]` would read as a guard of the whole conditional, so the parser refuses it and says what to write.
A guarded part never counts for "the literal is not empty".

The THIR helpers that list a part's expressions stay flat, never recursive (#1608): `each_child` is inlined into
every walker, and a recursive helper behind it made fat LTO run for over half an hour. Debug, gate and checked builds
do not show it; only a release build with `codegen-units = 1` does, so a change to the THIR walkers needs one.

## `Windowed` carries its window (#1574, 2026-12-18)

The cursor of `Windowed` holds the current window and builds the next as `window.drop(1) + [item]`; it does not
recompute a window from the source on `item()`. Persistent arrays make a step cheap (k = 1000: 0.07 s against 1.72 s
over 10⁵ items). The price: a step reads the next source item when the cursor advances, not when the window is read.
No stride, padding or partial windows (scope of the ticket); `Pairwise` stays for named access.

## The collection threshold does not remember the last peak (#1559, 2026-12-17)

- Tried: threshold = max(alive, SHARE of a recent peak), the peak fading to KEEP at every collection. The `alloc` kernel at eleven sizes,
  tier off, M2 Max, ns per step: today 6 at lucky sizes and 10.4–11.2 at unlucky ones. 100/75, 100/90 and 100/100 give 8.4–11.4
  at all of them, and at most lucky sizes 1.3 to 1.8 times the memory: the early collection that finds garbage keeps the
  program on memory it has just used. 50/75 changes nothing. 100/50 leaves the lucky sizes alone and takes 7–24% off
  the unlucky ones, for up to 23 MB more at one size.
- bench/gc (six workloads) has the same number of collections and the same memory under 100/50. One synthetic kernel does not
  pay for another rule in the collector, so nothing changed.

## Rust 1.100.1 and Unicode 18.0 for letter case (#1172, owner, 2026-12-17)

- The owner approved Unicode 18.0 together with the new toolchain. It reaches programs through Rust's own tables only:
  `lower()`, `upper()`, regex `i`, host names and X.509 names. Compared over every scalar value: four older letters get
  capitals (U+0277, U+027C, U+AB4B, U+AB4C), the rest is new characters, White_Space is the same. Properties, `\p{…}`, clusters
  and widths keep their own 17.0.
- The A/B of bench/micro (68 cells of the language, two layouts, three stack depths, cloud runners): geomean +0.04% on arm64, +0.17% on
  x86-64. `rat` cells lost up to 12% because `cvt` copied a `Type` and LLVM 23 no longer inlines the copy; `cvt` copies none
  now (`ops::Scalar`), and the cells are 4 to 8% faster than before. `map-index` keeps +7% on arm64 only (1.4 ns).
- So `rust-version` of the workspace is 1.100: an older Rust would build a program with other letters. The SDK crates keep 1.97.
- With the pin goes `tools/third-party/texts/rust-std-COPYRIGHT-library.html`: copy it from the toolchain, or
  `notices.py --check` fails the packages.

## Linux arm64 is a release platform; one image tag for both architectures (#1558, 2026-12-17)

- packages.yml has a `linux-aarch64` row on the native runner `ubuntu-22.04-arm`, built in manylinux2014_aarch64 (glibc
  2.17) and installed on the same nine distributions as x86_64. No cross build, no emulation.
- The Image workflow builds and smokes each architecture on its own runner; `publish` pushes exactly the images that were
  smoked (docker save → artifact → `buildah manifest push --all`) as one index, the version tag last; `verify` pulls the
  digest on both, without a login. The rule stays: a published tag is never moved, so tags up to 0.10.0 stay amd64 only.
- Whether a release has arm64 is read from its assets: a 404 is accepted only up to 0.10.x, later it is an error.
- The measurement that led here: hello in a container on Apple silicon, 3 ms native, 235 ms in the amd64 image.
- After the first release with arm64: the site's Dev Stack drops `platform: linux/amd64`, `test "$TARGETARCH" = amd64` and
  the sentence about emulation.

## Regexes in the language: the sketch is approved (#1546, 2026-12-17; owner)

- Alternatives are ordered as in Perl (leftmost-first: `a|ab` on `ab` finds `a`), in the language and in `std/regex`,
  before the syntax. Breaking.
- `text =~ m/…/g` is a lazy traversal for `for`; as a condition it is an error that says to remove `g`.
- A named group is a binding: a `string` when every match has the group, `Maybe<string>` when a match can lack it
  (the compiler tells by the pattern). It is visible in the `if` branch, to the right in `&&`, after
  `confirm … else throw` and in `return x if …`; never under `||`, `!` or in `else`. A taken name is an error. A group is
  always text: numbers are parsed by the program.
- **The type of `text =~ m/…/` follows from the pattern alone, never from the place** (owner; replaces "always a `bool`").
  No capturing group: `bool`. One unnamed group `(…)`: the group as `Maybe<string>`, so `let age = text =~ m/(\d+)/ else
  "101";` is a `string`, and the same match as a condition is a compile error. Parentheses that only group are `(?:…)`,
  which the error names.
- Consequences, settled by me: named groups bind names and leave a `bool`, so they stand only where names can be bound;
  several unnamed groups, or named and unnamed together, are an error that names `if` with named groups and
  `qr/…/.first(text)`.
- **The engine is our own** (measured first): 72% of a repeated search was comparing the whole text with the cached one, the
  rest allocations per position and maps per match; a library would remove neither. `host/native_regex/machine.rs`: a
  backtracker that marks every (choice, position) and so is linear, and a simulation of all ways when the marks would take
  over 2 Mbit. Compare it with Perl, not with the `regex` crate: they differ around loops that read nothing
  (`(?:x??){2,}`). `perl_cases.txt` holds 6,000 answers of Perl 5.42.2.
- Ours stays different from Perl on purpose: `$` is the end alone, not also before a last line feed.
- A walk over matches searches the whole text from a position (`Regex.observation(origin, range, position)`, new), so `^`
  and `\b` see what stands before (#1560). An explicit `RegexRange` is a text of its own.
- Every regex error shows the replacement, made from the program's own pattern and ready to paste, not a general rule
  (owner). Several unnamed groups: the same pattern with named ones in an `if`; a group in a condition: the two spellings
  `(?:…)` and `(?<name>…)`. The LSP offers the same replacement as a quick fix.
- Unnamed groups: `qr/…/.first(text)` and `capture(1)`; `$1`, `$2` only in the replacement of `s/…/…/`.
- A dropped result of `s/…/…/` is an error. Also in: `!~`, `m{…}`, lazy quantifiers, `\b`, the flag `a`.
- Settled by me while building it: groups are visible in the body of a guarded `case`; the escapes of a replacement are
  `\n \t \r \\ \/ \{ \} \" \u{…}`; a literal spans lines only with the flag `x`; an empty pattern is an error; a group may
  shadow a field, never a variable or a parameter; an unused group is no lint; a backslash before ASCII punctuation is that
  character.
- One mistake gives one error: the lexer still emits a token for a refused literal, so nothing echoes after it. A
  suggestion mends all mistakes of its literal, or is not shown. `tests/regex_literals.rs` holds every mistake with its
  text and proves that the program with the suggestion compiles; a new message goes there, not into a conformance case.
- The checker turns regexes into existing THIR (hidden imports in `std_paths::desugar`); lowering, OIR and the bytecode
  know nothing of them. Programs without regexes give the same `.spb` byte for byte (4,445 compared).
- A query and its match are one cell of the core heap (`host/native_regex/cell.rs`, #1561, 2026-12-18), not two handles:
  a handle costs an `Rc`, an arena entry, a watch and six hash operations, the cell one allocation. Their types stay
  opaque `native object`s; `natives::call` reads the cell without the host, which only makes failures and looks up names.
  `std/regex` did not change. Not done: matches searched ahead in batches (a walk must stay lazy: a program that stops
  early would pay for a search through the rest of the text), and `try` around a native instead of a check before it in
  `match.ok` (1 ms of 11, but the failure then shows the native's as its cause).
- `Heap::positions` (#1564): the ends of a string do not move the remembered place, and a string of at most 64 bytes
  never takes the place of a long one while another short one can go. Counting short strings without the table was
  tried: `string-length` 12.8 → 16–17.5 ns.
- The playground gets the replacement of an error from `okkama-wasm` as data (`fix` of a diagnostic, #1563), the same
  `Fix` the language server offers as a quick fix; it does not parse `Write: …` out of the message.
- Later, as tickets of their own: regexes in `case`, `text =~ pattern`, lookahead. Never: `\1` in a pattern.

## The slow first calls of `alloc` are the collector's phase, not the tier (#1545, 2026-12-17)

- The kernel takes 32n bytes and the threshold goes 8n, 16n, 32n: the last collection falls on the end of the array, before
  or after it by a few bytes. Objects of other sizes show no warm-up: first ten calls, tier against `SPARROW_CORE_TIER=0`,
  −4.5% to +1.4%.
- Tried and dropped: handing the builder's buffer over at a loop entry instead of copying it. 8 MB less in the first call,
  but no faster: the first ten calls are 2–10% slower, because the collector then starts from a smaller heap.
- The collector's side is #1559.

## An expected type is a requirement or a hint (#1553, #1554, #1555, #1556, 2026-12-17; owner approved, with Astra's advice)

- **Required** (a declared type, a parameter, a return): the expression must give it, and its parts are checked against it.
- **Hint** (the place converts by itself: a `...string` tail, `rat(n, d)`): the expression keeps its own type, and the hint
  only fills what the expression does not say (`Maybe.none else "ok"`, an empty `find`). The place converts afterwards.
- `any` is a boundary (#1555): a `reduce` under an `any` target keeps the seed's type for its accumulator, and the result is
  boxed once. No migration diagnostic: there is no external code before the beta, and our corpora were scanned.
- A generic tail (#1556): `Bag<string>` known from the target converts the tail's elements to text as `...string` does.
  Without a target `Bag("a", 1)` stays an error: a conversion is never inferred. A constructor that refuses the call gives
  no types to another one.
- This is compile time only. The bytecode of every program that compiled before is compared byte for byte.

## The size of `sparrow` is fine; no standalone executables (owner, 2026-12-17)

- A shared runtime of 16 MB and programs of kilobytes are what we want. No risky work for one or two megabytes: of #1170 only
  the regex crates go (our own engine replaces them); one crypto provider and another Brotli encoder are not done for size.
- #1154 (one file with the runtime inside) has no point for now. If ever, then real native code.

## Three open milestones (owner, 2026-12-17)

- `v0.11` (unstable, due on the freeze), `v0.12.0` (stable, due on the release day) and `Backlog`. Findings go into `v0.11`.
  Hotfixes TBD, Performance, Std T:02 and 0.8.2 are closed. Rules: LLM-GUIDE §10.

## A stable release on the first Sunday of every month (owner, 2026-12-17)

- 0.12.0 on 2027-01-03, 0.14.0 on 2027-02-07, and so on; 0.10.0 is the exception. The date is fixed and the contents
  are not; the release branch is cut a week before and takes only fixes; a patch is released on any day; a month may be
  skipped. Table and rules: LLM-GUIDE §10.

## A micro cell can be 20% slower only because of the stack depth (#1549, 2026-12-17)

- `int-big` and `string-rest` were 23% slower in the A/B 0.8.3 → 0.10.0 with the tier on, and only in Linux. The machine
  code is the same. In `int-big` a three-word struct crosses a page boundary of the VM thread's stack, and reading it
  back right after the store is slow. Without the tier, and in 0.8.3, the same times appear at other call depths.
- So this is not a regression and does not hold the release. Before blaming code for such a cell, shift the stack:
  `run.py --stacks 0,1360,2720` (`SPARROW_CORE_STACK_SHIFT`, `sparrow-core/src/stack_shift.rs`; from 0.11 on).

## 0.10.0 without 0.8.4; regexes in the language come in 0.11 (owner, 2026-12-17)

- 0.8.4 is not released: everything in it is in 0.10.0.
- #1546: regexes as in Perl over our own engine, for 0.11. The command is always written: `a =~ m/…/`, `s/…/…/`,
  `qr/…/`; a bare `a =~ /…/` is a syntax error. `=~ m/…/` without `g` is always a `bool`. `s/…/…/` returns a new string
  and takes no `r` (an error with a hint); the count of replacements stays in `RegexSubstitution.amount()`. The rest of
  the ticket waits for the owner.

## The JIT's three open switches are gone, with their code (#1453, 2026-12-17; owner accepted the plan; only 0.9)

- `SPARROW_CORE_CHEAP_CODEGEN`, `SPARROW_CORE_REUSE_CONTEXTS` and `SPARROW_CORE_CODE_BATCH` waited for a ladder A/B. M2
  Max, ladder 01–11 and the CLI: cheap codegen (300) is +7.2% cold and +14.9% steady (02-calls 2.3 times slower cold, 3.4
  steady); reused contexts and code batches are within the noise (about 2%). The tier (#1515) gives a short run what the
  first two were for. Numbers: okkama-docs/runtime/switches-1453-2026-12-16.
- So every function's code starts on a page of its own again (#933), without riders. `--stats` keeps `machine code,
  committed bytes` (`code_memory::Committed`). The measurement in a quiet window is not to be repeated for them.
- A switch whose A/B is done goes, or becomes the default: it does not stay as a third way.

## `-v` is the version, `--version` is the build (#1500, 2026-12-16; owner: as Perl's -v and -V; only 0.9)

- All three programs alike; `-V` is `--version`. The first line is always `PROGRAM X.Y.Z`. `okkama env` stays as it is: Blade
  runs it at every check of a build, and the std digest reads every module.
- The facts come from Git and cargo when the binary is built (`okkama-build-info/build.rs`), never from a variable someone
  sets. What is not found is `unknown`: an archive unpacked inside another repository does not take that one's commit.
- `modified` is about the binary's own sources (manifests, crates without tests, vendored crates, docs/agents). std is not
  among them: it has its digest.
- PGO is read from `-Cprofile-use` in the flags, the profile from the target directory's name.

## Programs are checked on an optimized build with the debug checks (#1450, 2026-12-16; owner)

- The `checked` profile (okkama-rs/Cargo.toml) is `gate` with debug assertions and overflow checks. Everything that runs
  Okkama programs to check them uses it: the conformance adapter (so the Wave, the CI, the gate and a local `ocs run`),
  the Wave's corpora and GC stress. Every check of ours hangs on `cfg!(debug_assertions)`, so none is lost.
- Only the depth of unoptimized Rust frames needs the dev profile. CI's "Tests (debug)" and the gate's part `rust-debug`
  keep it: after the merge, before a nightly or a release is published.
- The Wave on x64 runs the compiler's and the CLI's tests once, on `checked`; the build without the checks is tested by
  its arm64 `cli` part and by the CI.
- `differ.py`: a run that did not end is never "the same". A server goes into `SERVERS` with a URL; it is compared by its
  answer, output and status after SIGINT.
- The gate is three jobs, all required. Not done, on purpose: choosing checks by changed files, one shared build, fewer
  arm64 or tier runs.

## A folder is imported as one module (#1534, 2026-12-16; owner; only 0.9)

- The law: `"DIR/*"` gives a name exactly as the import of the one file that declares it would. So the import walk
  (`lowering/modules.rs`, `lowering/folders.rs`) turns it into imports of the files whose names the importing file uses:
  the `take` list, or every `NAME` the parser saw as `namespace.NAME` (`ImportDecl::uses`). The graph keeps one
  `(dependency, import)` pair per file; `Namespace` holds several modules.
- No index of std is kept: a file's names are read from its tokens, and only when its text has a wanted name. 79 files of
  `http/` add 4.5 ms to a check.
- A loader gives a folder with `ModuleLoader::folder` (names and ids over all import places, the first file of a name, not
  the importer itself) and a text with `read`. The program's own files are left out when one of them imports their folder.
- A name nothing declares: files that mention it are parsed, so that a syntax error in the file that would declare it is
  what the user sees. An unused broken file is not reported.
- Blade's stamp adds the names declared in the imported folders (`folder_names`): a file the build did not read can come
  to declare a name that the program uses.

## Anonymous actions may be async (#1499, 2026-12-16; owner; only 0.9; supersedes #323's refusal)

- `async (…) is T { … }` is an anonymous action of type `async (…) is T`. `async` is taken as the keyword only right before
  an anonymous action's signature; `async(x)` stays a call of a name.
- It is an async action in every respect: a call gives a lazy Future that runs once, cancellation unwinds the body, an
  error leaves through the await. It captures as a synchronous closure does (snapshot of values, `self` for fields), so
  several runs share the captures and have their own locals. No Cell, captured or local, directly or through a closure.
- No conversion between synchronous and async action types, in either direction. Blocks of `map`, `for` and the like are not
  anonymous actions and stay as they are.
- Lowering: the closure's signature answers with `Future<T>`, its body function returns `T` and carries `Attr::Async` beside
  `Attr::Lambda` (`lowering/body/mod.rs::lower_closure`). The engine needed nothing new: a bound async action already was
  such a value.

## A worker's error crosses as itself (#1507, 2026-12-16; owner; supersedes #1141's text)

- `await` of a process-parallel `spawn` throws what the worker threw: type and payload. Payloads are scalars and enums only,
  so every error can cross. A worker's `NativeFailure` crosses whole, and up to 64 causes follow the failure.
- No error of the program (panic, runtime failure, dead process, broken reply): a `NativeFailure` of `core.worker`, codes
  `panic`, `runtime`, `exit`, `transport` (and `cancelled`, `untransferable`, which a checked program does not reach).
- One reply format (`worker_wire::reply`/`settled`, frame OKW3) for process, pooled and emulated workers. The compiler
  brings the `NativeFailure` object along with every `spawn`; bytecode built before has none and keeps the runtime failure.

## Comparisons chain (#1536, 2026-12-16; owner)

- `a < b < c` is `a < b && b < c`, at any length, one way (`<`/`<=` or `>`/`>=`); the middle operand runs once. `==` and
  `!=` do not chain. Parentheses end a chain.
- The tree keeps what was written (a `Binary` on the left of a `Binary`, no node of its own), so the formatter prints the
  chain; the checker's `comparison_chain` gives it its meaning. A middle operand that is a name or a literal is read
  twice, any other is a local of the chain, and the operand before it too, to keep the order.

## An assignment takes a postfix `if` (#1535, 2026-12-16; owner)

- `x = v if c;`, `^field = v if c;` and a constructor's `field = v if c;` are `if c { … }` around the assignment: the
  condition first, the value only when it holds, and the same ends of objects. `let` takes none: its name needs a value.

## Caps cost what accessors cost; the verifier stays as it is (#1514, 2026-12-16; the owner asked for the fix, the way is mine)

- A cap is the language's idiom for showing facts, so reading through one must not be slower than an accessor action.
  Local caps are resolved in OIR (`caps`), caps from elsewhere in the JIT.
- A cap is its owner's word at run time, but the Sparrow verifier does not let bytecode move a cap back to its object.
  That is a boundary of the language and is not loosened for speed: the compiler reads the owner's value, which it has.

## SqliteJournal.default_mode sets no journal mode; SQLite concurrency documented (#1505 workstream A, 2026-12-14; settled by me under the coordinator's A3 rule)

- `default_mode` was declared "leaves SQLite's" and the module said "the journal mode is SQLite's own", while a
  file connection set `PRAGMA journal_mode=delete`, turning an existing WAL file back into a rollback journal (and
  failing with busy beside another WAL connection). Judged a defect against its own contract, fixed in 0.8.2 with
  no API change: std passes the journal "default" for a file, and the native (`Engine::open`, native_sqlite.rs)
  then issues no journal PRAGMA. A new file still gets DELETE, a memory database still MEMORY; `delete_mode`, `wal`,
  `memory` still set and verify their mode. A separate journal-preserving option is therefore not needed.
- Pooled IMMEDIATE transactions are new API: #1510 (0.9), not 0.8.x. In 0.8.x a pool (DbPool/DbPreparedPool over
  SqliteConnector/SqliteAcquiring) begins DEFERRED transactions; this is documented as the current contract.
- The db/sqlite module docs state which rules are Okkama's (one user per connection, DbBusy at once, a worker
  thread per connection) and which are SQLite's (locks, busy handler, no wait on a read-to-write upgrade, WAL kept
  in the file). The okkama-docs design note `docs/std/db-sqlite.md` still says "verified DELETE journal for files";
  it predates this and the std docs are the contract.

## A pool's SQLite transaction mode belongs to its connector (#1510, 2026-12-16; owner)

- `SqliteAcquiring(database, mode)` and `SqliteConnector(database, mode)`, default DEFERRED. The mode is kept by the
  `SqliteConnection` (through `SqliteOpening`), so no wrapper stands between a lease and the connection.
- Not in `TransactionOptions` nor in the pool: a lock mode is SQLite's, and portable code begins transactions without
  naming it. One mode per pool; an application that needs both keeps two pools.
- The journal half of #1510 was done in 0.8.2: `default_mode` sets no journal mode.

## web/routing: an Around never takes an error away from an exception scope (#1512, 2026-12-16; owner)

- `WebRouting.routes(prefix, chain is RouteChain)`: the chain carries the links and, apart from them, the exception
  scopes. Each Around holds the scopes outside it and, when something is thrown further in, runs them over the error
  (innermost first) before the problem reply. Own error types too. A successful request pays nothing.
- Accepted: an outer scope meets a failed request twice (the error, then the reply). An error no scope answers goes on
  as the original (`throw;`), and the outer scopes meet it again where they stand. `Cancelled` is never shown.
- `RouteChain` is public because the role names it; `around`, `scope`, `endpoint`, `empty` are what Scope and Resource
  themselves need (a public signature cannot name a hidden type, and hidden actions are the object's own).
- Supersedes the "Consequence kept" of #1503 below, in 0.9 only.

## web/routing: a level's exception scope stands inside its Arounds (#1503, 2026-12-14; owner)

- Owner: a table-level `ExceptionScope` sees an exception before an `Around` in the same table turns it into a
  reply. Chain per route, outer to inner: table Arounds (written order), table scope, then per `Scope` its Arounds
  and its scope, then the `Resource`'s Arounds, then the endpoint. An Around sees the reply the scopes of its level
  and the levels inside made. No API change.
- Consequence kept (no API change possible): an Around of an inner level answers an Exception with its problem
  reply before any outer level's scope sees it. Putting every scope inside every Around would need the chain to
  carry Arounds and scopes apart, i.e. a change of the public `WebRouting.routes(prefix, scopes)`; owner's call.

## Running out of the shutdown drain is not a failure of listen() (#1509, 2026-12-14; settled by me)

- `WebApplication.listen()`'s SIGTERM/SIGINT drain that runs out of its 10 seconds ends serving as a full drain
  does: the requests still in flight are cancelled and settled with the server (ServerDrain's cleanup closes and
  settles it), the logger drains, and `listen()` returns. Only the drain's `TimedOut` is absorbed, in the hidden
  `AppStopping.drained`; other failures, cancellations of the caller and panics still propagate.
  `HttpServer.drain(limit:)`, the public primitive, keeps throwing `TimedOut` when its limit runs out.
- std code that catches `Error` around work that can be cancelled and rethrows it uses bare `throw;`: `throw e` of a
  caught `Cancelled` is a new thrown failure, not a cancellation, and if no awaiter receives it (its awaiter was
  cancelled itself) it is reported at the end of the program. The runtime rule is unchanged.

## A directly constructed CancellationToken is never requested (#1481, 2026-12-13; settled by me)

- std/async/cancellation.ok already declared the intended behaviour on the declarations: `CancellationToken()` is
  "a token that is never cancelled", `requested()` false, `check()` does nothing, `wait()` waits forever. The module
  paragraph that called a direct construction "rejected by the runtime" described the defect and was rewritten. No
  public API change: the constructor stays public, no new error type. A token that sees a request still comes only
  from `cancelling()`.

## Bound-action boundary on the value; receiver checked before arguments on every route; exact operator operand (#1473, #1475, #1477, 2026-12-12; settled by me)

- #1473: "written" is a flag of the action type (`ActionTy::written`, outside its identity: `==` and hashing
  ignore it). A bound action made where no action type is expected is unwritten; the flag travels with the type
  through aliases, collections, branches (`Ty::unify_all` keeps an unwritten action unwritten), generic inference
  and results. A written type is the boundary: a typed `let` (its local's type is made written), a parameter, a
  field, a declared result, a written element type. Calling an unwritten action value is refused. The
  `Checker::unbounded` list of locals is gone. Bound role actions (`role.action`) keep their old rule (written).
- #1475: a call through a role (`call.role`) or of an action value (`call.fn`) checks the receiver before its
  arguments, as a direct call does. Two runtime intrinsics: `okkama.object.ready(role ref, action name)` at a call
  through a role some object handing out `self` declares (`Ctx::pending_roles`, from `thir::escapes_self`), and
  `okkama.closure.ready(action value)` at every action-value call when some body makes a bound action of such an
  object or through such a role (`Ctx::pending_bound`). Its helpers are the functions of the bound actions that may
  carry an unfinished receiver (a method of an object with `$pending`, a bound role thunk), filled when every body
  is lowered; then the checks no specialized object with `$pending` can meet are removed
  (`lowering::settle_ready_checks`). Programs without such objects (all of examples/, std's web stack) get none. The runtime reads `$pending` by descriptor (`Resources::pending`, #1308) and fails with the direct
  call's text; the action name of a bound action is its function symbol's last segment before `#`
  (`Node.read#1`, `member.read#3`). A role call on a receiver already known as an object uses `check_constructed`.
  Not taken: a hidden role slot (changes every role table), a new SPB instruction (format change), a check when the
  bound action is made (refuses a valid stored-for-later bound action).
- #1477: classified as a clear rule, not open: #215's approved design (owner, 2026-11-08) reads "an exactly matching
  right operand type and no implicit conversion", as std/operators.ok and Bible 14.7. The right operand of an
  operator on an object may not reach the declared operand type by `RoleWrap`, `RoleNarrow` or `Box`; retagging an
  untyped `[]`/`[:]` and settling a successor (`Take`, `Handoff`) are not conversions. Book 22.3 said "checked like
  any argument"; it now states the exact rule (EN, RU).

## `none` is never a binding; a rebind takes the binding names (#1471, 2026-12-12; coordinator's ruling, settled by me)

- `none` stays a member name only: enum cases (`Maybe.none`, `enum E = (none)`), `has` fields, `^field`, shorthand
  `O(:field)`, `.none`. In every binding position it is refused with the `let none` message at its token.
- A rebind `name = expr;` takes exactly the names `let` takes (BINDING, any case); A.3 says so.
- A field named `none` is assigned like any other: `self.none = …` in a constructor, `^none = …` in a successor (#1472).

## Owner rulings of 2026-12-12 (0.7.10 / 0.8.0)

- std tests (#1478, 2026-12-12): an object is covered when its name is an identifier in a `test` body of its own
  module file (comments and strings do not count); `std/runtime/*` is exempt (inventory_std's "substrate" class);
  checked by `tools/std/uncovered.py --check` with a temporary allow-list. Tests cannot import a module that imports
  them (import cycles are refused): objects whose natural fixture lives upstream use runtime natives or hidden fakes.
- Role-to-role narrowing (`let s is S = r`, r a role R) is an explicit conversion checked when it runs; the compiler
  accepts it when some object could be both and refuses it otherwise. Generic bounds are strict (#1456): a role
  argument meets a bound only by being that role.
- Blade: an app's `[apps."NAME".dependencies]` says what Blade installs for it, not what it may import; every app
  sees every package of the project (#1466).
- Documentation states the intended behaviour, never a bug; a mismatch is a ticket and a fix.

## The uncaught report: bounds name index and length; messages cut at 4096 characters (#1470, 2026-12-12; settled by me)

- An array index outside the array fails with `Array index out of bounds: index I, length L` on every engine and
  path (`okkama_runtime_core::failure::array_index_message`); only the cold failure path formats, the check is as before.
- An uncaught-failure report shows at most `REPORT_TEXT_LIMIT` = 4096 characters (Unicode scalars) of each message
  (an error's `text()`, panic, runtime and native messages, causes and secondaries); a longer one ends with
  `… (N more characters)`. The printed report and the embedder's `Uncaught::message` cut alike. No existing limit
  fitted (test output capture is 64 KiB of a stream, in okkama-cli). The program's own `e.text()` is never cut, and
  `inspect` of a failure value is not a report.

## rat to float rounds once; a key that holds itself is refused (#1474, #1476, 2026-12-12; tickets, settled by me)

- `rat.float()` / `float(rat)` is the nearest binary64 to the exact fraction, ties to even, one rounding (no
  34-digit decimal step); below half the smallest subnormal it is a zero with the fraction's sign; at or past
  f64::MAX plus half its ulp it fails as before (`Cannot convert rat to float: …`). One implementation,
  `okkama_runtime_core::rat::Rat::to_float`, serves every engine.
- Early self can make an object that holds itself (`Node() { link = Link.via(self); }`), so not every value of a
  key type is a finite tree. Such a value is no key: inserting it fails at run time (`map key must be a finite
  value: this object holds itself …`); looking it up answers absent, since every stored key is finite. The
  compiler still accepts the program (refusing early self into a key-typed field would be a language change;
  not taken). Value `==` is unchanged (visited pairs, two self-holding nodes compare equal).

## Documents state the intended rule, never a defect (owner, 2026-12-12; applied in docs/INTENT-AUDIT-0.8.0.md)

- The Bible, the Book and every document describe how Okkama is meant to work. No "known gap", no defect's output,
  no workaround for a defect; a disagreement is a ticket and a fix, and the document states the intended rule.
- An example whose intended output waits on a fix is marked: `docs/OkkamaBible/examples/NAME.pending` (the issue;
  `build.py --check` skips it) or the `PENDING` table of `docs/tools/book_diagnostics.py`. The fix's change removes
  the marker.

## ext declare refuses `any`; the environment snapshot is UTF-8 only (#1467, 2026-12-12; settled by me)

- `okkama ext declare` refuses an export that takes or returns `any` at any depth, with the compiler's #1463 reason
  (`Extension native "opaque": parameter "value" is any, and extension ABI 1 has no any`), as it already refuses
  invalid parameter names: the command never writes a module that does not check. Skipping with a warning was not
  chosen, because a module missing an export would bind no symbol for it and say nothing at run time.
- The host's environment snapshot (`okkama_runtime_core::host::Context::process`) reads `vars_os` and leaves out a
  variable whose name or value is not UTF-8 (`std::env::vars` panicked). A program and its children see only text
  variables (std/os/environment.ok, Bible 21.4.1). Switches read the process through `env_switch` (`var_os`), so an
  unreadable switch value is still its #1205 error naming the switch.
- The #1350 obligation place was already `file:line:col` on every reporting path since #1458 (check, run, build, ir,
  stdin, a module the root imports); #1467 adds the test. A module analysed without a SourceFile (the library's
  `lower_program`) names its module path alone, never a byte range.

## REPL stubs and build sidecars (#1459, #1462, 2026-12-12; owner tickets)

- Stub sites in an append-only session match occurrences of (file, line), retaining old cells and duplicate
  locations of distinct stubs on one line. A successful REPL load warns about added declaration/import sites
  and the current input's sites before user code runs; a rejected load emits no stub warnings.
- Existing non-regular build destinations have no sidecar map. For ordinary outputs, write the map before any
  SPB bytes so a map failure cannot publish or overwrite the artifact; retain compiler warnings on I/O errors.
- Unreadable `SPARROW_CORE_CONTRACT_CELLS` values are errors under the shared choice-switch policy (#1205).
  An unavailable profiling counter is missing evidence, never zero work.
- Coverage snapshot freshness is independent of completeness: `ocs coverage --check` checks both generated
  files without writing them and succeeds for a current snapshot even when coverage obligations have gaps.

## Small diagnostics (#1455, #1458 F2/F4/F5, 2026-12-12; owner task)

- An out-of-range main result is status 1 with `RuntimeError: `, whether it fits i64 or not.
  The shared `main_outcome` formatter and Sparrow's large-integer entry path agree; source runs,
  SPB execution, standalone Sparrow and the playground retain one report format on both engines.
- Generic equality witnesses render the originating SourceFile's name and scalar-based line/column,
  including when it differs from the logical module path. Without source text, retain only the module
  identity rather than printing byte offsets as a human location.
- Bible chapter 7 and appendix A remain the grammar: a Maybe fallback is a value expression, throw or
  panic. Bare next/last/return receive a construct-specific message directing control flow to match/if;
  calls with contextual keyword names and expressions containing blocks remain valid syntax.
- A scalar's exhaustive missing-action hint names the compare import that adds order when Order is
  not loaded. Existing near-name suggestions and the direct order call's import diagnostic remain.

## Formatter placement by tokens; Blade edits apps' dependencies; option failures after a reset (#1464, #1466, #1465, 2026-12-12; settled by me)

- #1464: `okkama fmt` places a `match` remainder's comments by its keyword token: the parser records
  `MatchBody::else_keyword` (the `else` token, or `case` of `case _`), a layout hint like `else_case`, not in the
  AST dump. No placement in the formatter searches the source text. A comment between the remainder's keyword and
  `{` opens the block, as for a case.
- #1466: `blade add NAME` moves the declaration where the manifest has it (`[dependencies]` and every app's own
  table that declares NAME, so they stay alike); a name declared nowhere goes to `[dependencies]`. `blade remove`
  drops NAME from every table. No `--app` option (a CLI addition, for the owner). `run --all` stops every app when
  an app's status cannot be read, then returns the error. A missing entry names the program's section:
  `[apps."NAME"] entry …` for an app (`Project::section`).
- #1465: a failure to set keep-alive or no-delay on a stream just connected or accepted is `connection_reset` for
  ECONNRESET, ECONNABORTED, EPIPE, ENOTCONN and EINVAL (macOS/BSD after a reset): the values are always valid, so
  only a gone connection fails them (`option_failure`). Other errors keep `host`'s codes.

## Key types through object–variant cycles; diagnostics said once (#1461, #1463, 2026-12-12; owner tickets, settled by me)

- #1461: a key type may close a cycle through objects and variants (`object Holder { has inner is Link; }`,
  `enum Link = (end, via(holder is Holder))`): both are keys under #289 (a variant is a key when its payloads are,
  recursively; a value object when its fields are). Values are finite trees (the recursion check makes some case
  end the recursion), and the runtime builds keys and compares on explicit stacks (20000-deep keys pass on both
  engines). The key walk (`registry::{key_part,variant_key,object_key}_problem`) carries one path (`Vec<Ty>`)
  across every hop: a type already on the path ends that branch (the frame that met it first decides); an object
  met again with only objects since is still "contains itself"; a walk deeper than MAX_TYPE_DEPTH or 1024 hops ends
  silently, because only a cycle that grows its type arguments gets there and `check_variant_recursion` refuses
  it. Bible 16.9 (EN/RU) states the cycle.
- #1463: an extension native (its symbol `module@major::name/arity` not in the runtime's table) taking or returning
  `any` at any depth is refused at the declaration in `collect_signatures`: `Extension native "opaque": parameter
  "value" is any, and extension ABI 1 has no any` (result: `the result is T, …`). The binder's refusal in
  `host/native_ext.rs` stays as the backstop. docs/extensions.md says so.
- #1463: one message per error. A recursive error enum is refused by the recursion check alone (its own type among
  its payloads is not a payload error; another non-shown payload still is). A construction that no constructor
  fits is not reported when the object had a constructor refused at its declaration, or none declared
  (`ObjectInfo::ctors_refused`): the call may mean the refused one. A #1350 equality obligation is reported once per
  instance and module, at its first use in source order (an annotation and the constructor that takes its type
  are one instance; a second statement with the same instance is not reported again).
- #1463: a repeated variant key in a map literal is named `a Reading.value key` (enum and case, as the source
  writes them; `testing::variant_name`), an object key by its display name, never a layout name (`$variant_…`).

## A role argument meets a bound only by being it; equality specializes either bare constructor (#1456, #1457, 2026-12-12; owner tickets, settled by me)

- #1456: a type argument meets its parameter's role bound (`registry::satisfies_bound`, both bound checks: written
  types in the registry, inferred constructors in `check_specialization`). A concrete type does the role; a
  parameter's own bound is the role; a role type only *is* the role (roles declare no other roles). Narrowing
  (§12.1, `narrows`: "some object does both") stays a run-time checked conversion of a value and is never evidence
  for a bound. Diagnostic: `… has type Counted, which does not satisfy Named: role Counted is not Named; that some
  object does both roles does not make every Counted a Named`. To pass a `Counted` value, narrow it first
  (`let n is Named = c;`), which makes `T = Named`.
- #1457: in `==`/`!=`, a constructor of a generic variant written without type arguments on the left (grouping
  allowed), facing anything but another such constructor on the right, is checked after the right operand and takes
  the right's variant type as its expected type, as the right one does from the left. Only the checking order
  changes; operands still run once, left to right. Two bare constructors still report "Cannot infer" (as before).

## The rest of std takes its clock from the caller (#1460 part 2, 2026-12-12; coordinator's rule, settled by me)

- Rule (Bible §22.6): (1) a public object that uses time ends with `clock is Timing = SystemClock()` and passes it
  down; (2) a hidden object takes `clock is Timing` from its owner; (3) not a dependency: listed, not changed.
- An overload family whose short forms made a `SystemClock()` folds into one constructor with defaults, same
  parameter names and order (named arguments are order-free; positional callers keep working):
  `TlsClientHandshake(origin, server, policy, clock:)`, `Http1Connecting(route, policy, limits:, clock:)`,
  `Http2Connecting(route, policy, local:, limits:, clock:)`, `Http1Session(input, output, owner, limits:,
  continue_wait:, clock:)`, `Http1TlsSession(connection, limits:, clock:)`, `WebApplication(routes, policy:,
  logger:, clock:)`, `StaticFiles(root, media, policy, random:, parameter:, clock:)` (clock now last; the one
  positional bench caller names its arguments).
- New defaulted clocks: `Files(…, clock:)`, `FileReply(…, clock:)`, `PostgresTls(…, clock:)`,
  `PostgresDatabase(url, clock:)` / `(url, password, clock:)`. Passed down (rule 2): Http1Connecting,
  HttpProxyConnecting and HttpConversationAdopting into their `Http1Session`; SMTP into its TLS handshake;
  Postgres through `PgUrl.transport(clock)`, `PgHostTransport`, `PgTlsStart`.
- `JwtToken(claims, key)` made a `SystemClock()` it never read: its clock is `@Timing`, empty there (as
  `TcpConnecting`'s single-address constructors).
- Category 3, unchanged: std's tests and their hidden helpers; `SystemClock` itself; `Logger`'s records'
  timestamps (informational; `NamedLogging(clock:)` takes one); `Sessions(store: MemorySessions())` (the clock goes
  in one level up, with the store); `PostgresTcp` and `PgCancelTcp` (single-address connects, no time).

## std objects take their clock from the caller: `Port`, `TcpConnecting` (#1460, 2026-12-12; settled by me)

- The form is std's existing one: a public entry point takes `clock is Timing = SystemClock()` as its last named
  parameter (as `HttpClient`, `HttpServer`, `MemoryCookieJar`, `JwtToken`, `Now`, `Today`); a hidden object takes
  `clock is Timing` required. No body in std/os/port.ok or the racing path of std/net/tcp.ok makes a
  `SystemClock()`; every deadline and its `Before` read the one clock, so a `ManualClock` drives them.
- `Port(command:, instances:, frame_limit:, clock:)` hands its clock to `PortHelper`, `PortSession` and
  `PortWaiter` (hello wait, write, answer, the 200 ms drain of stderr).
- `TcpConnecting` takes `clock:` only in its `host:` constructor, the one that races addresses; the field is
  `@Timing`, empty for the single-address constructors, which have nothing to stagger (no unused parameter on
  them). `TcpEndpointRace(origins, clock:)` and `TcpRacing(origins, clock:)` gained the defaulted clock too;
  SMTP passes its settings' clock to `TcpConnecting(host:)`. Postgres has no clock and keeps the default.

## Start-up: speculation that is never used, and what stays off (#1404 Part B, 2026-12-12; Fable §11, settled by me)

- Proof is native retired instructions of the CLI fixture, default config (worker on) and worker=0, each fix behind
  its own switch on one binary; per-function code is compared by CLIF counts and by bytes against a fresh context
  (machine-code sizes vary ±4 bytes between runs with embedded addresses, so sizes alone are no proof).
- On by default (`=0` turns each off): `SPARROW_CORE_SKIP_STALE` (a unit whose never-inlined call reaches the
  function being compiled or one emitted ahead is not emitted ahead; an emitted one whose lazy calls include one is
  dropped; a queued unit leaves the pool when a callee it calls lazily is published), `SPARROW_CORE_SKIP_COLD`
  (callees called only on the way to a throw/raise/panic/trap are not speculated), `SPARROW_CORE_HELD_CLOSURES`
  (closure entries are requested when their unit is installed, F2). Contracts find runtime cells once
  (`SPARROW_CORE_CONTRACT_CELLS=scan` is the old walk).
- Removed by #1453 (2026-12-17), were off by default: `SPARROW_CORE_REUSE_CONTEXTS=1` (thread-owned Cranelift context on #1185's shape): the fit
  `a + b × CLIF` has no fixed part (a < 0, b ≈ 14k host instructions per CLIF instruction for codegen, 3.6k for
  emission, r² 0.99), so it saves only ~0.7% for +1.1–1.4 MiB footprint. `SPARROW_CORE_CHEAP_CODEGEN=<n>`
  (loop-free units of ≥ n CLIF instructions: opt_level none + single-pass regalloc) changed compiled code.
- std/cli/command.ok: `CliParsing.option` → `long_option`/`short_option`; `CliSyntaxValidation.validate`'s flag
  and operand checks are hidden methods called only when there are flags/operands. The outliers' cost per CLIF
  instruction is at the fit (no emitter anomaly); their size was code a run does not execute. Public API unchanged.
- The stale path stays reachable with the default switches (a unit a worker is compiling cannot leave the pool; a
  callee may be published through a call no bytecode rule sees): #1147's
  invariant (a stale unit is compiled again as a synchronous run compiles it) is tested under the defaults (Fable's review, 2026-12-12).
- Mechanism tests of #1147/#457/#1442 that exercise a stale unit pin `skip_stale` off; `jit/startup_tests.rs`
  covers the rules.

## JIT block sealing: as the last predecessor is emitted (#1182, 2026-12-12; design Fable §10, CP0 verdict and additions)

- `SPARROW_CORE_SEAL=early|late` (read once by the first JIT; default `early` since #1529). `early` in
  synchronous functions; async bodies stay late (resume dispatch reaches every leader; explicit roots).
- Schedule: an instruction's own blocks after it, topologically (`seal_order`; a cycle's outside entry last); a
  leader on arrival when nothing at or after it jumps to it, else after its last jump (inner header first); open to
  the end: shared failure exits, the shared `return 0`, the small-int restart, handler targets; `inline_call`: the
  callee's exits, `fail`, `fail`'s body blocks, then `ok`.
- Additions Fable accepted: on arrival at a loop header every stack-mapped register live into it (`live_sets`) is
  looked up there (else a use after the loop enters through an inner join and the header keeps a trivial phi);
  without liveness the plain schedule applies. An inlined callee's `fail` with no predecessor is not emitted.
- The contract holds in release builds: a jump to a sealed leader is refused (trap + compile error), and before
  `seal_all_blocks` a pass refuses any branch created after its destination was sealed. No vendored-frontend change.
- Counters `clif block params`, `clif block params needing stack maps` (a parameter stored to a stack slot in its own
  block: the store #1182 removes), `clif instructions` (OKKAMA_DEV=jit).

## Toolchain preparation only (#1172, owner task / architecture §13, 2026-12-12)

- This branch prepares Clippy compatibility and the source-stamp audit on Rust 1.100.1 while preserving
  the four 1.97.1 pins and 1.97-compatible code. Adoption and the quiet-machine wall-time A/B belong to the
  coordinator; no performance conclusion is drawn here.
- Owner #1006 still pins Unicode per surface and requires version tests. Rust char tables are 17.0.0 on
  1.97.1 and 18.0.0 on 1.100.1 (compiled probes). The complete direct-call inventory and additional str
  conversions are in state.md §1172. Observable string/regex case-folding/IDNA/X.509 surfaces need D-1172;
  this task grants no public Unicode behaviour change. #1220 regex property tables stay at their own 17.0.0.
- Cargo 1.100 stores fingerprints/artifacts under `debug/build/<crate>/<hash>/{fingerprint,out}`.
  Sealing and an unchanged second stamp already worked, but changing an existing nested fingerprint after
  a seal was invisible to the two-level scanner (minimal reproduction in the preparation log).
  `stamp_sources.py` now traverses build subtrees without following symlinks; other outputs are scanned three levels down to include target-triple profiles. Regression tests cover old layout update markers, nested fingerprint/artifact
  changes, manifest exclusion and missing outputs; disabling build traversal makes the new-layout tests red.
- `AtomicU64::fetch_update` keeps its old spelling with a statement-local deprecation allowance: 1.100
  renamed it to try_update, which is unavailable on the retained 1.97 MSRV. No atomic/logging behaviour changes.


## SQLite request/reply allocation audit (#1447, owner and implementer, 2026-12-12)

- Owner approved this scoped follow-up to #7 in 0.7.10: retain worker-first; attribute request/reply allocation
  and instruction costs, remove redundant owned packaging/copies without changing std/API or behaviour.
- Experiments use independent cached process switches: SPARROW_CORE_SQLITE_COMPACT_JOBS,
  SPARROW_CORE_SQLITE_INTEGER_WIDTH (both default ON: the owner took −4.26% allocations as the win, 2026-12-12; `=0` turns each off). The first embeds
  the FnOnce + Send + 'static operation in the existing boxed job for typed cells/fetch/explicit cleanup;
  the second counts i64 digits, retaining out-of-range BigInt formatting/error order. No borrowing of worker/VM
  payloads is introduced. A reply-cell vector prototype was rejected and removed: std's flat DbPage readers do
  not call the legacy sqlite_reply_cells native, so that candidate cannot save allocations on this query.
- Keep oneshot, receiver Rc shared with cancellation, cancel hook, native future/output boxing, Rc<Reply>
  and arena handle semantics. Reusing a slot or consuming a reply would require a separate aliasing/cancellation
  design. Keep both awaits, PREFETCH_FIRST_PAGE=false, both 50 µs spins, close/settle barriers, exact errors
  and autocommit publication.
- Ordinary instructions use a preserved normal release binary with macos-count/RUSAGE_INFO_V4. Separate
  sqlite-audit feature builds use the counting allocator plus synchronous, per-thread exclusive XNU THSC_CPI
  scopes. Their instrumented instructions are diagnostic, not additive slices of the ordinary total; Rust
  allocation counts exclude SQLite/C. No guard crosses an await; allocator GC/region scopes remain independent.
- Counts, stage table and verification are recorded in docs/inline-first-7.md §5.1 and state.md. Defaults stay
  conservative pending coordinator single-binary quiet-window measurements; no inline admission is approved.

## Blocking native execution: research only (#7, owner D-7(a), 2026-12-12)

- Release 0.7.10 schedules measurements and an approval plan; implementation remains HOLD. PostgreSQL and
  server databases keep priority. The historical 2026-11-08/09 ownership, fairness and cancellation rules stand.
- No migration of an active SQLite prepare/step/fetch, no transparent replay after interrupt. Keep the
  connection-owned worker, 50 µs spin and PREFETCH_FIRST_PAGE=false. Counter instrumentation is the only
  runtime change authorized by this investigation. A standalone scheduling probe is not a VM inline A/B.
- Plan and the owner questions: `/Volumes/SamsungSSD/stuff/okkama-docs/docs/design/7-inline-first-plan.md`.
  Static short-class admission, call-history prediction and worker-first improvements are alternatives for
  approval, not adopted execution policies. A prefetch=true diagnostic also needs separate authorization
  under D-7(a)'s narrower runtime-edit boundary.

## macOS 12 is set per package, not workspace-wide (#1446, 2026-12-12; settled by me, within #1173)

- The owner's #1173 contract stands: okkama, sparrow and blade ship with minos 12.0 and chained fixups.
- `tools/cli-build.rs` sets `MACOSX_DEPLOYMENT_TARGET=12.0` with `cargo:rustc-env`, so only the three CLI
  packages' rustc (their bins and tests) links for 12.0. No `[env]` deployment target in `.cargo/config.toml`:
  it reached host proc-macro dylibs, which a 12.0 target links with chained fixups by default, and the CLT
  linker's output then fails to `dlopen` (mis-aligned LINKEDIT string pool). Other crates, C dependencies built
  by `cc` and proc-macros keep rustc's default target (11.0 arm64, 10.12 x86_64), as before #1173.
- Rejected: `-no_fixup_chains` for proc-macros (no per-crate-type hook in cargo for third-party crates);
  setting the variable only in release/package scripts (plain `cargo build` would ship 11.0 binaries); a
  `-mmacosx-version-min` link-arg for bins (relies on the driver's last-flag-wins over rustc's own flag).

## Int arrays as collector leaves; builder sizes learned per site (#1186, 2026-12-12; Fable §9 and its CP0 verdict)

- `heap::SMALLS = 1 << 31`, the header's last free bit: a flat Int array (not SHARED, TRIE, BUFFER or PACKED)
  whose elements are all tagged small ints. Sound because no element of such an array is written after a safepoint
  can see it (the writer audit, okkama-docs `0710-1186-cp0.md`). One writer, `set_smalls`, which refuses an
  ineligible array in every build; one contract: any even word (zero included) in a SMALLS array is a violation,
  checked by the debug/stress re-scan in `mark_and_queue`.
- Set lazily by marking, when a flat Int array is first marked in a collection (`mark_and_queue`'s ARRAY arms), so
  before #1185's `long_elements` ever sees it: a tag AND over the elements, stopping at the first even word; clean
  arrays are marked SMALLS and not queued, others are queued as before (a run past 256, else `trace_object`). Never
  in `trace_object` (shared with `reachable`/`reached_bytes`). Deviation from the CP0 verdict's "at the pop": the
  pop-time test cost every popped object a header test (08-roles +0.5%, 11-ownership +1.6% steady instructions,
  heaps of objects); in the ARRAY arms only arrays pay. Same rule, same order relative to the runs. Set at birth from known-small
  elements: copied slice, flat concat of SMALLS parts, the small-int sort (`sort_natural` now says when it took that
  path), the canonical empty Int array, `removed`, `replaced` with a small item. No `builder_finish` scan (not
  needed by the counts). `SPARROW_CORE_SMALLS=0` is the A/B switch.
- Learned builder sizes: the JIT numbers each `builder.new` by `(function, pc)` (from 1; 0 = none, the interpreter
  and the generic path); the site rides in the BUILDER header's payload (every payload reader tests the kind first).
  The table lives in the JIT's boxed cold state, renamed `Cold` (was #457's `Batches`), so `Runtime` keeps its size.
  A hint is the last length, used only when the last two lengths agreed within 2× (`HINT_AGREED`, the entry's top
  bit): without it 10-app gave 1.7 M unused elements per 20 repetitions. The room is taken at the builder's **first
  push** (the helper a builder without room calls), not at `builder.new`: a builder that stays empty allocates
  nothing (with room at creation, 10-app allocated 246 000 more buffers and lost 2.7% steady instructions).
  Results under 64 elements (`HINT_MIN`) are not learned and clear the entry: the table is not written for the
  many short builders of real code (10-app +1.5% otherwise). `SPARROW_CORE_BUILDER_HINTS=0` is the A/B switch.
- The two counters (elements traced, elements scanned) are kept only with statistics or devtrace on: reading every
  popped header for them cost 08-roles and 11-ownership 0.5–1.6% of steady instructions.

## One library, one extension: identity is the `dlopen` handle (#1443, 2026-12-12; settled by me)

- `ext::load` caches by canonical path as before; behind it the loader keeps one answer per `dlopen` handle, so
  every path to one file (repeated, symlink, hard link) yields the same `Extension` (same `exports` Arc) and
  `same_descriptor` binds it once. The handle, not device+inode: it is what the OS itself treats as one library
  and the identity #1321's attach already uses.
- Two different files (a copy) are two extensions; a symbol both export still fails with
  "duplicate extension symbol S in two extensions", text unchanged.

## macOS startup: chained fixups only (#1173, owner, 2026-12-12)

- The ~14.9M retired-instruction gap above empty Rust+mimalloc is mostly dyld work: ~11.2M extra binding and
  ~3.0M extra rebasing, not eager initialization of a runtime subsystem. Returning before Rust's entry retains
  almost all the cost. Initializers, std init/exit and CLI work are measured separately in state.md.
- Direct component-library binding is an experiment, not an adopted macOS dependency contract: Sparrow
  `--version` 31.875M → 19.830M, but it depends on the internal partition of `/usr/lib/system`.
  The owner chose **chained fixups only**, with the minimum macOS raised from **11.0 to 12.0** on both
  Apple Silicon and Intel. This supersedes #1146's deferral of chained fixups. Keep the normal libSystem
  umbrella: depending directly on Apple's internal component partition is outside the accepted compatibility
  contract. No direct `/usr/lib/system` binding is adopted.
- Cargo defaults, Make/install, both PGO stages and release packaging must agree on chained fixups and
  macOS 12.0. A shared CLI build script scopes the linker flag to macOS executable targets; it survives
  Make/package/PGO `RUSTFLAGS` overrides and avoids forcing chains on host proc-macro dylibs (the current
  CLT can emit an un-loadable LINKEDIT string pool). Packaging checks Mach-O even for `--no-build`.
  Linux and wasm flags stay unchanged.
- Counts use the exited child's `RUSAGE_INFO_V4.ri_instructions` when sandboxed time(1) cannot read
  `kern.clockrate`. Store raw shuffled samples and executable hashes; never substitute wall time or convert
  instruction savings to milliseconds on the shared machine. Final packaging-profile A/B and load-command
  verification are recorded in state.md, separately from the earlier attribution prototypes.


## Memory: the mark work list and compiled units' contexts (#1185, 2026-12-12; Fable's design §5, implementer)

- Footprint is the figure of record; RSS only at memory-pressure level 1. Each kept lever has a process switch read
  once (heap construction, the first JIT), so the quiet-window A/B runs one binary.
- Marking takes a long array (more than 256 traced elements) or builder buffer 256 elements at a time, once the
  work list is empty (`Marker::slices`). The list had held every element of every live array at once, and the heap
  kept that capacity (08-roles 2 MB, 11-ownership 1 MB). What is marked is unchanged; only the order is.
  `SPARROW_CORE_MARK_SLICES=0` traces arrays whole.
- A compiled unit keeps its `CompiledCode` (`Unit::code`) and the names its relocations use. The rest of its
  Cranelift context (CLIF, analyses, the register allocator's scratch) is dropped right after codegen, on the thread
  that built it. Speculated units can wait the whole run, and their contexts were most of the compile worker's cost
  (bench/startup cli.ok: 27.2 → 19.6 MB). `SPARROW_CORE_KEEP_UNIT_CONTEXT=1` keeps them.
- Rejected with numbers (Fable's levers 1 and 2). An idle compile worker retiring after 50 ms (`IDLE_MS`) never
  fires in a cold ladder run, and on 04-bigint it cost +3.7 MB of footprint: the thread's pages were abandoned and
  the dropped units were compiled again on the VM thread. At 1 to 5 ms it saved up to 0.9 MB on some programs and
  added up to 14% instructions on others. Keeping empty pages by the last cycle's page use (instead of a threshold)
  changed nothing on the ladder, because the programs that keep empty pages use as many again.
- Also measured and not taken: mimalloc options (purge delay, page retention, v2 instead of v3); `mi_collect` on the
  worker or the VM thread after compiles; in-place growth of large builder buffers in reserved address space (the
  moved buffers' memory is reused, so the peak did not change). `COLLECTION_FLOOR` stays at the owner's 4 MB (#920);
  2 MB would give −1 to −2 MB.
- On a plain build, 00-hello's RSS is mostly pages of the binary: RSS minus footprint is about 4 MB there, and about
  1.3 MB on the PGO build. The ≤ 5 MB target therefore depends on which binary is measured (D-1185, owner).


## Every may-reach-identity test through `interesting` (#1444, 2026-12-12; Fable's design §8a, implementer)

- `fields_may_reach_identity` (`created_built`, and through it `packets::holds_members_of`), machine code's
  `pointer_may_reach_identity(…, false)` (same commit), `message_identities` and the `lent.rs` stop walk ask
  `heap::interesting` for their own kinds; no site widened its kinds. The unbound-reference rule stays.
- Effects: an object whose fields are only inert containers gets no identity (an empty collection, the shared
  empties); a held packet member with only inert fields no longer dissolves its packet; a message walk skips
  inert containers and objects that are no identity (#905), where it descended into every object whose type can
  reach a destroy.
- Machine code's inline test is a pre-filter: the `created` helper decides in Rust, so the engines cannot
  disagree on identities; the twin's test is shown by the helper calls it saves.
- Check mode (`SPARROW_CORE_CHECK_INERT=1`, debug builds): a field skipped only for INERT is checked by a fresh
  scan; `message_identities` runs the old filter too and compares; the stop walk checks each inert container it
  skips.

## The end's walk remembers what it proved, for one epoch (#1396, 2026-12-12; Fable's design §13d, implementer)

- `of_the_end` keeps the frames a true verdict walked (`tasks::EndMemo`, boxed in the cold part of `Runtime`) and
  stops a later walk at the first of them. Valid while `Runtime::end_epoch` and the end's `from` stay; a false
  verdict is never kept (#1411). `publish`, `listen`, `settle` and `schedule`'s loop are not touched.
- The epoch is bumped (`Runtime::end_changed`) in exactly these places: `remove_waiter`; `Runtime::abandon`, the one
  way to set ABANDONED (forget_abandoned, abandon_spawned, await_root_destroy, the root closer's close of a running
  Future in failures.rs); when an `INBOX` driver settles (`drivers::inbox_settles`, on the arms of the collections and
  the stream completion, the only drivers that set INBOX: Fable placed it in `drive`'s loop; moved there because the
  flag test cost the channel cell +0.6% instructions); every collection
  (`collect_at_safepoint`, the only collection of a run); `Runtime::end_new`, the one way the runtime makes an `End`.
  Adding a waiter bumps nothing: only the end's own frames run during the end.
- The three direct `settle` calls in tasks.rs cannot settle a frame still listed as another frame's waiter:
  `settled_new` settles a fresh Future; `complete_action` (and `finish_inputs`' publish) settles a body frame that is
  running, so its await is over (woken by `publish`, which empties the awaited Future's list) or was left by
  `deliver_cancel` (`remove_waiter`); `cancel` of a COLD Future settles one that never ran. No fourth bump.
- The memo is also keyed by the end's `from`, so an `End` made by hand (the tests) cannot reuse another end's set.
- `SPARROW_CORE_END_MEMO=0`: the walk of #1394 (the single-binary A/B). `SPARROW_CORE_CHECK_END` (default on in a
  debug build): every memo hit is followed by the full walk, which must agree, or the runtime panics with the frame
  and the epoch. The CLI's root-cleanup and REPL harnesses set it to 1, so the gate profile checks too.
- `SPARROW_CORE_STATS` line `end walk steps` (`tasks::END_WALK_STEPS_STAT`): frames the end's walks examined, the
  cross-check's not counted.

## INERT: header bit 30 for empty structure indexes (#1183, 2026-12-12; Fable's design and CP0 verdict, implementer)

- `heap::INERT` (1 << 30): the container reaches no identity and never will. `Heap::set_inert` is the bit's only
  writer and refuses, in every build, all but reference arrays that are not buffers, closures, and finished map
  and box payloads. A fresh header clears it (CP0: every allocation writes the whole word), so nothing forgets it.
- One table-driven predicate `heap::interesting(header)` for the walk's leaf pre-check, `may_hold_identity`,
  `may_reach_free` (with its owner test), `lone_free`/`lone_frame` and `inherit_summary`. `fields_may_reach_identity`
  (and `packets`), `message_identities`, the `lent.rs` stop walk and machine code's `created` test keep their own
  tests until #1444 (v0.7.11): identity creation and serials are unchanged, so destroy traces compare byte for byte.
- Machine code reads INERT only in the region-add test (`SUMMARY | INERT`).
- Set by a walk where it found an empty index, and at birth (`arr.slice`, `arr.concat`, `map.new`, `map.merge` of
  parts that reach none; an empty inherited slice index; the shared empty array and map). `MapDiff`, `replaced`,
  `removed`: only if counts ask for them.
- A map builder is a `MapValue` with `building`: a walk pushes its values every time and never indexes,
  summarizes or marks it, and the walk is not plain (no packet over what `mbuilder.put` still writes, as over a
  buffer). This also closes the stale-index hole a builder had before.
- A region, packet or lent holder (`Heap::region_shaped`) met by a walk through a field of region type (eager
  regions: the interpreter, `SPARROW_CORE_PLAIN`) is walked every time and never indexed, summarized or inert
  (fix of 2026-12-12, found by the region tripwire in the interpreter-only build).
- `SPARROW_CORE_INERT=0` sets no bit; `SPARROW_CORE_CHECK_INERT=1` (and debug builds) compares every inert
  container set or skipped with a fresh scan. Region writers and `created` debug-assert the bit is absent.

## Tiered runs: start in the interpreter, compile hot code (#1515, 2026-12-15; owner approved the epic, design Fable)

- `SPARROW_CORE_TIER=CALLS,EDGES`, 50,5000 by default since #1519 (owner, 2026-12-16: the default once the full benchmark
  set shows no regressions); `0` compiles every function at its first call. The thresholds are flat: 30..200 calls and
  1000..20000 turns differ by a few percent on the ladder.
- Hot code is made behind (#1519): the VM thread emits the unit, a worker runs Cranelift, the interpreter goes on, and a
  later call or back edge installs it (`promote`, `finish_promotion`). Code needed at once (an async body with a loop, a
  small-int loop, `compile`) is waited for. A hot function is emitted only when no callee of it is being made
  (`callees_behind`): its calls are then direct, and how fast the code is does not depend on the worker's timing (11-ownership
  ran 7% slower without it). Under a budget, polling or a session the VM thread makes it.
- A run that reports on compiled code (`--stats`, a dump, `SPARROW_CORE_PROFILE_COMPILE`, `OKKAMA_DEV`) compiles all of
  it unless the switch says otherwise: interpreted code is not in those reports.
- `cargo test` sets `SPARROW_CORE_TIER=0` (`.cargo/config.toml`): the suites run most code once and would test the
  interpreter alone. t/'s `sparrow` configuration does the same; `sparrow-tier` (`2,2`) mixes the engines.
- One way only: a live activation moves from the interpreter to compiled code, never back (the engines represent a region
  that was not made differently).
- **Priority (owner, 2026-12-16): the steady speed of compiled code comes first.** The interpreter and the compiler are
  improved only where Sparrow's compiled code loses nothing by it.
- So code entered at a loop header is as good as code compiled from the call (#1519): it has a small-int version too
  (`loop_version`, `enter_small_loop`), and it knows the function's constants (`constant_registers`; without them `i % 7`
  was a division). A restart of the small-int version enters the general code of the same entry, from the registers the
  interpreter left: the small-int version never writes them, keeps their references alive, and goes on with copies of the
  live builders, the only values changed in place.
- OSR is part of the first version: a static choice (functions with loops compiled at once) gained 4% on a small script and
  made the CLI fixture slower than the JIT.
- No per-function trampolines: compiled code reaches a function without code through `rt_call_cold`. The roots of a mixed
  stack are the union of both engines' walks.
- An activation keeps one name in traces on both engines: an async body its heap frame, an OSR activation its interpreter
  register base, whose registers stay on the register stack until it returns.
- A closure's entry word (#1110) may be 0 when its function has no code yet; in a tiered run `closure_target` fills it at a
  call. Closure entries are compiled by hotness, not requested by the code that makes the closure.
- A function the JIT cannot compile stays interpreted and is not tried again.
- #1516: a function's code has three entries (`jit::Entry`): the body, a closure entry, an OSR entry at a loop header. An
  OSR entry does not poll at its start: the back edge it comes from was the step.
- #1520: in a tiered run an activation waiting for other code roots only what it needs afterwards (`Plan::wait`): live after
  the call for a callee, live before the instruction for a helper that runs other code (intrinsics, awaits, settles); the
  dead registers are cleared. A suspended body clears them as the JIT's does. The interpreter alone keeps rooting every
  register: it is the oracle and must not depend on the liveness analysis.

## Startup attribution and tier scope (#1404, 2026-12-12; owner D-1404(a), Fable §11/§17)

- 0.7.10 delivers attribution, a release retrospective and cheap no-compromise fixes plus a tier design;
  building the tier is a next-release epic. Phase A's table is reviewed before Part B.
- Proof on the shared machine is native retired instructions and deterministic counters, not wall time.
  Compile-worker-dependent attribution sets `SPARROW_CORE_COMPILE_THREADS=0`; separate call-count instrumentation
  changes emitted code, so it runs apart from the phase samples. `jit compile` is emission; `jit codegen` is new
  separate telemetry. Packaged builds retain the existing devtrace compiled-out contract.
- Historical controls must exist in that release: v0.5.8/v0.6.0 lack a Sparrow interpreter and worker. An ignored
  env switch is not an engine comparison; mark it missing. Match each runtime with its compiler and stdlib.
- Research result: repeated native retired-instruction pairs v0.5.8 → v0.6.0 decrease 764.650M → 669.242M
  (−12.47%; 5% material criterion). High whole-process CLI cost predates Tweed; no known-good v0.6.0 is invented
  for a binary search. Current worker=0 is 540.393M JIT / 61.358M interpreter; measured first-call compilation
  is 87.68% of the separately instrumented total. No Part B fix is claimed from historical improvements.
- The tier document is a proposal, not approval of thresholds, defaults or an ABI change. #1147's once-called
  long-loop objection remains: call-only promotion is insufficient; a complete design includes back-edge OSR.


## Float groups: one finiteness test per group, exact replay (#1184, 2026-12-12; design Fable §7, CP0 and CP1 rulings)

- A group: a straight run (no leader after its first instruction) of float.add/sub/mul/div, float.neg/abs, move,
  const, float.cmp; 2..16 checked operations; it ends at its last checked operation. Off in functions with
  handlers, async bodies, plain code. An inlined callee groups (no handlers; the caller's handler sees only the
  caller's registers).
- The sink rule (CP1): a checked result is tested exactly when no later checked operation of the group carries it
  (+ − × operands and ÷ dividend carry, through neg/abs/move; a divisor and a comparison do not). It is the lemma
  alone; no liveness analysis. `all` (every checked result) stays as a switch value.
- The cold replay (CP1): the group's inputs are the cold block's parameters (opaque to the egraph), the operations are
  recomputed in CLIF, and the first non-finite result goes to its operation's own slow path (rt_float, check(pc),
  trap), which is terminal: no value lives across a call. The replay through rt_float calls is rejected (it kept the
  inputs live across calls: spills in the hot loop). Every replay block is marked cold by hand.
- `SPARROW_CORE_FLOAT_GROUPS=0|all|sinks`, default `sinks`; the quiet window confirms the time through the switch.

## JIT code pages: batches with riders, parked until called (#457, 2026-12-12; Fable's design, implementer; the batches were removed by #1453)

- W^X stays literal: no finalized page is written again, no RWX, no writable alias (owner's review on #457).
  Packing by remapping (Fable's Stage C) is not for now.
- A batch's membership and order depend only on the program and the order of demands: a rider is completed
  (waited for, or compiled on the VM thread when still queued), never sampled from what the worker finished.
- Riders commit no page: admitted only while `size + alignment` fits in the room the allocator reports for the
  batch's last page (`code_memory::Meter`). At most 16 riders of at most 64 SPB instructions; each 64-byte aligned.
- #933 now reads: every **demanded** function starts on a page of its own at the shift; riders follow it.
- Riders are published at their first call, not with the batch: their stack maps and ranges are registered with
  the batch; a rider stale at its call, or called after a budget or polling made background codegen unavailable,
  is compiled again (anonymous FuncId), so published code is always what #1147 would publish.
- A callee that fails to compile or define is left out of the batch and fails at its own first call.
- `SPARROW_CORE_CODE_BATCH` (`0`, `callees`, `page`) was off by default; the A/B showed no gain (#1453).

## Large `@byte` without a copy on the VM thread: `okk_extras` revision 2 (#1300, 2026-12-12; owner D-1300 a, design Fable's 0710 note §13c)

- Five entries, signatures as §13c: `bytes_retain`/`bytes_release` (a retained view), `bytes_alloc`/`bytes_finish`/
  `bytes_discard` (a block the host allocates and adopts). Large values only (more than 1016 bytes: no small cell);
  no adoption of a foreign buffer. Checked mode answers UNSUPPORTED for `bytes_retain` (the copy path).
- Heap (`heap.rs`): `pin_bytes` keeps `(address, Arc<BytePin>)` in `pins`, roots of every collection while held;
  released pins leave the list at the next collection (the safepoint). `Heap::drop` moves a held pin's block out of
  `large` into the pin, which frees it at release, so a detached execute never reads freed memory. `ByteBlock` is a
  raw `Block` of the large-array layout from the global allocator; `adopt_bytes` writes the header, zeroes the
  padding, shrinks the block (realloc, as `take_large_buffer`) and gives it to `adopt_large`; a small `used` is
  copied. No `@byte` reader changed.
- Memory: a pinned value stays live heap memory; a block counts when finished (`preflight` checks the budget there).
  `--stats` reports `extension @byte bytes pinned`. `RANGE` past 4 GiB or on allocation failure in `bytes_alloc`.
- `OKKAMA_EXT_BYTES_VIEW=0` (default on) offers the five entries null (the old-host path, one binary).
  The extras table is now built once from both switches (`native_ext::extras`).
- Counts: devtrace `extension byte copies on the VM thread` / `extension bytes copied on the VM thread`: host
  copies, `bytes_new`, and views an async `prepare` reads (its job copies them).
- Naming (owner, 2026-12-12): `HeldBytes` (the retained argument view) and `HostBytes` (the host-allocated result
  block), names without collisions; the SDK stays compatible as 0.1.1. Fable's guards: `extension!` refuses a
  state named `HeldBytes`/`HostBytes` ("belongs to okkama_ext since 0.1.1"); the macros accept the two only bare
  or as `okkama_ext::Name` and refuse other paths ending in those names. `Bytes` is free again (the #1205 alias
  test is back to `type Bytes`).
- SDK: `HeldBytes` (argument; `Arc`-shared; releases on the last drop; `is_view`) and `HostBytes` (result; fixed capacity;
  host block or `Vec`; discards on drop; `is_host_block`). Fable's review: `HostBytes` falls back to a `Vec` only on
  `OKK_UNSUPPORTED` or without the entries; `OKK_RANGE` (no memory, past 4 GiB) is `try_with_capacity`'s
  `HostBytesError` and `with_capacity`'s panic, which fails the call (`OKK_PANIC`), never a second allocation of the
  same size (a Rust allocation failure aborts the process). `&[u8]` and `Vec<u8>` unchanged. The macros map both
  names to `@byte` (guarded as above).
- Tests' extras tables no longer list fields by hand (`..zeroed()`, offsets after `size_of::<okk_extras>()`), so a
  new revision does not break them.

## Cancellation notification: `okk_extras` revision 1 (#1289, 2026-12-12; owner D-1289 a, design Fable's 0710 note §13b)

- Entries `cancel_watch(cancel, notify, data)` and `cancel_unwatch(cancel)`, signatures and comments as §13b, with a
  typedef `okk_notify` (same C type). A null `notify` or `cancel` returns `OKK_RANGE`. Offsets asserted (8, 8+P).
- Host (`host/native_ext/asynchronous.rs`): `Cancellation` gains `Mutex<Listener>`; `request()` (the cancel closure,
  `Pending::drop`) sets the flag and fires; `notify` runs only under that lock, so `cancel_unwatch` cannot return while
  it runs (stress test; the mutation "notify outside the lock" fails it). `Job::execute` drops any registration left
  when execute returns. Run interruption: one process ticker thread (`sparrow-ext-cancel`, 2 ms), only for watched
  calls of runs with an interrupt flag, sleeping on a condvar otherwise; devtrace `extension cancel ticker`. If the
  thread cannot start, `cancel_watch` answers UNSUPPORTED.
- Fable's review (2026-12-12): accepted with two contract additions, done. `notify` must not call `cancel_watch` or
  `cancel_unwatch` (it runs under the registration's lock); the host refuses them from inside a `notify` (a
  thread-local flag: `OKK_RANGE` and nothing) instead of hanging; `OKK_RANGE` is listed among `cancel_watch`'s
  statuses. The null rule (`OKK_RANGE`) and the #1321 SDK header-size fix were accepted.
- `OKKAMA_EXT_CANCEL_WATCH=0` (default on): the host offers revision 1 with both entries null (rule 1, "in a mode"),
  so the old-host path runs on one binary (tests, the coordinator's A/B).
- SDK (`watch.rs`): `Entry::sync` registers with the host when both entries are present and OK comes back, else with
  the watcher thread; registration runs without the entry's state lock (the host may notify inside `cancel_watch`
  and holds its lock while notifying; lock order: the entry's `via`, the host's, the entry's state). Public API
  unchanged. The SDK reads the extras header through `u32` reads and accepts a table of 8 bytes or more aligned
  for `u32`, never `size_of::<okk_extras>()` (that grew with revision 1).

## Extension ABI evolution: optional `okkama_extension_attach` and `okk_extras` (#1321, 2026-12-12; owner option 1, contract Fable's 0710 architecture note §13a)

- ABI 1 stays (descriptor, `okk_host`, callbacks, number 1). An extension may export
  `uint32_t okkama_extension_attach(const okk_extras *)`; the table is `size`, `revision`, then function pointers,
  appended only. Revision 0 (0.7.10) has no entries; #1289 and #1300 append the first ones, in that order.
- Host (`sparrow-core/src/ext.rs`, loader `open`): after the descriptor is accepted, under the cache lock, `dlsym`
  with `dlerror` cleared; missing symbol = plain ABI 1. Called once per process per library: keyed by the `dlopen`
  handle, so a hard link (another canonical path, same handle) gets the first answer. Non-OK status refuses the
  library with "okkama_extension_attach refused the host (status N)" under the library's name. The table is
  `host::native_ext::EXTRAS`; `ext::extras()` is public for embeddings that register with `from_static` and call
  their extension's attach themselves. Devtrace `runtime` event `extension attach`.
- Rules 1–8 of §13a are in okkama_ext.h and docs/extensions.md. Presence = `offset + sizeof(pointer) <= size` and
  non-null; the SDK ignores a table under 8 bytes and keeps the first usable one; its export always returns OK.
- SDK API: public `okkama_ext::extras::{revision, size}` (`None` on a host without extras); the typed accessor
  `extras::get::<E: Entry>()` is crate-internal, so okkama-ext's API still names no C type (#1238). Entries are
  read through raw pointers at their offsets, never through the Rust struct (an older host's table is smaller).
- Header: the extras section sits between `/* Extras (#1321) begin.` and `end. */`; `abi_1_is_the_released_abi_1`
  hashes the header without it (constant unchanged, so ABI 1's declarations are byte-for-byte those of 0.6.8–0.7.9);
  `extras_only_ever_append` pins the section's declarations and a per-revision entry list (each row a prefix of the
  next).
- Versions: okkama-ext 0.1.0 is on crates.io (2026-12-05); this change makes the tree differ from it, so the next
  publication is 0.1.1 for all three crates (rule 8). Not bumped here (coordinator's call).

## Working protocol: local fast checks, batch CI, two workers, In Testing (owner, 2026-12-12)

- Whatever runs faster locally than in CI runs locally and is mandatory before a change goes into the pool
  (release) branch: clippy and the tests of the touched crates (`-p <crate>`), the OCS cases and families of the
  change on both engines. The test hook allows `-p` runs; workspace-wide runs, GC stress and the full-suite scripts
  stay in CI. This replaces the 2026-11-17 narrow-only rule.
- CI runs batches: about 7–10 tickets in the pool branch, then one CI/Wave run. No per-ticket CI before merge.
- Workers: two at most at first; from 0.7.10 the owner's agent trial — the coordinator leads, at least four agents work at all times (Codex included), Fable is the chief architect and reviewer. Agents get only tickets provable by tests and load-independent counts; quiet-machine timing comes last, run by the coordinator.
- Board: a ticket done, verified locally and merged into the pool moves to In Testing; Done only after the batch
  run is green. Never close a ticket to tidy the board.

## Literals: one heap value per program instruction per runtime (#1222, 2026-12-12; design Fable, 0710-fable-architecture.md)

- A string or big-integer literal is one word per runtime, keyed by the `(function, pc)` of its `const` (or
  `trap`) instruction: `sparrow-core/src/literals.rs`, field `Runtime::literals` (boxed, cold end). Every inline
  site (the key inside `inline_call` is the callee's), closure entry and re-emitted background unit takes it; the
  interpreter's `make_plan` uses the same table. The engine's own failure texts (`ARRAY_INDEX`, `INACTIVE_CASE`,
  `UNREACHABLE`, a stub's field message) are shared by content (std keyed hash, #1103).
- Roots unchanged: a word is pushed to `constants` once, when made; the table is a lookup, never scanned. Sharing is
  safe because one word already served every run of a site (no write through a literal; strings and big integers
  have no identity).
- Not equal counts by design: the JIT still makes the literals of code it compiles but never runs (an inlined callee
  on a cold branch, a closure entry compiled ahead) and its engine texts ahead; the interpreter only those of the
  functions it calls. The bound is the number of distinct literals, not of sites.

## #7 inline-first of blocking native work: HOLD, investigation before any code (owner, 2026-11-08 and 2026-12-12)

- Stays in the backlog (2026-11-08): PostgreSQL and server databases come first. The 2026-11-09 review of the
  proposal is the contract: a SQLite progress callback interrupts a running `sqlite3_step()`, it does not
  suspend it, so no operation may be migrated to another thread mid-flight and no interrupted statement may
  be replayed transparently (writes, transaction state, side effects and row iteration are not restored by a
  restart). Cancellation, interrupt lifetime, statement/cursor lifetimes, exact error propagation, autocommit
  reporting and cleanup after a cancelled success must all be preserved; `L11.sqlite.throughput-lifetime`
  pins the fetch cancellation point.
- Owner, 2026-12-12 (D-7 a): an investigation and a plan in 0.7.10; nothing is built without approval.
  Preferred direction is cheaper dispatch (reply and publication inside the existing
  per-connection thread), with fully inline execution as a diagnostic experiment only and connection
  ownership migration at idle boundaries as research.
- The code-side investigation and the measurement protocol are in `docs/inline-first-7.md`. No runtime, std
  or conformance change has been made for #7.

## Migrating off role equality (#1351, 2026-12-12; owner contract #1348, choices settled by me)

- A private role behind a public value with a documented `==` gets a hidden closed form in
  the stored field (UrlParts: `UrlHostForm`); the role stays for behaviour. No public
  declaration changes; `inventory_std.py --check` stays current.
- A CAS on a payload that cannot compare becomes a CAS on a private `Atomic<bool>` claim,
  with the payload stored by `replace` before the waiter is woken (os/port `PortWaiter`).
- Tests compare deliberate projections (`kind()`, dispatched text, `xml()`, canonical UUID
  text), never identity. Where a public role made an equality unobservable (HtmlEventCursor),
  the comment says so; the hidden object is not changed.
- Packages migrate in tests only, through a comparable mirror of their value enum (ClickHouse
  `ValueForm`); a UUID compares by canonical text, so two implementations of one UUID are
  now equal (they were unequal under role equality). Stated in the package PR.
- Staging cases that assert Allowed are marked in `notes` and flipped by #1352, not here.

## Generic equality obligations (#1350, accepted design, 2026-12-12)

- Use declaration granularity, like #242 key parameters: any equality use marks the
  declaration's parameter, and a finite fixpoint transfers that obligation through
  nested specializations. This avoids holes through dispatch, bound actions and
  implicit calls; #1351 owns migration, #1352 switches roles from Allowed.
- Atomic<T> remains legal without CAS. A compare_and_replace call checks T;
  extracting its bound action checks too, before an action type erases the receiver.
- Track written body annotations and inferred constructors separately from key_uses:
  key_uses misses annotations without construction and enum/role specializations.
  Preserve the first action/span and structural path as the diagnostic witness.

## DEC-04: symmetric explicit ADT equality (#1349; owner comment in #1348, 2026-12-12)

- For binary `==`/`!=`, an explicit payload-free constructor on either side selects
  tag-only comparison, without any payload comparability obligation. This supersedes
  the original right-first selection.
- Otherwise every explicit payload constructor requires comparability of the fields
  of its own case, including when the other constructor names a different case.
  Equal tags compare that case's fields; unequal tags are unequal. With just one
  explicit payload constructor, only its case is required, as before.
- Explicit type arguments (`Maybe<Pricing>.none`, `Reading<int>.missing`) and grouping
  (`(Maybe.none)`, `(PaymentResult.rejected("x"))`) preserve constructor recognition;
  `explicit_variant_case` already covers both through `variant_receiver` and grouping
  removal. Bindings, constants and action calls do not gain constructor status.
- Operands still execute exactly once, left to right, including their constructor
  arguments on unequal tags. Runtime lowering can select either checked payload case:
  matching tags imply the same case; differing tags short-circuit before payload reads.
  RolePolicy stays Allowed; the #1350 generic obligations follow both selected cases.

## Static equality boundary for 0.7.9 (#1349; owner contract #1348, 2026-12-12)

- One compositional query rejects statically reachable any, caps and handles, through object
  fields, arrays, map values and every variant payload. Map subtraction only removes keys.
- Declaration summaries reach a finite fixpoint over fixed refusal witnesses and required
  parameters, cached on the registry (rebuilt only when declarations were added). Witnesses are retained on first discovery so recursive
  paths cannot grow on later rounds. Growing variants remain refused at declaration; the
  query terminates independently of that registry guard.
- Only binary `==`/`!=` recognize explicit resolved constructors from AST (symmetric
  selection per DEC-04 above). They compare tags and the required payload, with once-only
  left-to-right operand evaluation. General comparisons, assertions, searches and value patterns gain no
  constructor exception. No constant propagation or call inlining grants it.
- Per the #1349 staging instruction, RolePolicy is Allowed until #1352; Param remains
  allowed pending #1350. Numeric/action/Future identity and runtime ValCompare stay unchanged.
- Module const evaluation uses the same expression checker; its existing inability to store
  variant values is retained. No constant expressiveness is added for the otherwise
  inexpressible module-constant constructor row.

## A variant pattern on a role (#1438, 2026-12-12; ruling by the coordinator, wording settled by me)

- A value of a role type is never taken apart into one of its implementations (#1400 grid C09), so a variant
  pattern (`Enum.case(…)` or `Enum.case` of a variant, error enums included) on a role-typed subject is rejected.
  Wording, at the pattern: `Variant pattern Coded.coded(code) cannot take apart a value of role type Error; match on
  a value of the enum type Coded`. The same text for a plain role and `Error`, at the top of a `match` (the scalar
  path, which used to read the pattern as a value: `Undefined variable "code"`) and in a payload of role type
  (which said `Pattern … cannot match payload "f" of type R`).
- The refused pattern's names exist with the error type (no cascade), and a `match` used as a value reports nothing
  more about coverage. A payload-free enum case or any other value against a role keeps `Cannot compare R and E`.

## Compiler findings of the #1400 review (#1433–#1437, 2026-12-12)

- **Based literals** (owner 2026-12-07, #1400 A05; #1433): `0x`/`0b` literals are exact `int`s of any width, like
  decimal; only bitwise operations keep the signed 64-bit window (a run failure outside it).
- **Argument order** (owner 2026-12-12, DEC-03 option a; #1434): explicit arguments run in the order written, then
  the left-out defaults in declaration order, for action calls (object, role, native) and constructors, shorthand
  ones included; a shorthand constructor's omitted field defaults run inside the constructor, after its arguments.
  Settled: THIR keeps arguments in parameter order and carries the evaluation order beside them (`Call.order`),
  so every consumer that matches on `Call` keeps working; no temporaries are introduced.
- **Public constants** (#1435): a public `const` is a public position; its type, inferred or declared, may not
  reach a hidden type, also inside collections. `hidden const` may.
- **Missing entry point** (owner 2026-12-12, DEC-07 option a; #1436): `okkama run` of a module without `main` is a
  semantic error before execution (`FILE: semantic error: Program requires main() declaration`, no position);
  `check` accepts the module and `run -t` runs its tests. Settled: one function, `commands::require_entry`, for the
  CLI and the OCS path; `build`/`exec`/`sparrow`/playground are not changed by this ruling.
- **Constant collections** (#1437): array and map differences in constants compute as at run time.

## Literal subpatterns and case guards (#1241, #1242; owner's contract 2026-12-12, details settled by me)

- Owner, 2026-12-12 (okkama-docs/docs/design/079-language-sketches.md): inside a variant pattern, int literals
  (decimal, hex, binary, leading `-`), string, char, `true`/`false`, payload-free enum cases; floats refused (`Float
  patterns are not supported; compare in the case body`); a constant's name binds and keeps #1244's error. An int,
  string or char column is covered by `_` or a name only (witness `_`), bool by `true` and `false`, an enum by its
  cases. Scalar `match` uses the same checker; only acceptance change: a bool `match` with `true` and `false` is
  exhaustive. Guards `case P [, P…] if cond` (block or compact), one guard for all patterns, `bool`, bindings
  borrowed, patterns first then the guard, false continues; a guarded row never covers but can be unreachable; it may
  call and throw; no await (`Guards cannot await; await before the match`); no guards in `catch`; scalar guards.
- Settled, 2026-12-12: literals are `thir::Pat::Value` of a `Constant` whose type equals the payload's exactly; an
  int literal in a float payload gets the float message; an int literal in a byte payload is refused like a scalar
  byte `match` refuses it (`Cannot compare byte and int` there, `Pattern 7 cannot match payload` here). `Op.add(x)`
  is `Wrong number of variant pattern bindings`.
- Settled: one redundancy wording for both matches: a flat repeat of an earlier unguarded row's case or literal is
  `Duplicate variant pattern` (an enum or variant case) or `Duplicate case pattern` (a literal or bool), any other
  cover `Unreachable case: earlier cases already cover P`. A scalar pattern the checker cannot see into (a local, a
  call, a cast, a float) is checked as a guarded `_` and never reported, so nothing the base accepted is refused.
- Settled: a guard is THIR `MatchArm.guard`, a block of the arm's binding `let`s (payload reads, borrows) and the
  condition; the arm body re-reads them. The decision tree gets `Decision::Guard { row, fail }`; a guarded match
  enters its shared arms and subtrees through `join`, because a guard may rebind a successor local (an `if`
  expression in the guard); unguarded matches keep their bytecode (1732 programs identical). The witness of a column
  no unguarded row names is `_` in the flat path too (the walk's answer).
- Settled messages: `Guard must be bool, got T` (the `expect` wording), `Catch patterns take no guard; test the
  error inside the catch.` (parse error at `if`).
- Owner, 2026-12-12 (the two open questions): `case _ if cond` is allowed in variant and scalar matches as a
  guarded remainder: it never covers and is an error (`Unreachable case: earlier cases already cover _`) only when
  earlier unguarded rows cover every value; it may stand before other cases. Names in a scalar `match` keep their
  meaning (a value compared by `==`, no binding), so a scalar guard reads the subject: `case _ if n < 0`.
- Settled: only `_` alone takes a guard (`case _, 1 if c` stays `Undefined variable "_"`); unguarded `case _` is
  still the `else`. THIR `PatKind::Wild` at the top: a guarded wildcard row in the tree, and the scalar lowering
  tests no pattern for it, only the guard.

## Unicode property classes in Regex Dialect 1 (#1220; owner's contract 2026-12-12, details settled by me)

- Owner, 2026-12-12 (okkama-docs/docs/design/079-language-sketches.md, #1220): General_Category short and long,
  `Script=`/`sc=`, `scx=`, Alphabetic, White_Space, Uppercase, Lowercase, Emoji, `\pL`; negation `\P` only
  (`\p{^…}` a syntax error); loose names (case, `_`, `-`, spaces); an unknown name a syntax error at its offset
  quoting it; inside classes; Unicode 17.0.0 from our own generated tables, not regex-syntax's; ignore_case leaves the
  set as it is, ascii cuts it to ASCII; every valid pattern keeps its meaning.
- Settled, 2026-12-12: names resolve when the pattern is parsed, in `okkama_runtime_core::regex_dialect`, so `okkama
  check` sees an unknown name. Tables: UCD files committed with SHA-256 in tools/data/ucd-17.0.0 (no fetch at
  generation), generator `tools/generate-unicode-properties.py`; General_Category and Script as runs (start + value),
  Script_Extensions as the ScriptExtensions.txt ranges over Script, binary properties as ranges. All UCD aliases of the
  supported values count (`Grek`, `Qaac`, `punct`, `Combining_Mark`, `space`, `WSpace`…).
- Settled: the quoted name is the text between the braces as written (`unknown Unicode property "sc=Foo"`), the
  offset its first scalar; `CompileFailure::UnknownProperty(offset, length)` replaces #1197's `Unsupported`; prepare's
  map reports it as status 1, kind 0 with `length`. An empty or unclosed name, `^`, or `\p` before anything but an
  ASCII letter is plain `invalid regex expression` at that scalar. `\pLu` is `\pL` then `u`.
- Settled: loose matching folds ASCII only (no Unicode case, no `is` prefix); `_`, `-` and U+0020 drop anywhere, also
  around `=`; inside braces verbose mode keeps spaces and `#` as part of the name. A property in a class is like `\d`:
  never a range endpoint. With ascii, `\P{X}` is the complement of the ASCII part of X (like `\W`).
- Not decided (owner): `gc=`, `Script_Extensions=` (long), bare script names, `Any`/`ASCII`/`Assigned`, `=Yes`; they
  are unknown names now.

## Variants with payloads are map keys (#289, owner sketch accepted 2026-12-12)

- A variant is a key type when every payload of every case is a key type: scalar, payload-free enum, value object
  (#212) or key variant, recursively; a variant holding itself qualifies (values are finite trees). Objects may hold
  key-variant fields. Arrays, maps, roles, any, caps, actions and Futures are not.
- Runtime: a variant value is its case's layout object (IR `Variant.cases`), so Sparrow keys it as `Key::Object(case
  layout, payload keys)`: equality is tag then payloads, and order is case declaration order (layouts are numbered
  in case order), then payloads. IR `Type::is_map_key` and Sparrow's `key`/`is_key`/key naming accept `Variant`.
- A type parameter in a key variant's arguments (`%Maybe<T>:V`) is a key parameter (#242) via
  `Registry::mark_key_params`.

## `...` stubs: the owner's rulings (#1402, owner 2026-12-12)

1. A stub that runs is a panic (bug class): no `catch` sees it, defers run, exit 1.
2. `run`, `exec` and `sparrow` warn of the sites of the production code they load; `run -t` also of those in test
   and fake bodies (an imported module's fakes too; its own tests are not loaded, so they do not warn).
3. The file is spelled as diagnostics spell it; warnings follow module load order, lines ascending in a file.
4. `...` stands wherever a statement does (constructor, destroy, successor and anonymous actions, main, tests,
   fakes); where an expression is required (`let x = ...;`, `f(...)`, `defer ...;`, a compact `if` branch, a
   compact `case p: …;`) it is a parse-stage syntax error.

## `...` stubs: how the sites are named, kept and warned of (#1402, 2026-12-12)

Choices the owner's specification left open, settled in the implementation:
- **The text is made in one place** (`okkama_runtime_core::failure::unimplemented_message`): the checker writes it
  into the panic, Sparrow into each warning. A site is named as diagnostics name its file (the root as the user
  gave it, an import relative to the current directory when under it, otherwise as found); a built `.spb` keeps
  the name it was built with.
- **One warning per site, not per line or message**: two stubs on one line warn twice, in column order. Order:
  modules as loaded (imports first, the root's files last), then source order (ruled by the owner, see above);
  conformance cases assert it exactly.
- **The sites are a table of the artifact, SPB 20**, not code: an imported action nothing calls is never lowered,
  and its site must still warn. A new table is an incompatible format change, so the version grows (the #1061
  rule) and every assembly header moves with it; an optional trailing section was rejected because a 0.7.8
  runtime would refuse such a file only by "trailing bytes".
- **Who warns**: every launch that runs the program's code (`okkama run`, `okkama exec`, `sparrow`, `okkama run -t`
  once per run, the playground, the conformance adapter), through the runtime's stderr writer, before any code.
  Not `okkama check`, `lint` or the LSP (no lint rule, per the specification), and not a worker process (the
  launch that started it already warned).
- **No new syntax**: `...` stays the lexer's ellipsis token; at the start of a statement it is a stub, after an
  expression an unpack. Variadic parameters and ranges are unchanged.

## The 0.8.0 language gate: scopes, anchors, report, gate and oracles (#1400 slices 1-3; owner 2026-12-12)

- Owner, 2026-12-12: Fable's recommendations on DEC-01 to DEC-11 are accepted (okkama-docs
  `docs/design/1400-fable-review.md`). DEC-01: owner rulings (issue texts, this file, the OCS ledger), then
  `docs/agents/language.md`, then Bible appendices A and B, then the Bible chapters; the Book is narrative
  only; the compiler is evidence, never an oracle. `conformance/release.json` names language.md and the Bible
  of the release tree. DEC-09: a language case may import only io/stdout, operators, compare,
  collections/iteration, cell, async/atomic and async/event; anything else makes it cross-surface.
- Every OCS inventory and contract has a `scope` (language, tooling, native-abi, stdlib, application,
  cross-surface); a contract whose scope differs from its inventory's gives a `scope_rationale`. The language
  gate counts only `scope: language`. OUT set: TEST.RUNNER tooling; NATIVE.* native-abi; X.EXACT-TRANSPORT,
  X.CONCURRENT-WRITERS cross-surface; X.MALFORMED-BOUNDARY, LEX.DECIMAL-LITERALS, VAL.DECIMAL-SPELLING stdlib.
- A language contract cites only authorities, each Markdown one with an anchor: the heading's section number
  (`docs/agents/language.md#3.4`, `.../a-grammar.md#A.2`) or its GitHub slug (`.../16-enums.md#exhaustiveness`);
  `#NNNN` cites an issue. A case mapped to a language contract inherits its contracts' anchors. `ocs validate`
  fails on a dead path or anchor in the language scope and on the two blanket N/A sentences; elsewhere stale
  references are counted, not gated.
- Evidence is per engine: the gate profile `profiles/language-core.json` names `sparrow-jit` and
  `sparrow-interpreter`; the adapter reports the engine in `--info` (SPARROW_CORE_INTERPRET by the env_switch
  rule), the run summary records it, and the gate requires one run per engine of one suite tree and one
  implementation revision. Verdicts: missing-mapping, not-run, skipped, unsupported, failing, passing.
- Stage tightening (MECH-03) settles each stage by running `okkama check`/`run` and the OCS endpoint; the
  reference decides (Bible 4.9: types before execution, value-dependent failures at run time). The one
  exception is `L00.entry.missing-main-fails`: DEC-07 makes it a rejection, `okkama run` still reports a
  RuntimeError (#1436), so it keeps both stages until #1436 lands.
- MECH-16: `expect.rejection.line` (file and one-based line, no column) and `control_of` (the passing twin).
  The gate requires both for every language negative; the lines are recorded only after reading each
  diagnostic against its source line, and a negative whose first diagnostic is an unrelated error is repaired,
  never relined.
- MECH-06/07/10: `L02.int.overflow-wraps` is retired for `L02.int.exact-beyond-int64` (D-016 superseded by
  R01); CTRL.MATCH-EXHAUSTIVENESS is mandatory and D-024 closed; the projection contracts fold into
  GRAM.REMOVED-SYNTAX (D-001), with the hollow positive and four duplicate `#projected` cases retired.
- Owner, 2026-12-12 (after slices 1-3): `control_of` is required for every language negative, so the gate stays
  closed until every twin exists; L07.catch.error-role-hides-fields keeps check/semantic at its line (a role is
  not taken apart into an implementation's variant, grid C09; the message is #1438 and is not asserted); the 97
  stale references outside the language scope are fixed in slice 10.
- A positive control is the negative's fixture with the one offending expression repaired, as a sibling case
  `<negative id>.control` in the negative's mode (check for a run-mode negative rejected before execution),
  mapped `normal` to the negative's language contracts. Fixtures that differ only in the offending line share
  one control. A control that is not accepted means the negative hides a second error: the fixture is repaired,
  never the control loosened. Where check mode cannot contrast (a module without main), the control runs.
- `rejection.line` 0 is a diagnostic about the whole file (a module without main names no line).
- DEC-06 in the suite: `expect.failure.exit_status` makes a failing run's status normative; every language
  failure case states 1, and uncaught errors name the primary's type. Cause and secondary lines stay unasserted.
- A case that imports a std module outside DEC-09 only because of an unused prelude is cleaned, not twinned
  (L08.shutdown.outstanding-task-cleanup); where std is really used, a pure twin with async/event takes its
  place as evidence and the original stays in the release gate.
- Equality (#1348) is its own contract family, EQ.*, citing #1348 and the decisions of #1349-#1352; the lane's
  cases are mapped onto it, not duplicated. A tag test is never refused, so EQ.CONSTRUCTOR-TAG has no invalid
  aspect; the refusals of explicit payload constructors are EQ.CONSTRUCTOR-PAYLOAD.
- The language gate is a blocking Wave job over the conformance jobs' artifacts (owner, 2026-12-12, after the
  gate passed); the incremental check runs on pull requests in CI and runs nothing. Implementations compare by
  the adapter's source fingerprint, because runners restore probes cached at other commits of the same
  sources; the suite tree hash ignores `*.log` files a job writes next to the runner.
- A reference outside the language scope to a document that moved to okkama-docs is spelled
  `okkama-docs:path` and is checked when that checkout is present (OCS_DOCS_ROOT or the sibling directory).
- The builtin registry `contracts/builtins.json` is written from Bible appendix B; the compiler's `NAMES` table
  is checked against it, so a builtin cannot be added without a row and a language contract.
- Contracts whose accepted rule the implementation does not meet yet keep their old cases with a note naming
  the ticket (LEX.BASED-LITERALS #1433; OBJ.EQUALITY, VAL.COMPOSITE-EQUALITY, COLL.ARRAY-SEARCH-SHAPE
  #1349-#1352); the cases change with those tickets (slices 4 and 8), never to bless current behaviour.



## Release 0.7.8: std reads PKCS#1 RSA keys; the board is a real release (2026-12-11)

- Owner, 2026-12-11: #1431 is fixed in 0.7.8. `ParsedPrivateKey.pkcs8()` accepts an `RSA PRIVATE KEY` block and
  returns the PKCS#8 that `openssl pkcs8 -topk8 -nocrypt` writes for it. No new public names. TLS identities stay
  PKCS#8-only, as documented in net/tls.
- Because of that std change, 0.7.8 is released and not closed as a package-only board.
- Owner, 2026-12-11: every finding and change of a release goes through a ticket with the board's Release field set.
- The micro A/B passes: 24 reliable pairs in the noise, geomean −0.16%.

## Release 0.7.7: the micro A/B passes; package work stays out of the CHANGELOG (2026-12-11)

- No cell past the band (29 reliable pairs in the noise, geomean −0.61%).
- Owner, 2026-12-11: the CHANGELOG lists only work in this repository (language, std, runtime, tools). External
  packages live in their repos (main by pull request, develop as sandbox); a release made only of packages is closed
  without a release and its version is skipped, once every package on its board is done.

## A request cut off by the server's stop ends as `shutdown`, said where the server stops (#1533; owner 2026-12-16)

`ExchangeEnd.shutdown`, log level info, no cause. It is reported by `close()` of the peer (HTTP/1.1) or of the session
(HTTP/2) before the cancellation reaches the handler, so the first report wins and a cancelled handler is never read as a
failure. It means no response had begun; one that had stays `cut(status)`, which keeps the status the client saw.

## The server tells the request how its exchange ended; logs write from that (#1281; owner 2026-12-11)

- A watcher on the request's context, not a completion Future: logging needs no task of its own and the server
  calls a synchronous `ended` at the moment it knows. Four ends: `answered(status)`, `cut(status)` (began, did not
  finish: the bytes may or may not have reached the peer), `reset` (HTTP/2, no status), `dropped`.
- `report` is public because the reporters live in other modules (server, HTTP/2, the test client); only the first
  report counts, so a handler cannot rewrite what the server said after it.
- Log lines keep their format; `-` for no status and an `end` field only when no whole response went out. The time
  taken now ends when the response was written.

## A refused argument names what it clearly meant, inside CliFailure's message (#1403 part 2; owner 2026-12-11)

- Owner chose sketch A: no new API; the message itself ends with "; did you mean --NAME?" and `main` prints
  `token: message` plus `Try '… --help'.` with status 2. Sketch B (`command.explain`) was not taken.
- A suggestion only on a unique nearest name; when two names are as near (`--portz` for `port`/`ports`) or none is,
  nothing is said. What is accepted never changes. The short-cluster refusal suggests only the exact undashed name,
  so `-pinterface` (meant as `-p interface`?) gets no `--interface`.

## Release 0.7.6: the micro A/B passes; the image is published by version, not by pin (2026-12-11)

- No cell past the band (17 reliable pairs in the noise, geomean +1.02%); the runtime's hot path did not change.
- #1237: the Dockerfile pin cannot name a release in that release's own commit (its checksum and tag revision do not
  exist yet), so a manual Image run names the version and reads both from the release itself. The pin stays the
  version the read-only builds check.

## #1421: cancel-async-cleanup's slowdown was code, and a close's rare parts stay out of its loop (2026-12-11)

- Measured, not assumed (the ticket's guess, #1356's walk and `finished_keep`, was wrong: neither runs in the cell).
  The runtime counters per iteration are equal (no walk at all); the instructions are not: +287 per iteration
  (+2.7%, callgrind, exact; the JIT's code is the same 639), all in the close: `region_close_until` grew from 22 to
  33.5 KB of machine code (`finished_keep` and the #1356 pass inline in it, `private_regions` no longer), and its
  loop gained per-close and per-Future bookkeeping (`lend_runnable` called for every Future, the `arrived` drain,
  #1311's re-keeping, `pinned_by_another` called by `region_add`).
- Layout and code are told apart by link orders, not by two seeds: the LTO object linked again with
  `--shuffle-sections` seeds 1–8 (seconds per binary). One link order moves this cell by about 2% (sd over eight),
  so a pair of seeds can show +1% or +14% for a true +4.5%.
- The fix changes no rule: what only a close with groups, lent children or kept Futures needs is in functions of its
  own (`lend_group_borrowers`, `rekeep_lent_child`, `finished_keep`, `lend_runnable_now`,
  `pinned_by_another_holder`, all `#[inline(never)]`, none `#[cold]`: a program with groups runs them at every
  close), and the two one-word tests are inline. New code for a rare form of a close goes the same way: a function
  of its own behind a test of the common case, and the cell's instruction count is the check.
- Left as it is: +21 instructions against 0.7.4, with 26 more branches and 56 more loads per iteration (the tests
  the new rules need in every close: is there a group, did a Future arrive, a channel's capability, a result's pin),
  about +1.5% of the cell's time. Taking them out means a second loop for the plain close, the same rules written
  twice: not done (one rule, one place; no-over-tuning).
- For the release protocol: two seeds per version cannot place a 5% difference (here +1.3% and +13.8% for a true
  +4.7%, and the fix shows as −1% and −3% on the same two). Eight link orders of one build cost seconds each
  (okkama-work/r-0750-1421/tools), and a count of instructions (callgrind in Docker) says at once whether there is
  code to look for.

## Release 0.7.5: the micro A/B passes; cancel-async-cleanup's 5–8% left to the owner (2026-12-11)

- No cell past the band (16 reliable pairs in the noise, geomean −0.59%; 8 suspicious cells rechecked). The one steady
  slowdown, `cancel-async-cleanup` (+4.8%, +7.7%, below the 10% threshold, seed 2 much worse than seed 1), is recorded
  as #1421 in Hotfixes TBD rather than tuned before the release (no-over-tuning rule). Native cold start in the noise.

## A group a running task borrows goes with the task (#1356, #1360; owner's decision 2026-12-10)

- Owner: the borrowed group goes with the running child in every form (older, newer, inner, flat), lives until the
  child finishes; at the end the end awaits its async destroy (#1367); tests that expected the opposite are rewritten.
- `region_close_until`: (1) before any group of the close closes, a Future of the region that can still run and whose
  walk reaches a non-discarding group of this close leaves (`lend_runnable`) with what it reaches: the flat forms
  (Fable's design 2 §5.6 prototype, narrowed); (2) the Futures that come out of a drained region leave at once, before
  the next group closes (§5.2 a; before: only once no group was left, the owner's 2026-12-06 variant).
- Narrowed against the prototype: not a member a discarding group holds, and not a Future that borrows no group of
  the close (the prototype lent every runnable Future first: a spawned reader of a let-go member then took that
  member to the root before its group let it go, "await of a consumed Future", the two #1317 tests; they stay green
  here, unchanged). A mutation without the "borrows a group" filter changes no test; kept as the rule's own scope.
- Rewritten (owner): the four tests with an async destroy waiting for a gate a spawned task sets
  (`RESULT_BORROWS_ASYNC`, k6 `late`, `lent`, `taken_running`): the group goes with the task that borrows it, the end
  cancels that task first, the destroy cannot complete: exit 1 with "the end of the program cannot complete", the pool
  destroyed once (#1367's documented outcome; no "released in a synchronous scope").

; owner's decision 2026-12-10; Fable's design 2 §6)

- #1311 G2 pinned what a close kept for a child that passed the gate until the child closed (`until_closed`). Now the
  pins end when the child ends, as any lent child's; what its cached result borrows is pinned then (`publish`, #1346
  fix B), which covers the reason G2 had for "until it closes". `until_closed` stays only on result pins' holders.
- So the scope that received the value destroys it when it closes if the child has finished, as its twin does (k18
  `finished` = `twin_finished`; before, the object went with the group returned up). Bible 11.5 EN/RU and the
  CHANGELOG line of #1353 are back to this reading (the text merged in #1392 described the old behaviour).

; owner's decision 2026-12-10)

- Owner: the value is destroyed when the task finishes (the body is done with it), not before the body reads it; no
  change to `walk`. Cause: `own_inputs` gives a fresh receiver (`Client(pool)`) to the Future's INPUTS, so the close's
  walk stops at it (owned elsewhere) and the pool it holds closed with the action.
- `finished_keep` (lent.rs) now also handles kept unfinished Futures: `input_borrows` walks what their INPUTS own
  (`holdings_walk` with the INPUTS as `own`, `ResultBorrows`) and moves what it reaches of the closing region (or
  nobody's) into those INPUTS, which close when the task finishes, or with the Future when it is dropped. A Future
  that owns no inputs is untouched: its retained arguments are the walk's (`cold_argument` stays the caller's).
- Bible 20.9 EN/RU: one sentence after #1357's.

; 2026-12-11)

- 1 constant ranges: confirmed (compiler panic at the `int` edges, also on 0.7.4); the length is counted in i128.
- 2 `sprintf_values`: confirmed (1.5 GB RSS under `--max-memory 64M`; a precision of 1.6 million digits 23 s, quadratic);
  `okkama_runtime_core::native::sprintf_field_bytes` measures a pattern's widths and precisions, `natives::call` checks
  it against the budget first (`Exhausted::Memory`); the zeros are padded at once.
- 3 `characters()`: confirmed (174 MB RSS under `--max-memory 40M` for 6 million characters); measured in
  `result_bytes`, the array written in place (`Heap::allocate_array_filled`).
- 4 `builder.push`'s doubling: bounded, not fixed. Measured on 0.7.4: a `map` of up to 20 million elements under
  `--max-memory 64M` stops with a peak RSS of 86 MB (about 20 MB of it the process): one growth step past the budget
  at most, which the next safepoint stops. A check before the growth would need a status check after a hot helper
  called from machine code in every push loop.
- 5 `repeat`: the transient was twice the measured result; now written in place (`allocate_text_filled`,
  `strings::repeat_times` keeps the checks and texts).
- 6 a byte array a builder finishes: staged in a host vector; now written in place (`allocate_zeroed_bytes`).

; 2026-12-11, the #1391 review's hypothesis, confirmed)

- A REPL session (or an embedding) runs the runtime again after a run whose end gave something up. `forget_abandoned`
  (tasks.rs), called after the end when it awaited a destroy (`end.awaited`): a frame in the timers, the native
  requests or the ready queue that only given-up frames await (`only_given_up_await`, every running waiter path ends
  at an ABANDONED frame or in a cycle) is given up too, and leaves the timers, the requests and the ready queue; a
  driver among them is unparked, so a late wake of a request already sent is dropped by `wake`.
- Not a check in the ordinary scheduler's loop (no hot-path cost): a given-up frame can be woken only by its timer,
  its request or a Future it awaits; the first two are forgotten here, and what it awaits is awaited only by given-up
  frames (a session keeps no value a given-up task could share with a later cell: `not kept between inputs`).
- A task a cell spawns (not given up by an end) still runs on in the next cell, as before.

; 2026-12-11, the ticket's direction, from the review of #1394)

- `schedule_until::<true>` keeps, in a list local to the end, each frame it does not resume when woken (not
  `of_the_end` then: a shared Future only a given-up task awaits), rooted with the end's other values
  (`self.roots`, truncated by `await_root_destroy`). When nothing is ready, before it waits for timers and I/O or
  reports a stall, it queues again those that are its own now (`requeue_skipped`, in the order skipped); one that
  settled or was given up is forgotten, one that is still not the end's stays. A frame the end resumes leaves the list.
- Only when nothing is ready (not after each step): the wake already happened, so running the frame later changes no
  order a program can rely on, and the end's loop does not walk the list at every resume (#1396's cost stays as it
  is). The plain `schedule` loop has the empty list only (no field, no hot-path work). Stall reports stay exact: a
  skipped frame that never becomes the end's is still not waited for.

; 2026-12-11, Fable's #1347 review)

- `closed_channels` walks into a Future a member's packet owns (`hidden_capabilities`): the capabilities its own
  regions (inputs, cache) own, and through the Futures they own, theirs. Such a capability is a record of the member
  that owns the Future and counts in `inside`, of its own channel too (it is in `holders`: its owner is the Future's
  region, not the packet). Only a Future that is not RUNNING (cold or settled) and not PINNED: nobody but the reader of
  the message can await it, so nobody else can reach the capability. A running Future or one somebody pins is not
  looked into: a missed close, never a wrong one (the walk's verdict stays exact: a channel stays in the set only when
  every capability counted in `holders` was found inside the set's packets).
- `Channel::hidden` is a hint: the capabilities hidden in Futures that live packets own, kept as such a Future enters
  or leaves a packet (`capability_moved` for a FRAME, `take_packet`). The tests that start or admit a walk use
  `Channel::may_be_inside` (`holders <= in_packets + hidden`) instead of `holders == in_packets`. A hint too high only
  costs a walk; too low, a missed close.

; 2026-12-11, Fable's #1347 review F1 follow-up)

- #1347 (F1) keeps a channel readable while a holder outside it pins a capability of it inside a packet. When that
  pin goes and nobody took the capability, the channel is checked as when a capability dies (`channel_released`):
  `unpinned_capabilities` in failures.rs, for an unpinned identity that is a capability in a live channel packet.
- Where the pins go, and where the packets that close then drain: (1) the closing region's own pins
  (`release_pins_keeping`, which now returns what it released and did not carry): into that region
  (`close_unpinned_into`), before its destroys; (2) a packet drained in a close (`release_pins(owned)` in the loop):
  into `others`, drained into the closing region with the rest; (3) a lent child that dies in a close
  (`release_lent` returns its unpinned identities): into `others` too; (4) a lent child that ends on its own
  (`release_lent_ended`): into its keeper (the group's packet or the root), which holds the child and is open; the
  message is destroyed when the group closes (Bible 20.9: a group keeps what its children borrowed). Not done for
  `release_result_pins` (its keeper, the region whose close just ended, is closed): a known gap, no form found.
- The PINNED early exit in `unpinned_capabilities` is a shortcut only (`packet_capability_pinned` and
  `closed_channels` see the remaining pin anyway): a mutation removing it changes nothing.

## The end's walk of waiters has no depth bound (#1394; 2026-12-07, the independent review of #1391)

- `of_the_end` decides by a path of running waiters (none given up) to a frame nobody awaits that the end started or
  made, at any depth: the `depth < 64` bound of the recursive walk is gone. An await chain (one running waiter per
  frame) is followed without allocation, a cycle found by Brent's method; from a frame with several running waiters
  the walk keeps a set of the frames seen. Each walk is linear; a cycle with no exit is never the end's.
- Known cost: the end's scheduler walks a resumed frame's chain at each resume, so unwinding a recursion d deep in a
  destroy of the end costs O(d²) hops in all (16 000 deep: 1.8 s against 0.8 s in `main`; 4 000: 0.37 s). No memo:
  a waiter can leave a running child (cancellation, `within`), which only a walk sees. Ticket #1396 (Hotfixes TBD).
- 2026-12-12, #1396: the cost is gone: the walk keeps what it proved for one epoch, bumped where a verdict can turn
  (see "The end's walk remembers what it proved", above); `publish` is untouched.

## A finished Future a close keeps takes what its result borrows of that close (#1357; 2026-12-10, owner's rule of 2026-12-06, Fable's design 2 §4)

- Owner's rule (2026-12-06, #1314/#1346): a value a result borrows lives as long as the result needs it, through the end
  of the result's own destroy. The accepted shift (coordinator's brief, Fable's design 2 §4.4): k15
  `read_by_child_waited` destroys the pool at its twins' moment (with the caller's scope, after the session), not when
  the caller's group closes.
- Runtime only (`lent.rs::finished_keep`, `result_borrows`; `region_close_until` right after the keep walk). When a close
  keeps a finished Future (DONE, owned by the closing region or free; candidates: the Futures a measuring keep walk
  passed, else those it found), what its result and the entries of its own regions borrow of the closing region (or of
  nobody), with what that reaches there, moves into the Future's regions, as `own_outcome` takes what an outcome
  reaches of the inputs. Where it was reached decides the region (`holdings_walk`'s `via`): the cache for the result,
  the INPUTS for what a driver's inputs reach (a driver keeps them until it closes, while its outcome can be taken
  alone, #845), a nested Future's cache for that Future's result. Not moved: what the close keeps beside its finished
  Futures, a static resource (#909 2b), a value that owns the target region (#1311). The keep walk then runs again.
- "Beside" is a walk from `keep` that stops at a finished Future, its arguments and its result alike
  (`WalkInfo::beside_finished`). Not Fable's lent walk (#1314), which goes into a finished Future's result: a result
  that is a container holding the pool kept the pool "beside" in that walk, yet the close destroyed it (unit test, the
  array case). A packet that walk takes whole counts by its members: the moving walk dissolves packets (P4), and outside
  a destroy loop a dissolve is not recorded (`kept_by_dissolved`).
- One walk, one rule: `holdings_walk` with a visitor (`AtHolding`) is `pin_stops`'s walk; `pin_stops` pins (`Pins`),
  `result_borrows` collects (`ResultBorrows`). The pins' behaviour is unchanged (its own commit; differential 0).
- Not here: an unfinished Future returned by an action whose fresh receiver holds the value (#1359; owner 2026-12-10:
  destroyed when the task finishes).

## The editor analyses a file with the other files of its module (#1399, 2026-12-10; ticket's Expected, Bible 19.1)

- `okkama lsp` checks an open file as one root of its module (`commands::inspect_module`, multi-root
  `lowering::inspect_module`, the same roots `okkama check` takes, in name order). Symbols, outline and lint are the
  file's; diagnostics are every root's, each in its file. A root that does not parse stops the analysis, as a broken
  import does. The module is in test mode when any root has tests (as `check`).
- Which files (`lsp/source_set.rs`): Bible 19.1 keeps "listed, not discovered" for the language, so a blade project's
  `[build] entry` decides (nearest `blade.toml`; a file it does not list is analysed alone). Outside a project the
  editor has no listing, so it joins by need (`ide::needed_siblings`): a file of the same directory, same module name
  and version, joins when the set uses a module-level name only it declares (lexer identifiers not after a `.`, minus
  the file's own names and imports), never bringing a second `main()`. A plain "same directory, same module" rule was
  rejected: the repository has 54 directories whose files share a module, nearly all of them separate programs
  (bench/micro/std 709 files, t/lang, cli tests), and merging them would publish false duplicate-declaration errors. Bounds: 64 `.ok` files per directory, 1 MiB per
  file, 256 listed files; closed files' headers are cached by size and mtime. No language change: the compiler
  still takes only the files it is given.
- A sibling's error is published on the sibling, not copied onto the open file's first import (copies stay for
  imported files). A client with dynamic registration is asked to watch `**/*.ok` and `**/blade.toml`; a change
  re-checks every open file.

## The VS Code extension as a release asset (#1398; 2026-12-10, the ticket's scope, choices by me)

- One platform-independent VSIX per release, built once by `.github/workflows/vscode.yml` (called by packages.yml and
  the Wave), named after the Okkama release: `okkama-vscode-<release version>.vsix` + `.sha256` (tools/package.sh's
  format), published by the same `publish` job as the packages, nightlies included. The Marketplace gets
  stable versions (marketplace.yml, #1542: Trusted Publishing, no stored token); no installer
  touches VS Code.
- The extension keeps its own version (0.12.0 for 0.7.5) and ID `Okkama-lang.okkama-vscode` everywhere (#1540, owner
  2026-12-16; `local.okkama-vscode` up to 0.13.0). Rule, enforced by
  check-vsix.py against the latest release tag not after the build's version: the version never goes down, and goes
  up whenever `vscode-okkama/` changed since that tag. Grammar/feature changes bump the minor, as before.
- Pinning: Node 24.11.0 (setup-node; vsce 4 `require`s ES modules, Node 22.12 or later: the first Wave run on
  22.11.0 failed there, and build-vsix.sh now refuses an older Node), the extension's runtime and test packages by
  `vscode-okkama/package-lock.json` (tests: vscode-textmate 9.3.2, vscode-oniguruma 2.0.1 as devDependencies, so
  `npm ci` replaces NODE_PATH), vsce 4.1.1 by `tools/vscode/package-lock.json` (kept out of the extension's lock).
  `npm ci --ignore-scripts` everywhere. One build path: tools/vscode/build-vsix.sh, used by `make vscode` too. vsce's
  issue linking is off, so README and CHANGELOG ship byte for byte. The grammar checks (`use v5.42`) run in CI in the
  official perl:5.42-slim image (the runner has 5.38).
- Licence: the extension is part of the repository and states GPL-3.0-only (`license`, a byte copy of the root
  LICENSE in vscode-okkama/, checked). The bundled npm packages ship their own licence files inside the VSIX; the
  checker allows MIT, ISC, BlueOak-1.0.0, Apache-2.0, BSD-2/3-Clause and fails on anything else.
- Release notes: the tag's release body is tools/vscode/release-notes.md filled in (download, checksum, install or
  update, no Okkama inside, tested-with version, `okkama.serverPath`), followed by GitHub's generated notes.
- The packaged server is checked per platform by tools/vscode/lsp-smoke.py in packages.yml's smoke test (no
  OKKAMA_STDLIB_DIR, serverInfo version = the release's). A real VS Code is not run in CI; install/upgrade in an
  isolated profile is checked by hand per release (state.md records it).

## The end of the program waits only for timers and I/O of its own work (#1391; 2026-12-07, N1 of Fable's #1367 review)

- Within the owner's #1367 constraints (no new timeout, the order and semantics of cancellation unchanged): when no
  frame is ready, the end's scheduler (`schedule_until::<true>`) waits on `wait_external` only if a pending timer or
  native request belongs to a RUNNING frame the end would resume (`of_the_end`; `Runtime::end_may_be_woken`, cold).
  A frame the end gave up (ABANDONED) or one only such a frame awaits is never resumed there, so its timer or I/O
  cannot make the end progress; with nothing else the stall is reported at once. Nothing is cancelled or removed: the
  given-up frames' timers and requests stay where they were, as their frames do.
- `schedule` (CLEANUP false) compiles as before (`!CLEANUP ||` folds away); the `schedule` machine code is identical.

## Channels whose unread messages hold only each other's capabilities close together (#1347; 2026-12-06, Fable's sketch)

- Fable's review of #1311/#1312 §3.3, implemented without a contract change (ABI 1, SPB, compiler and language
  unchanged): a channel keeps `in_packets`, the part of `holders` that other channels' packets own (`capability_moved`,
  through `Runtime::channel_packets`, a cold map from a live packet to its channel; `take_packet` drops the counts of
  what a closing packet owned). When a capability's death (`channel_released`) or a pin handover
  (`packet_held_only_by_itself`) leaves `holders == in_packets > 0`, `closed_channels` walks forward from that channel
  through the capabilities the packets own, takes as members the channels with a live packet and all capabilities in
  packets, and drops, until none does, a member whose capabilities are not all in members' packets. What is left has no
  capability outside its packets: those packets close into the closing region, as #1312's own packet does.
- Counted only where rule C counts: a capability the packet owns directly (not one inside a Future or another region
  inside a message). `in_packets` is a trigger; the walk decides from what the packets hold and `holders`.
- Visible only where messages were never destroyed: they are destroyed once, where the twin that reads them in the same
  scope destroys them. A receiving end held outside the set keeps it open (`kept`).
- Fable's review of 13720ee09 (2026-12-06, coordinator's instructions):
  - F1: a capability a packet owns may still be pinned by another holder (`hand_to_pin_holder` hands it to the first
    pin holder and leaves the rest): a pin by a holder outside the set's packets keeps its channel readable. In the walk
    each capability a member's packet owns is a record that holds its channel while the owning member and every member
    whose packet pins it stay; `holders == 0` closes at once only when no such pin exists (`packet_capability_pinned`).
    Fixes #1312's one-channel form too (#1365: wrong in release/075 since #1312, right on 0.7.4). Not done (#1364):
    when that outside pin goes and nobody took the capability, the messages stay (Fable's a2, as 0.7.4).
  - F3: members found through an index, the fixpoint a work list (each record once), `CLOSED_CHANNELS_MEMBERS` = 256
    per walk; a longer walk closes nothing (a chain is no closed set: its cascade closes it).
  - F2 (#1362, a bound capability that a surviving child borrows dies before the child takes it), on the ownership
    stack after #1354/#1356/#1367: `queue_private` puts a channel's capability in a queue of its own (not with the
    groups), and `region_close_until`'s first loop takes it after the Futures, so the child (or the root with a
    spawned task, its `async destroy`s awaited by #1367) takes a bound capability it borrows before it closes.
  - The hidden form (a capability in a Future's inputs inside a message) stays a known limitation (#1363).

## The end of the program awaits an async destroy (#1367, owner's decision 2026-12-06, option (c))

- Owner, 2026-12-06: on a normal process exit the runtime awaits pending `async destroy`s of what the root keeps;
  carrying Futures (#1354, #1356) must not turn working code into a new error. #760 (Champ's shielded root closer) is
  only the idea; nothing of Champ is reused.
- Runtime only (`failures.rs::close_root_awaiting`, `tasks.rs::await_root_destroy`, `schedule_until`,
  `end_cleanup_round`, `fold_let_go_failures`; `runtime.rs::run_function_with`). The compiler, SPB, the JIT, ABI 1
  and Runtime's layout are unchanged (no new field: the loop's state is local).
  - The root closes with `awaits = true`, in `rt_region_settle`'s loop driven from Rust: on `Closed::Async` the
    destroy Future is made as a settling scope makes it (SHIELDED | OBSERVED, RUNNING), run inline, and while it waits
    the scheduler runs (`schedule_until::<true>`; `schedule` is its `false` instance, the same loop). Its failure is
    linked to the primary as a secondary, or is the primary. A root without an async destroy runs the same code as
    before (`awaits` only matters at an async destroy).
  - `root_closing` is true only around the root's own `region_close_until` calls; a Future the destroy body leaves
    running detaches to a new root.
  - The end resumes by state, not by birth (Fable's review of 6933c45de, prototype 2; the first rule, "serial above
    `from`", froze a cold Future from before the end that a destroy starts and awaits, F5, and resumed a task the
    root's synchronous close spawned and closed, F1). A frame the end gave up carries ABANDONED (a FLAGS bit): tasks
    still listed when the first awaited destroy comes or spawned by the root's own synchronous close
    (`abandon_spawned`), a Future the root closer closes while it runs, a stalled destroy (F2), tasks of a round that
    could not settle (F3: one report). `of_the_end`: never a given-up frame; a frame running frames await is the end's
    when one of them is (bounded walk); one nobody awaits when it is a task or the end made it. A round's drain skips
    given-up tasks; no round after an engine stop (F4).
  - After a root close that awaited a destroy, what it left ends as `main`'s work did (`end_cleanup_round`): shutdown
    of the tasks it spawned (cancel, drain, §20.13 report), the let-go drain and fold, the root again; new failures
    follow the primary in #1318's order. A sync-only end never enters the loop.
  - A destroy that cannot complete (nothing ready, nothing external pending), or a task it started that cannot settle
    when the end cancels it, is the failure "the end of the program cannot complete: no task can make progress",
    linked like a destroy's (never the report in place of the primary); the close goes on with the other values. No
    timeout; cancellation semantics unchanged (shutdown has run; the destroy is shielded).
- #1315/#1318/#1317/#1320 stand: the root closes and awaits on a failing exit too; shutdown's report, `main`'s
  failure, the let-go failures, the root's destroys, each once; the primary report and the exit status never change.
- Abnormal ends unchanged: a fatal stop or an exhausted budget skips the root close as before (a stop during the
  cleanup ends it with the stop's report); a signal ends the process.
- Visible: programs whose root kept a value with an `async destroy` (refused, exit 1, or, where the value reached the
  root only through #1354/#1356, a lost destroy) now run it and exit as their twins with a plain `destroy` do. Bible
  11.8, 20.9, 20.13 (EN, RU); CHANGELOG [Unreleased] Changed.
- Owner, 2026-12-06 (question A2 of Fable's review): "an unfinished cleanup is an error". The end settles the
  program's tasks before it destroys what they borrowed, so a destroy at the end that needs such a task (asks it and
  waits: a stall; awaits it: `Cancelled`) cannot finish: that is a cleanup failure, exit 1 when the run had none
  (also where the destroy was silently lost before, fr1367 pa, pa2 on the stack), else a secondary of the primary,
  once, the primary and its code kept. A Future that can be awaited normally (#1356's forms, pa3) is carried without a
  new failure. The order of cancellation is not changed. Code: `await_root_destroy` links the stall and the destroy's
  failure (as #1315 for a plain destroy); test `a_destroy_at_the_end_that_needs_a_cancelled_task_is_a_cleanup_failure`.

## A child leaving at its group's drain carries Futures, not groups (#1356; 2026-12-06, owner's variant)

- Owner, 2026-12-06: no new failure "an object with an async destroy was released in a synchronous scope"; check the
  variant where the child carries Futures but not the sibling group (Fable's design 2 §10, question 1, fallback).
- Runtime: `lent.rs::lend_runnable` (the close loop's survivor paths, its first group or the root while it runs) is
  also called for each Future out of a drained private region (`region_close_until`), once no group is left in the
  close's queue and before its other Futures, so the close does not close a Future the packet kept for it. The
  close's groups have closed by then, as on release/075 when the loop reached such a Future later, so the child
  carries Futures and no sibling group by construction. Fable's review of 5e6af9945 (R1, R2): leaving at the drain
  itself, with groups skipped, closed a group or channel the close returns under the task (q2 `kept`, `kept_pipe`)
  and pinned a group another packet of the close held, sending it to the root (q4 `message_first`, a new async
  failure); the `Closing.groups` flag was removed. `lend` also leaves an identity that owns the keeper with the close
  (#1311's invariant; defensive).
- Async destroy at the program's end (R3): the owner chose option (c), #1367 (its entry): the end awaits it, so q3
  `root_keeper`, `then_drained` and q5 `spawn_running` end with exit 0, each destroy once, the result before what it
  borrows.
- Visible: k14 `root_keeper`, `then_drained`, `twin_root` (a Future the child's drained keeper held) equal their
  finished twin. Unchanged: k1 `newer_lent`, k9 `inner_group`, k16 `block_fails_inner` (the newer sibling group
  closes with the block under the running child: #1356 stays open for groups), k17 `newer` (clean) and `older`
  (fails as on release/075: the keeper rule of #1311 hands the older group to the root through the child's pin).

## Futures a keeper takes with a child (#1354; 2026-12-06, Fable's design 2 §3; owner: no new async-destroy failure)

- Owner, 2026-12-06 (via the coordinator, answering the k17 `newer` question): #1356 must not add a new failure
  "an object with an async destroy was released in a synchronous scope". The joint #1354+#1356 diff
  (fix/1354-1356-keeper-futures, which sends a newer sibling group to the root with the child) is not merged; #1354
  goes alone, #1356 separately as "the child carries Futures, not groups".
- Rule (`lent.rs::taken_by_keeper`): a Future a keeper takes not as the child but with it (from `lend`'s walk, or from
  the walk of a finished group child in `region_close_until`) gets a holder with that keeper. A holder it has already
  (#1346's result pins, its own lent pins) follows it: its keeper becomes the new one. A finished Future pins what its
  result borrows (#1346, fix B). One that can still run (COLD, RUNNING) gets a holder without pins, so `publish`
  (`lent_keeper_to_end` → `pin_result_borrows`, unchanged) pins its result's borrows when it finishes; while it runs,
  the task that can run it holds what it reads. A failure or a close before it runs drops the holder.
- Visible: k5 `taken_running_*`, k14 `two_readers`, `with_finished_child*`, k6 `taken_running` equal their finished
  twins. Not by this rule alone: a Future whose keeper drains while its reader runs (k14 `root_keeper`,
  `then_drained`, `twin_root`), #1356's drain.

## The editor leaves out `missing-docs` warnings (#1382, 2026-12-06; owner's preference in the brief)

- `okkama lsp` publishes every diagnostic except a `missing-docs` Warning (`lsp.rs::shown_in_editor`); a completed
  std wave's `missing-docs` Error still shows (it fails `check`). No server flag and no client setting: the LSP had
  no diagnostic configuration, and the narrow filter keeps analysis errors and every other lint
  (`unresolved-doc-link`, `doc-note`, …). `okkama lint`, `okkama man`, doctests and std documentation gates are
  unchanged; the warning is still produced by `ide::lint::missing_docs` and filtered only at publishing.

## A shared client's opening owns its connecting (#1316, 2026-12-06; owner: taken with #1367; Fable's direction on the ticket)

- std only (http/client.ok), no rule changes. The HTTP/2 and mixed pools hold a `HttpSharedClientConnector` (the
  client's resolver, TLS policy, client policy, clock, its routing when it has one, `multiplexing`), made with the
  `HttpSharedClientState`. `take(key, url)` starts the opening as `transport.opening(connector.connecting(url))`: the
  connecting (and its route) is fresh in the opening's call, so the opening's INPUTS own it and it ends with the
  opening. Before, the request's frame owned it; when that request left while others waited for the conversation,
  the running opening still borrowed it and 20.9 lent it to the `transports` group until the client closed (h2 3
  values, mixed 2 per event: `Http2ConversationConnecting`/`Http2Connecting`/`HttpEndpointSelection`,
  `HttpSelectedConnecting`/`HttpEndpointSelection`).
- A request still validates its URL before its operation (`HttpEndpointSelection`, discarded) and, through a proxy,
  its routing's connecting after the cleanup is armed, at the same points as before; a connecting it no longer passes
  on. The acquisition loop passes the url; each new conversation gets its own connecting (they hold no state).
- Unchanged: retry and timeout semantics (no request is sent again; the leaving request leaves by its own deadline;
  the waiters keep the conversation), the HTTP/1.1 client, the public API. Not taken: the two alternatives the ticket
  names (the leaving request waits for the opening; the conversation closed for its waiters).
- Binding the connecting to a `let` in `take()` brings the retention back (take's frame owns it and lends it): it must
  stay fresh in the call (cli test `a_shared_clients_opening_keeps_nothing_of_a_request_that_left`).

## HTTP/2 frames are read from a buffer and written in groups (#1305, 2026-12-06; worker's design, coordinator's brief: std internals only)

- **Reading** (std/http/internal/http2_reading.ok): `Http2BufferedInput` reads the transport up to 65536 bytes at a
  time and cuts later reads from what it holds; `Http2ConnectionInput` (new overloads with `frames`) takes a frame
  whose bytes are all held without a read (`Http2BufferedFrames.frame`, the same rule checks and faults as a read),
  and handles every frame but HEADERS without an async dispatch. The server's wire input sits on the buffer: bytes
  already held are taken without a timer (`Within`/`Before`), and the headers deadline is fixed at the first wait for
  the peer within a frame (`timed`), which a buffered HEADERS also arms for its CONTINUATIONs. A frame over 64 KiB
  or the frame limit goes through the reader as before. The server's idle loop is woken by `busy` only when no stream
  is active (it arms the keep-alive timer only then).
- **Writing** (http2_output.ok): the writer takes every queued group per wake (`take_all`) and writes the started
  ones in one write (`Http2WireFrames`): a group's frames, a WINDOW_UPDATE pair and groups queued meanwhile cost one
  write. Starting order and "a started group is never cancelled" are unchanged; `take()` stays for its callers.
- **Sending** (http2_sending.ok): a grant may cover up to four frames (when four fit the output's byte limit),
  sent as one group; the body loops read 64 KiB chunks. A stream may thus reserve up to 64 KiB of connection window
  at once (fairness between streams at grant, not frame, granularity).
- **End of stream**: when a body reaches the length its source knows (`known`, e.g. a body in memory), the end is
  read before the last chunk is sent, so the last DATA frame carries END_STREAM instead of an empty DATA after it.
  A length only declared in the head (Content-Length) is not read ahead: a streaming source may end later.
- **Sparrow** (`host/native_buffer.rs`): `buffer_state_read`/`buffer_state_bytes` copy the deque's two slices
  instead of collecting its iterator byte by byte (a quarter of an h2c upload's VM time). No ABI change.
- **Not taken**: a larger default SETTINGS_MAX_FRAME_SIZE or initial window (public `Http2Settings` defaults, owner's
  call; stream windows bound per-stream memory); byte-array slices as views (Sparrow heap change); `writev`.
- **Open**: copies of DATA payloads remain (byte slices always copy; body buffer append/read; frame joins); the per
  write cost of `StreamConnection.write_bytes` (lock, group, cleanup objects) is shared with HTTP/1.1.

## A finished Future does not keep what it no longer needs (#1314, owner's decision 2026-12-06, via the coordinator)

- Rule for 0.7.5 (also #1346's): a finished Future does not extend the life of values that are no longer needed; a
  value its result borrows is kept as long as the result needs it, including the end of the result's own destroy.
- #1314 takes variant B (Fable's full rule), not B+C: in a lent walk (`walk` with `WalkInfo.lent`, and lent's
  `pin_stops`) a DONE Future reaches its result and the entries of its own regions (INPUTS, which a driver keeps,
  and its cache; `finished_holdings`), never its retained arguments. A Future still cold or running at the close
  keeps its arguments lent as before (Bible 20.9); no pins bound to a nested Future that finishes later.
- Visible: a value only a finished Future's arguments named is destroyed when its own scope ends instead of when the
  child's group closes or the program ends. Wave on the experiment (47570683786): no corpus, conformance case or test
  output changed. The narrow rule (DONE reaches only its result) is refused: it destroys the lamp before a child reads
  the winner of a finished `Raced` (test `a_child_reads_the_winner_of_a_finished_race_of_futures_borrowing_a_lamp`).
- Supersedes the #1313 entry's "not taken: a Future reaching only its result once finished (#1314)".
- Scope (owner, 2026-12-06, after Fable's joint review §3.3): the rule stays with a Future that finished with a result
  and is then given to a child. A finished group child (the close's finished-child branch walks its arguments) and a
  Future that ended with a failure keep their arguments as before; not to be extended.
- #1346 (same rule; Fable's joint review §3.2, §5): what a finished Future's result reaches of other owners is pinned
  by a holder of the Future's own (`lent.rs::pin_result_borrows`, `Lent { until_closed: true }`), with the keeper that
  keeps the Future: in `region_close_until`'s finished-child branch (its group), in `publish` for a lent child whose
  pins end there (`lent_keeper_to_end`, fix B), and in `lend` for each finished Future the keeper takes (fix B). The
  holder is released when the close of the region that closes the Future has ended, async destroys included
  (`defer_result_pins`, `release_result_pins`, `result_pins`), with that region as keeper meanwhile; a pin of a value
  that region owns itself is dropped by #1311's rule (keeper is the closing region), so #1346's own
  `drop_result_pins_of` was removed at the rebase. Visible: a borrowed value whose owner closes first now closes after
  the result (n4 outer_owner, j2, j3, j8), once. A Future a keeper took while it still ran and that finished later:
  #1354 (entry above).

## A value a running task still reads belongs to the receiving scope (#1353, fix A; owner, 2026-12-06)

- Owner, 2026-12-06: the value passes to the caller's scope; it is destroyed when that scope closes if the reader has
  finished, otherwise the destroy waits for the end of the last hold; exactly once. The last hold is whoever keeps the
  value for the reader: its group or the root (the program), as Bible 20.9 says; Bible 11.5 (EN, RU) says so
  (wording corrected after Fable's second joint review, j7 `discarded_read_after`). The rule covers a Future (the
  `lone_frame` path of `region_add`) and moves a destroy later for a value an unread message or a kept result borrows
  when it is passed to a new child (k4 `sent_worker`, `opened_worker`).
- Runtime: `region_add` owns a free value (with what it reaches) that a holder other than the region pins
  (`pinned_by_another`; the region's own pins from `claim_pins` do not count). The pin hands it to the child's keeper
  when the scope closes while the child can still read it. Fable's prototype from the joint review of #1311, #1314,
  #1346. Fixes j7 (#1345's lamp read inside the block, a use-after-destroy on v0.7.4), j11 (#1311's gate turned a
  leak into a destroy under the child) and j4 `running_result_discarded` (a leak).
- With it (Fable's §4.1 accepted, refined): a lent child rehomed from its group's drained packet gets as keeper the
  place the loop will send it: another group that lists it, the root when it still runs (what it borrows goes with it,
  20.9: a running child borrowing an older sibling group; a newer one is #1356), else the closing region (that pin is
  dropped). A child the region already took from another group of the block gets its keeper again (k1 `two_groups`).

## No ownership cycles through groups and own channels: option B′ (#1311, #1312, #1345; 2026-12-06, owner; Fable's design)

- Owner, 2026-12-06: B′ for 0.7.5, full option B (a returned value a child in the caller's group can still read belongs
  to the caller, §11.5) not approved; the gate stays. #1346 (a finished child's result borrowing another owner) and
  #1314 go separately; #1347 (two channels) is a later diff.
- Invariant: an identity is never handed to a region it owns, directly or through its private regions. Runtime only
  (`lent.rs`, `failures.rs`, `tasks.rs::publish`); the walk, the compiler, SPB, the JIT and ABI 1 are unchanged.
  - G1: `lend` takes `Closing { keep, kept }`. When what the close keeps, among what the child's walk finds, holds an
    identity owning the keeper (`owns_region`), what is kept stays with the close; the rest goes to the keeper as before.
    When the gate opens, kept identities are taken from a second keep walk (a kept packet met below its root dissolves in
    the child's walk and is not in `dissolved` outside a destroy loop); a kept packet taken whole makes the child walk
    again. A finished group child whose walk finds such an owner is lent the same way instead of being moved.
  - G2: the child's holder pins what it left with the close (not the keeper's owner); its pins last until the Future
    closes (`Lent::until_closed`, `release_lent_ended` in `publish`). A value moved to the keeper loses the same holder's
    pin on it.
  - G3: `hand_to_pin_holder` drops a lent pin whose keeper the identity owns.
  - G4 (#1345): a free pinned identity goes to the keeper through `lend`, with what it reaches.
  - Found while building it: a lent child rehomed from its group's drained packet gets a new keeper (refined with
    #1353, section above), and a pin handing to the closing region during the same close is dropped (the nested shape
    handed a group into the drained packet; on v0.7.4 that leaked as well).
- Channels (rule C, #1312): `holders` counts capabilities outside the channel's own packet (`capability_moved` in
  `hand_over`, `hold_message`, the pin handover); a pin handing a capability into its own packet with no capability
  left outside closes the packet in that close (`packet_held_only_by_itself`). `channel_released` unchanged.
- Visible change only where v0.7.4 ran no destroy (or, for #1345, destroyed parts under the child): the destroy runs
  when the object's twin (bound in place, starting its own action) runs it. No Bible change (§20.9 and ch. 11 already
  promise exactly one destroy at the owner's exit); CHANGELOG [Unreleased] Fixed, and the 0.7.3 Known limitations line
  removed.

## Release 0.7.4 and the SDK's first crates.io publication (2026-12-05; owner)

- The owner authorised the standard release of 0.7.4: a PR into main, a merge commit, a new tag v0.7.4 (no retag) and
  the GitHub Release from the tagged Packages run.
- He also authorised the first crates.io publication of okkama-ext-abi, okkama-ext-macros and okkama-ext 0.1.0
  (MIT OR Apache-2.0), after the release and only with the verified bytes:
  - a `git archive` staging with no VCS, where `publish = true` is set in the copy only;
  - the leaves first, then okkama-ext;
  - the sha256 checked before and after the upload.
  `publish = false` stays in the repository.
- ABI 1 is unchanged. #1321 stays out of the first SDK. #1343's exceptions are not in effect.
- #1238 is Done only after a smoke test against the registry alone.

## The SDK is MIT OR Apache-2.0, the core GPL-3.0-only (#1238, 2026-12-05; owner)

- Owner: okkama-ext, okkama-ext-macros and okkama-ext-abi are `MIT OR Apache-2.0`; everything else stays
  GPL-3.0-only. The rights to the relicensed SDK code, including the files moved out of the core (ext.rs →
  okkama-ext-abi/src/lib.rs, okkama_ext.h), are his; `Copyright (c) 2026 Alexander Ponomarev` is right. Not covered by
  that confirmation: hidden third-party rights, relicensing the examples, the runtime or std. Supersedes the licence
  part of "The SDK packages carry the licence text" below (the copies are LICENSE-MIT and LICENSE-APACHE now).
- Texts kept once in tools/sdk/licenses: Apache-2.0 byte for byte as apache.org's LICENSE-2.0.txt, MIT as the
  standard text with the copyright line. Each crate holds byte copies; `license` is written literally. Checks: the
  workspace tests `sdk_crates_carry_their_license` and `sdk_sources_state_their_license`; tools/sdk/check.py pins
  tools/sdk/licenses to the official texts (MIT with its copyright line put back to the template) and checks each
  packaged .crate's normalized `license`, both texts, and that no other licence or notice file is packaged.
- SPDX lines in the SDK's sources and okkama_ext.h only; the rest of the repository has none and gets none. NOTICE:
  none (Apache-2.0 §4(d) applies only when the work has one).
- The descriptor's string formats (symbol, signature grammar, params, state names) are part of the documented C ABI
  and live as comments in okkama_ext.h; no ABI or API change.
- Licence exceptions under GPL v3 §7 are drafts on their own branch (license/exceptions-draft-074), not in effect.

## Third-party notices: one generated file, a guard, symbols archives too (#1341, 2026-12-05; coordinator's brief, method by me)

- Inventory = what links: `cargo tree --locked -e normal,no-proc-macro -p okkama-cli -p sparrow-cli -p blade-cli
  --target T` for aarch64-apple-darwin, x86_64-apple-darwin and x86_64-unknown-linux-gnu (one build of the three
  packages, as package.sh and packages.yml; no cfg-gated deps on okkama_release). 182 third-party crates (mach2 only
  on macOS, linux-raw-sys only on Linux), num-bigint and cranelift-frontend vendored. Cross-checked against the
  candidate's unstripped binaries: every crate named in their symbols is in the tree except the Rust standard
  library's (std, core, alloc, addr2line, object, rustc_demangle, std_detect …), covered by the toolchain's
  COPYRIGHT-library.html. C linked: AWS-LC (aws-lc-sys), ring's BoringSSL parts, zstd, mimalloc 2, SQLite (public
  domain); blade links none of them.
- Texts are copied, never written: each crate's root LICENSE*/COPYING*/NOTICE*/COPYRIGHT*/UNLICENSE*, plus the
  bundled C libraries' files named in inventory.json; five crates that ship none take the texts of a crate from the
  same upstream release (alloc-stdlib from alloc-no-stdlib; cranelift-assembler-x64, cranelift-bitset,
  wasmtime-internal-core, wasmtime-internal-jit-icache-coherence from cranelift-codegen). Byte-identical texts are
  printed once with every package they come from. zstd is used under BSD (its GPL-2.0 COPYING not reproduced).
- MPL-2.0 (canonical text from mozilla.org/media/MPL/2.0/index.txt, sha256 3f3d9e00…) is reproduced for the PSL; its
  Source Code Form is named: tools/data/public_suffix_list.dat at the release tag and upstream commit 3929462.
- Shipping: THIRD-PARTY-NOTICES and RUST-STD-COPYRIGHT.html join tools/package-licenses.txt, so every format of
  #1340 carries them (the .deb's copyright grows to ~0.9 MB, concatenated); the symbols archive gets the same texts
  at its top, checked by `check-installed-license.sh symbols` without install.sh.
- Guard: `notices.py --check` fails on a licence id outside allowed_licenses, a crate without a text, an inventory
  entry no longer linked, a stale THIRD-PARTY-NOTICES, or (on the pinned toolchain) a changed Rust std notice. Runs
  in packages.yml (every platform, before packaging) and in audit.yml (push, PR, weekly).
- Open questions, not decided (listed in the file): WHATWG entities (CC BY 4.0?), IANA subtag registry and ISO 4217
  (no licence stated), RFC 7541's HPACK table (IETF Trust), whether the comment-free psl.dat meets MPL §3.2/§3.4.
- References to licence files a package does not ship are closed from upstream (coordinator, 2026-12-05):
  aws-lc-sys 0.46.0 = aws/aws-lc-rs 9df49750 (.cargo_vcs_info.json), whose aws-lc submodule is aws/aws-lc fa9bc8d6
  (AWS-LC 5.11.0; its LICENSE equals the crate's). s2n-bignum's and jitterentropy's LICENSE are fetched verbatim
  from that commit into tools/third-party/texts/, recorded as `upstream_texts` (URL, sha256) and printed with
  aws-lc-sys; the guard fails when one is missing or its sha256 differs. A scan of every shipped text for file
  references found no other gap: googletest and wycheproof (aws-lc: testing only, not compiled) and rustls-webpki's
  third-party/chromium (not in the package, nothing linked) need no text.

## Where each package puts the licence texts (#1340, 2026-12-05; coordinator's brief, placement by me)

- One list, tools/package-licenses.txt: the repository's LICENSE (GPL-3.0-only) and tools/data/cldr-46.1/LICENSE
  (Unicode License V3, installed as LICENSE.unicode: the runtime embeds CLDR 46.1 tables and the Unicode/IDNA tables
  of okkama-runtime-core/data, and that licence asks for its notice in every copy). Not listed: tzdb (public domain,
  its BSD part names files we do not ship), ICU (loaded from the host, not shipped), the SDK crates' copies (#1238).
  Texts are installed unchanged; no new text.
- tar.gz and `install.sh --prefix P`: `P/share/doc/okkama/` (GNU docdir, `$datarootdir/doc/$package`; the prefix
  already has share/man). The archive lays out the installation, so it holds share/doc/okkama/ too; LICENSE at the
  archive's top stays (the unpacked archive's own notice, and the runtime image #1237 copies it from there).
  uninstall.sh removes share/doc/okkama.
- .pkg: `/usr/local/share/doc/okkama/` in the payload (the same tree under /usr/local).
- .deb: `/usr/share/doc/okkama/copyright` only, the texts concatenated in list order (Debian Policy 12.5: all
  licences in copyright; minimised Ubuntu images path-exclude /usr/share/doc/* except copyright, checked on
  ubuntu:20.04).
- .rpm: `/usr/share/licenses/okkama/<name>` as `%license`, replacing `%doc /usr/share/doc/okkama/copyright`:
  `--excludedocs` and dnf's tsflags=nodocs in container images drop %doc but keep %license.
- tools/check-installed-license.sh is the one check (kinds dist, archive, pkg, deb, rpm, prefix, deb-root, rpm-root);
  packages.yml runs `dist` after packaging on every platform and `deb-root`/`rpm-root` in each install-test image;
  the CLI test of the package archive asserts the installed LICENSE and runs `prefix`.
- Open (not in #1340): third-party notices of the statically linked Rust crates (MIT/Apache, vendored num-bigint),
  the Public Suffix List (MPL-2.0) and WHATWG entities embedded in the runtime have no text in the repository; the
  list is where they would go.

## async/collect: documentation follows the behaviour of repeated calls (#1339, 2026-12-05; coordinator's brief)

- Each `results()`, `winner()`, `outcome()` call is a new Future over inputs that never restart; settled inputs
  answer at once in input order, so a second call may end `Cancelled`. The comment and Bible 20.7 say this and
  recommend keeping the returned Future to share an outcome (as #1335 did for `Within`). Tests in
  std/async/collect.ok fix it for `Raced` and `AllFutures`. Returning "the same future" would be a contract change:
  the owner's decision, open in #1339.

## Within/Before: the origin's actual outcome decides; TimedOut only when the deadline stopped it (#1335, 2026-12-05; owner, option A; Fable's review)

- The deadline requests cooperative cancellation and the wrapper waits for the origin's actual outcome (as before).
  A value → the waiter gets it. An ordinary failure → it is the PRIMARY failure thrown (TimedOut neither replaces nor
  wraps it); an origin that catches `Cancelled` and returns a fallback or throws decides the same way. `TimedOut` only
  when the deadline's cancellation really stopped the origin (it ended `Cancelled`; a cleanup failure while
  unwinding stays attached to `TimedOut`). No hard deadline by the clock: a value can arrive after the limit.
- Independent cancellations are not masked (Fable П3): a cancellation of the origin requested by somebody else
  before the timer won (`CANCEL_REQUESTED` on the origin at the decision, `Collection::independent`) leaves the
  origin's `Cancelled` as the outcome. Limit: an origin that ends `Cancelled` because a future it awaited was
  cancelled by somebody else (no request on the origin itself) is indistinguishable and gives `TimedOut` (Bible 20.7,
  timeout.ok name it). Consequence (Fable's delta Д1, accepted): two pending `outcome()` calls of one wrapper, like
  two wrappers over one origin, are each other's "somebody else": the first whose limit passes throws `TimedOut`,
  the other `Cancelled` (0.7.3: `TimedOut` twice). Sharing one outcome = keeping the Future `outcome()` returned.
  `TimedOut` for both would need a "requested by a deadline" mark on the origin: not in #1335.
- A cancellation of the wrapper itself (`external`) stays `Cancelled`, whatever the origin ends with, and its own
  synthetic `TimedOut` is not attached to it (Fable П2; `collect_finish` drops `Collection::timed_out` when
  `external` is set): a run ending while a timed-out wrapper waits for its origin's cleanup exits 0. A failure of the
  origin's own after that is still attached.
- Owner (2026-12-05): the plain-await rule (`tasks.rs::wake_waiter`) is NOT in scope and does not change. Its
  consequence is documented (Bible 20.5/20.7, timeout.ok, CHANGELOG): an origin two Okkama frames or more above its
  wait can make a value inside and still end `Cancelled` at its own `await`, so the wrapper throws `TimedOut`; the
  value stays in the inner future. Recommended: put only the waiting call under `Within` (process the result
  outside), or keep the inner future and `await` it after `TimedOut`. Test: std/testing/time.ok "an origin two frames
  above its wait is stopped, its inner value kept" (intended behaviour of this contract).
- Repeated `outcome()` (Fable П4): the text follows the code. Each call is a new race over the same origin: an
  immutable wrapper has nowhere to keep an outcome (std objects hold no hidden mutable state), and the origin's
  future already keeps it; once the origin has settled, a later call returns that outcome at once (`timeout_start`),
  so after a `TimedOut` the next call throws the origin's `Cancelled`, the truth about the origin. "Returns the same
  future" was removed.
- Why: investigation of the #1283 finding (state.md): the old boundary ("settled before the wrapper looked") depended
  on the depth of the origin's await chain; a one-frame wrapper over a wait lost 989/1000 values in the repro.
  Rejected: B (decide at the end of the scheduler turn: a new scheduler phase, plain await not covered), C (keep and
  document the `await origin` pattern; the pattern stays valid).

## lint = the inspection plus check; a builtin's import is needed where it loads the module (#1336, #1337, 2026-12-05; coordinator's brief, design by me)

- `okkama lint` = the inspection plus check's later stages on the same analysis (`lowering::inspect_checked`,
  `commands::lint_inspect`): when an inspection pass has no error, lowering (`lower_analyzed`) and check's Regex
  scan run on its analysis, in both passes (test mode, production), which are check's two profiles; an error or a
  warning fails lint. Not a second `commands::check` (that doubled lint: std 24.5 → 43.7 s; now 27.1 s). The
  analysis without errors is the one check builds (`analyze_lenient` = `analyze_mode` then), and the stages are
  check's own functions under check's condition. The editor (LSP) keeps the inspection only.
- unused-import for a name the file never writes: used when a builtin form of the file rested on that standard
  declaration (`Registry::relied`, recorded by the checker at the forms that need it) and the import is what loads
  its module (no other name of it used, no other import reaching the module). Exactly "the file would not compile
  without the import"; a name the module gets anyway is still reported. Not a per-builtin table in the linter.

## `@byte` copy costs are stated per platform, as measured (#1334, 2026-12-05; coordinator's brief, figures by me)

- docs/extensions.md gives the VM thread's time per call by platform and condition (local machine or shared GitHub
  runner; first or later call of a size; under or over 32 MiB on Linux) from `tools/sdk/copy-cost`, which times
  only `prepare`/`complete` of an extension that does nothing else (the host's devtrace callback timing). No single
  figure for "other machines"; the tool repeats the measurement on any machine with a development build.
- The section does not promise more than measured: a runner's CPU varies between runs (two Linux CPUs differ 2.5x),
  so both are named, and the thresholds are approximate sizes from those runs.

## The SDK packages carry the licence text (#1238, 2026-12-05; owner's acceptance item, method by me)

- Each of okkama-ext, okkama-ext-macros and okkama-ext-abi holds a byte copy of the repository's LICENSE (and
  would hold any root NOTICE*, COPYRIGHT*, AUTHORS*). The licence is not changed: `license.workspace = true`
  (GPL-3.0-only) stays, no `license-file`. This closes "no LICENSE file in the packages" from Fable's review
  below; the licence for publication stays the owner's decision.
- Copies, not symlinks or `license-file`: cargo packages nothing from outside the crate's directory, and
  check.py's git archive holds okkama-rs only, so a symlink to the root would dangle there. Drift is caught twice:
  the workspace test `sdk_crates_carry_the_project_license` (copies equal to the root, in `include`) and
  tools/sdk/check.py (each packaged .crate's LICENSE equal to `git show <commit>:LICENSE`).
- Notices: none apply today. The SDK packages contain only their own sources; num-bigint comes from crates.io in a
  consumer (the workspace patch to vendor/num-bigint does not travel), and CLDR, tzdb and cranelift-frontend are not
  in them.

## Debug builds check the loans dynamically (#1333, #1330 step 3, 2026-12-05; coordinator's brief, my design)

- Design: "take while held". Helpers derive the runtime only through `runtime::derive` (via `runtime()` in
  runtime.rs, `parts` in tasks.rs and failures.rs, and directly in ops.rs and `rt_intrinsic`); under
  `debug_assertions` it checks that `ctx.runtime` holds a loan, puts null there and returns a `Held` that puts the
  pointer back when the helper's scope ends. So inside a helper (and below it) `ctx` holds no loan until someone
  lends again: a nested entry or direct helper call that skips `lend_to_ctx`/`lend_open` derives null and panics
  with "internal error (#1333 loan check)" (an abort inside `extern "C"`). The interpreter and `jit::invoke`'s
  spread adapter, which derive per instruction and keep no reference across a call, use `runtime::peek`: the same
  check, nothing taken.
- Chosen over a loan generation (it needs the same exit hook to know when a derivation's borrow ends) and over a
  depth counter (siblings and nesting are indistinguishable by depth alone); the null root (#1331) and `lend_open`'s
  debug null already make "no loan" a null pointer, so taking reuses that one signal.
- What it catches: a missing loan anywhere a frame holding the runtime hands `ctx` to deriving code, on both
  engines, including the JIT path Miri cannot run. Mutations: removing the loan at tasks.rs 518 (future_inputs),
  drivers.rs 693 (scope_reentry), in the hot `invoke` (jit::) or `resume` (future_inputs, JIT) or in the
  interpreter's `resume_cold` branch fails with the message. What it does not: a reference derived from `ctx`
  kept across a call (rule 3) inside the interpreter (Miri's), and anything in release builds.
- In the required CI (2026-12-05, owner's acceptance of 0.7.4): job `Tests (debug)` (dev profile) runs the two loan
  check tests by exact name — the unit test and `loan_check_jit_tests::loan_check_on_the_jit_through_nested_entries`
  (a scope inside a scope's body, destroys through the hot `invoke`, async bodies through `resume`; each case asserts
  no interpreter and published machine code, and prints the count) — and fails unless both passed and the JIT line
  is in the log; then `--test future_inputs --test scope_reentry --test all_futures`. Removing the loan at drivers.rs
  693 or 874, in the hot `invoke` or the hot `resume` fails that test with the check's message. Chosen over a
  okkama-cli integration test: the sparrow-core test can assert the engine and the published code directly.
- Release: `Held` is empty and `derive`/`peek` are plain dereferences; the release binary's functions are the same
  as before (all 14 434 compared, masked relocations).

## The JIT's seam is under the loan too (#1332, #1330 step 2, 2026-12-05; Fable's design and `resume` form, coordinator)

- `Runtime::invoke` (hot, `#[inline]`) and the JIT branch of `invoke_cold` call `jit::invoke` inside `lend_to_ctx`
  (+3 instructions per entry from Rust: load the old pointer, store this frame's, store the old one back; no
  measurable cost).
- `resume` (both engines, both branches of `resume_cold`) uses `Runtime::lend_open`: it stores this frame's pointer
  and does not put the old one back; `run_body`, `resume`'s only caller, reads `ctx.runtime` before the step
  (`body_step`, inlined) and writes it back on every way out, after `running.pop`, a `compiler_fence` keeping that
  order. In the gap nothing derives the runtime from `ctx` (the tail of `run_body` takes `self`; its direct helper
  calls are loaned); debug builds leave null there. Nesting holds: an inner `invoke`/`run_body` saves and restores
  whatever `ctx` holds.
- Who derives the runtime from `ctx` (all under a loan now): the `extern "C"` helpers (`runtime(ctx)` in
  runtime.rs, `ops.rs`, `parts` in tasks.rs and failures.rs, `rt_intrinsic`), `tasks::await_future` (from helpers),
  `jit::invoke` past eight words (`jit.rs`, the spread adapter), `interp.rs`. Machine code runs only from the
  `jit::invoke` calls of the seam (invoke: closed loan; resume: open loan); the interpreter only from its loaned
  entries (#1331); Rust calls helpers directly in four places, each loaned (#1331). Only tests build a context from
  a reference (`bridge_context`).
- The loans expose the lent reference's provenance (`expose_provenance`, no instruction): machine code writes runtime
  fields (`Heap.free` heads) at addresses fixed at compile time, which by the model need an exposed tag.
- `ctx_root` is null under `debug_assertions` on both engines.
- Next: #1333, the dynamic check of the rule under `debug_assertions`.

## No store between an async body's return and `running.pop` in `run_body` (#1332, 2026-12-05; Fable's measurement)

- On the Linux release build (M2 Max, Docker), any store placed between the return of an async body (`blr` in
  `run_body`) and the store of `running.pop` costs 2–3 ns per resumption (7–11 cycles): async-await +4.5…+6.8%,
  spawn +4.1…+6.1%, event-many-waiters +3.2…+3.9% on three layouts. It does not matter what is stored or where (the
  loan's restore into `ctx.runtime`, a zero into a free stack slot, `ctx.scratch`); the same store before the body
  or right after the pop is free, and swapping the restore and the pop in a finished binary moves the cost both
  ways. Not layout, not forwarding on `ctx.runtime`; natively on macOS the store is free. The cause inside the
  processor is not established (no PMU in the VM).
- So `run_body` keeps its restore after `running.pop` (`compiler_fence`), and any new store in that stretch needs a
  micro A/B on async-await, spawn and event-many-waiters.

## `ctx.runtime` is a loan from the entering frame (#1331, #1330 step 1, 2026-12-05; Fable's design, variant B)

- `Runtime.interp` is `interp::Owned` (`repr(transparent)` over `NonNull<Interp>` from `Box::leak`, `Drop` boxes
  it back): no deref of a `Box` on every entry. `parts`, `extend`, `limit` and the collector take its pointer.
- Rule: code that has only `ctx` (helpers, `interp.rs` without a reference argument) derives the runtime from it;
  a frame holding `&mut Runtime` hands `ctx` on either with its reference or through `Runtime::lend_to_ctx`, which
  puts its own reference in `ctx.runtime` for the call and restores the old value. A reference derived from `ctx`
  is not used after a call that took `ctx` without it (`unwind`, `step`, `allocate`, `created`).
- Loans now: the interpreter branches of `invoke_cold`/`resume_cold` and the no-JIT `invoke`/`resume`; the direct
  helper calls in `tasks.rs` (finish inputs, scope cleanup) and `drivers.rs` (group wait: body call and settle).
- Root: `Runtime::ctx_root` is null with the interpreter under `debug_assertions` (a missing loan on the outer level
  crashes at once), otherwise the runtime as before (release unchanged). Two limits: it works only on the dev
  profile (Miri, Conformance/t on the debug `sparrow-interp` adapter; the `gate` profile of CI's tests is release),
  and it sees only the outer level: inside a loaned entry `ctx.runtime` is no longer null, so a missing nested loan
  is Miri's (scope_reentry, future_inputs) or step 3's dynamic check.
- `lend_to_ctx` has no guard that restores `ctx.runtime` on a panic, on purpose: an unwind out of a loan either hits
  an `extern "C"` frame (abort) or leaves the frame that owns `ctx`; the `catch_unwind`s of `rt_native` and `rt_exec`
  get no `ctx`, so no loan is open under them (Fable's review).
- Not in this step: the JIT's hot `invoke`/`resume` (#1332, needs a full A/B); a dynamic check of the rule (step 3).
- Miri job `sparrow-interp` (a matrix: SB and TB in parallel), `--no-default-features`: the nine program-running
  interpreter tests matched exactly and counted, then `--test future_inputs --test all_futures --test
  scope_reentry`, which reach the four direct loans (tasks.rs's on the outer and nested levels, drivers.rs's scope
  body call and settle, nested too); removing any of the three loans they reach (518, 693, 874) is UB there under
  both models. Under `cfg!(miri)` `engines` runs no GC stress, `frames_root…` runs one explicitly (the collector's
  walk through `interp::Owned`), `deep_recursion…` uses 64-register frames on 2 MiB, the async test two budgets.

## The interpreter's register chunks are heap blocks too (#1329, 2026-12-05; coordinator's brief, found by me in #1328)

- `Stack::chunks: Vec<heap::Block>` (zeroed), `Block::new`, `as_mut_ptr`, `len` pub(crate). A frame pointer comes
  from the block's address (`as_mut_ptr` borrows the `Block`, not its words), never from a `&mut` to a chunk.
- Not this ticket (Miri, interpreter-only build, both models, after the fix): every test that runs a program still
  stops in `interp::parts` (`&mut *(*ctx).runtime`, `&mut **runtime.interp`) or in the heap reached through the
  runtime while an outer `&mut Runtime` is protected (`Runtime::run_function_with` builds
  `Ctx { runtime: &mut **self }` and then calls `self.invoke(&mut ctx, …)`). Now #1330. That is the runtime's re-entry aliasing (runtime, interpreter, heap
  structs), a design question of its own: reported to the coordinator as a ticket candidate.

## Heap memory addressed by words is a raw block, never a Box (#1328, 2026-12-05; coordinator's brief, Fable's finding in the #1326 review)

- Pages and large objects are `Block`s: `(base, words)` from `alloc`/`alloc_zeroed` with `Layout::array::<u64>`,
  the address exposed once (`as Word`), every access through integer addresses, freed by `Drop`. Builder buffers
  were already raw (`builder_large`); `take_large_buffer` hands one over with `Block::from_raw`. A `Box` must not
  own heap memory that integer words point into: its retag on a move or reborrow invalidates them (Miri SB/TB).
- Pages were not named in the ticket but are the same defect, and nearly every heap test hit them first; fixed in
  the same branch (own commit).
- Miri runs the heap with `-Zmiri-permissive-provenance` (the heap, the collector and JIT code are integer-address
  by design) and the aliasing models on: `heap::` under Stacked and under Tree Borrows, CI job `sparrow-heap` in
  miri.yml (paths: sparrow-core/src/**). Tests that take minutes under Miri (14) or build a Runtime (JIT, 1) carry
  `cfg_attr(miri, ignore)`; `heap_blocks_1328` covers what they would (shrunk builder buffers, pages freed while
  the heap lives on). A green Miri here means no owner reference conflicts with the integer addresses, not a full
  proof: wildcard (exposed) accesses are checked more weakly (Fable's review).

## `@byte` across ABI 1: copies stay, cheaper; the limit is documented (#1300/#1326, 2026-12-05; coordinator and owner on the #1300 design note)

- ABI 1 has no zero-copy path: its contract ends views at callback return and copies constructor inputs, and an
  extension cannot detect a host that keeps a view longer. A retained view or an adopting constructor goes to
  #1321's design: it needs argument roots until `drop(job)`, teardown that waits for blocking jobs before
  `Heap::drop` (the heap is dropped before `Io` today), unpinning from a pool thread, large packed cells only, and
  for adoption a second `@byte` representation.
- Taken (#1326): `Heap::allocate_bytes` builds a large array in an uninitialised box (header, zeroed last word, then
  the copy) and shows it to the collector only once whole (`adopt_large`); that is every large `@byte` the runtime
  builds from a slice (about 30 callers: files, `+`, codecs, worker wire), not only an extension's. `bytes_reserve`
  uses `Heap::allocate_zeroed_bytes` (calloc for a large cell, `write_bytes` for a small one) and preflights one
  allocation, not two (tested). Small arrays are unchanged. `Heap::allocate`'s large path now counts (`allocated`,
  `large_bytes`) and calls `watch.grow` after the allocation instead of before (`adopt_large`): under
  `MemoryScope::Process` the allocator probe sees the block already taken, so the stop can come one large allocation
  earlier; under `Runtime` nothing changes (Fable's review, harmless and more exact).
- The large heap objects break Miri's aliasing models (address taken before the Box moves into `large`), before and
  after #1326: #1328, not this change.
- Speed evidence (2026-12-05): ladder 01–11 and micro ext-bytes/ext-async/async-await/array-literal A/B against
  release/074, seeds 1/2: no cell moved beyond noise on both seeds after `allocate_bytes` stopped checking the size
  class twice (state.md). No `#[inline(never)]` on `adopt_large` (not needed).
- Not taken: parallel copies (host or SDK) and SDK buffer pools (≤ 1.5×, threads and RSS for it).
- docs/extensions.md states the cost per MiB, the sizes past 1 ms and the alternatives; #1300 stays open until it
  is merged. Prototype with all variants: design/1300-byte-copies 0e5573c3f, not merged, kept.

## A live extension state's declared bytes are held memory until its payload drops (#1324, 2026-12-05; coordinator's brief for #1301, host fix by me)

- `state_new`'s `bytes` go through `Heap::hold_native`: pressure (`external`) until the next collection, then, settled
  by `Runtime::collect` (`Heap::settle_native` with the host's live total), part of `external_live`, so of
  `held_bytes()` and the threshold, while the payload lives. `free_native` takes them out: still fresh, from the
  pressure (as `discharge_external`); otherwise from `external_live`, resetting the threshold as a sweep would (never
  under stress). `host::Heap::released` closes dead states and subtracts them from the host's total first.
- The counters live in the cold, boxed host (`host::Heap::native`), not in the core heap: the heap is in `Runtime`'s
  hot part, whose size is pinned (layout_runtime_hot_part_and_size_are_pinned, 0.7.3 micro regression); two
  fields there moved `capacities` 5920 → 5936 and failed CI on 67408a8ce (fix/1324-hot-layout, 2026-12-05).
- The process scope (CLIs' `--max-memory`) keeps the 0.7.3 contract (extension memory outside it); counting
  `native` there is a separate commit for the owner to take or drop (coordinator, 2026-12-05).
- `needs_collection` is unchanged (no new term on the allocation path); no allocation per call.
- The value is fixed at creation; growth needs a host call that ABI 1 lacks (#1321, owner).

## SDK lower bounds are tested, not guessed (#1325, 2026-12-05; by me under #1238)

- A dependency's lower bound in the SDK's manifests must resolve and build with `-Z direct-minimal-versions`
  (`tools/sdk/check.py --minimal-versions`); a bound below what another direct dependency needs (syn 2.0.119 →
  quote 1.0.35, proc-macro2 1.0.91) is a defect. Nightly-only, so it is not a Wave gate.

## Waitable cancellation: SDK watcher now, host push is the owner's call (#1289, 2026-12-04; Fable)

- Now (ABI 1, released hosts): one shared watcher per extension inside the SDK, polling only registered calls, tick
  2 ms; `on_cancel` guard, unix `fd()`, runtime-agnostic `wait()`; deregistration before execute returns is enforced
  by `Cancel`'s Drop in the shim. A waitable cancel cannot be negotiated inside ABI 1 from the extension side
  (`okk_host`/`okk_cancel` carry no size/version).
- **Owner decision pending, no host change now.** A) optional exports the host looks up (a wake function and a
  capabilities call): layouts and the ABI number stay, old hosts ignore them, the SDK falls back to its watcher; cost:
  a host-thread callback into the extension, and pushing on run timeout/interrupt needs host work. B) ABI 2 with a
  subscribe call or an fd on `okk_cancel`: cleaner, the host serves both ABIs. Fable recommends the helper now and A
  later if measurements ask (the helper API stays the same). Nothing is blocked (watcher latency ≤ 2.4 ms).

## Pull results the host discards: `Taken<T>` (#1290, 2026-12-04; contract by Fable, compatible SDK change)

- The signal is ABI 1's: the job's `drop` runs once, after `complete` or instead of it, so a value still in the job
  at drop did not reach the program. "Delivered" = `complete` returned OK; the shim keeps the value until the host's
  write succeeds. `cancel.requested()` before returning is NOT the contract (racy, and misses discards after return).
- Give-back on either thread, no host access; also on any undelivered drop (panic after taking). `Taken` only as a
  whole result (`Taken<T>`, `Result<Taken<T>, Failure>`), payload an ABI value or one state, no state collections.
- Documented limits: reorder with concurrent pulls; process exit may skip the give-back (durable position).
  "Processed" stays a protocol matter (`seen` sequence, AMQP settle). Shims without `Taken` stay byte-identical.

## Rust SDK before its first publication: Fable's review applied (#1238, 2026-12-05; coordinator, Fable's verdict "accept with changes")

- **Kept:** three crates (abi, macros, ext), SDK semver apart from Okkama and OKKAMA_EXT_ABI, the exact macros pin.
- **Surface:** okkama-ext does not re-export ABI 1's C names; the macros use `::okkama_ext::__private::abi`.
  After publication narrowing would be 0.2.0.
- **ABI 1 frozen:** compile-time size/offset asserts in okkama-ext-abi (pointer-size relative), and the header's
  declarations (comments aside) compared with ABI 1 as released; a change is a new OKKAMA_EXT_ABI. The header is
  normative: cancelled() from any thread until execute returns (#1257's `Sync` relies on it).
- **Packages:** README each, MSRV 1.97 and edition written out (the toolchain's MSRV must not move the SDK's), no
  build scripts/links/features, `[package.metadata.okkama] ext-abi`. Tests that need the workspace live in
  okkama-runtime-abi (unpublished), never in a package. `publish = false` stays in the repository until the owner
  approves publication; tools/sdk/check.py lifts it only in a throwaway export.
- **Checked, not promised:** docs/extensions.md lists only combinations a run checked (SDK × ABI × host × platform ×
  Rust); Linux x86_64 is "being checked" until okkama-mysql's native CI reports.
- **Open for the owner:** the SDK's license (manifests still inherit GPL-3.0-only; no LICENSE file in the packages),
  crate names and publisher on crates.io, a 0.1.0-rc.1 rehearsal, the first publication.

## Cancellation for blocking Rust natives (#1257, 2026-12-04; owner: compatible change only; contract by Fable)

- SDK-only: an optional trailing `cancel: &Cancel` on `#[native(blocking)]`, `requested()` reads `okk_cancel`; not in
  the Okkama signature; plain blocking functions, `okk_async`, export names and arity unchanged; works on released
  hosts. Contract text (docs/extensions.md): cancellation is a request, outcome indeterminate, host discards the
  result, helper threads joined before execute returns, make remote state definite.
- Refused for ABI 1 (Fable): resolving the Future without waiting for execute (breaks drop-not-concurrent), a
  waitable cancel (callback/fd) — that needs ABI 2.

## SDK macros: hygiene by full paths and reserved prefixes (#1256, 2026-12-04; owner's ticket, fix by me)

- Generated code never glob-imports the SDK: it names every helper by its full path and keeps `use super::*` only
  so that the user's types in a signature resolve. Its own locals, parameters and items start with `__okk_`/
  `__OKK_`/`__Okk` (documented as reserved). Mixed-site spans were tried and do not help: a user's constant named
  like a local still turns the `let` into a pattern, since item lookup stays call-site.

## Rust extension SDK: a public ABI crate of its own (#1238, 2026-12-03; Fable's recommendation, checked against the code by me)

- **What external code needs.** An extension uses only `okkama-runtime-abi/src/ext.rs` (the C ABI 1 structs,
  status and kind constants, `OKKAMA_EXT_ABI`, `OKKAMA_EXT_STACK`) and `include/okkama_ext.h`; nothing in ABI 1
  changed since v0.6.8. The rest of okkama-runtime-abi (the std native table with wire IDs, regenerated from
  `std/runtime` by gen-abi.py; the catalogue; the `Type`/`Signature` parser) belongs to the compiler and Sparrow and
  changes with std: publishing it would leak it and force an SDK release for every std change.
- **Choice:** a new crate `okkama-ext-abi` with no dependencies holds ext.rs and the header, moved verbatim (layout,
  symbol names, semantics unchanged). okkama-runtime-abi re-exports it as `ext`, so the host and the SDK share one
  definition and internal paths stay. `okkama-ext` depends on it; `okkama-ext-macros` does not need it (its output
  names only `::okkama_ext::…`), a refinement of Fable's "both depend on it". The native table stays internal.
- **Refused:** publishing all three crates as they are (leaks the table, ties the SDK to std); folding ext.rs into
  okkama-ext (the host would depend on the SDK with num-bigint and the macros, or keep a second copy of the layout).
- **Wire text outside the crate:** the signature grammar (`async (@@int, %string:?int) -> void`) is part of ABI 1
  but has no shared code: the macros write it, the host parses it (`Signature::try_parse`); the macros' unit test
  pins the Rust-type table.
- **Versions:** the SDK crates have their own semver (0.1.0), apart from the toolchain (`version` of the workspace)
  and the wire ABI (`OKKAMA_EXT_ABI` = 1, matched exactly by the host). okkama-ext pins okkama-ext-macros exactly,
  since the macro output uses okkama-ext's hidden `__private`. Before 1.0 a new wire ABI or a breaking Rust API is
  a minor bump. docs/extensions.md keeps the table of SDK ↔ ABI ↔ tested Okkama releases.
- **License and publication:** unchanged. GPL-3.0-only (the workspace's; okkama-ext and the macros had no field and
  fall under the repository's LICENSE, now stated). What GPL means for extension authors who link the SDK is the
  owner's call before any publication; `publish = false` stays.

## Official CLI image (#1237; owner through Alex 2026-12-02 and 2026-12-05)

- The image repackages a published release archive and nothing else: `ADD --checksum` with the SHA-256 pinned in the
  Dockerfile, which must equal the release's `.sha256` asset; install.sh into /opt/okkama; CA bundle only; uid 10001,
  entrypoint okkama, workdir /work; base pinned by digest. tools/docker/Dockerfile stays the contributor image.
- Base: debian:trixie-slim. Alpine was measured, not chosen (2026-12-02): a dynamic musl build of v0.6.11 needs no
  code change and passes smoke, JIT, `--ext` and ICU collation as non-root, but the release has no musl archive, and
  adding one changes the release process (package.sh platform, packages.yml job). Open for Alex.
- First public image (2026-12-05): `0.7.3` only, linux/amd64, from the v0.7.3 archive; no `latest`, SDK/RC, Alpine or
  arm64. Version, checksum and tag revision are pinned in the Dockerfile; a new version is a pull request.
- Publication is the `publish` job of the `Image` workflow: manual, main only, packages: write in that job only,
  the repository's GITHUB_TOKEN (no PAT, no organisation settings changed). A published tag is never overwritten:
  an existing one is only checked (labels, smoke) and its digest reported. Package visibility is a package-admin
  step in the UI when the token cannot change it.


## Never a `Runtime` by value on a hot function's stack; `Runtime` is `repr(C)`, hot fields first (0.7.3 micro regression, coordinator 2026-12-04; reviewed by Fable)

- Why: the 0.7.3 release A/B put map-miss, map-replace, map-merge-overlap and cancel +16–23% on #1320 (05f0e7836).
  One unused 32-byte field of `Runtime` reproduced the maps' +20% (d3896f905 plus the field: map-miss 176 → 211 ns),
  and every later layout attempt moved other cells (boxed: array-plus +28.5%; `align(4096)`: string-length +12%;
  `align(16384)`: string-length +50%). The cause, from perf and the disassembly: `worker::spawn` →
  `worker_emulated::work` builds a `Runtime` by value, and inlined into `ops::rt_exec` (every generic instruction)
  it put a whole `Runtime` on that frame: 13 KB, probed page by page on each call, its size and alignment deciding
  the frame and every local's place. `worker::spawn` is `#[inline(never)] #[cold]` now; `rt_exec`'s frame is 0x1a0
  bytes, and a dummy 32-byte field moves no cell. Layout seeds shuffle only functions, so the release A/B could not
  tell this from a real cost.
- Rule 1: no hot function (instruction, call, await or allocation path) holds a `Runtime` by value, inlined or not:
  a path that builds one (workers, sessions, tests' helpers) stays out of line (`worker::spawn`,
  `worker_emulated::work`). `layout_tests` checks `worker::spawn`'s attribute; `bench/micro/toolchain.sh` runs
  `frame-check.sh` on every micro toolchain (`rt_exec`'s frame under 1 KiB, no stack probe; v0.7.2 had 12.7 KB,
  84a86e391 13.2 KB, the fix 416 bytes). A one-time audit of the release binary found no other by-value struct in a
  hot frame (the async path's frames are as in v0.7.2).
- Rule 2: `Runtime` is `#[repr(C)]` (no extra alignment): the hot part first, in this order: heap, loaded program,
  JIT, scratch vectors, invocations, constants, roots, globals, resources, scheduler queues (ready, spawned, running),
  timers, async states, natives, external, intrinsics, held, host, io, stats, limits, poisoned, budget, interpreter;
  then the cold part: session capacities and values, the closure bridge switch, fatal, uncaught, `let_go_failures`,
  `failed_tasks`, created, worker command, emulated workers. Hot means read per instruction, call, await or
  allocation; once per collection, at setup or at shutdown is cold. A new field goes to the cold end; a new hot field
  at the end of the hot part, with a micro A/B. Growth of the inline hot sub-structs (`Heap` at offset 0, `Loaded`,
  `Jit`, `Resources`, `Io`, `Limits`, `Budget`) shifts the hot fields after them: measure it the same way.
  `runtime::layout_tests` pins the order and, on macOS aarch64 with the JIT, the cold part's offset and the size.
- #1320's bookkeeping stays as ruled; its hot-path cost was allocations (a `Vec` per failed task, two per delivery):
  the first task inline, the walk's lists on the stack, insert and walk out of line. A bare-`Cancelled` shortcut
  (skip the map) is not exact: a record gains secondaries after `publish` (a group's `wait` links members' failures
  into the first, a region close links destroy failures into its primary), so it was not taken. What it costs
  `cancel` is measured: with the accounting stubbed the cell equals v0.7.2; a record without links skips the walk's
  lists. Details: state.md.
- Array `-` (ArrayDiff) with at most eight removed keys scans them with the keys' own equality (`Key`'s `Eq` is its
  `Ord`), above that a `BTreeSet` as before: array-minus 135 → 94 ns, and the cell no longer depends on how the
  inliner places the set's build (+10% after the `rt_exec` fix). `t/op/array-minus.ok` covers both sides.

## A task's failure counts as received on delivery, not when waiting starts (#1320, owner's ruling 2026-12-04)

- Replaces the old rule that a Future was `OBSERVED` as soon as something started waiting for it (`await`,
  `driver_await`, a group `wait()`'s seal, a collection's, timeout's or completion stream's start): a waiter
  cancelled before delivery left the failure unreported (exit 0). Ruling: a background task's failure delivered to no
  one is reported (exit 1); a delivered or handled one is not repeated; #1318's order stands.
- `OBSERVED` now means delivered. Set by `Runtime::delivered` when an `await` returns the failure (both engines,
  `await_future`): the awaited Future, and every spawned or let-go task whose failure the record carries (itself,
  cause, secondaries: what a wrapper such as `Within`, a collection or a group's `wait()` threw or attached), always,
  for a spawned wrapper too. A collector passing a failure over by design delivers it the same way, through nested
  wrappers: a race's loser settling after the winner, `FirstSuccessful`'s failures before its success (`consume`).
  A failure that reached Okkama code as a secondary of a caught one is handled (Bible 11.14; coordinator and Fable).
- The tasks are found through `Runtime::failed_tasks` (failure record → spawned or let-go tasks that failed with it,
  filled by `publish` and `let_go_failed`, emptied on delivery, pruned with `spawned`): the walk costs the record's
  size, never a scan of `spawned` (Fable's review: 2000 caught failures × 3 awaits with 5000 sleeping tasks, debug,
  base 410 ms, fix 411 ms; the first version scanned `spawned` and took 770 ms). A task is marked only while the
  record is still its failure (`get(task, FAILURE) == next`): a let-go close may give it a new one, and the old
  record's address may be reused (defence; no deterministic test).
- One record, one delivery: tasks that rethrew the same record (relays of one Future) are all delivered when it
  reaches any `await`; the others are not reported (exit 0; before #1320 the unawaited relay was reported).
  Test `delivery_a_record_delivered_through_one_task_is_delivered_for_every_task_that_carries_it`.
- Reported (`undelivered`, shutdown and `prune_spawned`): a spawned task failed, not delivered, and not a plain
  cancellation; a `Cancelled` carrying a secondary (a cleanup failed while it unwound) is reported.
- Bible 10.x ("A failure is never lost") and 20.13 say a failure must reach someone (EN, RU).

## When a task's failure ends the run, main's failure is its secondary (#1318, owner's ruling 2026-12-04)

- Replaces the order recorded under #1315 below, where shutdown's report alone was the primary and `main`'s own
  failure was dropped. Now: shutdown's report (§20.13) stays the primary and comes first; `main`'s own failure (the
  root Future's, which already carries the failures of its scope's destroys as its secondaries) is linked to it as a
  secondary, then let-go failures (#1317), then the root's destroys (#1315), each exactly once. Exit status
  unchanged. Only main failing, or only a task failing, reports as before. Bible 20.13 says so (EN, RU).

## A let-go member's failed result destroy is reported at the run's end (#1317, 2026-12-04; by #1309's rule)

- Both let-go paths (`let_go`, a live group; `let_go_past_close`, a lingering member) record (member, failure) in
  `Runtime::let_go_failures` (`let_go_failed`) and take the member out of `spawned`, so shutdown's search never sees
  it. The run's end folds the list after the drain, in order: the primary when shutdown and `main` gave none, else
  secondaries of it, skipping a member whose failure was delivered since (`observed`, #1320: an `await` returned it,
  handled or rethrown, as for an awaited spawned task). Independent of the collector (`prune_spawned`), the
  engine and whether the member ends before or at shutdown (Fable's review: the live path, a self-linked secondary
  and a handled failure reported again, all fixed this way).
- `SPARROW_TRACE_DESTROY`: a refused async destroy is `destroy refused: <Type> <serial>`, not a destroy (#1319).

## The root closes on a failing exit too; its destroys' failures are secondaries (#1315, 2026-12-04; by Bible 11.4, 11.14, 20.9)

- An async run's end (`run_function_with`): the primary failure is shutdown's report (a spawned task's unobserved
  failure, §20.13), else the root Future's own failure (superseded by #1318 above: with both, main's follows as a
  secondary). `drain_discarded` and `close_root(ctx, primary)` run on that
  path as on a normal one (the root closes what it closes on a normal exit; a let-go member's failure stays on its
  frame either way), and a destroy that fails is linked to the primary as a secondary (`region_close` with
  `primary`). The primary is rooted across the close (shutdown let go of the spawned tasks). Exit status and the
  report's first line stay the primary's. Before: a shutdown failure returned before `close_root` (the root's values
  never destroyed), and a failing root destroy replaced `async main`'s own failure. `dev_left_owned_at_shutdown`
  runs whenever the root closed (the engine did not stop the run).

## std's HTTP peers and openings belong to their tasks (#1313 option A, 2026-12-04; std only)

- With #1313's runtime fix, what a task reaches through a fresh receiver is pinned for the task's whole life, so a
  task must reach nothing a scope that closes before it lends it. Two std shapes did, and are reworked:
- **Server:** the peer is made fresh in its work's start expression
  (`self.admit(HttpServerPeerWork(HttpServerPeer(made: made, ..).run()).settled())`), so the work's INPUTS own it and
  it ends with its connection; `run` publishes `self` into `made` and joins the server (`enter`) first, then runs the
  old body (`serve`). The peer has no group of its own (#1311): its work is named in an `Atomic` for `close()`
  (`Future.cancel()`), `settled()` waits for the `ended` Event and rethrows a non-cancellation failure kept in `failed`
  (the old `group.wait()` did). What it borrows of the server (state, handling, policy, clock) is pinned only while it
  runs: the server settles its peers before it closes.
- **Clients (HttpClient, HttpSharedClient):** a transport's opening is a task of its own in `transports`
  (`transport.opening(connecting)`, named in the transport for `close()`): it borrows `connecting` (and through it
  the route, resolver, TLS policy and clock) and ends once it has handed the connection over through the
  transport's `Channel` (`send(await connecting.acquisition())`: the result of an awaited temporary is fresh, so it
  moves into the channel's packet and on to the transport's frame). The transport's task reaches only its own state
  and the connection, ends after its opening (`defer await opened.wait()`), and on `close()` cancels the opening and
  closes its inbox (`HttpClientOpeningHalt`). The shared opening waits for the transport's permit (`granted`) first.
  A failure to open is kept in `failed` as before. Not taken: a named Future's outcome (`await f`, or through a
  wrapper) stays the Future's, so it cannot be handed to a task as owned.
- Fable's review of b3bbc73f8 (two must-fixes, both std): (1) a failed attempt (connection timeout, a request
  cancelled while connecting) left its connecting state for the group, and an HTTP/2 client closed right after one
  went to the root: `HttpTransport.response()` now binds `connecting` to a `let` (the request's frame owns it and its
  cleanup settles the operation first), and the shared operation remembers the transports it released (`left`) and
  `settle()` awaits theirs through `HttpSharedClientTransportSettlement` (async destroy), as the H1 operation does.
  (2) A handler's panic no longer ended the server (`catch e is Error` misses Panic and Program failures): `failed`
  is gone; `quiet` is set when `serve()` returns or is cancelled, and `settled()` awaits the work when it is not quiet,
  so the failure reaches the drain as on the base. Tests: cli `an_http_clients_connection_timeout_leaves_nothing_behind`
  (bounded: it fails when an opening is not cancelled) and `a_handlers_panic_still_ends_the_server`.
- Residue (20.9 as written): a client closed while a connection is still opening sends the opening's task to the root
  with what it borrows of the closing scope (the clock among them) until the program ends.
- Open (#1316, confirmed, not fixed): in the shared client, when the request that opened a conversation leaves
  (timeout, failure, cancel) while other requests still wait on it, its connecting state is handed to the group and
  kept until the client closes (h2 3 values, mixed 2 per case). A narrow fix is not available: waiting would stretch the
  leaving request past its timeout, and closing the conversation for the waiters needs a retry path with one deadline
  per request. Owner's decision.
  Fixed in 0.7.5 without either: the opening owns a connecting of its own (#1316 entry at the top).

## What a survivor reaches through its own inputs is lent too (#1313, 2026-12-04; found by Fable's #1311 review)

- No rule changes (Bible 20.9 as written). `lend`'s walk stops at what the surviving Future owns itself (its INPUTS,
  its cache, and those of the Futures it passed), and `pin_stops` never pins those: they end with the child (#1252).
  It now also looks *inside* them: the fields of an identity they own, and the retained inputs of a Future they own
  (whose INPUTS and cache join the owned set), so `group.start(Reader(lamp).later(gate))`,
  `spawn Reader(lamp).later(gate)` and `Wrap(Reader(lamp).later(gate)).settled()` pin `lamp` like a direct argument;
  its owner's close hands it to the keeper (`hand_to_pin_holder`). The receiver itself is still not pinned.
- A Future another owner keeps, found inside an owned value (made earlier and held by a fresh receiver, cold or
  finished: `Holder(pending).later()`), is pinned there like the Futures the walk passes (`lend`'s frames loop, #1252
  m2): owned by a region other than the keeper and the holder, or free and listed in a group (no program reaches the
  latter today, as in the frames loop). Its owner's close hands it, with its outcome, to the keeper; a running one
  would also survive on its own (detach). Fable's review of 1f35cb468 found the cold and finished cases.
- The result edge (Fable's #1314 assessment, add-only): in a lent walk (`WalkInfo.lent`, set by `lend`) a finished
  (DONE) Future reaches its result besides its retained arguments (`finished_result`), in `walk` and in `pin_stops`. A
  child lent `spawn Caster(lamp).wrapped()` after it finished reads a `Shade(lamp)` whose only path to `lamp` was the
  released receiver; `lamp` now stays with the child's keeper. In `pin_stops` a foreign Future is looked through as well
  (its cache joins `own`, its result is pushed): a finished Future an outer group holds whose result reaches an inner
  block's lamp, held by a fresh receiver (Fable's must-fix #3). Nothing goes earlier than before. Not taken: a failure's
  payloads (error payloads are plain values, the checker refuses an object, so they reach nothing), a Future reaching
  only its result once finished (#1314, rejected by Fable for 0.7.3), the regions' entries (Fable's F1314=2).
- Runtime only: `lent.rs::pin_stops`, and the result edge in `walk`; the close and the frames loop are unchanged. The
  retained-argument range (#931) is one helper, `retained_arguments`, read by `walk`, `lone_frame` and `pin_stops`;
  `pin_stops` skips arrays of plain values as the walk does (`a_fresh_receivers_array_of_ints_costs_one_lent_step`).
- Option A (owner's rule, 2026-12-04: no release with a known violation of a promised contract): std relied on the hole
  (`HttpServerPeerWork(self.run())` reaches the peer, `HttpClientOpening(connecting)` the connecting state); with the
  fix they are lent to the root or the discarding group. std is reworked separately so that the peer and the opening
  belong to their task (section above); the runtime rule is not changed for it.
- Timing: a value reached only through a fresh receiver or argument of a child still running when its owner closes now
  lives to the group's close or the program's end instead of dying with the owner, as when the child borrows it
  directly. A child that has finished keeps nothing (test `a_finished_child_with_a_fresh_receiver_…`).

## The shared HTTP client pool hands out a busy HTTP/1.1 conversation only at its limit (#1310, 2026-12-04)

- `HttpSharedClientState.take` (the HTTP/2 and mixed clients, and every client through a proxy) skips a conversation
  that a request holds and that cannot take another at once (`HttpSharedClientTransport.occupied`: HTTP/1.1, or still
  connecting unless the pool is HTTP/2-only, `multiplexing`), and opens a new connection, as the HTTP/1.1 client's
  per-request permit does. Only when every one of `connections` is held and none is idle does a request wait for the
  least used usable conversation of its origin (the H1 slot, outside header timing, as the ALPN contract in
  okkama-docs `docs/std/http-alpn.md` says); no new timeout. A narrow selection fix: the transport's ownership is
  #1309's, untouched.

## A discarding group's cancelled member leaves the root when it ends; clients own their connections (#1309, 2026-12-04; Fable's ruling B narrowed)

- **Rule** (runtime, internal discarding kind only): a discarding group that closes after its own `cancel()` marks its
  RUNNING members with CANCEL_REQUESTED `LINGERING` (task flag 8192, set in `region_close_until` where the group's
  packet is drained; the detach branch reads only the bit, never the group: the collector may reclaim it). Such a
  member still goes to the root through `lend_survivor` (what it borrows of the closing scope stays with the root to
  the end), is not counted as detached, and is let go (`let_go` → `let_go_past_close` → `close_future`) when it ends
  DONE or with Cancelled without a secondary, has no async destroy and the root still owns it. A failure stays with the
  root and is reported at shutdown. `drain_discarded` runs once more before `close_root`. Unchanged: a group without
  `cancel()`, a member cancelled on its own, `FutureGroup`, an awaited member, #817's orphan start.
- **Addition (worker, flagged for review):** a region drains its groups before it runs its objects' destroys, so an
  owner whose destroy cancels the group (an `HttpClient` left in its scope) cancels it after the close. `group_cancel`
  of a closed discarding group marks its root-owned members `LINGERING` too (`linger_after_close`; devtrace
  `discarding group: cancelled after its close`); they were counted as detached at the close.
- **std, both clients** (std/http/client.ok): the state owns `transports is DiscardingFutureGroup<bool>`, `close()`
  ends with `transports.cancel()`. A transport is made fresh in its start expression and belongs to its task
  (`HttpClientTransport(made).run()`, the shared one `.run(capacity.permit())`); it has no group, no reference to the
  state, operation, connecting, policy or clock; `run` publishes `self` into `made` first. Superseded by #1313: the
  fresh opening wrapper (`HttpClientOpening`) worked only through the hole #1313 closed; the opening is now a task of
  its own that hands the connection over (section at the top). A failure to open is kept in the transport (`failed`)
  and rethrown by `acquisition()`/`admitted()`, so the task ends quietly.
  `settle()` waits for the `ended` Event. The shared operation's `bookings` group is gone (an ownership cycle, #1311):
  `reserving` is awaited by `response` directly and named in an `Atomic` for `cancel()`.
- **Devtrace (#1309, #1311, one implementation):** `identity reclaimed while owned: <name>` (`Resources::forget`) and
  `identity left owned at shutdown: <name>` (after `close_root`), side-table identities only, names recorded at
  registration (`dev_names`); their sum does not depend on the collector. `root entry at shutdown: <type>`.

## `DiscardingFutureGroup` is internal to std (#1291, owner's decision 2026-12-04)

- Option B goes into 0.7.3 (release/073) as a group internal to std: `std/async/internal/discarding.ok`, imported by
  std/http's server.ok, http2_server.ok and http2_session.ok. Not exported from async/scope, not documented as public
  API, no type of it in the Bible; the Bible and CHANGELOG state only the observable behaviour (finished connections
  and HTTP/2 streams are let go, not kept to the end of the program).
- Internality follows std's existing `internal/` convention (http/internal, compression/internal, locale/internal):
  the header says programs do not import it; nothing enforces it. The Bible's std index skips paths with an
  `internal` segment (build.py `std_index_refresh`); `okkama man` and the inventory (contract
  STD.ASYNC.INTERNAL.DISCARDING) list internal modules like any other, as for http/internal.
- Lowering binds it by module and name (`intrinsics::OBJECTS`, `ctx::group_decl`); its intrinsics keep the names
  `okkama.scope.DiscardingFutureGroup.*` (`intrinsics::family`), since OIR's ownership reads the `okkama.scope.`
  family; an intrinsic's thrown error enum may be one its module imports (FinishedFutureGroup from async/scope).

## `DiscardingFutureGroup`: a group that lets go of a child when it finishes (#1291 option B, 2026-12-04; owner's decision, Fable's design B; integrated as internal, section above)

- A new kind beside async/scope's FutureGroup (std/async/internal/discarding), not a FutureGroup option: `start` takes
  the future. A member that settles with no waiter is queued by `publish` and let go by the scheduler between turns
  (never inside publish): unlisted from entries/owned, its group's packet and the identity's groups, then closed when
  the packet owned it (a member its lexical owner still holds is only unlisted; that owner closes it). Failures stay
  listed and `wait()` reports them in registration order; a failure of the result's destroy is the child's; children the
  group's own `cancel()` stops are let go; a running child at the group's close goes to the root (§20.9 unchanged);
  values a closed scope lends a running child stay with the group to its close (devtrace "values kept until it closes",
  by type), so std passes fresh values.
- Prototype choices awaiting review: (1) "someone awaiting" excludes group waits (FutureGroup.wait, a scope's), which
  read no result; (2) a finished member still owned by the closing scope that made it is closed there, not handed to
  the group; (3) #817's orphan start leaves a child a live discarding group holds; a closed FutureGroup's wait treats a
  let-go child as settled; (4) an outcome that may need an async destroy is kept to the group's close.
- Fable's review (2026-12-04): accepted as a prototype, no must-fix, all four choices accepted. (4) is wider than
  first written: an outcome owning runtime state (event, atomic, lock, channel, group) or a kept packet stays too.
  (3) is part of the kind's contract (its module's notes state it), re-checked when #1303 lands: std no longer needs
  it once the per-stream group is alive, the test of a really closed group still does. A scope's wait reads its body's
  result: only its member waits count as group waits (`drivers::group_wait_reads`). Three limits are stated in the
  module's maintainer notes.


## A failed constructor's object is never destroyed (#1307, 2026-12-04; Fable's ruling, option (c))

- The lowered `destroy` of an object that has `$pending` returns at once while `$pending` is unbound (Bible 12 as
  written: the object never existed; its fields close). It is the destroy-side twin of `check_constructed`, uses
  `obj.pending`, and covers whichever region closes the object. Objects without `$pending` keep identical IR.
- Not taken: (a) the runtime reading `$pending` on every destroy path; (b) a new region op on the constructor's unwind.
- Async destroys: superseded by #1308 below (the runtime skips them too).

## An unfinished object has no destroy in the runtime either; `$pending` is a compiler–runtime convention (#1308, 2026-12-04; Fable's ruling, option (a) narrowed)

- Sparrow finds the `bool` field named `$pending` per descriptor once at load (`failures::pending_fields`, beside
  `descriptor_flags`; no SPB format change) and `destroy_one` returns before the async check when it is unbound: the
  object never existed, so nothing is run, refused or awaited. The #1307 lowering prologue stays and covers the paths
  that run the body directly (an async destroy handed to a settling close). The name is fixed at both ends
  (`lowering::ctx::PENDING_FIELD`, `failures::pending_fields`); renaming it changes both.
- A completed object with an async destroy released by a synchronous scope is still refused.
- Not taken: (b) a region op on the constructor's unwind; (c) accepting a spurious cleanup failure.

## A constructor's early `self` belongs to the constructor's root (#1303, 2026-12-04; worker's fix, Fable reviews)

- Once a constructor uses `self` as a value (#279), the object built by `obj.new` is adopted by the constructor's root
  region at once, like the field values it holds, and kept by the root's `leave keep` as before. No rule changes: the
  first binding (the constructor's root) owns a fresh value; a Future, a task or a collaborator made from `self`
  borrows it. A Future made from `Helper(self)` owns only `Helper` in its INPUTS.
- Not taken: special-casing INPUTS or the keep walk for the object under construction (the defect was the lowering
  leaving an owned graph's root free, not the runtime's walks).
- A failed constructor still destroys the unfinished object when some region owns it (long-standing; #1307).

## HTTP/2 receive credit is announced when what is held reaches what the peer has left (#1293, 2026-12-04; worker's fix, coordinator's brief: narrow fix once the cause is confirmed)

- **Rule** (`Http2ReceiveFlow.return_credit`/`credit`, `Http2ReceivingSlot.hold`, std/http/internal/http2_receiving.ok):
  credit a body returns goes into the ledger at once (`remaining()` counts it), but a WINDOW_UPDATE goes out only
  when the credit held reaches what the peer has left of that window (ledger minus held): the connection's in the
  flow, each stream's in its slot. With the body drained that is half the window (65535 → ~32 KiB updates); held
  credit is always less than what the peer has left, so the peer can always send, on every stream. DATA is checked
  against the announced windows (ledger minus held): FLOW_CONTROL_ERROR as before. RFC 9113 §6.9 leaves the timing
  to the receiver; the advertised windows (65535) are unchanged. `Http2BodyBuffer`, the `Http2BodyEvents` role, the
  session and the server are unchanged.
- **Why**: per-read credit plus a sender that sends any credit it has (`Http2DataScheduler.reserve`) collapse into
  ~500-byte DATA frames between two Okkama peers (silly window syndrome): 4 × 4 MiB PUT = 33 540 DATA frames and
  67 072 WINDOW_UPDATEs, ~650 ms per 4 MiB; after: 1 536 and 1 024, ~40 ms. The sender was left as it is (nghttp2
  batches its own credit; the fix belongs where the updates are made).
- **Not taken**: holding credit per body for both windows (a first version): the connection's credit held by two
  streams under half their windows starves the connection (test "credit held by streams does not starve the
  connection"). Larger initial windows or SETTINGS_MAX_FRAME_SIZE (the run is CPU-bound, not window-bound; 16384 is
  hard-coded in several places), sender-side SWS avoidance. The remaining per-frame cost is #1305.

## A type parameter used only as a result may be `void` (#1295, 2026-12-04; Fable's ruling, option (a), owner approved)

- **Rule** (Bible 17.3, Book 25.2): a type parameter may stand for `void` when its object uses it only as a result
  (the argument of `Future<…>`, an action's or action type's result, or a bare argument of another generic object
  whose own parameter is used only so). It is inferred as `void` from a void future or a void action. Owner's limits:
  no explicit `<void>`, no `FutureGroup<void>`, `void` is not a value type. Any other use (field, parameter, local,
  element, key, `Maybe<T>`, role done, bound, any T-typed expression in a body, `await origin` returned as the result
  included) refuses `void` at the specialization, naming the parameter and the use. Forwarding (`await origin` as
  the result) is not admitted in 0.7.3.
- **Shape.** `Ty::Void` is an internal marker, only ever a bare type argument: `Ty::subst` turns `Future<T>` into
  `Future(None)`, `Ty::subst_result` a result `is T` into none (call.rs results, registry role actions, lowering's
  `ir_result`). Two unify arms in check/generics.rs. `ParamInfo.value` (beside `key`, #242) holds the first value
  use: declarations in `Registry::note_declared_value_uses` (start of `check_bodies`), bodies in `Checker::finish`
  (locals and every expression type, `Ty::value_params`); `check_key_arguments` follows bare arguments through
  `key_uses` (`follow_value_uses`) and reports. A variant's parameter is never inferred as `void` (variants.rs).
- **FutureGroup/FutureScope**: children stay one value type; `start` with a void future says so (call.rs
  `void_children`). A `FutureScope` whose body returns nothing (R = void) is admitted by the rule and runs (t/);
  so are `Raced`, `FirstSuccessful` and `FutureCompletions` over void futures (`Sequencing<Future<T>>`), while
  `AllFutures` (`results() is Sequencing<T>`) refuses. Fable's review (2026-12-04) accepted: a role argument and a
  role done count as value uses; any T-typed expression refuses, a discarded `await work;` included.
  `FutureGroup<void>` would need syntax: the owner's.

## A race returns one outcome and destroys none (#1306, 2026-12-04; Fable's verdict (c), owner delegated)

The contract stays and the runtime does not change. A losing origin of `Raced`/`FirstSuccessful` is still its own
future: `Cancelled` when the cancellation reached it first, its own outcome when it had finished; a receive that had
taken its message is finished and holds it, and the race does not return it. Keep the origins and await the losers;
`SelectedReceiving` takes exactly one. Rejected: a committed loser wins (breaks "first settled wins", one result
slot), refusing a race over taking origins (not decidable at compile time, breaks the pool.ok pattern), a diagnostic
(a race cannot know whether the futures are kept). "The loser's outcome is discarded" (20.7, CHANGELOG) was wrong.

## Taking waits are finished at the commit (#1304, 2026-12-04; Fable's ruling)

Fable's review (2026-12-04): a driver that declines a delivered cancellation because it holds a committed taking
outcome (Within/Before, `collect`'s `deliver` path) re-arms it: `Runtime::decline_cancel` marks the driver KEPT
(`wake_waiter` keeps its waiter's AWAIT_SUSPENDED, so that await takes the outcome) and clears CANCEL_DELIVERED on
the frame above whose request reached it; the task's next await raises. A losing committed receive of
`Raced`/`FirstSuccessful` keeps its message in its own future; the race does not return it (Bible 20.7, #1306).
Fable's re-review (2026-12-04): `committed_taking_below` stops at a spawned frame unless that frame is itself the
committed taking driver (a receive started in a group, then awaited): the spawn flag is incidental, the wait finished
at its commit. A spawned task with user code between keeps the structured rule (the child takes the value, the
parent's await raises Cancelled once the child settled). KEPT is bit 4096; #1291's prototype renumbers its bit.

A wait is *taking* when its completion hands this waiter something exclusive from a shared source: a channel
receive, a selection, and the sender's half of the same hand-off (`drivers.rs::taking`: `Receive`, `SelectionItem`,
`Send`). Event, timer, barrier, group waits and ordinary futures are not; lock guards and permits are not either,
because a grant dropped with a cancelled acquire gives its permit back (checked: std/async/lock.ok, semaphore.ok).
A taking wait is finished at its COMMIT (`complete_wait(…, COMPLETED, …)`), not at its driver's publication (Bible
20.5, 20.6 "each value is received exactly once"). Deliver, never put back. Mechanism: `tasks.rs::cancel_running`,
before it records the request, walks the await chain down as `deliver_cancel` does (a spawned or shielded frame ends
the walk; `committed_taking_below`); a committed taking driver at the bottom (`drivers.rs::committed_taking`: RUNNING,
resume COMPLETED) runs now and only publishes, so the waiter's `await` takes the outcome and #663's rule applies
unchanged. `drivers.rs::timeout_committed_taking` (was `timeout_committed_selection`) keeps a committed taking origin
under Within/Before. No std change; Bible 20.6 one sentence. #663 `cancel_before_settle` (Event.wait) and #940's
selection tests unchanged. Reversal of #940's control (a plain receive consumed by the wrapper, the wrapper cancelled
during timer cleanup: the value is now returned, not Cancelled) is a separate commit, approved by the owner on 2026-12-04 (an already received message is delivered; an
external cancellation stays for the next await; before the receive, ordinary cancellation or timeout applies): the
`consumed[0]` branch of `timeout_committed_taking` takes every taking origin, and the control keeps a non-taking
origin (an ordinary settled future; `selection_tests::Origin::Ordinary`).

## Published means delivered; a cancellation before publication means never published (#1302, 2026-12-04; Fable's ruling)

Both orderings are right, each for its own; they never conflict (publication and a cancellation request are ordered on
the VM thread). R1: in `drivers.rs::consume`, when a Within/Before timer's notification is consumed and the origin has
already settled (DONE or failed), the origin is consumed first and wins, for any origin, not only `SelectionItem`
(#940 keeps its committed-selection path for an origin still running). R2: `drivers.rs::native_io` treats a
cancellation requested and not delivered (`Runtime::cancel_requested`: the frame's own, or of a frame awaiting it up
to its task, the inverse of `deliver_cancel`'s walk; single-waiter chains without allocating) as delivered until it
has published, and calls `host::cancel` instead of `host::poll`; `request_cancel` drops the unpublished result, so an
extension job drops without `complete` (the SDK's give-back fires). Builtin requests too, no visible change for them.
ABI text and `native_ext/asynchronous.rs` unchanged; #663 and #940 tests unchanged. A committed channel receive
(plain or selection) under task cancellation, and a plain receive committed by a timer under Within, still lose the
message: not covered by R1/R2, filed as #1304 (needs a ruling: consuming waits vs plain wakes, #663's Event test).

## ClickHouse findings #1297–#1299: documentation and diagnostics in 0.7.3, behaviour to the owner (2026-12-04; worker's classification, coordinator's brief)

- #1297: `HttpLimits.body_size` bounds every client response body, whole or streamed, and the decoded bytes of an
  answer the client decodes (okkama-docs http1-body-reading: cumulative; http-client §Compressed answers). Only the
  std comments were wrong. Open for the owner: a separate (or no) limit for `reading()`, a ratio guard against
  decompression bombs, and whether `br, gzip` is offered by default.
- #1298: a module overview's first code block is the man SYNOPSIS; write it as a checked `okkama` fence so `run -t`
  compiles it (not an indented block).
- #1299: the strict RFC 5280 profile (OpenSSL `X509_STRICT` below the anchor) stays; a refusal's native message is
  `code` or `code: rule`, `CertificateFailureCode` reads the part before ':'. The `CertificateFailure` enum is
  unchanged (a new variant or a detail field is API, the owner's). Accepting leaves without AKI is the owner's
  security-policy call.

## The formatter keeps the remainder's spelling (#1296, 2026-12-04; coordinator's brief)

- `case _ { … }`, `case _: value;` and `else { … }` all name a match's remainder (Bible Appendix A); `okkama fmt`
  prints each as written, recorded in `MatchBody.else_case` (with `else_compact`), never rewrites one into
  another. The formatter's token-preservation check stays strict.

## A default value sees its generic object's type parameters (#1294, 2026-12-04; release defect, coordinator's task)

- **Defaults may name `T`.** The Book (11.4) and the Bible (13.2) allow a default on any trailing parameter of an
  action or a constructor; they never excluded the declaring object's type parameters (Bible 17.11's "no default
  arguments" is about type parameters' defaults, `<T = int>`). So `c is Maybe<T> = Maybe<T>.none` is valid, and the
  fix makes it compile; no new rule. Both books now say so.
- **How.** `Checker::param_default` re-checks the default at each call (#149) with the declaring object's scope
  (`generics`) and `Checker::bound`, its parameters → the call's type arguments (`DefaultRef::env`, from the shape's
  substitution env); every type the body writes goes through `Checker::resolve_type` (resolve, then substitute).
  Anonymous actions inherit both. In generic code the arguments are the caller's own parameters, which lowering's
  body env substitutes as for any other type. The declaration check (`check_param_defaults`) is unchanged: an
  ill-typed default is reported once, there.
- **An anonymous action's body resolves in its module (Fable's review).** `Checker::new` moves the registry to the
  object's module or, with no object (a default re-checked at a call), to the entry module; `closure` now sets the
  registry back to the checker's module, so a default's closure names the declaring module's types across modules.
- **A call-only failure is said at the call (Fable's should-fix).** The call-site re-check's errors are dropped, as
  before, but the first one becomes `The default value of parameter "x" cannot be used in this call: …` in
  `Registry::default_failures`, emitted after the bodies (and key arguments) only when no other error exists: no
  cascade from a declaration error or a wrong type argument, and never an error type in lowering. Live case: a
  synchronous action of an object with an async destroy leaving out `r is Res = Res(n: 1)`.

## `Expect: 100-continue`: no upload after the wait in 0.7.3 (#1292, 2026-12-04; coordinator, contract stands)

- **The contract wins over the comment.** okkama-docs `docs/std/http1-continue.md` ("Timeout raises TimedOut, closes
  transport… There is no automatic upload-on-timeout") and the Book describe the code; the module header that said
  "the body after a 100 or after a short wait" was wrong. 0.7.3 fixes the comments only (option B).
- **Upload after the wait is the owner's call.** RFC 9110 §10.1.1 lets a client send the content without a 100 (curl,
  Go do after a timeout); it is a behaviour change of public std. Option A is prepared on fix/continue-wait
  592bc66c7; option C (a switch) would change the API. Not to be merged without the owner.

## `run -t` refuses arguments after its files; spawn's diagnostic shows the bound form (#1280, #1288, 2026-12-04; coordinator's brief)

- **#1280: an error, not a warning.** Tests read no program arguments (`sparrow_core::run_test_report_limited` takes
  none; `core_tests` passes none), test workers put the files last (`workers::start`), process workers use `--worker`,
  and no tool, CI job or check script (std-tests.py, Bible build.py/check.py, t/run.py) passes anything after the
  file in `-t` mode. So any argument after the module's files is refused (exit 2), not only test options:
  `main.rs::after_test_files` words an option, a missing `.ok` and a plain word differently. A lone trailing `--` is
  allowed. Without `-t` nothing changes.
- **#1288: documentation and diagnostic only.** Accepting `spawn local.action(…)` (the receiver borrowed for the
  task) is a language change and the owner's decision; not implemented. The diagnostic keeps its first clause and
  adds the bound form; language guide 3.10, style guide 7.2 and Bible 20.4 (example 20-started) show it.

## An HTTP/2 stream's holding ends with its response; the request does not ride along (#1291, 2026-12-04; Fable's ruling)

- The client's `Http2StreamHolding` (the task that owns a stream's entry) is kept by the response body
  (`Http2SessionBody`, `Http2SessionReading`), not by `Http2SessionExchange.run`'s scope. Where an async edge exists and
  the stream is already released, the exchange waits for the holding: the read that delivers the end
  (`Http2SessionReading.bytes`), the head-only prime in `Http2SessionExchange.run` and `Http2ExchangeCleanup.close`
  (an exchange that fails or times out before its response; Fable's should-fix) `await holding.settled()`, so a
  finished member closes in place and nothing goes to the root. The entry's writer stops before taking the body when
  the entry was closed while its head went out (`stopped`): the writer runs on to its next await (Bible 20.5), and
  the emptied request would otherwise throw `Http2SessionClosed` instead of settling quietly (Fable's must-fix). Not when unreleased (the end would wait for an upload).
- A response left unread, or a stream that ends after the response or never, cannot wait (a synchronous destroy closes
  it), so its holding may still go to the root (Bible 20.9). It keeps no body: the holding and the entry hold the
  request in an `Atomic`, emptied by `release()` (which `close(failure)` calls) and by the entry's `close()`.
- Not taken: the root releasing finished unowned Futures (Fable: inconsistent with Bible 20.9: the root also keeps what
  the work borrowed, destroys it at the end, and reports an unawaited failure there). Full fix awaits the owner:
  (A) session- and server-owned workers fed by a Channel, one stream or connection per iteration, pool sizes from the
  existing limits; (B) a FutureGroup that lets a child go when it finishes (Swift's discarding task group).
- Residue (#1291), each kept until the program ends and long-standing (the same on v0.7.2, measured live heap under
  GC stress, client and server in one process): one small Future per abandoned HTTP/2 response, about 5 KB per
  HTTP/2 request (the server's stream task; 10 KB on 0.7.2), about 390 KB (HTTP/1.1) and 405 KB (HTTP/2) per
  connection (client transports, server peers).
- Devtrace: `root reaches bytes at shutdown` (`Heap::reached_bytes`, packed byte arrays reachable from the root's
  entries, frames included) is the assertion that a detached Future keeps no body.

## Per-exchange groups belong to the exchange; the root's rule stands (#1271, 2026-12-04; mine, by Bible 20.9)

- A FutureGroup that must settle its members is bound by the scope that awaits them (or a field of an object that
  owns it), never only named by an `Atomic`: an Atomic borrows, so a group made as a constructor local is dead when
  the constructor returns, and every start into it is an orphan (`GroupStart`): a running member goes to the root
  and stays, with what it reaches, until the program ends. `Http1Session.exchange` now binds the lease's `writes`
  and `reads` groups and passes them to `Http1SessionLease`; `release_startup` and the settlements are unchanged.
- The runtime's rule is not changed: the root keeps a detached Future until shutdown (Bible 20.9, D3 of #1252).
  Releasing a finished detached Future that owns nothing would also cover HTTP/2 (#1291), but it is a model change
  for the owner; std waits for its children instead.
- `OKKAMA_DEV=runtime` counts `future detached to the root: <function>` at both detach sites
  (`Runtime::dev_detached`) and `root entries at shutdown`: zero per-request entries is the check for a request path.

## A Surrounding learns the matched route's template (#1268, 2026-12-04; scope by the owner, ruling by Fable)

- **Scope (owner).** 0.7.3; a narrow API, the full template with scope prefixes, an explicit fallback, never the raw
  URL in labels.
- **Shape (Fable).** `enum WebRoute = (template(pattern is string), fallback);` in web/request and one action
  `WebRequest.route() is WebRoute`; no string form (the caller matches, so the fallback is never taken for a path).
  Route names are not exposed; labels are templates.
- **Where (Fable).** Fixed at table construction, not at match time: `MethodRoute`, `Files` and `WebSocket` give
  their compiled pattern's `string()` (the text `WebLinks` keeps for a named route) to their `WebEndpoint` /
  `WebSocketEndpoint`, which builds the `WebRequest`; the table's fallback endpoint gets `WebRoute.fallback`.
  `LinkScope` rebuilds the request and carries the route. http/routing unchanged; a HEAD answered by a GET route
  runs GET's endpoint, so it gets GET's template.
- **Seen and not seen (Fable).** 405, a malformed path and the slash redirect are answered by Routes before any
  chain: no Surrounding runs (documented, not changed). A table served under another http table reports its own
  template, without the outer prefix (documented). `WebRequest(…)` gains an optional `route:` defaulting to
  `fallback`; Surrounding, ExceptionScope, AccessLog output and the WebApplication logger unchanged.

## An index or a key fallback takes the general fallback's right side (#1267, 2026-12-04; owner: into 0.7.3, as documented)

- **One right side.** `xs[i] else …` and `m[k] else …` accept exactly what `maybe else …` accepts: a value,
  `panic "…"` (a unary form) or `throw value`. The parser has one function for it, `Parser::value_or_throw`
  (`syntax/parser/expr.rs`), shared by the general fallback, the index postfix and a compact match case; the index
  postfix used a plain `expression()` and refused `throw` although language.md §5 and Bible 7.5 document it.
- **Nothing downstream changes.** The thrown fallback is the same `ExprKind::Throw` the general fallback builds: the
  check types it as a diverging block (the index joins it with the element type, so the result is the element's
  type; a value of another type stays "Branches produce different types"), and the lowering evaluates the fallback
  only on the missing path (lazy: the error, its arguments and their side effects exist only there). Control flow
  (`return`, `next`, `last`) is still not a fallback. Grammar appendix: `fallback = "throw" expression | expression`,
  used by both the general and the index fallback.

## A request log line carries the status on the wire (#1270, 2026-12-04; ruling by Fable; merge waits for the owner)

- `http/internal/failure_response` holds the servers' tables: `Http1FailureStatus(failure, phase)` (0 head,
  1 handling, 2 writing; the chain that was inline in `HttpServer.run()`) and `Http2FailureStatus(failure)`
  (TimedOut 503, else 500; http2_server's handling catch uses it). Rethrow-and-catch inside expresses the table.
- `HttpServerBodyTimedOut` is declared in http/server, which the internal module cannot import: its 408 arm stays in
  `run()` and is repeated in `RequestLog.status`, pinned by the loopback test in web/app. The enum is not moved
  (public path = owner's call).
- `RequestLog.status(cause)` picks the table by `request::Head::version` (HttpRequestContext has no public version;
  not added); `error()` and `AccessLog` use it. The `catch Exception.status` arm in `WebApplication.handling` is gone:
  an escaped Exception logs 500 at error, itself as cause. Levels are not keyed on the status class.
- A cancelled handler logs 500 with cause Cancelled; the wire has 503 (handling deadline) or nothing (client gone);
  indistinguishable at this layer — documented, a real fix needs the server to report what it wrote (owner, #1281).
  Over HTTP/2 a stream fault (rethrown, stream reset, no status) also logs 500; documented alike. Fable accepted
  220c909a6 with the version taken from the request.
- Owner approved #1270 for 0.7.3 (2026-12-04): escaped Exception → 500 at error; response and record format
  unchanged; a 409 the table answers stays 409 at info. Condition: the version is the connection's, not the
  client's. Pinned by tests: ParsedHttp1Version / ParsedHttp1RequestHead refuse HTTP/2.0, HTTP/2, HTTP/3, HTTP/1.2,
  http/1.1, HTTP/1.10 and the PRI preface; an HTTP/1 server answers them 400 before handling; an `Upgrade: h2c`
  offer stays HTTP/1.1 (no h2c upgrade path exists).
- Changes visible log output (status token, one level) and Bible 24: not merged until the owner agrees.

## WebTestClient answers a failure as the HTTP/1 server does (#1269, 2026-12-04; ruling by Fable, owner put it in 0.7.3)

- WebTestClient catches the set HttpServer's HTTP/1 path catches around handling and answers the same response:
  500, `Connection: close`, no body, from one internal value `http/internal/failure_response.FailureResponse`
  (the server's handling catch and its `failure_response` use it too; no copy). It rethrows the same five the
  server rethrows to its own answers: Cancelled, TimedOut (503), HttpServerBodyTimedOut (408), InvalidHttpMessage
  (400 while handling), Http1LimitExceeded (413/431). No rethrow option: a test that wants the error calls the
  table's `handling()`. The two catch lists are kept in step by a comment at each and by the tests.
- Arounds see the error pass (not a reply); the 500 is made after the chain, in server and client alike.
- An Exception that escapes the table (e.g. a `Responding.response()` that throws) is a 500 too: the server does
  not know web exceptions. The application log still records the exception's own status (409) at info.
- Bible 24: a `TimedOut` leaving an endpoint reaches the client as 503 (code: `run()` answers TimedOut after the
  head is read with 503), not 500; the text was fixed, not the code.

## `okkama check` validates literal Regex patterns (#1221, 2026-12-03; scope by the owner, design ruling by Fable, built by an agent)

- **Scope (owner).** Only explicit `okkama check`; only a string literal passed straight to the standard
  one-argument `Regex(expression)` of `regex/pattern`, positional or named. Not checked: a dynamic pattern, a
  `const`, a concatenation, the flags overload, any other object named `Regex` (a user's, or a module
  `regex/pattern` that shadows std: the object's file must be the one `ModuleLoader::resolve_std` finds, compared
  by `identity`, as the docs gate does). Build, run, lazy construction, `Source` and dynamic patterns unchanged;
  inspect (LSP, lint) untouched — showing it in the editor is a separate decision.
- **One validator (Fable).** The front half of Sparrow's compile (pattern-length limit, parser, NFA compiler with
  the state limit, `CompileFailure`) lives in the ungated `okkama_runtime_core::regex_dialect`; Sparrow's
  `compile_pattern` wraps it into its `Program`. No second grammar; all four limits are reported. A recorded
  differential test pins the move.
- **A warning, exit 0 (Fable).** Construction is lazy and the throw catchable; std/regex/pattern.ok:571 builds
  `Regex("a(b")` on purpose. Message: `Regex throws InvalidRegex at offset N: <prepare()'s text>` or `Regex throws
  RegexLimitExceeded: the <RegexLimit case> limit is <bound>`; a test compares the words with pattern.ok.
- **Where (Fable).** `commands::check_profile` → `lowering::check_linked_inspected` → `commands::regex::literal_patterns`
  after a clean analysis and lowering check, over the THIR of the checked files (never the lowered IR: a defer
  body is lowered twice); closures included; a default value expanded at several calls warns once (`seen`); the
  production/test merge dedups by text. CLI and okkama-wasm reach it through `commands::check`. Follow-up
  (Fable's review): a default value written in another file (THIR has it at the call, span of its declaration) is
  scanned as that file's and checked only when that file is checked; check's warnings are listed by (file, position).
- **Span (Fable).** The runtime's scalar offset is mapped back by the lexer's own scanner (`lexer::string_scalars`
  records where each decoded scalar is spelled; an escape at its backslash); the end → the closing delimiter; a
  limit, or `endl`, → the whole literal. A literal is direct when its source text is exactly one string token
  whose value is the THIR constant.

## Lint `accessor`: the plain getter of style guide 1.2 (#1195, 2026-12-03; rule set by the coordinator's brief, details by me)

- One finding, `accessor`, a note (see the last item), on the action's name: a public action (not `hidden`, not async, no parameters,
  with a result) of a public object (not `hidden object`, not a role's fake `Role$fake`) whose body is exactly one
  statement, `field;` or `return field;`, reading a field of the receiver, through any coercion (a role, `any`).
  Message: "action `a` of `O` only returns its field `f`; give `O` the action its callers need instead (tell,
  don't ask: style guide 1.2)". No name lists and no guessing about domain words (owner, via the brief).
- Read from THIR (`ExprKind::Field`), not the AST: `cents` and `self.cents` are the same `Field` there, while a
  parameter, a local or a `const` of the same name is not; `returns_value` already excludes successors,
  constructors and `void` actions.
- Not reported, each for a structural reason: hidden actions and hidden objects (not the object's surface, as
  `hidden-error` and `missing-docs` count it); actions with parameters (ignoring a parameter is another defect);
  async actions (`needless-async` of #1195 is the finding there); caps (a deliberate grant, 1.5), constructors,
  `destroy`, field defaults, `main` and tests (no action of an object; objects cannot be declared in a test); a
  role's fake (test code, 11.5); an action that answers a role the object does (same name, no parameters): the role
  asks the question, and the scan showed the guide's own patterns there (a composite's leaf, a decorator chain's
  base, a fixed clock: Bible 02-decorators, 21-authority, 25-composite); `string() is string`, the conversion the
  language calls for `...string` (the same predicate as `check::call::textual`; style 1.3 asks for it).
- Generic objects (`Box<T>.get`), documented actions, bool fields and §11.4 cases (a name/value pair's `value()`,
  an identifier) are reported: the rule is a review aid, there is no suppression mechanism and none was invented;
  the finding marks the decision. No CI step runs `okkama lint` over std, examples, t/ or the guides (checked:
  wave.yml, gate, examples/check.py, examples/bible/check.py, docs/agents/check.py).
- Fable's review (2026-12-03) accepted the rule and both exclusions (an object cannot drop an action its role
  requires; `string()` is the language's own protocol, one predicate `registry::converts_to_text` shared with
  `check::call::textual`). M1, owner's ruling 2026-12-04, option (a): a third severity `Severity::Note`. A note is
  printed by `okkama lint` (`note[accessor]`), shown as Information by the language server, and never sets lint's
  exit status; errors and warnings keep exit status 1. `Severity::as_str` is the one word list (CLI, playground).

## A value lent to a child is pinned while the child can run (#1252, 2026-12-03; owner's D3 keeps Bible §20.9, design by Fable, built by me)

- Runtime only (`sparrow-core/src/lent.rs`, a child of `failures`). At a region close, a Future that survives it
  (a group child that is cold or running: `lend_survivor` to its group's packet; a running task: to the root,
  replacing the bare `detach_to_root`) takes what it reaches of the closing region to that keeper (#914's rule, now on
  the root path too) and pins with a holder region of its own (`lent_holders`) the identities other regions own where
  the walk stops: the walk's stops, the frontiers of the packets it skipped (#1254, Fable's warning), and the
  identities summarized containers among them hold.
- A pinned identity whose owner closes goes to the Future's keeper (`lent_keepers`), not to the holder, with what it
  reaches of the closing region, and the new stops are pinned in turn (`hand_to_pin_holder(identity, from)`; #915
  message pins are unchanged). The holder's pins go when the Future completes (`publish`) or closes: a child that has
  ended keeps nothing, so repeated children do not pile pins up (`pins, most held at once`), and what was handed over
  lives until the group or the program ends (D3).
- A group child that has already completed when its block ends is handled as before (moves only, no pins): a value
  is kept for a child only while the child can still run. A pinned packet member dissolves its packet (`pin`). What
  the Future owns itself (its INPUTS, its cache) is never lent-pinned: it ends with the child (a fresh value passed
  straight to `spawn` is destroyed when the task ends, t/lang/reduce-chains.ok 20). Fable's review (M1): neither is
  what any other Future the walk passes through owns (`WalkInfo::frames`): a task given another task's Future must
  not keep that task's fresh input past its end (probe k1 `nested`, t/lang/lent-to-children.ok "a task given another
  task's Future").
- A Future the survivor's walk reaches that a group holds stays with its group on the root path and in the handover
  cascade (#914 took everything only for a group child's survival, and still does): a task that registers a Future it
  was given in a group of its own (HttpServerPeer `waiting`, `future_outcomes`
  future_outcome_accepted_connection_survives_peer_start_and_dispatch) lost it to the root, so its resource lived until
  the program ended instead of dying with the task's body. Futures no group holds (a bound array of tasks lent to a
  child) still go with the child. Found by CI on 428676a2a; fix on fix/1252-own-frame.
- Fable's review of that fix: skipping alone reopened a use-after-destroy (probe m1 `outer group`: a task in an outer
  scope's group, lent to a spawned child; the group ended in another frame's close before the child read the result).
  Rule: it is about who closes the group. The skipped Future is pinned with the survivor's holder. When its owner
  closes, `hand_to_pin_holder` honours the pin (the Future, and what it reaches, goes to the survivor's keeper) unless
  the frame running that close is the survivor itself (`running.last()`): a task closing a scope of its own drops its
  own lent pins there. Fable proposed recording `this` in `rt_region_settle` only; the peer's `connections` closes by
  a synchronous `region.leave` in the task's body, so the innermost frame on the machine stack is used for every
  close (settle, leave, a sync callee's, the inputs' release). Checks: lent-to-children "a task in an outer scope's
  group" (fails on ff1cf19c7) and "… of the same scope"; peer (check 5) still settles A at the task's end.
- A Future is a lent value like any other (m2, a use-after-destroy since before #1252, d4b9886b4 too; rule agreed
  with Fable). The walk goes through a Future rather than stopping at it, so `pin_stops` never saw one another
  owner keeps: a task of an outer scope (in a group or not) lent to a child a callee spawns, or one its group took
  before the child's block ended, was destroyed by that owner's close while the child could still read it. `lend` now
  pins every Future the walk passed (`info.frames`) other than the survivor whose owner is a region other than the
  keeper and the holder and not in `own` (a fresh argument of the survivor or of a passed task ends with that task);
  the Futures it takes to the keeper are the keeper's by then, and the grouped ones it leaves with their group are
  pinned the same way. The owner's close hands the Future to the keeper (`hand_to_pin_holder` in the drain loop), the
  child's own close drops the pin, the child's publish releases it. Checks: lent-to-children "an outer scope's task in
  its group…", "an outer scope's task…", "a task its group took first…" (all fail on b5bf2ba6f); "a task given another
  task's Future that owns a fresh task" holds the `own` exclusion for Futures (the fresh task dies with its owner).
- The pins also go when the Future is closed without completing (the groups loop sets it dead: a group drained, the
  root closer at shutdown); otherwise a pin would hand its identity to a keeper that has closed, and nothing would
  destroy it (twin `a_lent_future_the_root_closes_releases_its_pins`).
- Cost: a surviving Future's pinning looks at its walk's stops and the elements of summarized containers among them,
  once per survival (`lent pin steps`, bounded per child by tweed_ownership `pinning_a_lent_array_costs_the_same_for
  _every_child`). The first pin on a packet member dissolves that packet (`pin` → `leave_packet`): O(members) once,
  after which the members are single identities.

## A packet's frontier is skipped while nothing in it can be found (#1254, 2026-12-03; owner put it in 0.7.2, Fable's fmax idea, built by me)

- A whole walk skips a packet's frontier (`frontier_quiet`) when (1) the packet is sealed in the current seal epoch,
  (2) the walk's region owns no frontier identity (`fowners`: the owning regions noted when sealed) and (3) for a
  walk through a region, every entry of it is newer than `cmax` (the newest summary serial of a frontier container;
  such a walk would skip the container anyway). Then pushing the frontier would only produce stops: exact.
- The seal: `freed` of a serial ≤ `fmax_max`, `set_owner` to a region of an identity that old, or a packet given a
  region as owner whose oldest member is that old, starts a new epoch (O(1); `fmax_max` = the largest `fmax` of a
  packet sealed in the epoch). An unsealed packet verifies its frontier on its next whole walk (O(|frontier|), what
  walking it costs anyway) and seals again with fresh `fowners`, `fmax`, `cmax`; nothing dissolves, the fallback is
  today's exact walk. A packet formed from a walk carries skipped frontiers over (deduplicated by `frontier_set`) and
  verifies its new stops when it forms (a destroy in that close may have set one free).
- Why owners, not only Fable's `oldest(via) > fmax`: when the borrowed resources are made between links, the
  closing region lists the packet's own token (its oldest member) older than `fmax`, and the test fails at every link
  (twin `a_chain_of_borrowing_links_skips_its_frontier`). `oldest > cmax` stays for containers.

## A close sets what it keeps free after its destroys (#1253, 2026-12-03; found by Fable, 0.7.1 defect fixed in 0.7.2)

- `region_close_until` collects the kept entries the closing region owns (`CloseAction::Kept`: identities and
  packets' tokens) and sets them free after the destroy loop (`release_kept`), not where the sorted loop meets them.
  A destroy that reached a kept value through an Atomic and passed it to an action let the callee adopt and destroy
  it while it was being returned (probe d2: the chain's tail died before `back`). The destroy order is unchanged;
  only the moment kept values go free moves (it is unobservable except by such a destroy).
- Fable's re-review: a kept value the scope only *tracks* (a call's result never bound) was free during the
  destroys all along (probe d3). Before the first destroy of a close, the closing region takes the kept free
  identities and free packets as its own entries (`protect_kept`, lazily: a close that destroys nothing pays
  nothing; as entries, so a suspended async close finds them when it resumes) and `release_kept` frees them after.
- Test: t/lang/kept-while-destroying.ok (11 shapes, all failing on 0.7.1), twins
  `a_destroy_cannot_take_a_member_of_a_packet_its_close_keeps`, `a_tracked_value_a_close_keeps_is_its_own_while_its
  _destroys_run`.
- For the #1249 lowering (Fable, notes only): under #1251 the accumulator's region must not be the region that owns
  the temporary source; the cursor-step transfer T→S should stop at the S-owned packet root so it stays O(1); the
  #1249 walk-steps test stays the end-to-end gate.

## Kept packets: a kept graph travels as one unit (#1250, 2026-12-03; design by Fable, built by me with one deviation)

- Runtime only (`sparrow-core/src/packets.rs`, a child of `failures`): no change to lowering, IR, SPB or the
  verifier; one branch in machine code (below). A close that keeps one value whose kept graph has ≥ 8 identities, or holds a packet, makes the
  graph a packet: each member's owner word is `Owner::Packet(token)` (the token's address | 4, never 0/1/2 or a
  region), and `owner_of` answers with the packet's owner (Free or a region), so every owner comparison keeps its
  meaning. **Second deviation:** Fable expected the JIT to read a packet word as owned and need no change, since a
  static resource (a lone identity with plain fields) is never a member. The stress differential found one that
  was (a call's result in a one-member packet at `SPARROW_CORE_PACKET_MIN=1`; at the default a lone leaf cannot
  form one, but nothing rules out a free packet's member reaching a pin): the inline `resource.pin` skipped it while
  the runtime's pins it. The inline pin now calls the helper when the word has the packet tag; `resource.leave`
  needs nothing (a member is never static).
- Whole-packet paths: `region_add` (track lists the token, adopt also sets the owner), the close's keep walk,
  `region_transfer` (moves the owner) and `take_outcome` (sets it free); each only at the packet's root. Every
  other path dissolves first (P4): a walk meeting a member below the root, `set_owner`, a pin, a rehomed cache,
  a region a dying group or Future drains. Dissolving writes the packet's owner into each member and pushes into
  each listing region the members it tracked then (`listed`: region and count; members are appended, so the
  count is a prefix): exactly the state without packets.
- **Deviation: a frontier instead of Fable's seal (`fmax`).** A packet records where its forming walk stopped
  (identities owned elsewhere, summarized containers); a whole-packet walk goes on from there, so it finds what
  walking the members would, whatever became free or owned since, and needs no unsealing. With the seal, a chain
  whose outside link is owned by the closing region itself (an accumulator passed down and returned: `fold(acc,
  i)`) failed the "no entry of the region ≤ fmax" test at every level and stayed quadratic (2 000 links 32 M steps).
- Exactness rules found while building it: a tracking walk stops at what its region already holds, so a region
  holding a member one by one whose fields may reach an identity takes the walk instead of the whole packet
  (`holds_members_of`, scanning the smaller side: the region or the packet's members; a held leaf hides nothing); a
  close dissolves before its sort every packet it destroys (`settle_packets`); members a destroy's code dissolves
  into the closing region are taken after the loop (`late`) and stay kept when their packet was (`dissolved`,
  Fable's M1); a token listed again refreshes the region's cached oldest serial. An unwind (a failure so far) keeps
  nothing whole and forms nothing. The first build's split rule (dissolve a kept packet a dying entry falls inside)
  went with #1253 below.
- Fable's review (2026-12-03): the frontier and the machine-code pin branch accepted; M1 and M2 (quadratic scans
  with many packets in one region: 20 000 chains of 8, 2.2 → 6.7 s) fixed; a large frontier (links each borrowing a
  distinct outer resource) stays quadratic, no worse than before: #1254 (Backlog, fmax as a pre-filter).
- The #1249 step-owned reduce must use only paths without `known`: adopt the step's value into the result region,
  transfer the accumulator from it into the next step, leave the step keeping the new link. A track into the result
  region would hold the first links one by one and dissolve at every step (twin test
  `a_step_owned_reduce_by_transfer_and_adopt_is_linear`).
- GC: packets live in `Resources::packets`; the collector keeps one while its token or any member is marked
  (ephemerons), and then its members, frontier and listing regions; `forget` drops a released token.
- Not used from Fable's sketch: `in_flight` (the ephemerons keep a free packet alive while a member is), the seal.
- `SPARROW_CORE_PACKETS=0` forms none (default on); `SPARROW_CORE_PACKET_MIN=N` (default 8) sets the threshold,
  1 being the stress setting of the differential (the corpora form packets in 3 programs at 8, in 38 at 1). The close's second keep walk is skipped when no group or Future
  was drained (same set).

## A fresh value is moved whole or read in place (#1251, 2026-12-03; rule by Fable, implemented by me)

- A fresh value (a call's result, a literal, a functional operation's result) has one of two fates, decided by the
  syntax where it is used. **Moved whole** (argument or receiver of a call, `spawn`/`send` argument, constructor
  field, literal element, `let`, return): the taker owns it, unchanged. **Read in place**: an owner adopts it first,
  so its parts are lent and no callee adopts them.
- Read in place, by form (`lowering/body`): the source of a functional operation, by the operation's own region
  (`functional` → `owning_result`, opened when the result is non-plain or the source is a non-plain temporary array
  or dictionary; closed through `exit_scopes` keeping the result, which leaves fresh); the source of a `for`, by the
  scope around the loop (`source`); a fresh cursor item, by its step's region (`cursor_loop`, `emit_untracked` +
  adopt; kept items move out through `hand_to`); the base of an index and of a builtin with a non-plain result, by
  the reading scope (`index`, `calls::builtin`). Only syntactic temporaries are adopted (`is_temporary`: calls,
  literals, functional operations, variants, awaits, block-like expressions), so indexing a binding costs nothing.
- A temporary cursor or batching source (a fresh `Iterating`/`Batching` a functional operation reads in place) is
  owned by the operation's region and dies when it ends (Fable's review M1, D2): #483 only required the source to
  outlive the traversal. A bound source and a `for` source stay with the scope around. L07 traversal.early-exits
  changes with it (30565c55e, under D2); defer-direct 7–9 (60b4a0154).
- A throw in a cursor step of a `reduce`: the step's region unwinds before the cursor's (`c2 c1 c3`).
- The accumulator's region is apart from a temporary source's (`latest`, `twice` in t/lang/reduce-chains.ok show
  the shared region releasing a source element early).
- D2 (owner's ruling 2026-12-03): the unkept items of a temporary source die when the operation ends; an outer
  borrow never becomes ownership, only a temporary source is adopted.
- One rule for fresh direct arguments (owner's ruling 2026-12-03, Bible §11.5): a `map`/`filter`/`reduce` result
  passed straight to an action is that action's, destroyed when it returns. t/lang/defer-direct.ok checks 1–6
  changed to it (42cfe496d); §11.5 EN/RU states the rule (4858b5390).
- Before: the source and result of map/filter/builder reduce were owned by the scope around (so a task spawned
  with the result read destroyed resources), and a literal's or map result's items were adopted and destroyed by
  the first call they were lent to. No runtime change, no new op, no verifier rule changed.

## Each `reduce` step owns the accumulator it is given (#1249, 2026-12-03; design Fable, owner's ruling on D1)

- A scalar `reduce` (not a #243 builder) whose accumulator may hold a resource: the reduce's region (`owning_result`)
  owns the start; each step opens a cleanup of its own, `region.transfer` takes the incoming accumulator into it
  (whole when it is a packet, #1250), the body's block closes into it, `take_from_traversals` transfers what a
  cursor's or batch's step region owns of the value (stopping at the step-owned packet), the step closes keeping
  the value (after the step's defers) and the reduce's region adopts it whole. Never a track into the reduce's region:
  it would hold the first links one by one and take packets apart at every step (twin
  `a_step_owned_reduce_by_transfer_and_adopt_is_linear`). Over a temporary source (#1251) the accumulator has a
  region apart from the one that owns the source. The result leaves fresh (direct argument, `spawn`, `send`).
- D1 (owner's ruling 2026-12-03, per Bible 11.11: each step is an iteration): a replaced accumulator neither kept
  nor passed on dies at the end of its step. This differs from 0.7.1, where it lived until the scope around ended
  unless a call adopted it. The first merged version (option (a): until the reduce ends) broke 11-rotation.
- Fixed besides the quadratic walk: premature destroys of an accumulator passed to a call or read by a step's
  defer, of cursor- or batch-made items the chain keeps, and the start passed to a call (use after destroy).
- History: the first patch handed each step's value to the scope around (Fable rejected: the result was not fresh);
  the second kept every step's value in the reduce's region (D1 (a), merged in b4622cabd, superseded here).
- No verifier rule changed. Chains built by recursion: #1250 (packets).

## Scopes have an identity apart from their depth (#1245, 2026-12-03; owner's decision to fix in 0.7.1, design by me from Fable's analysis)

- A cleanup has a `CleanupId` (`lowering/body/scopes.rs`), unique in the body; the root's is `CleanupId::ROOT`. A
  binding keeps the cleanup innermost when it was bound (`Var.home`), a loop the cleanup around its body
  (`LoopFrame.outer`, the traversal step's as `retire`), a reduce its builder home, a block its own; each finds its
  place (`position`) when it needs it. The newtype keeps stack positions and identities apart at compile time.
- `close_cleanup` keeps the closing scope on the stack while its failure-path defers lower (only its defers and fail
  blocks are taken out), so `scopes` and `cleanups` stay parallel: the old cause was the pop before those defers,
  after which every `scopes` index read as a `cleanups` index was one too deep. The defers run with `exiting` set to
  that scope, as on a normal exit, so their fresh values go with it on both paths (F_0 unwinds it after them).
- `BodyLowerer.left` (ranges) became a per-cleanup `left` flag that `exit_scopes` sets as it leaves each scope and
  clears when the exit is built: a defer's rebind transfers only from regions still open.
- Homes and tracking regions skip cleanups an exit has left (Fable's review): `home_cleanup()` (the innermost cleanup
  not `left`) for bindings, `let` adopts, a collection's source, map/reduce builder homes; `region_below` and
  `tracking_region_at` skip `left` too (awaits, `last value`). `LoopFrame.outer` stays the literal top, so a loop
  opened in a defer leaves only its own scopes. `exit_scopes` debug-asserts that an exit stays above the scope whose
  defers run (#1246 refuses the jumps that would leave a defer; the assertion is the lowering half of #1247, the
  flow.rs guard is the coordinator's).
- The removed partial patch (block depth from `cleanups.len()`, an `unwinding` list) is not used. No verifier rule
  changed.

## `return` inside a `defer` (#1246, 2026-12-03; owner's ruling)

- A `return` from the deferred expression itself out to its action is a semantic error ("`return` cannot leave the
  action from a `defer`; the deferred code runs as its block ends"); a separate anonymous action inside the defer
  returns from itself, and a loop inside the defer keeps its own `next`/`last`. This replaces the earlier spec text
  that let a deferred `return` replace a pending one (OkkamaBook, okkama-spec, llm-context): that path crashed the
  compiler (the return re-ran its own defer) and the owner chose the refusal. The refused statement is a diverging
  poisoned expression, so no `Return` out of a defer reaches flow or lowering. #997's "defers count on every exit"
  holds for every exit that remains.
- `next`/`last` leaving a `defer` for an outer loop has the same defect (Fable, by reading flow.rs and lowering) and is
  refused the same way ("`next` cannot leave a `defer` for a loop outside it"); a loop inside the defer keeps its own.
  Every refused `next`/`last` (leaving a defer, outside a loop, directly in a functional block) is a diverging
  poisoned expression, never a jump, so flow and lowering cannot bind it to an enclosing loop.

## A rebind hands its value to the binding's scope (#1243, 2026-12-02/03; fix by me for the coordinator, reviewed twice by Fable)

- Invariant restored: a resource is destroyed once, by the scope that owns it, and never while a live binding can
  still reach it. A rebind (`keeper = keeper.keep(item)`) was the one escape from a nested scope that did not move
  ownership: it adopted only the free part of the successor, so a value a nested scope owned (a `match` payload, a
  lent object, a block's `let`) was destroyed while the outer binding still held it. `rebind` now calls `hand_to`
  (`lowering/body/mod.rs`, `scopes.rs`), the rule constructor fields (`transfer_to_root`) and `reduce` builders
  (#266) already follow. No program is refused; `destroy` itself is unchanged.
- **Supersedes the #592 ruling** that a rebound value is always fresh, so no borrow can outlive its owner through a
  rebind: a successor can store a borrowed argument. A rebind now takes ownership of what nested scopes own of the
  new value, which lives until the binding's scope ends (Bible 13.5, docs/agents/language.md, OIR-2 §3.3/§9.1 in
  okkama-docs).
- Transfers are chained (Fable's review): each nested region to the next one out, the last to the binding's region,
  then the adopt; as the scopes' own exits would. A runtime transfer walks only through values free or owned by its
  source, so transfers straight to the binding's region left behind what a holder from an inner scope kept of a
  middle scope. `transfer_to_root` (constructor fields) had the same gap and is chained too. Regions an exit has
  already closed while it runs a defer (`BodyLowerer.left`) take no part. The JIT tests a transfer's source region
  first: one never made transfers nothing, and the target is not made for it.
- #1245 was first left open (Fable's second review, 2026-12-03); it is fixed on its own (section below).
- The Full verifier is not extended: a borrow outliving its owner is a run-time reachability fact (no IR operation
  names the payload), so catching it would need a points-to analysis over the census' store edges.

## Nested variant patterns (#288, 2026-12-02; design by Fable, decisions 1–5 approved by the owner on the issue)

- Patterns are typed in THIR (`thir::Pat`: Wild, Bind, Case, Value, Error; `Match.arms: Vec<MatchArm>`); the surface
  AST stays expression-based, so fmt, ast and the depth cap are untouched. Scalar matches keep `covers` (literal
  patterns would move them, a follow-up).
- One usefulness implementation (analysis/patterns.rs, Maranget 2007) decides exhaustiveness, redundancy and the
  decision tree; analysis stores the tree in `Match.tree` and lowering only follows it. One budget (steps and tree
  nodes) per match; overflow is a semantic error, never an ICE.
- A reported pattern counts toward exhaustiveness (no cascade of "missing") but covers nothing for redundancy or
  `Unreachable else`. A flat repeat keeps `Duplicate variant pattern`; a nested or combined cover is
  `Unreachable case`; flat gaps keep `Non-exhaustive match: missing <case>`, nested ones name witnesses.
- Lowering: tag read once per occurrence on a path, payload read only under its proven case, each arm lowered once
  (inline under one leaf, its own block under several), tree code pure; a binding reuses a payload the tree read on
  its path (`BodyLowerer.proven`). Flat matches must stay byte-identical (corpus check, 1069 programs).
- Out of 0.7.1 (owner): literal subpatterns, guards (refused by the parser, the AST has none), payload-free enum
  subpatterns (decision 4), nested patterns in `catch` (it shares the payload elaboration, names and `_` only),
  recursive error enums (#287).
- Review (Fable, 2026-12-02): nothing the base accepted may be refused. A flat match is checked and gets its switch
  by its cases alone (linear, outside the budget; same answers and tree as the general path, unit-tested); the tree
  builder shares equal subtrees (`Decision::Shared`, lowered once in its own block, re-reading the payloads it tests
  from the subject); usefulness cuts at a row of wildcards, and witnesses are searched only where usefulness says a
  value is missing (algorithm I: one witness per missing case at a column, not every gap) and only without `else`.
  A grouped binding `(x)` stays refused, a refused nested pattern still defines its names (error type), and a
  scalar `match` lowering a case pattern is an internal error. Literal/payload-free subpatterns #1241, guards #1242.

## Web logging tax (#1201, 2026-12-02; owner through Alex, analysis by me and Fable)

- Kept: the behaviour-preserving changes with a measured gain — the writer's 1 ms linger (0.7.0 first candidate),
  the clock domain formatted once per process, the request duration from digits, StderrLogs' text line in one native
  call that declines (old path) where TextLogLine escapes, falls back to Rfc3339 or exceeds 262144 characters.
- Not done: a record-free logger path. Okkama has no run-time type test and roles have no default actions, so
  selecting it needs an API change (split Logger's constructor, a StderrLogs overload, or a LogWriting action);
  moving work to the writer thread was ruled out. The owner accepted the remaining tax and closed #1201 with numbers.
- Measured, not a lever: Logger's level comparison objects are already scalar-replaced; GC is under 0.1 µs per line.

## Test harnesses: a probe listener and a spawn exclude each other (#1226, 2026-12-02; cause confirmed by me)

- A test binary that finds a free port by binding a listener and closing it, while other tests spawn children in
  parallel, holds one lock across that listener's life and every `spawn` (`tests/signals.rs` `SPAWNING`): a child
  forked meanwhile keeps a copy of the listener until it execs, so the "free" port accepts a readiness probe before
  the program listens. `spawn` returns after the exec, so holding the lock across it is enough.
- Readiness of an HTTPS program that a test signals is an answer from that program, not only a TCP connect, where
  the test is about the drain (`fetch.ok`).

## Release 0.6.11: first hour with Okkama (2026-12-01; owner through Alex)

- Scope fixed by Alex: #1196, #1198 and #1225's README; #1195, #1234 and milestone #35 stay out. No merge into main,
  tag or publication without a separate permission.
- README: the final edition of #1225 (e5b43efa6), positioning "a general-purpose language for complex backend
  software" opened by the background job lifecycle; payments do not open the README. #1227 (merged by Alex into main)
  changed one line of the payment example #1225 removes, so that line is not carried over and the payment example is
  not brought back for it. The file is taken whole from e5b43efa6, not cherry-picked from the stale feature/1225-readme.
- Speed evidence without a micro A/B: byte-identical bytecode for every micro and ladder program between 0.6.10 and
  the candidate, unchanged std and runtime crates. A micro A/B would measure noise and binary layout only; it can be run
  on request.

## Release 0.6.10: stability (2026-11-30; owner through Alex, scope by me with Fable's review)

- Scope and checks: docs/map/state.md "Release 0.6.10". Same authorization pattern as 0.6.9 but nothing carries over:
  merge to main and the tag v0.6.10 wait for Alex's separate permission; existing tags are never moved.
- #1194 (Alex, 2026-11-30): a compile error for an expression statement that drops a Future made by a call
  (`Worker().run();`), in `Flow::dropped_future` (analysis/flow.rs). Not extended to ambiguous cases: an unused
  binding stays legal (conformance `L08.future.never-awaited` pins it), the result of `spawn` may be dropped (the task
  runs), `cancel()` is a builtin giving back the same Future, a successor's Future keeps its obligation error.
  Cancellation semantics unchanged (an earlier cancel raised by the next `await` stays as it is).
- #1215: `await` discharges its Future also on failure, so a `try` handler starts without the obligations awaited
  before every failure point of the body; any other discharge does not count for the handler (Fable audited).
- #1216: a branching value (`if`/`match`/`try` arms) carries a binding's obligation only when every arm that leaves
  it pending carries it.
- #1214 (Alex, 2026-11-30/12-01): criterion = observed peak RSS of exec ≤ 1.6 GB under the unchanged 2048 MB limit;
  full ASan stacks kept through `compress_stack_depot=2` (malloc_context_size untouched; the shortening idea dropped
  after Fable's review). Corpus minimization (`-merge=1`) measured on an isolated copy and not adopted (811 s of merge
  per night for ~1 min of window). Filling the harness's std cache before the first input (warm_std) measured: −16 %
  of the seed pass, not taken into 0.6.10. Adopted: exec gets three times the window (1800 s at 600), the job 180 min;
  other targets unchanged. Open risk: a fixed window is eaten again as the corpus grows (tripwire or a window scaled by
  the corpus: later).
- Release authorization (Alex, 2026-12-01, 0.6.10 only): after green final Fuzz, CI, Audit and Wave on one candidate,
  merge the release PR into main, push the new tag v0.6.10, publish the release and check the packages. #1226 is not
  called fixed without a confirmed cause.
- #1233 (Alex, 2026-12-01: «делаем»): the final Fuzz on e9ee535d1 (run 46519361791) found exec OOM on a range past
  the inline integers; fixed in 0.6.10 — `builder.range` checks the length limit (builder + range) and, under a
  budget, measures the buffer's real growth and the big integers before building (below the watch's 256 KiB probing
  step not measured: the watch bounds it). Ordinary ranges unchanged on both engines; under a budget ~+10 ns per
  range expansion (release), no change without one; no micro or ladder program expands a range, so no new A/B.
  Fable's review: no blocker; S1–S3 and N1/N3 applied, N4 (exact reserve, a part after a large range doubles the
  buffer: #1171's policy) noted on the ticket. The authorization moves to the fixed candidate only (Alex): one new
  candidate, full Fuzz, CI, Audit and Wave again.
- Release 0.6.10 shipped 2026-12-01 under Alex's authorization (only this release): all final checks green on
  f269f7c6f → PR #1228 merged normally (merge ac0d85252), new tag v0.6.10 pushed, packages published and checked.
  #1214 kept open until a green nightly on main (its two-green-dispatches criterion is met once); #1226 kept open.

## Release 0.6.9: stabilization (2026-11-29/30; owner through Alex, scope by me with Fable's second look)

- Scope: regressions, correctness, stability, user blockers from the open issues across milestones (#1206 #1199 #1204
  #1192 #1193 #1197 parts 1+3 #1205 #1207 sabotage item #1203); no large initiatives. Every bug filed while working on
  0.6.9 belongs to it (#1211, #1212). Authorization for this release only: push release/069 and wave/069-*, PR to
  main, push a new tag v0.6.9 after green checks; an existing tag elsewhere is never moved.
- #1199: the low layer only (`core.stdio` NativeFailure); a typed `io/stream` case would be new public std API → owner.
- #1212: a request log line the destination or output refuses is dropped (pino's `filterBrokenPipe` precedent);
  logging never changes the response.
- #1205: a type alias in a `#[native]` signature is refused at build time by asserting `State` for every type the macro
  takes for a state (a proc macro cannot resolve aliases); bad values of `SPARROW_CORE_COMPILE_THREADS` /
  `SPARROW_CORE_RELOADS` are errors (`env_switch::count` / `choice`).
- #1203: an inlined instruction carries its origin (`ir::Inst.origin`); only it has the callee's rights.
- #1197: `\p{…}` stays unsupported (named in the error); supporting it is the owner's std decision.

## Release 0.6.8: the tag moved to main's tip (2026-11-29; owner's explicit permission for this one tag)

- The first v0.6.8 tag (966574f6f) failed its release gate on a CI fetch (#1209), so nothing was published. The owner
  allowed moving exactly this tag to 3b71c7eb0 (the gate fix + Bible 21.5.4), after checking that the remote tag still
  pointed at 966574f6f. Packages run 46232962731 published the release. Not a general rule: a pushed tag is moved
  only with the owner's explicit permission for that tag.
- Lesson: an example built offline by a test needs its `cargo fetch --manifest-path` in ci.yml, wave.yml and
  gate.yml at once; only the gate runs on a tag, so a miss there shows up only at release time.

## Server logging: one Logger, a non-blocking destination in the host (#1179, 2026-11-28; research by an agent, ruled by me)

- Measured on Sparrow: stdout/stderr writes are a blocking write(2) on the VM thread, so a stalled reader stops the
  whole scheduler (a request that logs nothing waited 2.6 s); `QueuedLogs` does not isolate (its writer task blocks
  the same thread). In the normal case the cost is CPU: ~18.8 µs per line (−30% on the web benchmark).
- Decision (a): `Logger` stays the only logger. Like pino's SonicBoom, the non-blocking part lives in the host: a
  bounded byte buffer per log descriptor drained by a writer thread; a full buffer drops whole lines and counts them,
  and "… N log lines dropped" reaches the log; flushed at exit within a bound and before an uncaught failure's report;
  EPIPE is silent there. std: `StderrLogs` becomes Logger's default destination; `async drain()` on `LogWriting` and
  `Logger`; `Stderr()` stays synchronous, `QueuedLogs` stays for truly asynchronous deliveries.
- Order: cheaper formatting first (≤ 1.5 µs per line, same text) → host destination (#1180) → `WebApplication(…,
  logger:)` (#1181) whose `listen()` drains it. The request object never carries a logger (owner).

## Request logging in the web framework (#1181, 2026-11-28; owner's request, built by Codex, ruled by me)

- `WebApplication(…, logger: Logger = Logger(name: "web", destination: DiscardingLogs()))`; the application wraps
  the route table, so 404s and fallbacks are logged. Line: `METHOD TARGET STATUS N.NNN ms`, field `address`.
  Exception → its status at info; other errors → 500 at error with the cause, rethrown. A silent logger costs one
  level check per request. WebApplication `does Handling` (WebTestClient can run it whole) — accepted as a
  testability addition. AccessLog's line is unchanged and shares the builder.

## Helper processes: `os/port` (#1081, 2026-11-28; agent's design, API ruled by me — the owner delegated decisions)

- Module `os/port` (processes live in `os/`; there is no `process/`). `Port(command is Commanding, instances = 1,
  frame_limit = 16 MiB)`; `async call(method:, payload: Json | Cbor, bytes:, timeout: 30 s) is PortReply`;
  `close()`. `PortReply` gives `json()`, `cbor()`, `bytes()`; asking the other codec is `wrong_codec`.
- `PortFailure`: unavailable, incompatible, unsupported, timed_out, crashed (exit + last 2 KiB of stderr),
  malformed, refused (helper's code and message), wrong_codec, closed.
- Protocol v1: frame = u32 BE length + body; first body byte is the type — `J` JSON message, `C` CBOR message, `B` raw
  attachment bytes (no base64). Both sides send a JSON hello first; CBOR only to a helper naming it in `codecs`. The
  codec is chosen per call, not per connection; a reply comes in its request's codec, in any order. Unknown fields,
  kinds and ids are ignored (so `cancel` can come later without a version bump). At most 1024 attachments.
- A timeout stops the helper (a hung helper holds up every call after it); calls in flight there fail `crashed`.
  A helper starts on the first call; a helper's failure never fails the program.

## CBOR in std (#1082, 2026-11-28; agent's design under std-principles, the owner delegated the API)

- Module `cbor` at the top level beside json/toml/xml (a data format, not a byte-to-text encoding).
- rat = tag 30 `[n, d]` reduced, d > 0; map keys any CBOR value, equal by deterministic encoding (bignum 1 = 1,
  1 ≠ 1.0); duplicates refused at decode and at build. Unknown tags, simple values, undefined and non-finite floats
  are kept and written back; `float()` on a non-finite value throws `unrepresentable`. Encoding never produces
  indefinite lengths. A declared length past the remaining bytes is `truncated` before any allocation.
- The codec is native (Rust): an Okkama decoder's header walk alone took ~4 ms per MB against 6–9 ms for the full
  native decode with the tree.

## Native-extension ABI (#1083, 2026-11-28; design Fable, the owner delegated the decisions)

- The design is okkama-docs/runtime/native-abi-1083.md (supersedes native-extension-abi-design.md): a C ABI of opaque
  slots over host::Slot/Shape, one data export `okkama_extension`, `abi` = 1 matched exactly until beta; no language,
  compiler or SPB change, binding by symbol at runtime creation; `native object` carries no ownership (the `.ok`
  wrapper with `destroy` does), payload dropped exactly once; no calls into Okkama, `any`, objects or persistent refs
  in ABI 1; async = prepare/execute/complete over native_io; only the host names a library (`--ext`, Blade allow-list,
  Limits.extensions), `--no-native`; Blade `[native]` + root allow-list, cargo at `blade build`; prebuilt at beta.
- Step 0: handle types are named in full (`module::Name`) everywhere; the #976 short-name rule is gone. `Maybe` is
  recognised by its variant's shape (`$variant_Maybe_N`, cases `some(value)` and `none`): SPB has no other mark.
- SDK (2026-11-28, my ruling on step 5b): a shared state (`#[state(shared)]`) is released only by a
  `#[native(release)]` function, which calls state_release after the call however it ends (success, Failure, panic);
  a job's `Shared<T>` keeps the data until it ends. By-value shared `T` does not compile. Rust `rat` waits for a
  rational dependency; `okkama ext declare` takes one module per library.

## `okkama agents`: texts built into the binary (#1190, 2026-11-28; owner's request, epic #1191)

- The agent texts (docs/agents/language.md, style.md, workflow.md) are `include_str!`-ed into okkama-cli instead of
  installed under lib/okkama: they always describe the binary that prints them, and no install or package change is
  needed. The std map is generated at run time from std's doc comments (`man::std_index`), like `okkama man`.
- `okkama agents init` stamps AGENTS.md with the toolchain version on its first line; `--check` compares it. It never
  overwrites without `--force`, and writes nothing unless every file may be written.
- Facts from #1188 that the agent texts follow: errors are enums (no `Exception` type); no free functions, `while` or
  `+=`; no regions visible to programs; loops are `for … -> x`, `loop`, `next`, `last`.

## Direction (owner)

- **2026-11-27. Trunk-based branches (owner).** «main — источник релиза, туда льем только через пулл-реквесты,
  прямые слияния веток отвергаем; develop — общая песочница для всех изменений, на релиз не влияет». Release
  branches are cut from `main`, features leave and rejoin the release branch, a merge into `develop` is a nightly
  build (`okkama-nightly-YYYY-MM-DD`), the release ends with a pull request into `main` and the tag on its merge
  commit. A ruleset on `main` enforces it; LLM-GUIDE §10 has the steps.
- **2026-11-27. #1100 debug tests before the merge (lead decision).** The Wave and CI run `cargo test` of
  okkama-compiler and okkama-cli in the dev profile (debug assertions, the ownership linearity check) besides the
  gate profile; the nightly's workspace debug run stays. Debug info is line tables only on the runners (disk).
- **2026-11-27. #1101 okkama-cli tests start okkama through `tests/tree` (lead decision).** `tree::okkama()`
  sets the tree's std; no test relies on the binary's own std lookup, and `cli.rs` refuses a file that names
  `CARGO_BIN_EXE_okkama` itself. A test of another std sets `OKKAMA_STDLIB_DIR` again on that command.
- **2026-11-27. #1095 one switch implementation in okkama-devtrace (lead decision).** The environment-switch rule
  lives once, in `okkama_devtrace::env_switch`: the lowest crate the six readers share, with no dependencies, and
  not compiled out in a release (only its gates are). No new crate; okkama-runtime-core, whose only switch is a
  test's, takes it as a dev-dependency. Old paths stay as re-exports, so no call site changes.
- **2026-11-27. #1097 a runtime that cannot be built is a load error (lead decision).** Everything before `main`
  runs (decode, verify, intrinsic contracts, JIT setup such as `SPARROW_CORE_CODE_SHIFT`) is reported with the
  launcher's prefix (`okkama:`/`sparrow:`), exit 1 as before; only a failure of the run itself keeps the runtime
  report's formatting. Before, setup failures printed without a prefix under `run` and `exec`.
- **2026-11-27. #1096 the update report covers the lock (lead decision).** A lock change that `pkg/` already has
  is the pkg line's text plus ` in blade.lock`; a package already reported for `pkg/` gets no second line.
- **2026-11-27. #1086 release A/B on two builds per version (lead decision).** Each version is built with
  `toolchain.sh` at LAYOUT_SEED 1 and 2 and runs one campaign per binary, A1 B1 B2 A2 (order balance and binary
  layout in the same four campaigns). The binaries' spread widens the band instead of being reported apart: a
  change smaller than twice it is the runtime's layout, not the code.
- **2026-11-27. #1085 micro harness warms the closing clock path, not `finish` (lead decision).** The span ends at
  the clock read in `Measurement.elapsed_since`; `start()` calls it once before reading the start instant. A quiet
  warm call of `finish` was measured worse (0.76/0.87 ms left against 0.38/0.51), so `finish` keeps one meaning,
  report. The rest (`finish`'s own lazy compile without inlining, ~0.4 ms; the async path after the loop, ~0.5 ms)
  is below 0.13 ns/iteration at the release N; small-N cells are judged by slope.
- **2026-11-27. #1025 micro toolchains are release builds (lead finding).** A micro A/B toolchain is built as
  the packages are (`--cfg okkama_release -C force-frame-pointers=yes`, `-p okkama-cli -p sparrow-cli -p
  blade-cli`). With devtrace compiled in, async programs run 2–5% slower (gates in the Future, await and
  allocation helpers); that, not a commit, was 0.6.4's async "slowdown". Judge a small-N cell by its slope
  over two N (the timed interval holds a fixed ~1.3 ms, #1085), never by one median.

- **2026-11-26. #933 JIT code placement (lead task, implementer measurement).** Keep one page per
  function (entries page-aligned, in-page offsets independent of compile order, now a tested rule in
  `code_memory`); no 16/64 KiB granule, cache-line padding or index-derived pages: on Apple silicon (macOS
  and the okkama-dev container) none of them moved array-plus, float or map-replace beyond run noise, on
  release/065 and on v0.6.1. `SPARROW_CORE_CODE_SHIFT` (bytes, 0–65536, refused when malformed) is the
  layout perturbation; the micro A/B uses it through `run.py --placements`, every placement in every round.
  The v0.6.1 array-plus gap is not JIT placement (it follows the AOT runtime binary's layout); no
  instruction-count mode, because the Docker VM has no PMU.
- **2026-11-26. Closure captures (#1077, lead decision).** An anonymous action
  captures exactly the names its body uses, a nested action's uses included,
  in the order of first use; the enclosing action captures a name for a nested
  one at the nested action's position. Nothing iterates a hash map to decide
  captures; a closure written in a default value sees no caller locals (#149).
- **2026-11-27. A bound async action's Future is tracked like a direct call's (#1102, coordinator's task, lead
  design).** `call.fn` of an async action value returns a lazy Future that owns the call's fresh arguments
  (#587), so lowering tracks it in the scope. An immediately taken one follows #932 (`awaited_temporary` accepts
  `call.fn`). The bound action's closure, when it is defined in the function, decides driver or not. An unresolved
  one (a parameter) counts as a driver, so the track follows the take: the conservative form, which costs a
  skipped add of a spent Future.
- **2026-11-27. Closure and cap-field results are tracked like call results (#1099, coordinator's task, lead
  design).** `BodyLowerer::emit` tracks the result of `call.fn` and `call.cap` in its scope as it does for
  `call`/`call.role`/`await.take` (a Future result excepted: its rules are #932/#587).
  `lowering::untrack_borrowed_results`, run once the module is whole, drops that track where the ownership census
  reports no creation (the census, not the type, decides: the same notion as the check, #1093), so borrowed
  results stay untracked as before. The census is computed once and handed to the statics pass, which it does
  not invalidate (the census reads no region operation); `okkama check` skips the step.
- **2026-11-27. The linearity check takes freshness and argument ownership from the model (#1093, lead
  decision applying #553/#555).** A call result is a resource the function must own only where the ownership
  census reports a creation site (`ownership::analyze`; call resolution shared via `ownership::resolved_call`),
  never by type alone. A call whose callee adopts the parameter (its body has `region.adopt` of it, as kept after
  the param-adopt elision) owns the fresh argument from the call on, including the call's unwind edge. A branch
  moves a resource's ownership state into the block parameter it is passed to (coordinator, from the book
  review). The `statics` pass removes the regions it emptied itself instead of relying on `regions` after it.
  A `LoweringError::Internal` message is bare text; the kind is named once by whoever prints it (Display adds
  "internal compiler error: "). A discarded `call.fn`/`call.cap` result that is a new resource is a real leak
  in lowering, refused by the check (#1099), not a false positive.
- **2026-11-26. Every resource has an owner before the function leaves (#1073,
  lead decision; the owner gave none).** The ownership linearity check
  requires each resource a function makes (an object with its own `destroy`,
  from `obj.new`, a call or `await.take`) to be tracked, adopted or transferred
  by a region, or pinned, on every path to an exit, unless it is the value the
  function returns or throws; `region.leave/settle … keep` frees it again. A
  resource outside any region is an error, and lowering must satisfy the rule
  (a `return` through nested scopes re-tracks the kept value in each next
  region). `await` leaves the outcome with its Future; containers, roles and
  Futures are left to their regions. A `region.enter` of a region that may be
  open is reported at that enter, naming it.

- **2026-11-26. #1029 entry-result report (implementation choice under the
  owner's six-ticket task).** Preserve the bare runtime message used for
  results beyond i64: `main() must return an int in 0..255, got VALUE`, newline,
  exit 1, in both CLIs for every out-of-range integer. Remove the small-value
  CLI prefixes; keep Runtime::run_entry's i64 API and ordinary failures intact.

- **2026-11-26. Test/tool audit (owner, #1067/#1051/#1052/#1055).** Boolean
  switches are OFF when unset, empty, or ASCII-case-insensitive 0/false/off/no,
  otherwise ON. Correction (9d7749f4e): the default-ON switches keep their default — OKKAMA_TRACE,
  SPARROW_CORE_POINTER_FREE and SPARROW_CORE_INT_RANGE are ON when unset (`enabled_or(name, true)`),
  and 0/false/off/no (or empty) turns them off. NO_COLOR
  uses nonempty presence. Micro rounds aggregate geometrically, requiring every
  cell VALID; binary versions are checked against declared local revisions before
  measurement. Fuzzing rejects ordinary compile errors but crashes on typed
  compiler invariant failures, codegen failure and encoding failure.

- **2026-11-23. #1006 formatter: header comments, width, std fmt-clean (owner).**
  A block comment between a declaration's parameter list (or result) and its `{`/`;` stays on the header
  line; a `//` comment there opens the body (a bodiless header prints it after its `;`); a list ends at its
  real `)`. Lines over `WIDTH` break at the outermost list, operator chain or call chain on them until
  they fit; the layout with the least overflow wins (no break that gains nothing). A body under a header
  that broke stays one level in from the statement. `okkama fmt --check` over std is a gate step (gate.sh,
  CI `std` job, wave Corpora); generators run their output through the formatter (`tools/okkama_fmt.py`).

- **2026-11-23. #1016 no native provider twins in runtime-core (owner).**
  `okkama-runtime-core::native::execute` provides exactly the natives Sparrow's
  `host/mod.rs` `classify` routes to `ORIGIN` (minus those `natives.rs` answers
  itself: stdout/stderr and `runtime/bytes`); every other native is refused as
  "not provided by runtime-core". A twin of a Sparrow provider is not kept "just
  in case": live behaviour is fixed in the host. Guard:
  `native_origin::tests::origin_routes_match_the_runtime_core_providers`.

- **2026-11-22. #946 worker reuse (supplied implementation task).** Keep the
  public `parallel/map` and `spawn` APIs. A hidden map helper gives a copied
  bound action a pool for one `results()` call; existing batches, FutureScope
  and AllFutures retain ordering and failure/cancellation. Extend spawn's
  Request/ProcessGroup/OKW2 transport with a Unix duplex control socket, not
  the #938 test scheduler (which also uses fresh processes). Every request
  creates a fresh Runtime/heap/JIT/thread/host context and reconstructs its
  receiver from declared fields, excluding synthetic once slots. OS/native
  process-global state can persist within the run; pools never cross calls.
  Keep one-shot spawn outside map, without a reusable host transport, or in
  programs containing native process launches (descendant cleanup). Embedded
  execution never acquires a worker command. Scope settlement and shielded
  pool close kill/reap active and idle workers before publishing results.

- **2026-11-22. #957 local Cell rule (owner design and amendment).**
  A Cell-bearing value cannot be erased into any/roles or bind a generic
  parameter; Cell itself and builtin collections preserve visibility.
  Cell-retaining closures and bound actions may only be locally bound,
  captured by another frame-bound action, or called synchronously. Arbitrary
  synchronous callbacks are not non-escaping contracts. Enum payloads obey
  the field restriction. Further implementation amendment, authorized by the
  task's counterexample policy: `once let` is hidden field storage and cannot
  hold Cell, even through a pure-looking action-field call. One lexical
  body walk plus existing coercion/instantiation checks; no fixed point or
  public effect types. Source: #957 owner comments and amended task design.

- **2026-11-22. Security refresh #960/#963/#962 (owner task).** Keep one
  advisory failure policy for main/fuzz lockfiles. cargo-fuzz lacks a locked
  option, so its child Cargo build/check/metadata commands are wrapped with
  --locked. Coverage references identify the inspected source revision; runtime
  records separately identify binary provenance and never turn external guard
  stops or excluded scenarios into PASS. Document channel payload matching only
  within its verified scope; budgets and native groups are not OS isolation.

- **2026-11-22. #949 HTTP/2 session startup (supplied ticket).**
  `FutureGroup.start` is eager and `close` seals the loops group. Hold the
  reader and idle loop on a local Event, register/start the writer last, then
  release the Event. The writer must own output cleanup before a reader can
  queue GOAWAY and immediately see EOF. Preserve protocol faults, timeouts,
  cancellation and the public API; do not catch `FinishedFutureGroup`.

- **2026-11-22. Format native #13, CSV (owner performance rule).**
  Accept the pure default-grammar scalar/span parser and the indexed streaming
  byte scanner: all measured sizes pass 1.5x (worst median 1.326x, worst final
  run against best baseline 1.337x). Retain all eight natives for owner retirement.
  Keep custom-dialect behavior and public API unchanged; use hidden helpers.
  The byte scanner is maintained in csv.ok and mechanically copied into
  csv/stream.ok, avoiding a new public helper API or a dependency cycle;
  `tools/csv/sync-scanner.py --check` enforces identical copies.
  [Numbers, semantic inventory and verification](../csv-13/README.md).

- **2026-11-22. #943 fixed JUnit wire format (performance task).**
  Serialize its constant XML vocabulary directly in testing/report instead
  of constructing and repeatedly validating an XML tree. Keep user text
  escaping in the existing JUnitReportText/EscapedXml mechanisms and escape
  the shared suite/classname once per render. Keep the public API, exact
  output (including xmlns on each element), and document size bound.
  Verified by 2100 differential reports and eight killed test mutations.

- **2026-11-22. #940 finding 1: cancellation during timeout timer cleanup.**
  For a directly selected origin, `Collection.winner` with `consumed[0]`
  preserves the irreversible receive commit until the wrapper publishes its
  outcome, including `finishing` while it awaits the cancelled timer. Check
  the `SelectionItem` intrinsic before applying this protection. Keep waiting
  for timer cleanup; do not consume the origin twice or change cancellation
  precedence for ordinary futures. Deterministic Rust regressions cover both
  `Within` and `Before`, with an ordinary-future control and a mutation check.

- **2026-11-22. Response content fields (#942, owner task).** Both content
  overloads use the existing ContentFields policy, preserving compatible media
  types and explicit framing and deriving known byte lengths. Open content once
  and reuse the opening. Public signatures and raw-body overloads stay unchanged.
  A supplied application/json field requires JsonBody, not a plain TextBody.

- **2026-11-22. Format native #13, diff (measured implementation decision).**
  Under the owner's one-module instruction, keep the existing public API and
  retain `runtime/diff::diff_script` (ID 141). A behavior-equivalent pure Okkama
  Hunt–Szymanski port adds 20.88 ms/call at 512 repeated lines (30.43×); the
  absolute cost exceeds the migration budget. Preserve the experiment outside
  std, keep all native registrations/counts, and add mutation-confirmed tests.
  This native is LCSidx, not Myers. [Numbers and evidence](../diff-13/README.md).

- **2026-11-22. Std integers (#511).** The owner authorizes the whole supplied
  review for this release, replacing its planning/report workflow with an
  implementation summary and excluding CHANGELOG/Git changes. Ordinary std
  integer quantities use int, including BigRational components and optional
  readers; domain objects and BigInt remain. Keep existing explicitly bounded
  readers, format/driver constraints and every power budget. One int-based
  BoundedPower beside BigInt serves both parsers and BigInt.power; exact rat
  handles rational normalization. [Audit, decisions and evidence](../std-int-511/README.md).

- **2026-11-22. Documentation Phase D (#515).** The owner authorized the
  entire supplied ticket without approval or language changes. Publishing
  consumes the same compiler model and Phase B declaration identities:
  man(7) section 3ok, static relative-link HTML, explicit JSON schema v1.
  Full-std export uses one compiler graph; optional install/packages generate
  pages from std. Site integration is a portable artifact directory within
  the requested worktree. Choices and checks: [Phase D record](../std-docs-phase-d-515.md).

- **2026-11-22. #329 runtime implementation and conditional gate.** Under the
  owner's runtime-first task, optimize a single ordinary async-destroy entry
  inside `region_close_until`; share `region_action` with the general close
  for owner/keep/pin decisions, and retain the ordinary shielded Future and GC
  roots in `rt_region_settle`. No ownership model, lowering or language change.
  The final measured destroy is still 1.884× close, so the owner's explicit
  stop after step 3 applies: no std guard conversions. Evidence and validation:
  [#329 record](../async-destroy-329.md).


- **2026-11-22. Documentation Phase C (#514).** The entire supplied ticket is
  authorized, without approval or language/API changes. Implementation choices
  under #512 §§12, 14, 16, 18: compile tagged Okkama examples by default; run
  only explicit opt-ins with expected output in a bounded, capability-restricted
  child, otherwise compile only; count actual public declarations and enforce
  only recorded completed std waves. Details and limits are implementation
  choices in the [Phase C record](../std-docs-phase-c-514.md).

- **2026-11-22. Atomic channel selection (#509).** The owner authorized the
  supplied review as the whole scope, replacing Phase A approval with an
  implementation decision record. `SelectedReceiving<T>` is a persistent,
  homogeneous receiver selector in Sparrow; it is not a race of receives.
  One frame registers on distinct underlying channels. A receive commit wins
  over subsequent cancellation, including direct `Within`/`Before` composition;
  cleanup removes all losing registrations. Rotate ready ties after the winning
  index, drain closed buffers, fail only after all sources are exhausted, reject
  empty/duplicate configurations and concurrent requests with typed errors.
  API, state machine and verification: [#509 record](../channel-selection-509.md).

- **2026-11-22. Documentation Phase B (#513).** The owner made the entire ticket
  the scope, without a new approval round or language changes. Open choices
  use the simplest behavior consistent with #512 §§11, 13, 16, 18; implementation
  choices and checks: [Phase B record](../std-docs-phase-b-513.md).

- **2026-11-20. One engine, no selector.** `okkama run` has no `--engine`, and `OKKAMA_ENGINE` and
  `OCS_RUST_ENGINE` are ignored (a4b8ad285). Only `bench/micro/run.py` still passes the flag, and only to old
  toolchains that know it.
- **2026-11-20. Tweed is built on Sparrow 0.5's pipeline**, keeping every Sparrow 0.5 optimization (persistent
  collections, reduce/map fast paths, JIT). Only the ownership tracking is replaced, in phases (#903). Sparrow 0.5's
  async bugs are fixed on the way: #587, #797, #817, #845, #846. The board was cleaned the same day:
  - 95 Champ/OIR-2 tickets were closed as not planned;
  - the 0.6.0 milestone was renamed to "Tweed";
  - 30 Sparrow 0.5 tickets were kept: the OH-* ownership roadmap #523 and the JIT, GC and startup items.
- **2026-11-20. The next engine is named Tweed** (Sparrow's next version, after Sparrow 0.5; "Champ" is retired:
  the static-ownership attempt). Tweed is the next release's engine. Its ownership has one implementation:
  lowering holds the rules, one elaboration pass (static where proven locally, otherwise dynamic), a runtime
  owner tree with O(1) transfers, and one checker in debug and CI only. **Target:** the ownership overhead
  should be at least on par with Python, which it is 4–5× slower than today. "10× Sparrow 0.5" is not the goal.
  Phase 0 is measurement (Sparrow 0.5's ownership tax, the share that can be static, a prototype of the owner tree).
- **2026-11-20. Ownership gets one implementation.** Five layers re-derive the same rule. The owner wants to
  throw that out and adopt a proven model after a survey of Swift, Rust, Koka/Lean, Nim, Mojo, Python, Lua and
  Go, even if that means a rewrite. **Decided** the same day: Tweed (above). Don't extend the old own and don't
  chase deep blocker chains in it.
- **2026-11-20. Development instrumentation is a must-have.** It is the `okkama-devtrace` crate, switched on by
  `OKKAMA_DEV`; release builds compile it out (`--cfg okkama_release`).
- **2026-11-20. Code maps.** This directory is read before every task and updated after it.
- **2026-11-20. More code runs on Champ in the Wave CI (#894).** This covers t/, bench/micro (moved from
  okkama-docs; results stay there), examples/, and examples/bible (a copy of the Bible branch's examples). On
  Sparrow a failure fails the job; on Champ failures are only reported.
- **2026-11-20. Immutable containers inherit summaries (#529).** A container made only from summarized parts
  reaches nothing they do not, so it is summarized at birth; summaries are all undone together (`freed`), so an
  inherited one is as valid as its parts'. Machine code reads the same headers the helpers read and calls them only
  when the answer could be yes.
- **2026-11-20. Static resources reuse the ownership census (#909 2b).** The escape question has one
  implementation (`ir/ownership.rs`); `ir/statics.rs` adds only type, region and dominance conditions. A pinned
  resource is invisible to every walk and is destroyed once by `resource.leave`/`resource.unwind`.
- **2026-11-20. Resource identity lives in the object (#528, owner's choice: +16 bytes).** An object whose
  descriptor has a destroy of its own (and is not builtin) carries serial and owner in two hidden words after its
  fields; `Heap::object_words` is the one size rule for heap and JIT. Frames and destroy-less carriers keep the
  identity map. The +8 packed layout was measured and rejected (a region-id table costs back the speed).
- **2026-11-20. Conformance on Champ uses the `gate` profile** (#894 context, wave/76).
- **2026-11-20. The Full verifier is not optimized further.** It stays a CI gate. If it hits its limits, raise
  the limits first (#887).
- **2026-11-16. Claude writes the code.** Fable is the architect and reviewer for async, and since 2026-11-20
  is consulted only for a new model rule, in one compact message.
- **2026-11-15. Champ is Sparrow 0.5 minus runtime ownership.** Every Sparrow 0.5 optimization is mandatory in Champ
  (#826). Performance is measured only once Champ is production-ready.
- **The parity reference is Sparrow 0.5 built from the same tree** (#794), never an installed or released binary.
- **The JVM backend was removed** (#585), and the IR engine before it (#584).
- **2026-11-21. Inlining lives in the JIT, not in OIR** (#541, `docs/inliner-541.md`). Only field accessors are
  inlined; an inlined entry still polls the budget. Inlining a callee that can fail waits for an inline-frame
  table, so that traces keep the callee's frame.

## Std benchmark action inventory (#244, 2026-11-22)

Implementation choices under the owner's generator-only task:

- Read the current checkout's API via production/test-pruned AST JSON, excluding
  runtime and hidden declarations. Include object constructors, role signatures
  and payload enum constructors; exclude caps and non-callable enum constants.
- Use `module:Owner.action`, `Owner.new` for object construction and `Enum.case`
  for payload construction. Group overloads by target while displaying every
  distinct signature; one benchmark does not establish all-overload coverage.
- Count only explicitly called actions in the measured loop, including supporting
  construction there, not fixture setup before timing or implementation internals.
- Scaffolds preserve micro-v2 shape but remain unregistered until a person writes
  representative inputs and independent oracles. No generated checksum guesses.


### m–z measurement expansion (owner task, 2026-11-22)

Use bounded varying inputs and independent mathematical/content oracles, including
an explicit PCG32 implementation from the public reproducibility contract. Measure
pure network/terminal values without opening resources. Count explicit role calls
separately from concrete implementations and declare directly measured support
modules. Skip effectful-only APIs and modules without callable targets. All new
programs preserve protocol v2 and validate measured and warmup checksums at small
and larger N; correctness checks establish no performance result. Evidence and
scope: [m–z record](../../bench/micro/REVIEW-244-MZ.md).

## The Okkama Bible: source of truth (owner, 2026-11-22)

- The Bible is checked against the source code and the behaviour of the current toolchain only; the
  specification in okkama-docs may be stale and is not consulted. Where the book and the code disagree, the
  book is fixed; where the code looks wrong or the intent is unclear, a ticket goes to the milestone
  "Bible findings", to be assigned to releases later.
- The Bible lives in the main repository (`docs/OkkamaBible`) from 2026-11-22; it no longer stays on an
  unpushed branch.

## URL transformation semantics (#133, 2026-11-22)

Implementation choices under the owner's supplied review of 2026-11-21 and
implementation instruction of 2026-11-22:

- Keep existing parsing, `Parts`, canonical equality, resolution and normalization.
  Add methods directly on `UrlParts`, returning validated `UrlParts` rather than
  unchecked successors. The existing constructor gains empty/absent defaults.
- `path_replaced` accepts raw encoded URI/IRI path text, including valid escapes;
  the existing canonicalizer handles Unicode and rejects malformed escapes and
  delimiters. `joined` accepts only plain text segments; percent is data even in
  `%HH`, whereas base-path escapes are preserved. Slash inside a segment is `%2F`.
- Joining appends, never resolves or normalizes dots. No arguments is identity.
  One existing trailing slash is reused; all other slashes and empty segments
  remain. Empty paths begin with `/` if there is an authority, otherwise remain
  relative. Escape colon in the first relative segment; reject an undeclared
  leading `//` through existing structural validation.
- Query replacement takes `QueryParameters`, preserving its ordering, assignment
  distinctions and RFC data encoding. Empty parameters supply `?`; an explicit
  `query_removed()` removes the component. No form-urlencoded plus semantics.
- Port replacement takes `Maybe<int>`: some(0..65535) requires a host, none removes
  the explicit port. No scheme defaults; preserve userinfo and bracketed IPv6.
- Retain existing URL/path/segment bounds and `QueryParameters`' configured
  parameter bound. URL percent-encoding does not promise filesystem safety.

## Ownership model rulings (OIR-2): historical — OIR-2 and Champ were removed on 2026-11-20 (#911)

- **2026-11-20, L13** (6d466cae8). A close's envelope covers the destroy failures that settling any of the
  function's Futures may run (outcome and unstarted inputs). Own adds them to every scope of such a function.
- **2026-11-20, #847, Fable.**
  - A bound Future leaves its binding's scope by `cache.rehome`, and B9 does not carry "bound" across an edge
    that leaves the binding's scope.
  - Codegen admits a static split of an object that holds a resource without its own destroy; the loader
    reconstructs it (#732).
- **2026-11-20, #847, parked** (4a6c0faee, branch feature/847-schedule). A value bound from enclosing scopes
  that can hold service entries makes its owner dynamic (loader: SPB_SCHEDULE). It is not merged and has no
  test.
- **#848, Fable.** `own.accept` and `own.bind` put entries in the bound journal. An admissible `scope.split`
  never selects a bound entry. The loader tracks "admitted" apart from "carries".
- **#870, Fable.** The outcome of a shared await stays in the Future's cache. The value is a view, and its
  binding takes nothing.
- **PR-B1, #784.** A binding keeps the duty, and storing or offering a bound Future is an alias. Own never puts
  a bound Future in an admissible selection.
- **#732.** The loader reconstructs static selections after generation. Codegen's count is only a draft.
- **D1, async destroy.** Ruling PR-K is still only proposed; async destroy is unsupported on Champ.

- **2026-11-22. #329: static async-destroy guards (owner: option (a)).** A frame-owned guard with an own async
  destroy, alone in its scope's region of an async body, is a static resource: `resource.pin` after the
  creation, `resource.settle` / `resource.settle_unwind` (ISA 161/162, SPB 16 additive) at the exits instead of
  `region.track` + `region.adopt` + `region.settle`. The runtime closes the identity once (a pin holder may take
  it), runs the destroy SHIELDED | OBSERVED like `rt_region_settle`, and parks a still-running destroy per
  awaiting frame (`Resources::static_settling`, a GC root; the heap does not move). A guard sharing its region
  stays dynamic. Guard benchmark (2M calls, mode hoisted out of the loop): destroy 0.333 → 0.186 s against a
  deferred close of 0.181 s.


## data_dump unsupported values (#965, owner decision, 2026-11-22)

Keep data_dump primitive: no object dumper, reflection or user-defined actions.
Use the existing NativeFailure contract (core.debug / unsupported_type, native
symbol as operation); reuse data_kind/data_type metadata and point to
`Dump` of `debug` (`debug/dumper::Dumper` then). Sparrow already retains NativeFailure.message in its
report and uncaught metadata. Only the dump argument bridge gets category-only
future/failure values and fieldless object metadata; other inspection behavior
is unchanged. The current Bible example uses an enum and remains valid.


## Overloads with defaults (#993, lead decision, 2026-11-22)

A candidate that takes the call's arguments without filling trailing defaults
beats one that needs them: `f(a)` is chosen over `f(a, b = 1)` for `f(1)`, and a
shorthand constructor over a full one with defaulted trailing parameters for
`Q(a: 5)`. This is the C# and Kotlin rule. Two candidates that both need
defaults still tie. Before 0.6.4 every such pair was a call-site ambiguity, so
no valid program changes meaning. Enforced in `analysis/check/call.rs`
(`no_defaults_first`, next to `fixed_first` for variadics).

## A rebind is a successor of the same object (#984, owner ruling, 2026-11-22)

«Successor должен быть от объекта, а не от конструктора… Правило важнее.» A
rebind `p = …` is valid only when the value is a successor of the object bound
to `p` (`p = p.move()`). A fresh object, another local or any other value is
refused, whether or not the type has successor actions.

## defer on early exits (#997, lead decision, 2026-11-23)

`return`, `next` and `last` run the defers of every scope they leave, inner
scopes first and, within a scope, in reverse registration order, each once.
`throw` is unchanged: obligations are legitimately dropped on it. The flow
check (`analysis/flow.rs`, `run_defers_from`) reports a defer's own error once
however many exits run it.

## SQLite refusals, Unicode versions, process refusals (#1006, owner decisions, 2026-11-23)

- **SQLite: text + precise kind.** A refusal's DbFailure message is SQLite's
  own (`sqlite3_errmsg`; the provider's own refusals keep "SQLite operation
  rejected"), the code stays `SQLITE_<extended code>`. Plain SQLITE_ERROR (1)
  is classified by that message, following PostgreSQL's classes for the same
  failure: a statement that does not compile (syntax error, unknown or
  duplicate name, wrong argument count; PG class 42, including 42P01
  undefined_table) is `syntax`; a limit (PG 54) `resource`; integer overflow
  (22003) `data`; the rest (`SQL logic error`, transaction state) `unexpected`.
  Extended codes: MISSING_COLLSEQ `syntax`, FULL and IOERR_NOMEM `resource`,
  NOLFS `unsupported`. Messages may quote the token a statement failed at and
  schema names, never bound values or the path (`std/db/error.ok`).
- **Unicode versions per surface** (std docs state each, tests pin each):
  character properties 17.0.0 (`unicode.dat`), normalization 18.0.0, display
  clusters 17.0.0 with widths from the same 17.0.0 properties (not
  unicode-width, which only rustyline uses), regex properties 17.0.0,
  CLDR/ICU/UCA as in `std/locale`. #1019 (2026-11-23): clusters and widths
  share one version; `unicode.dat` comes from ICU4C 78
  (`tools/runtime-data/gen-unicode.c`, replacing the Perl 5.42 generator that
  stopped at 16.0), names its version in a `V` line, and a runtime-core test
  compares it with unicode-segmentation's `UNICODE_VERSION`. Name corrections
  (NameAliases.txt) still replace the Name, as Unicode::UCD did.
- **Async refusals.** An async native's refusal is a Future that has already
  failed, decided by `signature().is_async` (process, unix, network, TLS,
  UDP alike); no hand-kept list.
- **Child pipes** rely on Tokio's `into_owned_fd` clearing O_NONBLOCK (tokio
  1.54.1, `convert_to_blocking_file`), pinned by a test.
- Dead natives `random_sample_accepted`, `random_integer_from_sample`,
  `random_float_from_sample`, `signal_wait` removed (IDs 386–388, 632 retired).
  #1020: fs `chown`, `opendir`/`readdir`/`rewinddir`/`closedir` (and
  `DirectoryHandle`), `lock_shared`/`lock_exclusive`/`unlock`,
  `file_state_create`, `environment_get`/`_set`/`_remove`/`_all` and
  `pg_page_rows` removed (IDs 149–152, 167–169, 171, 213–217, 616 retired;
  555 natives). Programs cannot change the environment: os/environment is a
  snapshot, so host::set_environment went too. The legacy SQLite and
  db_capture natives stay.
  #1022: fs `chdir`, `read`, `seek`, `truncate` removed (IDs 161, 163, 165,
  211 retired; 551 natives). Programs have no `chdir`: the run's cwd starts
  as the process's and only a worker's directory (`host::set_cwd`) changes
  it, inside the run's session. A native must have a caller in std or, by
  symbol outside tests, in sparrow-core, okkama-runtime-core or okkama-cli;
  `tools/engines/native-callers.py` checks it (gate, Wave) and its `KEPT`
  list names the 13 legacy SQLite/db_capture natives kept without one.

## A failed TLS handshake is the peer's (#1000, #1021, 2026-11-23)

The HTTP server's handshake deadline races `HttpServerHandshake.secured()`,
never the handshake itself: secured() turns a failed handshake into "no
connection", so a handshake that fails just as a drain cancels it cannot
become a secondary cleanup failure of the drain's cancellation (the runtime
keeps a failure that settled before the cancellation arrived, #663, and a
cancelled `Within` reports its origin's failure). Fixed in std, not in the
runtime: a cancelled operation that fails is a real cleanup failure in
general; only the server knows a failed handshake is nobody's failure.
#1023 makes the peer the boundary for every such race, not one site at a time:
the server runs each peer's `run()` through `HttpServerPeerWork.settled()`,
which absorbs the peer's `Cancelled` with whatever secondary failures its
connection attached (idle and header reads, body reads under their idle
timeout, the handler, writes, the upgrade, cleanups). run() already answers or
drops every other error; a non-cancellation failure of a peer still reaches
the server.

## A TLS record header is checked before its body (#1024, 2026-11-23)

`Tls::feed_record` (sparrow-core native_tls, client and server alike) feeds the
engine one whole record at a time, so it used to wait for as many bytes as any
five-byte header announced: "GET /" read as a record of 8239 bytes, and a plain
HTTP client held a server's handshake until the headers timeout. A header that
cannot start a TLS record (content type outside 20..=24, major version not 3,
body over 2^14 + 2048) now goes to rustls at once, which answers with an alert.

## Name< in an expression (#1004, lead decision, 2026-11-23)

`Name<` opens type arguments only when what follows parses as type arguments
closed by `>`; otherwise `<` compares, so a capitalised binding compares
(`let Count = 2; Count < 3`). `A < B > c` stays a type, as before: read as
comparisons it would order a bool, which is never valid. Bible appendix A.

## Floats past the range saturate (#986, lead decision, 2026-11-23)

The runtime never produces an infinite float from text: `float_parse` gives
±f64::MAX for a literal past the range (std's `Decimal.float` relies on a value
above 1e308 for 1e400), binary32 encoding refuses a value it cannot hold, and
`exp` past the range is refused.

## Reserved system type names (#987, 2026-11-23)

A role or an enum named `Error`, `Maybe` or `Presence` gets "… is the name of the
system role/enum" instead of "already declared". An object named `Maybe` or
`Presence` still shadows the system enum: whether to reserve these names for
every declaration is open (#1005, owner decision).

## Sparrow host net and data hotfixes (#1011, #1012, fixer decisions, 2026-11-23)

- **`test.case` and an uncatchable failure.** The Bible (ch. 15) promises that
  a failed check or a *thrown error* fails one sub-case and the rows after it
  still run; the parser's desugaring catches `Error`, and that already holds. A
  panic or a runtime error is uncatchable (ch. 10): it fails the sub-case it
  happened in and ends the test, the later rows are not run and not reported
  (`okkama-cli/tests/cli.rs` "nested"). Code unchanged; ch. 15 (en, ru) now
  says so.
- **No implicit dual stack.** An IPv6 TCP listener or UDP socket sets
  `IPV6_V6ONLY` to `!dual_stack` explicitly, whatever the system default; with
  `dual_stack: false` a bind to `::ffff:a.b.c.d` is refused.
- **Listen backlog.** `tcp_bound` binds without listening; `tcp_start_listening`
  calls `listen(backlog)` (the system may round or cap it). No peer is queued
  before the program starts listening.
- **DNS failure codes.** `EAI_NONAME`/`EAI_NODATA` stay `not_found`
  (`UnknownHost`); `EAI_AGAIN` is `unavailable` "System resolver is temporarily
  unavailable"; anything else is `unexpected` with the resolver's text. std maps
  every code but `not_found`/`resource_exhausted` to `DnsFailure.because(message)`.
- **Legacy natives stay.** The kind-code SQLite path and `db_capture*` have no
  std caller but are declared in `runtime/database` and `runtime/db`; std loses
  nothing (owner rule), so they are kept and documented, and the floating text
  of the old path is refused (`SQLITE_FLOAT_RANGE`) instead of becoming 0.0.

## One Duration constructor (#1018, owner decision on #1005, 2026-11-23)

- Replaced by #1930 for how a duration is written; unit factories and wrapper objects stay out.

- `Duration(seconds is rat)` is the only constructor of `time/duration`
  Duration: exact seconds, a whole number of nanoseconds or `InvalidDuration`,
  no rounding, no implicit int → rat. `Duration(value:, unit:)`, the seven unit
  constructors and `DurationUnit` are gone; do not bring back unit factories or
  wrapper objects (owner). Other units are arithmetic at the call site:
  `(5 * 60).rat()`, `rat(250, 1000)`, `30.rat()`.
- Migration wrote units out as that arithmetic, keeping the unit visible
  (`(15 * 60).rat()`, not `900.rat()`); `value * rat(1, 1000)` where the value
  was already a rat. The printed form `Duration(origin: 2)` (test failure text)
  is the field, not a constructor call, and stays.

## One overload identity (#1005, owner decision 2026-11-23)

- An overload is name + parameter count + resolved parameter types + variadic
  shape, for actions, role signatures, fakes and constructors; a shorthand
  constructor's types are its fields' (declared or inferred), so the check runs
  after field inference. Names, results, async, hidden, successor do not count.
- Reported once at the later declaration with a note at the first, as module
  duplicates already were (no separate note kind in diagnostics).
- The six system type names are reserved for every nominal declaration and type
  parameter; binding names stay free.

## dce after fold (#1006, 2026-11-23)

- A separate, switchable pass (`dce` in OKKAMA_IR_PASSES), not a widened `undef`:
  it drops only unread `const` (and `undef`), renumbering values as `undef` does.
  Listing tests that check lowering use the values they inspect.

## Length limit: pre-check, not catch_unwind (#1033, 2026-11-26)

- A direct helper of machine code that can build a value past the header length
  (2^32 − 1 bytes or elements) checks `heap::passes_length_limit` first and fails
  the program, as `+` and `join` do; `heap::length` stays the panic of last resort,
  caught only by `rt_exec` and `rt_native`. No `catch_unwind` per direct helper.
  Tests lower the limit per thread (`heap::MAX_LENGTH`, test builds only).

## A cut trace keeps its tail (#1034, 2026-11-26)

- A failure trace past `TRACE_LIMIT` keeps the innermost `TRACE_LIMIT − TRACE_TAIL`
  activations and a ring of the 4096 outermost; the omitted ones are between the
  two. The renderers keep their `Fn(&[Site])` shape: the joined trace is rendered
  and one line after it counts the middle, for the root and for every cause.

## Argon2 memory is the provider's (#1026, 2026-11-26)

- okkama-native never calls argon2's allocating entry points (`hash_password_into`,
  `PasswordHasher`, `PasswordVerifier`): they free the password-derived blocks
  unzeroed even with `zeroize`. `argon2_into` owns and zeroes them; PHC making and
  checking mirror the crate's code over it (tests compare with the crate).
- A crate whose `zeroize` feature a wrapper does not forward gets a direct
  dependency only to enable it (`ed25519` for `KeypairBytes`).

## Single backticks and formatting (#1811, 2026-12-31)

- Keep expression tokens in their source file. The parser uses an unspellable
  call so the ordinary visitors traverse expressions in their lexical scope.
  Each value uses the conversion of a variadic string argument. Format before
  evaluating the next value. Width counts Unicode scalar values, precision
  rounds ties to even, and Decimal keeps its canonical base-ten representation.
- SPB 22 belongs to develop's `int.div`. The main-based feature uses 23 for
  `str.fn format`. Use a distinct version for the union of both instruction sets.
- If hosted macOS capacity runs out, recheck and retry the cancelled job about
  once an hour (owner, LLM-GUIDE §1.1).

## Every new opcode bumps SPB (#1061, 2026-11-26)

- `codec::VERSION` changes with every new instruction, operation-enum code or
  operand list, not only with encoding changes: a runtime that cannot run a file
  refuses it by version. A test pins (VERSION, instruction-set fingerprint); when
  it fails, bump the version and record the new pair.
- SPB 17 was Champ's format (retired, #911) and is skipped: SPB 16 → 18.
  The assembly text version stays equal to the SPB version.

## Model lookups the printer uses are fallible (#1064, 2026-11-26)

- `Role::slot_name` returns `Option`, like the other lookups by index (`Module::role`, fields, enum cases): the
  printer must print a damaged module (#1003), so it never indexes; only code after `ir::verify` may unwrap.

## `^C` passes for `C` only on unwind edges (#1063, 2026-11-26)

- The cleanup relaxation of OIR edge types (`^C` and `C` compatible) is for `block.unwind` targets only. The
  handler of `catch` and the `found` target of lookups also fill an implicit last parameter but are normal
  paths: a successor keeps its type there and its obligation is followed into the parameter.

## `blade new` writes only what it creates (#1039, 2026-11-26)

- An existing `NAME` (any file or directory) is refused, like `cargo new`; an existing empty directory too.
  The name must pass `manifest::check_package_name`; the default output has one definition,
  `project::default_output`.

## A shift does not close type arguments (#1032, 2026-11-26)

- `Name<…>` (#1004) is a type only when its closing `>` is a whole `>` token or the second half of a
  `>>`/`>>>` that a nested type closes too; a type closed by the first half of a shift would leave the
  other `>` comparing a type value, so the comparison reading wins (`Count < a >> 2` = `Count < (a >> 2)`).
  `>=` is not treated so: neither reading of `Count < a >= 2` is valid.

## undef stubs are checked by the SPB verifier (#1069, 2026-11-26)

- A read of an `undef` stub is refused by the verifier, not checked by Sparrow: the JIT trusts the verifier's
  initialization proof ("Registers start unbound; the verifier proves defined use", jit.rs), and a check at
  every dereference would tax every program. The rule covers the compiler's two shapes, a constructor field
  bound on some arms and a `for` in value position: a `bool` guard false wherever the stub may remain, read by
  `br`. `obj.new`/`obj.init` may store stubs (a constructor whose `self` escapes early, #271, needs it: std/http
  breaks otherwise), so the heap is outside the rule.

## The register check refuses early writes (#1043, 2026-11-26)

- An instruction's result and a terminator's edge value (the found value of `arr.lookup`/`map.lookup`, the
  value `catch` gives its handler: the target's parameters beyond the edge's arguments) may be written before
  the operands are read, so `codegen::sparrow::check` refuses either in the register of an operand of the same
  instruction or terminator. This is the allocator's conservative rule (#1007), now checked independently of
  it; the JIT happens to write the found value after the edge moves, and the rule does not rely on that.
- `TermKind::targets`/`targets_mut` and `operands`/`operands_mut` come from one macro each, as `InstKind`'s
  operands (#1006).
- The current IR is OIR-2 in names and in its text (`oir 2 high`); "OIR-1 §N" stays where it cites a section
  of the OIR-1 specification (`okkama-docs/docs/compiler/OIR-1.md`), whose numbering the code still follows.

## One adopt for an awaited result; strict `--passes` (#1044, 2026-11-26)

- The result of `await.take`, tracked as it is taken, then adopted by its binding: the adopt replaces the track
  (`FnBuilder::adopt_tracked_await`), and the take-extraction pass emits neither track nor adopt when the
  binding adopts right after (temporary or bound Future, #999). Track then adopt of one value in one region
  equals the adopt (`region_add` with `own` takes every identity the track would follow). Call results bound
  by `let` (`call`, `region.track`, `region.adopt`) are left as they are: not in #1044's scope.
- `okkama ir --passes` refuses a name that selects nothing (usage error, as `--after`), through
  `lowering::unknown_passes`, the one list check; lowering warns once for `OKKAMA_IR_PASSES` or a list
  selected through the library and names which.

## Blade rebuilds by content, locks local paths from the project (#1040, 2026-11-26)

- `blade run` decides by a stamp beside the output (`OUTPUT.blade-stamp`): SHA-256 of the input set (`.ok`
  files outside the output's directory and hidden directories, `blade.toml`, `blade.lock`; each by path and
  bytes) and of the output the build wrote. No modification times: a deleted file or an older copy must
  rebuild, and hashing a project's sources each run is cheap next to a build.
- A `path` dependency is `path+<dir relative to the project root>` in `blade.lock` (canonical directories, `/`
  separators); an absolute lock is not translated (pre-beta, no shims): `blade update NAME` rewrites it.
- `blade install` is removed (pre-beta); local directories are declared by hand in `[dependencies]`.

## Blade's stamp covers the toolchain (#1080, 2026-11-27, no owner comment: own design)

- The toolchain is what the `okkama` Blade runs says in `okkama env` (version line, `binary`, `std`); Blade
  does not resolve std itself (`OKKAMA_STDLIB_DIR`, install root, repository ancestors stay in one place,
  okkama-cli `stdlib_dir`). The stamp records the version line and SHA-256 of the binary and of the std tree
  (every non-hidden file by tree path and digest), by content only: the same std or binary at another path
  reuses the output (an SPB holds no std paths).
- Stamp format `blade-stamp 2` as the first line; up to date only on an exact match, so a stamp of another
  format (#1040's `inputs`/`output` alone) rebuilds once. No compatibility reading of old stamps (pre-beta).
- Digests cached per file in `OUTPUT.blade-cache`, keyed by (path, size, mtime) plus on Unix (dev, inode,
  ctime): ctime cannot be set back, so a `cp -p` or a restored mtime still rereads. The key decides only
  whether to reread, never whether to build; a file younger than 2 s is not remembered (racy-clean, as git).
  Measured: uncached hashing ~29 ms per no-op run (22.6 MB binary, 7 MB std), cached ~1 ms, so the cache is
  needed; per output beside the stamp (no global cache dir).
- `okkama env` (~3.7 ms to start) runs while Blade fingerprints the project, and the std the cache last saw
  is listed on a thread meanwhile, used only if `okkama env` names the same directory. The remaining +~4 ms
  per no-op run is the price of asking `okkama` itself; caching its answer would duplicate std resolution.

## Blade's stamp covers import directories and build variables (#1087, 2026-11-27, own design)

- `okkama env` stays the one place: it names each `OKKAMA_IMPORT_DIRS` directory (`import`, search order, the
  same split as the loader through `import_dirs`) and each set variable of `lowering::BUILD_ENVIRONMENT`
  (`build NAME="VALUE"`, the raw value Debug-quoted so it is one line). Blade does not know the variable names.
- Build variables are those that change the SPB: `OKKAMA_IR_PASSES`, `OKKAMA_OWNERSHIP_PROTOTYPE`. Checks,
  reports, profiles and dumps (`OKKAMA_VERIFY_OWNERSHIP`, `OKKAMA_CHECK_REGISTERS`, `OKKAMA_PROFILE_REGISTERS`,
  `OKKAMA_OWNERSHIP_REPORT`, `OKKAMA_DUMP_INVALID_IR`) and runtime or diagnostic switches outside the compiler
  (`OKKAMA_TRACE`, `OKKAMA_DEV*`, `OKKAMA_ARRAYS`, `OKKAMA_MAPS`, `OKKAMA_ICU_LIBDIR`) are not: a check may fail a
  build but never changes what a passing one writes. `build_environment_tests` fails on an unclassified literal.
- An import directory counts by content and position (`import` lines in order, `missing` for an absent one);
  with no import directory and no build variable the stamp text is #1080's, so outputs stamped by #1080 stay
  valid. `okkama env` runs in the project root, where `okkama build` runs, and Blade joins relative paths to it.
- Cache format `blade-cache 2`: `tree` lines for every tree listed (std, then imports), all listed on one thread
  while `okkama env` starts.

## `unreachable` compiles as a trap (#1072, 2026-11-27)

- `unreachable` stays in SPB (opcode 145, verifier and codegen unchanged): Sparrow compiles it as
  `trap unreachable` would, a program error "Unreachable code reached" that a handler catches, so a verified
  function holding it runs. Dropping it from the instruction set would be an SPB version bump for nothing.

## Closures of any width (#1074, 2026-11-27)

- Supported rather than refused: a verifier limit would have been the only width limit of SPB (static calls
  take any number of parameters), and an Okkama lambda of 9 parameters would have failed in the verifier at
  compile time. Rust's calls of compiled code (`jit::invoke`, used by the closure helper, `run_function_with`
  and intrinsic calls) take up to 8 words through named signatures; a wider one goes through `Jit::spread`, a
  Cranelift adapter per arity that loads the words and calls the code. It holds no value across the call and
  is not in `ranges`, so the collector passes over its frame as over a Rust one. Machine code calls a wide
  closure directly, as a narrow one (the `args + captures > 8` cut is gone).

## A stub in an object field is checked where it is read (#1076, 2026-11-27)

- The verifier keeps letting `obj.new`/`obj.init` store an `undef` stub (early `self`, #271); Sparrow checks
  the reads instead. `Program::stub_fields` (okkama-sparrow/src/verify.rs) lists per object type the fields
  some `obj.new`/`obj.init` may store a stub in: flow-insensitive over `undef`, `move`, edge and handler moves,
  so a superset of what the initialization analysis lets through; per type, since `obj.next` copies fields
  within one type and `variant.of` keeps the descriptor. `Loaded::new` computes it once (functions without
  `undef` are skipped: 10 ms over 1245 corpus programs, 0.7% of their verification).
- Only reads of those fields pay: `obj.get`, `variant.get`, and a #541 accessor of such a field stays a call.
  A session runtime checks every field (`Loaded::check_every_field`), since an extension may store a stub in
  a published field whose readers are compiled already.
- The stub of a `bool` field reads as `true`; any other stub fails the program ("Field `x` of `T` is read
  before it is bound", catchable). The compiler's construction check (`ObjPending`, #271) reads an unbound
  `$pending` as "still under construction" and relies on that; it is the one compiled read of a stub.
- Rust helpers that walk fields take a stub (`word::unbound(repr)`) as unbound: equality refuses it (as
  before), test output prints `null` (as before), the collector and ownership walks skip non-pointers (as
  before); map keys refuse it, `data_items` refuses to box it, `data_kind`/`data_dump` read it as undefined.

## Fuzz harness contracts (#1088, #1089, #1050, lead, 2026-11-27)

- The module of a runtime intrinsic is user input: any source may say `module async/barrier`. Lowering checks
  the shape the runtime needs where it lowers the intrinsic (`lowering/intrinsics.rs`, `Site::refuse`) and
  reports a semantic error at its declaration. The runtime keeps checking layouts at load (`sparrow-core`
  `contracts.rs`). Nothing in analysis duplicates the check.
- Unlinked OIR is valid OIR: `lower_program` keeps imports unresolved (§2.1), the verifier accepts them, and
  codegen refuses them. A harness that runs code links first (`fuzz/fuzz_targets/support/linking.rs`). Only
  `lower_linked*` output is a program.
- The fuzz coverage replay runs with the same ASan options as `cargo fuzz run` (`detect_odr_violation=0`).
  The SQLite `aiOff` report is a false positive: two identical internal-linkage tables at one address. It is
  not a duplicate link.
- The exec target links against the repository's std tree (#1091, 2026-11-27): one parse per module and
  process, plain std names only, budgets unchanged, no host natives (`Limits.natives = Some([])`).
- An intrinsic's thrown error is the object of its case's own payload (#290), and its fields are exactly
  what the runtime raises, in count and kinds (#1090, 2026-11-27). The `[$tag, payload arrays]` layout is
  not a thrown error any more.
- Every tracked `test_*.py` runs in CI through `tools/test-python.sh` (#1092, 2026-11-27). A tool test
  needs no toolchain, Docker or network.
- A native whose canonical symbol (`module@major::name/arity`) is in the ABI table must have the table's
  signature, or lowering refuses it at the declaration (#1098, 2026-11-27). A symbol outside the table
  compiles, and the runtime refuses it, as the SPB verifier does.
- A fuzz finding's input is kept in `okkama-rs/fuzz/regressions/<target>/`. `run.sh` adds it to the corpus,
  and a test replays the target's logic on it.

## The playground's compiler in wasm (#1078, 2026-11-27, owner-approved ticket; design by the implementer)

- **okkama-runtime-core has a default feature `native`**: the modules `native`, `host` and `data` and every
  dependency only they use (okkama-native with aws-lc and getrandom, libc, the C zstd, Brotli, miniz,
  unicode-normalization/-segmentation, md-5, sha1). okkama-compiler depends on it with `default-features =
  false`: it uses only `Value`, `IntValue`, `heap` (arrays, map keys), `ops`, `integer` and `float` (constant
  folding and value types), and no compiler code reached the gated modules. Cutting the dependency instead
  would have moved the value types out of the crate the runtime shares them from (two copies of one rule).
  Every runtime (sparrow-core, okkama-cli) keeps the default, so a native build unifies to the same features and
  compiles the same crate: corpus SPB byte-identical (std -t 499, t/ 51, examples 264, okkama-rs/examples 13,
  Bible 181, conformance 541: 1549 built programs), check/fmt output identical on all 2220 files.
- **`okkama_compiler::commands`** is the one place that renders what check, fmt, tokens, ast, ir and build
  report (`Finding`: file, span, severity, kind, message and the printed text; `Report`: findings and the whole
  text), including the missing-docs gate, the two-profile check of #649, the merge of their findings, pass
  selection (`passes_named`, `passes_after`), the parse of a found import (`commands::module`) and the editor's
  two-pass inspection (`commands::inspect`). okkama-cli, its OCS adapter and okkama-wasm call it; the CLI keeps
  only files, flags and exit codes. Nothing in it reads a file or the environment: sources come from the
  caller, imports from the `ModuleLoader` it passes (a factory taking the test mode).
- **The playground's loader** (`okkama-wasm` `Loader`) follows the CLI's search order without Blade packages:
  a std file looks in std, then beside itself; any other file beside itself, then in the import directories,
  then in std; a module never imports itself. Files are the bundled std under `std/` plus what the page sets
  (`setFiles`). The CLI's `FileLoader` stays in the CLI (it needs the file system and blade.toml).
- **The std is embedded** by `okkama-wasm/build.rs` (`include_str!` of every `std/**/*.ok`, unchanged, so
  positions in std match the CLI): 499 files, 5.97 MB of the 9.6 MB wasm.
- **API**: each export takes one JSON request and returns one JSON response. Commands answer `{ok, code,
  stdout, stderr, diagnostics}` with `stdout`/`stderr`/`code` exactly the CLI's; a diagnostic is `{file,
  severity, kind, message, text, span: {start, end} (bytes) | null, range: {start, end: {line, character}}
  (zero-based, UTF-16) | null}`. Requests: `{source, path = "main.ok", tests?}` for check/ir/spa, plus
  `passes`/`after` (ir), `format` (tokens: text|json; ast: tree|json), `mode`, `spans`, `pruneTests` (ast);
  `{source, path, line, character, trigger?}` for hover → `{hover: {markdown, range} | null}`, definition →
  `{definition: {path, range} | null}`, signature → `{signature: {label, parameters, active} | null}`,
  complete → `{items: [{label, kind, detail, documentation, insert, snippet}]}` (kind: method, field,
  variable, object, role, enum, enumMember, function, keyword, module, argument, folder), in the order to show
  them. The IDE calls answer from the last inspection of the file that parsed (since #1128: the last analysed one,
  `ide::Answering`), as the language server does
  (recorded by each IDE call; the server records one per change). `version()` → `{version, stdModules,
  stdBytes, passes}`, `passes` the IR passes in order (`lowering::PASSES`, #1118). `lastPanic()` → `{panic:
  {message, location: "file:line:column" | null} | null}`: the last call's panic (each call clears it; the
  hook is installed by the first call), read from the trapped instance before the page starts a new one.
- **`std.…` completion reads a `StdTree`** (#1115, 2026-11-27): `key`, `modules`, `stamp`, `entries`, `source`
  (the stored text the stamp describes) and `unsaved` (an editor's text, applied on top of the cached index and
  never cached). `ide::DiskStd` is the language server's std directory (stamp: each file's length and mtime;
  native only); okkama-wasm's `BundledStd` is the embedded std, a constant stamp, with the page's files under
  `std/` as unsaved texts. The wasm sorts the items as the editor shows the server's (`sortText` = deep, label).
  The parity test compares them with `okkama lsp`'s, item by item.
- **The compiler's only host calls are in `host.rs`** (#1116, 2026-11-27): `host::Clock` (the
  `OKKAMA_PROFILE_REGISTERS` timings; zero on wasm32) and `host::dev_output` (`OKKAMA_DUMP_INVALID_IR`,
  `OKKAMA_OWNERSHIP_REPORT`; dropped on wasm32). `ide/std_disk.rs` is native only. File identity is the
  loader's (`ModuleLoader::identity`, default the name; the CLI canonicalizes). okkama-devtrace treats wasm32
  like `okkama_release`. `host::tests` greps every other source file (comments and the trailing test module
  excluded) for file-system, clock and process calls.
- **How diagnostics name files** (#1119, 2026-11-27): a file the user named keeps the user's spelling; a file
  found through an import is named relative to the current directory when it is under it, and by its canonical
  path otherwise (`source::display_name(found, base)`, lexical). The CLI's `FileLoader` names loaded modules so
  (`LoadedModule::id` stays canonical; `commands::module(id, name, …)`), and run-time traces use the same
  function. The language server keeps whole names (they are URIs) and names a relayed import error from the
  checked file's directory. `okkama man` keeps whole names in its loader (the export records them) and names
  its warnings by the rule. The playground's names are the page's, relative to its root, its current directory.
  The parity test runs the CLI in the repository root on relative paths against a page-like workspace (`std/`,
  root-relative names), unnormalized, with imported files' diagnostics in the sample.
- **The playground page is published with the release** (2026-11-27), like the /man/ reference: the site repo
  (okkama-site, `playground/`) is rebuilt per release by `playground/tools/build.sh CHECKOUT [WASM_BINDGEN]`
  (wasm, wasm-bindgen of Cargo.lock's version, `pkg/manifest.json`, `examples.json`).
- **Parity is a test of the CLI binary** (`okkama-cli/tests/playground.rs`): `okkama check`, `fmt` and `ir`
  against `Workspace::check`/`fmt`/`ir`, and `spa` against the disassembly of `okkama build`'s SPB, on t/, the Bible's rejected examples, six std modules and the fixtures of
  `tests/playground/` (a warning, a module shadowing std, an imported fake), byte for byte with the exit code.

## Sparrow's interpreter, synchronous part (#1120, 2026-11-27; design Fable, `okkama-docs/runtime/sparrow-interpreter-1079.md`; implementer's choices where it leaves room)

- **The helpers are called as they are; `rt_exec` is not split.** The interpreter calls the `extern "C"` helpers
  (`ops::rt_exec`, `failures::rt_failure_op`, `rt_native`, `rt_intrinsic`, `rt_future_new`, …) directly, with the
  instruction's uses gathered from its registers into a stack buffer in visit order (the plan keeps the use list
  per instruction, as the JIT keeps `operands`). `execute` and `Operands` are untouched: no second access path,
  no second monomorphisation, the JIT's `rt_exec` source byte for byte as before (the design's split was for a
  generic register-file access; a copy of a few words per generic instruction costs less than the risk).
- **The mode lives in `Runtime`, not in `Loaded`.** Synchronous roots read every register by kind and do not
  depend on the pointer-free proofs; #1122 moves the choice to load time when async frame layouts need the
  proofs off.
- **Refusal at the moment of need.** A failure at an instruction an active handler covers, a `catch`, and an
  async body (`Runtime::resume`, the suspending instructions) stop the run (status FATAL) with "`symbol:pc`: … is
  not supported by the interpreter yet (#1121/#1122)". A program with handlers that never fails runs. No
  refusal at load.
- **Regions and resources already run.** The `failure_or_region` family (regions, `resource.unwind`,
  `fail.*`, `raise`, `panic`, `role.narrow`) goes through `rt_failure_op`, `resource.pin`/`leave` through
  their helpers: they need no handler, and a destroy is the seam's re-entry. #1121 keeps handlers, `catch`,
  unwinding through them and the differential test.
- **Own branches only where the JIT has no helper.** Every `program::generic` instruction runs `rt_exec`, also
  where the JIT has an inline fast path (the PLAIN reference); the 48 own branches follow the emitter (small
  integers inline, else `rt_int`/`rt_int_order`; a non-finite float through `rt_float`; allocation from the free
  list, else `rt_allocate`; `rt_created` where the type can reach a destroy; the stub check of #1076). A call of
  an accessor or of a small callee is an activation: the JIT's #541 and #926 shortcuts change no step, failure
  or trace.
- **Limits.** The register stack takes at most the run's stack bytes (1 GiB; under a memory budget the capped
  stack, `stack_capped` making it "out of memory"); a re-entry from Rust checks the Rust stack against
  `Ctx.stack_limit`, as the JIT's prologue checks SP. No re-entry counter yet: the design gives it to the async part (#1122).
- **Shared code moved out of `jit.rs`.** `program.rs`: `generic`, `failure_or_region`, `suspends`,
  `dispatch_table`, `role_slot_is_async`; `texts.rs`: the four emitter texts. Moves only, no change in the JIT.

## Sparrow's interpreter: handlers and the differential test (#1121, 2026-11-27; design Fable; implementer's choices)

- **Unwinding mirrors `check`.** For each activation from the innermost: record (`rt_trace`, keyed by its
  register file), then take the first handler whose range covers the instruction (ranges end before `end`, as
  the JIT reads them); FATAL and EXHAUSTED pass every handler. The handler's edge is a step when it goes back,
  its moves read before they write, the failure goes into the handler register last; `ctx.failure` keeps the
  failure, as in the JIT.
- **One observation API, not a second runner.** `sparrow_core::observe(Engine, bytes, arguments, limits)` is
  `run_described` with the engine chosen in the call (`Runtime::use_engine`, before anything runs) and both
  streams captured; the environment switch stays the way to choose it for a process.
- **Standard error has a sink.** `okkama_runtime_core::stdout::write_error` is the one way `stderr_write` writes;
  inside `capture_streams` it appends to the capture, otherwise it flushes standard output first, as before.
- **Coverage is dynamic.** A test-only recorder in the interpreter's loop collects the mnemonics a run executes;
  the coverage test runs every `.spa` with an entry of the SparrowBook, sparrow-core's tests, `tests/mnemonics`
  and sparrow-cli's handler programs on both engines and fails while a synchronous mnemonic is not executed.
  Templates that do not assemble on their own are skipped (their tests complete them). `fut.spawn` counts as
  async: spawning runs a body (#1122).
- **The differential samples are fixed lists**, not the whole corpora (CI time, debug profile included): t/
  base, op and lang; sixteen examples whose output depends on the program alone; every single-file conformance
  case expecting a run-time failure that builds (at least 50). Whole corpora stay #1123's (`sparrow-interp`
  configurations).

## The interpreter in the test runs (#1123, 2026-11-27; design Fable §6.2–6.3; implementer's choices)

- **One exceptions file for every runner.** `okkama-rs/tools/engines/interp-exceptions.txt`, read by
  `differ.py`, `tools/t/run.py` and (through `differ.py ocs`) the Wave and the gate. Selectors: `refusal:` (the
  interpreter's own refusal), `both:` (both outputs contain it, statuses equal), `either:`, `jit:`, `path:`; each
  line names a ticket or §6.3, or the file does not load. The fuzz `exec` differential mode keeps the same four
  rules in Rust (`linking::differ`), with no file reader in the fuzz target.
- **A memory budget is `either`, not `both`.** The interpreter's register stack is allocated memory and the JIT's
  machine stack is not, so a deep recursion under the fuzz budgets stops on steps under the JIT and on memory
  under the interpreter (found by the differential test). §6.3 lists the moment of memory exhaustion as a known
  divergence; the exception follows it, for either side.
- **Report-only first.** The Wave's `sparrow-interp` matrix branch has `continue-on-error`, the gate's step
  records `informative`; both become blocking after the first green run (design decision 11). The JIT's
  branch is unchanged: `SPARROW_CORE_INTERPRET` is empty there, which the switch rule reads as off.
- **The interpreter's t/ run compares with the JIT in one invocation** (`--configs sparrow,sparrow-interp,
  sparrow-interp-gc-stress`): t/run.py already requires one TAP stream of all configurations. The GC-stress
  interpreter gets four times the timeout (#1120's 105 s file); ten since #1122's follow-up: on the Wave's debug
  adapter t/gen/persistence/04 needs 121 s locally (JIT under stress 57 s) and ran out of 240 s on CI at 520 of
  618 checks; with slow runners (x1.86, #843) 600 s. Chosen over a subset: the branch is blocking and should
  see the whole suite; only a hang waits the full timeout.
- **An extension of an interpreter's session loads as the session did (#1122 follow-up).** `Runtime::extend`
  drops the pointer-free proofs of the new `Loaded` when the runtime has an interpreter, before the prefix
  checks: otherwise every published function's metadata and frame layout differ and every extension is refused.
- **The seeded JIT defect needs no reference build.** The mutated build's interpreter does not run the emitter's
  code, so `okgen.py --engines sparrow,sparrow-interp` on that one build finds it; the existing shared-helper
  mutant keeps its unmutated reference.

## Sparrow without the JIT and the host, wasm32-clean (#1124, 2026-11-27; design Fable §7, §4.2; implementer's choices where it leaves room)

- **Features, as the design's §7.1.** sparrow-core `default = ["jit", "host"]`; okkama-runtime-core's `native`
  (still the default) is `providers + host + zstd + brotli + crypto`; okkama-native `aws-lc` (default). Every
  binary and every other crate's tests build the defaults, so `cargo tree -e features` of okkama-cli and
  sparrow-cli changes only by the new feature names of these three crates (every external crate's version and
  features identical). `jit` or `host` on wasm32 is a `compile_error!` that names `--no-default-features`.
- **sparrow-core depends on runtime-core `providers + crypto` and on okkama-native without `aws-lc`
  unconditionally; `host` adds the rest.** RustCrypto digests, HMAC, HKDF, AEAD, ECC and argon2 stay in the
  no-host build (sparrow-core's own `native_crypto`/`native_secret`/digest handles use them); what the playground
  allows is the profile's question (#1125, owner decision 6 of the design), not the build's. zstd (C) and Brotli
  are left out without the host; their formats are then refused as `unsupported` ("zstd is not available in this
  build"), not as unknown.
- **What `host` gates in sparrow-core** is the design's list, files and sockets, plus `native_glob`, `path_syntax`
  (path natives use the host's path rules) and the worker modules. `native_net` (numeric IP parse/format) and
  `native_postgres` (DataRow pages, no socket) are pure and stay: the design listed them with the host, but they
  touch no OS. `native_db`, `native_input` (stdin through `std::io`), `native_io` (the request machinery) stay.
  runtime-core's `native::idna` (public suffixes) serves only `x509`'s name checks and goes with it.
- **The bridge routes only what runtime-core provides.** `native_origin::handles` (the catch-all for synchronous
  natives) also requires `okkama_runtime_core::native::provides` without the host, so a native neither side has
  is unsupported (`--native-capabilities`, `natives::supported`) instead of routed to the bridge's refusal; with
  the host the condition is constant true. `origin_routes_match_the_runtime_core_providers` holds in both builds.
- **`Engine::Jit` exists only with `jit`** (#1121's `observe`/`Runtime::use_engine`): a build without the JIT
  cannot be asked for it.
- **Without `jit` every runtime interprets** (`Runtime::assemble`: `!cfg!(feature = "jit") ||
  SPARROW_CORE_INTERPRET`), `invoke`/`resume` call the interpreter directly, the collector's JIT branch is
  `unreachable!`, `frame_pointer!` is 0. The JIT path's `invoke`/`resume`/`*_cold` bodies are unchanged under
  `cfg(feature = "jit")`.
- **Process workers without the host behave as a runtime without a worker command** (`worker_absent.rs`; replaced
  by the emulation of #1127, below): `bind`
  copies the action (`Runtime::closure_copy`, shared with `worker.rs`), a pool hands the plain action back, closing
  one is done, `spawn` refuses with `texts::NO_WORKER_COMMAND` (the text `worker.rs` gives without a command). The
  `WorkerBinding`/`WorkerPool` states exist only with the host.
- **The VM thread** stays natively without the host (deep recursion needs its 1 GiB); only the host session
  (`okkama_runtime_core::host::enter`) is the host's. On wasm32 the run takes the caller's stack.
- **`clock`.** `clock::Instant` is `std::time::Instant` natively (timers, statistics, JIT-path code unchanged)
  and a virtual timeline on wasm32: `now = installed source + skipped`, `skip_to(deadline)` never goes back, the
  wall clock is the source's wall clock at installation plus the timeline's progress. Without an installed source
  time stands still except for skips (a deterministic run). The embedder (#1125, sparrow-wasm) installs
  `Source { monotonic, wall }` as plain function pointers: sparrow-core has no wasm-bindgen. The time natives
  (`wall_clock`, `monotonic_clock`, `clock_domain`'s process number) read `clock`.
- **`io.rs`: one portable part, three waits.** The woken queue, requests, wakers and the firing of due timers are
  shared by `wait_external`; the wait is `wait_tokio` (host, the old body unchanged), `wait_sleeping` (native
  without the host: a condition variable the waker notifies holding its lock, woken by the earliest timer and the
  interrupt look) or `skipping` (wasm32: a fired waker needs no wait; else skip to the earliest timer; requests
  alone cannot progress there, so false and "no task can make progress").
- **`sort_or_stop` under `panic = "abort"`** is a stable bottom-up merge sort over two copies whose comparison may
  stop it, the slice taking the result only when the sort completes; the unwinding version stays the native one.
  Both are tested natively (`sort_tests` run the same properties on each).
- **Budget arithmetic in `i64`**, not `isize` (`Runtime::memory_used`, `would_exceed`, `over_budget`,
  `rt_allocate`, `budget::Meter::used`, `Watch::grow`): identical on 64-bit targets.
- **`catch_unwind`** (`rt_native`, `rt_exec`'s panic guard) stays: under `panic = "abort"` a panic is a trap, and
  the page gets its text from a panic hook (#1125).
- **Recursion over value depth (audit, design §7.2).** Unbounded by value depth: `Runtime::is_key`/`key` and
  `Key::cmp_other`/`data_bytes`/its drop (`ops.rs`, nested value-object map keys). Bounded: the regex parser
  (nesting ≤ 256), `data_dump` (depth 64), test-report `show` (`SHOWN_DEPTH`); iterative: `equal`, JSON, marking.
  v1 keeps the trap (design); the keys' rewrite is a ticket.
- **Tests without the JIT.** Tests that need an async body or a failure handler carry
  `cfg_attr(not(feature = "jit"), ignore = "#1122 …"/"#1121, #1122 …")`; the JIT's own tests (`jit/`,
  `ready_callees`, compile limits) are `cfg(feature = "jit")`; `interp_tests::engines` compares the interpreter
  with itself under GC stress when there is no JIT.

## The polling of a runtime is fixed at its first run (#1129, 2026-11-27, lead decision)

- **Read at the same moment, not recompile.** Whether code polls the fuel cell is fixed when a runtime first runs
  (`Budget::polled`, set in `start_budget`): the JIT compiles it into every function, the interpreter and the
  sorting intrinsics read `Runtime::polled`. A later run whose budgets would turn polling on or off is refused
  with a message; the values of the budgets may change. Recompiling was rejected: compiled code embeds published
  addresses (ready callees, dispatch tables), and dropping every function between a session's cells would lose
  what the session compiled for an embedding case no command line reaches. Before the first run `polled()`
  answers from the budgets as they are (a session's destroys at close, direct compiles in tests).
- **`toolchain.sh` fetches first.** A networked `cargo fetch --locked` on the registry volume runs before the
  offline build; with every crate present it passes without network. A failure names its step.

## Sparrow's interpreter: async bodies (#1122, 2026-11-27; design Fable §2.4, §6.4; implementer's choices)

- **An async activation is the base of its entry.** `interp::resume` pushes an activation whose registers are the
  frame's `REGISTERS` (no register-stack chunk); a suspension writes `RESUME = pc + 1`, leaves and answers
  pending; a resumption starts at `RESUME - 1`. Await-like instructions occur only in the async function itself, so
  no synchronous activation is ever above a suspension. Each resumption is a step (the JIT polls in every entry of
  the body).
- **Pointer-free off by mode.** `Loaded::without_pointer_free` runs when the runtime is assembled for the
  interpreter, and `Runtime::use_engine(Interpreter)` re-lays the heap's descriptors before anything ran.
- **Re-entry counter.** `Interp::depth` counts entries from Rust (`invoke`, `resume`); past `REENTRIES` (200 on
  wasm32, unbounded natively, where `Ctx.stack_limit` decides) the entry is a stack overflow.
- **§6.4 fixed in the JIT.** `rt_trace`'s rule is one record per activation; the JIT's `check` now passes an async
  body's heap frame (stable across resumptions) instead of its frame pointer; synchronous and inlined code keep the
  frame pointer (#926). Ticket filed for the record.
- **The interpreter's branches block.** With async running and every difference explained, the Wave's
  `sparrow-interp` matrix branch loses `continue-on-error` and the gate's interpreter step fails the gate.

## The playground's runtime (#1125, 2026-11-27; design Fable §5, §8 item 6; implementer's choices; owner's §9 answers taken as recommended, awaiting the owner)

- **Owner's decisions provisional.** §9 #4 (profile text "Native X is not available in the playground"), #6 (hashes
  and HMAC in; ECC, AEAD, RSA, X.509 out — ECC's RustCrypto code is still linked through okkama-native, the profile
  only names what has no provider), #7 (two modules, 2.0 MB gzip), #8 (workers refused:
  `Limits::permits_workers`, "Process workers are not available in the playground"), #9 (real clocks through
  `performance.now`/`Date.now`, real randomness through getrandom's `wasm_js`), #10 (5·10⁷ steps, 256 MiB
  `MemoryScope::Runtime`, 1 MiB output) are implemented as recommended and await the owner.
- **No `okkama run --profile playground` (#5).** The parity test calls the two crates' Rust functions (rlib), so the
  CLI surface was not needed; not built.
- **The profile is data beside `PURE`.** `Profile {name, groups, allowed, refused, budgets}`, checked first in
  `Limits::permits`; `allowed` names natives of refused groups the playground offers: `stdin_*` (the buffer) and
  natives that compute although their module sits in a group (`input_state`, net `ip_*`, postgres `pg_page*`,
  `timezone_local_*`, `system_platform/architecture/byte_order`). The consistency test (build without default
  features) requires offers ⇔ `natives::supported`. Reclassifying those natives in `Reach::classify` was left
  out: the companion catalogue of the compiler (#569 C7) agrees with the groups by test, so it is a compiler
  change; the profile does not depend on it.
- **CLDR out of the module.** Measured 2.80 MB gzip with the tables in; the five CLDR files are 0.94 MB of gzip
  that does not compress further. okkama-runtime-core feature `cldr` (in `native`) embeds them; without it
  `native::provide_cldr(file, gzip)` installs a family (checked: gzip, UTF-8, three-part records), and a table of a
  missing family fails `core.cldr`/`unavailable`. `requirements` lists all five files for any program declaring a
  CLDR native: which family it reads shows only when it runs. tzdb, Unicode, IDNA and PSL stay in.
- **Paths stay under `host`.** `host/path_syntax.rs` depends on `path_regex.rs` (fancy-regex) and serves the fs,
  glob, temporary and watch providers: not cheap to move, and the playground refuses fs anyway.
- **Output as pieces.** `stdout::with_sink` hands every write of both streams to a closure on the VM thread (after
  `capture`, before buffering); `run_embedded` marks each piece with nanoseconds since the run's start on
  `clock::Instant` and joins consecutive writes of one stream at the same moment. sparrow-wasm turns pieces into
  text holding back a character split between writes of one stream. Since #1134 the writes can stream instead (below).
- **Uncaught across modules.** sparrow-wasm describes the failure as JSON (`category`, `errorType`, `message`,
  stacks as runs `[function, pc, count]`, offsets, causes); okkama-wasm reads it back (`Uncaught::category_named`)
  and renders with the module of its last `build`. `main_outcome` is the CLI's 0..255 rule and report newline.
- **stdin.** `Heap::set_stdin` puts a `Cursor` in `Stdin`; `Stdin::read` reads it instead of the process's; after
  it, end of input. The playground always passes a buffer (empty without the field).
- **Streamed output (#1134).** `run(spb, request, sink?)`: with a sink (a JS function) every write is handed to it
  while the program runs, as one chunk's JSON text, and the answer's `output` is `[]`; without one the output comes
  back in the answer as before. One chunk per write, not batched: a run is one synchronous call, so neither the
  module nor the worker's JS can flush on a timer, and a chunk held back would be lost when the page stops the run
  (`worker.terminate()`); the output budget (1 MiB) bounds the number. sparrow-core: `Embedding::pieces`
  (`PieceSink`, called on the VM thread) instead of collecting. On wasm32 the sink sits in a thread-local for the
  call (`JsValue` is not `Send`); a sink that throws loses that chunk (`catch`), the run goes on. Natively
  `sparrow_wasm::run_streaming(spb, request, emit)` takes a closure and returns the answer as a `Value`.
- **Batches at the budget poll (#1136).** A streamed run joins a stream's consecutive writes into one chunk while
  they fall within a window of the first (default 16 ms of the run's timeline, `window` in the request; 0 is a chunk
  per write, kept for a page that wants every write) and within 64 KiB; the chunk goes when the next write does not
  join it, at the run's next budget poll (`stdout::tick`, called from `rt_poll`; the playground always polls, it has
  a step budget) and at the end. So no tail waits while the program computes: a poll comes every 65 536 steps.
  Measured in wasm (Node 26, release build, best of three):

  | slice (steps) | window | 60 000 lines: chunks | run | max wait | print-then-compute: "started" arrives |
  |---|---|---|---|---|---|
  | any | per write | 120 000 | 158–163 ms | 1.7–2.3 ms | 0.1–0.2 ms |
  | 4 096 | 16 ms | 162 | 51 ms | 0.9 ms | 0.2 ms |
  | 16 384 | 16 ms | 41 | 48 ms | 1.7 ms | 0.4 ms |
  | 65 536 | 4 ms | 21 | 48 ms | 4.3 ms | 1.4 ms |
  | 65 536 | 16 / 50 ms | 11 | 50 ms | 5.4–6.0 ms | 1.5 ms |

  The interpreter runs about 50 million steps a second there (the design guessed 4–10 million), so the default slice
  already bounds the wait to a few milliseconds: `SLICE_PLAYGROUND = SLICE` (65 536), now a field of the profile and
  of `Limits` (`Limits::slice`) so it can be tuned; 16 ms windows (one frame). A run that writes per write costs three
  times the time in messages alone. On Stop the page loses at most what was written since the last poll. The poll's
  tick is a thread-local look in `rt_poll`, which runs only under budgets (micro-benchmarks have none: no A/B).
- **A user's stop has its own text (#1136, wording awaiting the owner).** `version().profile.stopped` =
  `"Execution stopped\n"` for the Stop button; `interrupted` stays the watchdog's, as `--timeout`'s in the CLI.
- **The page's texts come from the runtime (#1134).** `version().profile.interrupted` is the line `okkama run`
  prints when interrupted (`Exhausted::Interrupted`), written by the page on Stop and on its watchdog;
  `profile.exhausted.{steps,memory,output}` are the budget lines (a run's own report carries them too).
- **Reachable natives (#1135).** `requirements` names the refused natives a run can reach (`sparrow_core::reach`)
  from the entry, or the tests of a test build; `declared` keeps the old list. The walk over-approximates: direct
  calls and closures, constants' inits, cap fields called, intrinsic helpers and objects, built objects (`obj.new`,
  `variant.new`, builtins) with their destroy, and a built object's implementation of a role method once that
  method can be called (a reached `call.role` of that role and slot, or `reach::RUNTIME_CALLS`: `Error.text` for an
  uncaught report, `size`/`item`/`order` from an intrinsic). A test counts the runtime's role-dispatch sites so a
  new one cannot slip past the list. CLDR `files` follow the reachable natives too. Measured: the Bible's refused
  examples 8→4, 16→12, 23→22 refused natives (others equal), the smoke test's file program 8→4; over examples/
  (315 programs) every run that stopped at a refusal (47) stopped at a named native.

- **Module tests in the playground (#1127).** `test(spb, request, sink?)` runs an SPB built with `tests: true` as
  `okkama run -t` does (`sparrow_core::run_tests_embedded`: the same `test_profile`, each test on its own runtime,
  here on the interpreter with `Limits::playground()` and the request's standard input given afresh to each test).
  The human report goes through the same receiver as the tests' output, through a `LineWriter` (the report is
  written in fragments; one chunk per line, not per fragment). Exit as the CLI's: 0 all passed, 1 a test failed, 4
  with `report` `okkama: …` when the tests cannot run. Not done in the playground: `okkama run -t`'s
  documentation examples (`ok - doctest …`, each a program of its own), name filters (the CLI filters the module
  before codegen), workers (`-j`). Parity: the Bible's 13 `-tests` examples and 25 std modules' tests (json, csv,
  diff, toml, plist, strings, crypto/hmac, crypto/kdf, digests, uuid, checksums …) byte for byte, doctest lines
  left out of the CLI's side.
- **Hashes, HMAC, HKDF, UUIDs, checksums (#1127, owner's §9 #6 still provisional).** Already in the profile since
  #1125 (`crypto`, `host_crypto`, `uuid`, `checksum` are pure, RustCrypto in wasm); now checked: a test that every
  native of those modules is offered, their std modules' tests in the parity test, a digests program
  (`okkama-cli/tests/playground/digests/main.ok`) compared with the CLI and run in wasm by the Node smoke test with
  the known values (SHA-256 "abc", HMAC-SHA256, HKDF, UUID 5 of example.com, CRC-32, Adler-32).
- **CLDR on demand** (design §8 item 8, first point) was done in #1125 (`provide`, `files`).
- **Left for the owner:** workers' emulation (§9 #8) and the resumable scheduler (§9 #3).

- **Workers emulated in the instance (#1127, owner's decision 8: emulation; decision 3: time stays
  fast-forward).** Without the host (`worker_emulated.rs`, and with it when `Runtime::emulated_workers`: the
  playground's embedding natively, `run_embedded`/`run_tests_embedded`), `worker.spawn` runs the worker at the spawn
  on a runtime of its own: a clone of the parent's `Loaded` (no second load), the parent's engine and budgets
  (each worker its own steps, memory and output, the same interrupt flag), empty standard input. Receiver fields
  and arguments cross by the process codec, moved to `worker_wire.rs` (so `spawn cannot transfer …` and every
  decoding rule are the same), the result back the same way; a failure comes back as the worker's report text;
  its stdout and stderr are captured and handed over when the parent takes the result, before it. The Future's
  driver waits one scheduler round at the spawn (as a process worker's reply comes after the parent goes on), so
  the parent's own writes after a spawn come first; a cancelled worker reports nothing. Nondeterminism of real
  workers resolved as one valid order: workers finish at their spawn, their outputs reach the parent in the order
  their drivers run (spawn order). Pools reuse nothing (every spawn is a fresh runtime). `system_cpu_count` is 1
  without the host (one processor runs the emulated workers in turn), offered by the profile, so `ParallelMapped`
  with its default bound runs. `permits_workers` no longer refuses under the profile; its text went. Differences
  from the CLI, recorded: a CLI worker runs without budgets (the playground's does, so a spinning worker ends
  with the budget's text as the parent's failure), a worker's stderr is written through `write_error` (ordered
  with stdout; the CLI writes the child's stderr directly). No Bible example uses workers (chapter 20 says its
  examples do not); the parity uses `okkama-cli/tests/playground/workers/` (two workers, output, failure, bound
  action, parallel map, a compile-time transfer refusal), all equal to the CLI's process workers.

### JSON shapes of the playground's runtime (sparrow-wasm; #1125, #1134, #1135, #1127)

- `run(spb, request, sink?)` → request `{stdin?: text, arguments?: [text], window?: ms}` (`window`, #1136: a
  stream's writes within it of the first are one chunk; 0 a chunk per write; default 16); answer
  `{exit: 0..255, output: [chunk], report: text | null, uncaught: Uncaught | null}`, or `{error}` for a request
  that is not JSON. A program that does not load: `exit` 1, `report` `"okkama: …\n"`. `report` is null when there
  is nothing to print (exit 0..255 from main), else the stderr text `okkama run` prints before the stack.
- chunk `{stream: "stdout" | "stderr", text, t}`: `t` nanoseconds since the run started on the run's timeline
  (wasm32: virtual, sleeps skipped). Without a sink, writes of one stream at the same `t` are joined.
- Uncaught `{category: "uncaught-error" | "runtime" | "panic" | "exhausted", errorType: text | null, message,
  trace: [[function, pc, count]], traceOmitted, traceOffset, causeTraces: [[offset, [[function, pc, count]],
  omitted]]}`: stacks as runs of equal consecutive sites. okkama-wasm `failureText({report, uncaught, cwd?})` →
  `{ok: true, text}`.
- `test(spb, request, sink?)` → request `{stdin?: text, seed?: 0..2^53-1, window?: ms}`; answer `{exit: 0 | 1 | 4, output:
  [chunk], report: text | null}` (`report` only with exit 4), or `{error}` for a request that is not JSON or a bad
  seed. With a sink, `output` is `[]`.
- `requirements(spb)` → `{refused: [symbol], declared: [symbol], files: [name]}` (symbols sorted), or `{error}`.
- `provide(name, gzipBytes)` → `{ok: true}` or `{error}`.
- `version()` → `{version, profile: {name, groups: [name], steps, memory, output, interrupted, stopped, exhausted:
  {steps, memory, output}}}`.
- `lastPanic()` → `{panic: {message, location} | null}`.

## Map keys walk their depth on their own stack (#1130, 2026-11-27, from the #1124 audit)

- **What is iterative.** `Runtime::is_key`/`key` (their object arms, `is_object_key`/`object_key`, `#[cold]`),
  `Key::cmp_other`'s object arm (`cmp_fields`: the open levels as slice pairs), `owned_bytes` and `data_bytes`
  (`owned_object_bytes` bottom-up, since each level divides by its own owners; `object_data_bytes` a plain sum)
  and the drop of nested keys. The scalar and string arms, `Key::cmp`'s inline fast path and every map entry
  layout are unchanged.
- **The drop.** `Key::Object` holds `Fields(Rc<[Key]>)` (same size as before) whose `Drop` returns at once when
  no field is an object key; otherwise the last owner moves each nested level's `Rc` out of its parent (leaving an
  empty slice) onto a list before the parent is freed, so no drop goes more than one level down.
- **Same results** are a test, not an argument: 300 keys of every kind, objects three deep and partly shared,
  compared pairwise and sized against the recursive definitions kept in the test (`ops/key_depth_tests.rs`); a
  100 000-deep key is checked, built, compared, sized and dropped on a 1 MiB thread, in both builds.

## Sparrow on 32-bit targets (#1131, 2026-11-27)

- **How it runs.** The suite of sparrow-core without default features is built for `i686-unknown-linux-musl`
  (static, linked by rust-lld with the target's self-contained musl, no C toolchain) and run on a 32-bit Linux:
  locally a `linux/386` alpine container (Docker's emulation on the arm64 Mac), on the Wave's x86_64 runner
  directly (`wasm` part). Locally it ran by module filters and one integration file at a time.
- **`STACK_BYTES` is 1 GiB on 64-bit targets and 128 MiB on 32-bit ones**: a 1 GiB reservation per VM thread left
  no room for a second run's thread in a 32-bit address space ("VM thread: Resource temporarily unavailable"). The
  interpreter's register stack takes the same bound (so 128 MiB on wasm32). Refused, it is halved (#1664).
- **Tests.** `length_tests`' past-4 GiB case exists only on 64-bit targets (a 32-bit `usize` has no such length).
- **A session on the interpreter** (`extend`) drops the pointer-free proofs of the extension's functions as
  `assemble`/`use_engine` drop its own (#1122); the published-metadata check refused every extension before. Found by
  this run; it fails natively without default features too.

## Pure natives are pure in both classifications (#1133, 2026-11-27)

- `input_state`, `net` (`ip_*` only) and `postgres` (`pg_page*` only) are pure modules in `budget::PURE` and the
  companion catalogue's `PURE`; `timezone_local_*` falls to `time_zone`'s pure; `system_platform`,
  `system_architecture`, `system_byte_order` are pure by name (`budget::SYSTEM_CONSTANTS`, the catalogue's
  `effect`), the rest of `runtime/system` stays Env (host name, CPUs, storage) or Random (`secure_*`). Effect counts
  of the catalogue: pure 275, stdio 3, host 264. The playground's `allowed` keeps only `stdin_*`.

## One rule for the inspection an editor's answer uses (#1128, 2026-11-27)

- **`Inspection::analysed`**: parsed, std paths desugared, the import graph loaded and analysis ran.
  **`ide::Answering`** keeps the last analysed inspection and its text; the language server records every
  inspection (each change) and okkama-wasm every IDE call's, and both answer hover, completion, definition and
  signature from it. A std path or import that does not resolve no longer costs the language server every symbol:
  the earlier answers stay, the new diagnostics are published. The outline is syntax: the current text's when it
  parses, else the answering one's.
- **Left as it is:** the playground inspects only at IDE calls, so a text that was analysed between two calls and
  never sent is not seen; with the rule above that changes an answer only when such a text differs in its symbols
  from both neighbours.
- `docs/OkkamaBible/build.py --check` no longer rewrites `examples/` out of the output: since #1119 the CLI names
  imported files relative to the current directory (249 examples, unchanged).

## Float fast paths without safepoints (#1105, 2026-11-27; owner approved lifting #537's caution for these conversions; audit Fable)

- The inline int→float and float→int conversions call no safepoint. A conversion adds nothing to the collection
  counter (`Heap::needs_collection`), so its safepoint only collected for its neighbours' work, and the same code
  without a conversion never had one (Fable's review: not every allocation path is a safepoint, e.g.
  `charge_external`, map-node growth and `[Allocates]`-only helpers, so "the allocation slow path is a safepoint"
  is not the argument). #537's "do not remove required safepoints" stays for anything that allocates or polls.
- `check`'s failure blocks are cold everywhere since #1107 stage 2 (first only inside slow paths, `Emit::cold`,
  removed then): cold is not inherited, and they sat in the hot layout between the fast path and its continuation. After the range proof float→int uses `fcvt_to_sint_sat` (a bare `fcvtzs`).
- Float `+ − × ÷` on finite operands: a non-finite result always fails (`scalar::float_binary`), so the JIT's slow
  path never returns. After its `check` the continuation is `trap(user 1)` (`FLOAT_SLOW_PATH_RETURNED`): reaching it
  is a broken invariant, not a program failure. Finiteness is `fcmp ord (x − x), (x − x)` (`Ordered`: one condition on x86-64).

## Scalar operations inline, shared path as the oracle (#1166 / #1106 stage 1, 2026-11-27; lead)

- Byte `& | ^ ~` are always inline (a byte is a raw u8 word). Byte shifts inline when the int count is
  tagged-small in 0..7; any other count goes to a cold slow path that always fails (`fail_generic`, trap 2 after it).
- `int.ushr`, `int.abs`, int `bits` rotations, reversal and swap are inline for tagged-small operands whose result is
  tagged-small again (`tag_if_small`); otherwise the shared path, so BigInt results and failure texts stay exact.
  `sign` of an int or float and `sqrt` of x ≥ 0 are inline; rat `sign` stays generic.
- Tests compare the inline build with `jit.plain` (every such instruction through rt_exec) on edge values, and
  assert the fast inputs never reach rt_exec (`exec <mnemonic>` stats).

## Shared empty and fieldless values (#1168 / #1106 stage 3, 2026-11-27; owner approved sharing; rules from Fable's review)

- One instance per runtime of: the empty array of each representation (and the packed byte array), the empty map
  of each (key Repr, value Repr), and the fieldless value of each shareable object type. The heap keeps them as
  roots (`Canonical`), made on first use; the JIT bakes their addresses as constants.
- Substitute only at the construction instructions (`obj.new`/`variant.new` with no fields, `arr.new []`,
  `map.new []`); never a map builder (`mbuilder.put` changes it) and never inside `allocate_payload`.
- Shareable type = no fields, no destroy, not builtin, not `held` (Atomic/Event cells are written in place and
  keyed by address), no traced layout slot, and not throwable: a rethrow is recognised by the thrown value's
  address (`failure_link`), so `throw Oops{}` inside a handler must be a fresh value.
- A session extension that turns a published descriptor unshareable is refused (`held` is recomputed on extend).
- `map.len` stays a checked helper (#537); the remaining cost of map-empty is that call.

## Cold blocks: rare paths only (#1107 stage 2, 2026-11-27; lead, from the audit's item B)

- Cold: `check`'s failure blocks, the allocation's free-list refill, compile on first call, array index outside,
  the BigInt paths of int arithmetic, comparison, bit operations and not/neg, the atomic intrinsics' closed path,
  and the failing slow paths of #1105/#1106. int-big did not move (+0.1%), so BigInt paths may stay cold.
- Not cold, because real data takes them often: equal-length string comparison, `StrLen` of non-ASCII text,
  structural `val.cmp` of objects.

## Explicit roots for synchronous functions: rejected (#1107 stage 1, 2026-11-27; lead, by the owner's rule on #1107)

- Fable's reconstruction: the audit's proxy numbers were `SPARROW_X_NORELOAD` + `SPARROW_X_COLD`. The cold half is in
  (stage 2: recursion −11.9%, method-call −8.1%).
- Prototype (Fable's scheme, first step): sync functions on `Roots` with words spilled before every call and
  reloaded after it, nothing stored at definitions, inlining off (`SPARROW_CORE_SYNC_ROOTS`, A/B in one binary,
  two layout seeds): baseline 2.13 → 2.00 ns (−6%), compare +12%, closure-call +17%, constructor +19%, role-call
  +50%, method-call +54%, recursion +65%; geomean +16% over 12 cells.
- The remaining gain on scalar loops (−6%) does not pay for the losses on calls, and the full scheme (store
  skipping, inlining with per-callee word maps, a live-across set per call) is a large change. By the owner's rule
  ("if explicit roots create excessive complexity or regressions, retain the existing stack-map mechanism"),
  synchronous functions keep Cranelift's stack maps. The patch is kept in
  okkama-docs/runtime/perf-audit-2026-11-27/1107-sync-roots-prototype.patch.

## Shared failure exits; stack maps spliced, not sorted (#1108, 2026-11-27; lead, owner approved the direction)

- `check` keeps its hot path (status load and branch); a failure goes through a two-instruction cold trampoline that
  passes the pc to one exit per (function, inlined activation, handler). The exit reloads the status, records the
  activation at that pc (`trace`), then goes to the handler or out. Handlers are chosen at compile time by pc, so
  pcs share an exit only when their handler (or its absence) is the same.
- Async bodies with explicit roots keep an exit per call: their stack maps report different words at each call.
- A function's code range overlaps no other's, so its maps are one sorted batch spliced in at their place; code
  addresses need not grow from function to function (`register_code`, tested with addresses in random order).

## An internal compiler error has one kind in check and build (#1143, 2026-11-27; lead — the ticket left it to the owner, no owner comment)

- `okkama check` and `okkama build` both say `internal compiler error: <text>` for a lowering invariant failure
  (`SemanticError::internal`, `Finding::semantic`): it is a compiler bug, not a semantic error of the program.
  Other kinds still differ between the two commands ("analysis limitation" vs "lowering error"); left as they are.

## Oracle tooling (#1144, 2026-11-27; an Opus agent's choices, accepted by the lead)

- The fuzz differential target embeds `okkama-rs/tools/engines/interp-exceptions.txt` (`include_str!`) and applies
  its `jit:`, `both:` and `either:` selectors as `differ.py` does; `path:` never applies to a fuzz input.
- The dead refusal text is gone everywhere; a run without the JIT is explained only by `path:` lines, and a
  `refusal:` line is rejected as an unknown selector.
- `differ.py run` exits 1 when a program differs and when nothing built; some programs unbuilt still pass.
- The interpreter test harness turns on emulated workers, so workers.spa's spawns run in-process.

## Playground positions (#1139, 2026-11-27; agent, accepted)

- Hover and definition take zero-based line/character in UTF-16 units against the text of the inspection that
  answers (the last analysed), as `okkama lsp` does; completion and signature help against the current source.

## Block parameters in the linearity check (#1138, 2026-11-27; agent, accepted by the lead)

- A branch moves every argument's ownership state into its parameter reading the state before the branch (all
  sources cleared, then all destinations set, so swaps keep their resources). A destination that may hold a FREE
  resource the branch does not pass on is refused: "%P takes a new value at the branch from block X to block Y
  while the one it holds may be in no region". One shape stays refused as on release/065 (a dominating value
  passed to the same parameter twice); lowering does not produce it.

## Worker failures (#1141, 2026-11-27; agent, accepted)

- A worker's run error crosses without its "RuntimeError: " prefix (`worker_wire::failure_text`), so the parent's
  report has it once; other report names (a panic's "Panic: …") are kept.

## Closure entries (#1110, 2026-11-27; design Fable, owner approved the direction)

- A closure's first word after the header is its entry (0: the general path); captures follow from offset 16. The
  layout declares the entry Raw, so tracing and the ownership walks skip it.
- Entry ABI `(ctx, a1..aA, closure)`: code of a function taking the arguments alone ignores the trailing closure
  (C calling conventions, caller cleanup), so its ordinary code is its entry; for c ≥ 1 captures a second
  compilation of the body reads them from the closure in its prologue. Its frames are the function's (traces,
  stack maps registered as any code).
- The entries a compiled function's `fn.closure` names are compiled right after it (`compile` drains
  `closure_requests`); the closure reads its slot when it is made, so no helper patches closures. Closures made
  by the interpreter, `rt_closure` or `closure_copy` keep 0. Not for async functions, natives or bodies over 400
  instructions.

## First-run compile (#1147, 2026-11-28; design Fable)

- Mixed mode (interpret first, JIT later) rejected: most compile time is in once-called functions with long loops,
  which need OSR. Cheap Cranelift settings rejected (single_pass, opt_level none: steady losses).
- Step 1 hygiene kept where measured: no-std frontend, exits by handler target, no status check after int
  add/sub/mul without budget/polling. Not kept: dropping the check after rt_compile (regalloc loss on a hot closure),
  direct branch edges (07-objects +32%: block layout), compile-context reuse (no gain). Lesson: measure the whole
  ladder, not only the programs a change aims at.
- Step 2 (done): background codegen with demand-driven speculation of static callees: emission stays on the VM
  thread, workers only run Context::compile, installation (definition order) only at a demand; a unit is stale when
  a lazy callee was published after its emission (then recompiled synchronously, keeping the synchronous code).
  Default on with 1 worker (2 measured no faster, +3 MB more peak footprint each); synchronous under stats, profile,
  dump, memory budget, polling, sessions.

## Safepoint fast path (#1175, 2026-11-28; owner put it in 0.6.7)

- The not-due check is inline at every allocating helper; the collection is a cold out-of-line function.
- The heap keeps a pointer to its thread's map-node counter cell (`pmap::memory_cell`): the heap never leaves its
  thread (the pointer makes it !Send; nothing needed it to be Send), and the cell has no destructor.

## Floats in small-int versions (#1178, 2026-11-28; owner returned the ticket to 0.6.7)

- #1113's small-int versions now admit float registers and float arithmetic/comparisons/constants. Float arithmetic
  has no effect, so the restart from the entry stays unobservable; a float failure fails the small version at the same
  instruction as the general one (no handlers in such functions). `Convert` stays out (its fast path tests an int tag,
  untagged in the small version).
- Why it mattered: the general version kept a cold helper call in the hot loop (the int counter's slow path), and
  register allocation spilled every float across it on every iteration.

## GC roots across calls in synchronous functions (#1151, 2026-11-28; design Fable)

- Synchronous functions keep Cranelift's frontend stack maps (not `Roots`): the naive move to explicit roots lost
  inlining, stored every definition and cleared every written register (02-calls +122%).
- The frontend's reloads after safepoints are needless for a non-moving collector. Vendored `cranelift-frontend`
  0.137.0 adds `set_stack_map_reloads(false)`: the slot is written at the definition and listed in stack maps as
  before; uses keep the SSA value. Policy: off in synchronous functions with a loop (it amortizes the callee-saved
  registers); functions without a loop keep reloading (02 ±0). A per-value rule (cold safepoints, live-count limits,
  closure bodies) was tried: counts and "not a closure" did not separate the 09 loser from the winners.
- Vendoring follows num-bigint's pattern: `[patch.crates-io]`, OKKAMA.md with the removal condition; re-apply at each
  Cranelift bump.

## Structure index known at birth (#1152, 2026-11-28; design Fable)

- No new ownership rule: the #906 index of a container is inherited when it can be derived instead of being built
  by the first walk. An array's index keeps child positions (ascending u32); a copied slice takes the part inside its
  range, rebased. The parent's index is complete for its elements, so the restriction is complete for the slice.
- Views (shared slices) do not inherit yet; planned next: an INERT header bit for "index empty" (no table entry, no
  watch), map.new/merge/concat inheritance, one `interesting(header)` predicate, and the JIT region-add test.

## Bounded string slices (#1176, 2026-11-28; Fable's review of #1149)

- A string version's storage is either a text buffer (BUFFER, grows) or a flat string (never written). `+` treats
  a SHARED string as a chain only when its storage is a buffer (`Heap::text_chain`); `text_buffer_write` asserts it.
- `substring` shares at ≥ 64 bytes when the piece keeps at most twice what it holds (flat length, or the buffer's
  room), the array rule (#249). Views point at the storage, never at another view. A piece of a buffer is just
  another version of it (it may continue the chain where it ends, as a branch may).

## One instruction for a chain of string `+` (#1177, 2026-11-28; owner: in the compiler, not the JIT)

- The ticket's JIT fusion of consecutive `str.concat` does nothing: the parts are computed between the concats
  (const, int→text, calls), 1 consecutive pair in ~20 per program. Fusing across them needs the parts kept as GC
  roots, which the SSA values of a lowering give for free: `a + b + c …` lowers to its parts, then one
  `str.concat_n` (two parts stay `str.concat`). Right-nested chains flatten too (associative; order kept).
- `concat_parts`: any part ≥ `TEXT_CHAIN_MIN` or in a text-buffer chain → the pairwise `concat_text` sequence
  (amortized appends unchanged); otherwise one flat allocation, APPENDED when all but the last part reach 256 B.
- Past 4 GiB the failure (pairwise text) comes after every part is evaluated, not between them: accepted.
- Opcode 164 shares SPB 19 with `builder.sized`: 19 is unreleased, so no second bump.

## Builders in the heap (#1171, 2026-11-28; owner: back into 0.6.7; design Fable on #1111)

- A builder is `heap::BUILDER` `[header|repr][length][capacity][buffer]`; the buffer is an ARRAY cell whose header
  says length 0 (a leaf: marked, not traced); the builder traces slots below its length. Builders stay linear in
  the IR, but the cell keeps one identity anyway: a push never changes the builder word.
- Not a BUFFER array (#246) as the builder itself: the header has no room for an exact capacity (6 bits, powers of
  two), and an exact capacity is what lets `builder.sized` finish in place.
- `finish` in place when `class_of(length + 1) == class_of(capacity + 1)`, or for large cells when at most an eighth
  is left; otherwise copy (memory of retained arrays stays exact). Spare buffers (≤ 16, ≤ 512 elements) live until
  the next collection, which clears the list before marking: they are no roots.
- `builder.sized` is a capacity hint, not a contract: a non-small or negative count is no hint, at most 4M
  elements up front. Only `map` uses it; `filter` sized by its source cost 10-app +5% (filters that keep little).
- Walkers treat BUILDER as they treated the Builder payload (may reach; no children; never summarized).
- #1150 follow-up: a large buffer (past the small classes) is a raw global allocation in `Heap::builder_large`,
  grown by realloc (only the growth counts toward a collection; no garbage per doubling) and shrunk at `finish` to
  its length, then owned by `large` as a boxed slice of exactly that layout. A small result of a large buffer is
  copied and the buffer freed at once; a dead builder's large buffer is freed by the sweep.

## 0.6.7 scope after the mid-release showcase (2026-11-28; owner)

- Showcase mid-0.6.7 against v0.6.6: cold −23%, steady −32% (okkama-docs/benchmarks/reports/2026-11-28-v0.6.7-mid).
- Background codegen keeps one worker by default; its ~3 MB of peak footprint is accepted (owner: a little memory
  for this speed-up is fine, the JVM takes far more).
- Back into 0.6.7: #1171 (builders as a heap kind; the rest of #1150 and part of #1153), #1151 (own root slots in
  the JIT instead of the frontend's spills), #1152 (steady ≤ 4 ms through a walk of the ownership graph on a move
  into a region; after #1151), #1176 and #1177 (from Hotfixes TBD). Designs by Fable, full-ladder A/B per step.
- 03-float (steady 2.7× Go and HotSpot) goes to #1178 in POSTPONED; not started.

## Vendored num-bigint (#1148, 2026-11-28; owner: vendor + upstream PR)

- num-bigint 0.4.8 lives in okkama-rs/vendor/num-bigint with a Rust-native change (`|` carries, 4-digit add
  step), not inline assembly, so it can go upstream as is; not a workspace member. Drop it when upstream has it.

## Sweep by page (#1114, 2026-11-28; owner: measured prototype; design Fable)

- Payloads and big integers live on owner pages; general pages never hold Rust state. Owner pages are swept
  eagerly (cleanup timing unchanged); only general pages may be taken back unread.
- Page liveness is a byte per 4 KiB granule over the pages' span, set by `mark_and_queue` (the only writer of
  MARK). Pages are not aligned: a granule shared with a neighbour or a large object only makes a page look live.
- Lazy sweep rejected (unmarking and counting live is the walk; owner pages must stay eager); a per-cell side
  bitmap deferred with the marking follow-up.
- Owner (2026-11-28): a little more memory for this speed is acceptable, unless something is plainly wrong.
- Bump lanes (step 3) rejected with numbers: allocating from a bump region before the free cells of partly live
  pages cost cycles (10-app +5.6%, 05-strings up to +6%) for +0.8% instructions; the free-list pop stays.

## Keys from outside the process take a keyed hash (#1103, 2026-11-28; owner: research first)

- Text or bytes that come from outside (DB column names, JSON members, headers) key std's RandomState
  (SipHash-1-3); FastHasher (unkeyed multiplicative) is for engine-assigned integers only and asserts so in debug.
- foldhash was 2–5× faster but claims no HashDoS resistance; ahash is not in the lock file; a seeded FastHasher
  keeps seed-independent collisions (zero padding, a bit-63/bit-4 differential). Security wins: the cost is
  nanoseconds once per result set.

## Small-int function versions (#1113, 2026-11-28; owner: a guarded prototype; #1107's spill prerequisite rejected)

- Only functions without effects get one: the instructions are int add/sub/mul/mod/cmp, bool not/cmp, moves,
  constants that fit small, jump/branch/return; registers are ints, raw words and references only passed on.
- The fallback restarts the whole call in the general version with the entry's original (tagged) arguments,
  instead of a transfer at the same pc: no state to reconstruct, and nothing observable repeats.
- The general version is compiled at the first restart (a slot per function), so a function that stays small
  costs one compilation, smaller than before.
- Inside, ints are untagged; add/sub check the range by `(v << 1) >> 1 == v`, mul also the i64 overflow, mod
  restarts on divisors 0 and −1. Tagged small ints (the first variant) gave baseline −46%, untagged −60%.
- Off while the runtime polls (budgets): a restart would count the entry and loop steps again.
- #1525 (2026-12-16): array reads (`arr.len`, `arr.get`) and `trap` are admitted: arrays are immutable, and a failure
  leaves at the same instruction in both versions. A big element restarts, late in a loop too: the work before it is
  repeated once per call.
- #1526: no register of a small-int version has a stack map: no safepoint follows while a reference is used (a trap, an
  index failure or a restart leaves with the entry's arguments). An instruction with a safepoint must not be admitted
  without giving the maps back (#1527).
- #1526: `jit/range_facts.rs` is a forward must-analysis of what comparisons prove: a small-int version's ints are all in
  the small range, so `l < r` makes `l + 1` and `r - 1` safe, and a natural counter below an array's length is inside. A
  wrong fact reads out of bounds: every fact dies with any register it names, and the negative cases are unit tests.
- #1526: a back edge repeats the header's test (`repeat_test`) instead of jumping to it. Branches, not instructions, bound
  a small loop on Apple M2: `if i % 3 == 0` went from 1.69 to 0.81 ns a turn by this alone.
- #1526: the array header is a movable read-only load there. A trie flattens itself as it is read, so `rt_trie_get`
  accepts an array that is no longer one.
- Rejected with numbers: the range check as `v ^ (v << 1) < 0` (same instruction count, a bare `loop` 40% slower).

## Early sealing is the default (#1529, 2026-12-16)

- `SPARROW_CORE_SEAL=early` (#1182) lost to `late` only because it switched the repeated loop test of #1526 off: simple
  loops took one branch more a turn (0.60 → 0.86 ns over an array, 07-objects +13%). Now `SealPlan::new(repeats)` knows that a
  small-int version's back edge jumps where the loop's test does, so the body waits for the edge and not the header;
  `repeated_test` decides it for the plan and for the emission alike.
- Measured early against late in one binary: 06-collections −14% steady, 10-app −5%, `map` 1.23 → 1.10 ns, the other
  kernels and 07-objects level. So `early` is the default and `late` stays for comparison; `small_ints.rs` runs both.

## A function's call of itself; one SP adjustment per frame (#1527, #1532, 2026-12-16)

- `Emitter::own`: the function whose body the unit is, and its module id. A call of it is a direct `call`, not a load from
  the table, a test and an indirect call. Inside an inline site `self.function` is the callee, whose own code may not exist, so
  `own` and not `function` decides. Closure, OSR and general entries have no `own`.
- Dropped with numbers: small-int versions with real calls. On top of the direct call `fib` gained 3%; the design for it
  (`Entry::Resume(pc)`, an exit at every instruction) is not worth that.
- Cranelift on arm64 saved callee-saved registers by a chain of pre-indexed pushes and restored them by post-indexed
  pops. With three of them in one recursive function an M2 Max stalls: 20.2 ms against 8.0 for the same instructions with one
  SP adjustment, whatever the alignment; fixing only the prologue or only the epilogue is enough. It looked like the
  register-allocation lottery before (the "+17% on 09-closures' hot closure" of #1147 may be the same thing; not checked).
  Vendored `cranelift-codegen` 0.137.0 with `adjust_sp_once`; `jit/frame_tests.rs` guards it.
- `okkama-rs/fuzz/Cargo.lock` has Cranelift 0.137.0 again, as the main lock: 0.137.1 has the same codegen sources.

## Small-int versions that make values (#1527, 2026-12-16)

- `map` and `filter` are builder loops after the compiler's inlining. A builder, and an object without a resource
  identity, is seen by nobody before the call returns, so the restart from the entry stays correct: no exit at the exact
  instruction is needed for them. `jit/small.rs` says what is admitted (`Admission`): only with a loop, so that start-up
  code keeps its ahead-of-time compiles.
- Calls are admitted only when inlined: short leaves of the same kind, a role's behind type tests; any other receiver
  restarts. A real call inside a small version would need `Entry::Resume(pc)` (a restart at every level of a recursion
  repeats it exponentially): the second half of #1527.
- In the small version `word`/`set_word` cross the border (tag, check and untag), `get`/`set`/`raw_word` stay inside.
  References have stack maps once the function can reach a safepoint; the arguments for the restart too.
- A builder's length, capacity and buffer live in variables (`KeptBuilder`): a length written and read back through memory
  made every push wait for the one before (map 1.98 → 1.21 ns at the same instruction count). Only for elements without
  pointers, because the collector reads the length in the cell, and only when the builder is used linearly.
- Restarts in the middle are counted (`General::restarts`); after 64 the small version of a loop leaves at its entry. A late
  big int cost +40% on every call before, now about +14% (0.07 -> 0.08 s).
- The tier still compiles at the first call only loops of plain instructions (`small_loop`); the others start interpreted.
- `SPARROW_CORE_SMALL_VALUES=0` turns all of this off.

## Role methods inlined behind a type test (#1528, 2026-12-16)

- A `call.role` inlines its implementers' methods, each behind a compare of the receiver's descriptor, when there are at
  most four, all inlinable (#927), and the call is in a loop of short arithmetic leaves (`short_leaf`), or the run is
  tiered (hot functions only). Any other receiver goes through the dispatch table, so a session's later objects work.
- Why not every small method: in an untiered run the collections' cursors cost a start more than their calls return
  (06-collections cold +12%, the CLI fixture +5%). With the tier on by default (#1519) the restriction falls away.
- Not done: the code address in the dispatch table (about 5 of 126 instructions a turn).

## OIR inlining and scalar replacement (#1112, 2026-11-27; owner revisited "inlining lives in the JIT"; design Fable)

- `inline` takes direct callees that cannot fail: no loop in their blocks, no unwind, terminators br/cond/ret,
  instructions from a fixed set (const, int add/sub/mul/neg, comparisons, bool not, obj.new/obj.next of plain
  objects, obj.get, succ.take), at most 24 instructions in one block or 64 over several; callers stop past 400.
  Failure traces stay identical (only FAILED records an activation). The JIT inliner stays.
- Owner, 2026-11-27: `--max-steps` may count differently (an inlined callee's entry step is gone); no step opcode.
- The verifier grants an inlined callee's rights (`obj.new` of a constructor, `obj.next` of a successor, `obj.get`
  of its object) through `Attr::Inlined` on the caller; source encapsulation was checked by the analyser.
- `scalars` replaces plain objects whose uses are field reads, receivers of candidate successors and branch
  arguments of candidate block parameters; a parameter an edge fills itself, or of an unwind target, is never
  split. No in-place reuse (a missed alias would corrupt silently; Fable: no gain after scalar replacement).

## 0.7.3 micro residue accepted (owner, 2026-12-04)

The comparable full A/B of the final candidate (main run and a rerun with the same binaries, seeds 1 and 2) has no slower
cell. Direct three-run checks still show cancel about +8 ns (+3%; #1320's own cost, the stub without it equals 0.7.2)
and ±5% shifts of cancel-async-cleanup and map-plus that move with unrelated edits inside `ops::execute` (codegen
placement, same runtime counters). The owner took option 1: these are the price of a correct #1320 and of codegen
placement; #1320 and the HTTP/2 speedups stay; no further optimisation cycle for these numbers. Outlining generic op
bodies (so one op's edit cannot move another) is the structural option if it returns.

## One native signature contract, two handle-name rules (#1223, 2026-12-11)

`okkama_sparrow::native_signature_matches` is the one check of a native against its ABI signature: the SPB verifier
calls it for std natives, the runtime's extension binder for extension exports. Everything but handle names is the
same rule (async, arity, scalars, arrays, maps, `?T` as `$variant_Maybe_N` of `some { value }` / `none {}`).
`HandleNames::Full` (std, #1083) matches a handle by its full name only; `HandleNames::OwnModule` (extensions) also
takes a short name for a handle of the export's own module. The difference is deliberate and pinned by
`native_abi_types_match_by_one_contract_with_two_handle_rules`; which signatures load did not change, and changing
it needs a design decision of its own.

## Source stacks for built artifacts: a map beside the SPB (#1403, 2026-12-11)

`okkama build` writes `OUTPUT.map` (`okkama_compiler::commands::locations`): the artifact's sha256, each source
file's sha256 and name (project files relative to the build directory, std files relative to the std directory,
others as found), and per function the instructions where the place changes (span, line, column). The SPB format
is unchanged: old and stripped artifacts run as before. `okkama exec` (`okkama-cli/src/stack_map.rs`, through
`sparrow_core::ExecutionOptions::render`) re-reads and digests the artifact only when it draws a stack, uses the map
only for that digest, and shows a source line only for a file whose text has the built digest. Without a matching
map the stack names the functions; `OKKAMA_TRACE=vm` keeps the Sparrow terms; `sparrow` (the VM tool) keeps them by
default. The snippet rule is `okkama run`'s (the nearest frame of a root file), one renderer (`render_places`).

## Named apps in Blade (#1406, 2026-12-11)

- `[apps."NAME"]` replaces `[build]`/`[run]` (both together are refused). NAME is a project-relative path (segments
  of letters, digits, `_`, `-`); defaults `src/NAME.ok`, `target/NAME.spb`; outputs must differ. Selection is the
  exact name; several apps and no name is an error; one app needs no name.
- Dependencies: `[apps."NAME".dependencies]` join the project's (one `pkg/`, one lock, one version per package); a
  name declared differently in two places is refused. An app checks only `[dependencies]` and its own as installed.
- Invalidation: stamp format 3 = toolchain + tree (names of all `.ok` files, manifest, lock and the entry by
  content) + the build's map digest, with every non-std file in the map still at its digest. An edit rebuilds the
  apps whose build read the file; an added or removed file rebuilds all. Without a map (old okkama) every source
  counts, as before.
- Natives: an app builds its bytecode first and then only the native packages under `pkg/` its map lists.
- `run --all`: build all first, start none on a build failure; stdin null; output lines prefixed `[NAME] `; exit 0
  of one app ends it alone; a failure stops the others (SIGTERM, SIGKILL after 5 s) and is Blade's status (signal:
  128 + n); SIGINT/SIGTERM to Blade stop and reap all (exit 128 + n). Args after `--` are refused with `--all`.


## Two lines: stable 0.8.x on main, unstable 0.9 on develop (#1493, owner, 2026-12-13)

- **Stable line:** even minor, fixes only. It lives on `main` and ships as releases: `release/08N` from `main`, a
  PR, a tag, packages, the image and Latest.
- **Unstable line:** odd minor, new features only. It lives on `develop` (version `0.9.0-dev`) and ships only as
  nightlies: no releases and no tags unless the owner asks for a pre-release. It becomes the next stable as 0.10.0
  (`release/0100` from `develop`).
- **Fixes reach 0.9** because `main` is merged into `develop` after every stable release. Features never flow into
  0.8.
- **`stable/0.8`** is cut from the last 0.8.x tag only if 0.8 needs a fix after 0.10.0.
- **Packaging:** a deb or rpm version turns every `-` into `~` (`0.9.0-dev-nightly.…`).
- **Devil books** follow the stable line.
- **Why:** people building on 0.8 get only fixes; features accumulate where the curious can try them through the
  nightlies.


## Shorthand named arguments `:name` (#1567, owner's spec, 2026-12-18)

- `:name` is exactly `name: name`, expanded by the parser; it needs no rule of its own in analysis.
- One plain name, written right after the colon: `: name`, `:a.b` and `:42` are syntax errors that name the long form.
- fmt never rewrites `name: name` into `:name` or back. Renaming a local that a shorthand reads keeps the label:
  `Customer(:name)` becomes `Customer(name: client)`.


## A guarded `for` (#1576, owner's spec, 2026-12-18)

- `for s -> x if c { body }` means `for s -> x { if c { body } }`, for every source and for `for await`; it is
  never lowered to a `filter`. A non-`bool` guard is `For guard must be bool`.
- The named groups of a regex the guard matches follow the rules of `if`: variables of the body for one step.


## Word lists `qw/…/` and `qw{…}` (#1566, owner's spec, 2026-12-18)

- Split on runs of ASCII whitespace by the lexer; always an `@string`, `qw//` and `qw{}` included.
- Escapes: `\/` in slashes, `\{` `\}` in braces, `\\` in both; any other backslash stays. Braces nest in pairs,
  as in `m{…}`. No interpolation, quotes, comments or escaped whitespace.
- `qw/` and `qw{` always start a list, like `qr`: `qw//` is the empty list, not a name and a comment; `qw / 2`
  divides. An unfinished list names its closing delimiter and stops at its line.
- Commas and quotes are word content; the lint warns only when every word looks like part of an enumeration.

## Compile HTML URL boundaries; preserve context lookup semantics (#1623, 2026-12-20)

Rendering keeps no per-character HTML lexer at runtime outside unsettled URL attributes (review: a runtime lexer
made rendering 7x slower). The compile pass records URL
collection and check boundaries; a static relative delimiter or allowed scheme prefix settles the scheme so later
values only need HTML escaping. Unsettled URL sections/partials are rejected at compile time with a clear HTML
error. Branches must preserve settlement as well as lexical HTML context, including when markup closes and
reopens an attribute. Runtime checks retain adjacent-value, literal-tail and encoded-scheme protection.

First-component Mustache lookup tests the current object before walking enclosing contexts; a present null
shadows outer names, and a failed dotted tail never falls back. Use compiled paths, with no combined context
array allocated per lookup. Keep paths for scalar resolution cached in the compiled step too.

## Blade code generation: trusted generators, outputs beside inputs, one project record (#1621, 2026-12-20)

Generators are trusted project code (no sandbox), run as `okkama run GENERATOR -- ROOT IN OUT…`. Outputs live beside
their inputs so the compiler and LSP see ordinary modules; ownership is the first-line header, never overwritten
without it. History is one project-level record (not per app, not per build output) so changing apps or removing a
step still cleans up; a delete happens only when no current step claims the output and its header still matches.
Hidden directories, `target/`, `pkg/` and files with unportable names are never inputs. Dependencies' hooks do not
run: packages ship generated files.

## Template files are `.tok` (owner 2026-12-20)

`template2` sources use `.tok`, not Mojolicious's `.ep`, so both can live on one machine and in one editor.

## template2 generates ordinary objects; escaping is chosen by overload (#1622, 2026-12-20)

A template becomes an object with `write(destination)` and `html()`; parameters are fields. The generator knows the
HTML place of every `<%= %>` and emits `text`/`attribute`/`url`/`rcdata`; the compiler picks the overload by static
type, so a type with no overload is a compile error and `Html`/templates go into text only. Places with no correct
encoding (script, style, event and style attributes, comments, unquoted attributes, names) are generation errors.
URL attributes are assembled and checked once. Branches must leave the HTML state unchanged. Blocks and layouts are
rendered into buffers and passed as `content is Html`; no raw-output tag exists, only `Html.trusted`.


## template2 = Mojolicious `.ep` conventions; generated modules in target/generated (owner 2026-12-20)

- Syntax follows Mojo::Template / Mojolicious rendering exactly (`begin`/`end`, `%=` lines, `<%==` raw in text only,
  `=%>` trimming, `%%`, line continuation, `% layout` + `<%= content %>`); Okkama replaces Perl. The Mojo::Template
  documentation is the reference; no mix with Rails or Mustache conventions (#1626).
- `HtmlReply(page is HtmlRendering)` and `HtmlReply(html is Html)` in `web/reply` (#1627).
- Blade writes generated modules to `target/generated/` (mirrored paths), found by imports like `pkg/`; never beside
  templates, not committed (#1628). Importing modules as bytecode is not available; not pursued now.

## Keyed actions `name(=> KEY, …)`; template2 renders by path (owner's spec v2, 2026-12-20, #1629)

A keyed action is a flat declaration `name(=> KEY [as binding], params) is R { … }`, called as
`recv.name(=> KEY, args)`. KEY is a literal or const of string, int, char, bool, or a payload-free enum.
One family per object and name, with one key type and one result type. Each key has exactly one signature.
The front end picks the variant; the call lowers to the ordinary direct call: no hidden argument and no
runtime lookup. An `as` binding is a local constant.

The call rules are unchanged: arguments are never mixed, and overloads never differ by names (owner). Rejected:
- `render("path", …)` overloads by shape: names conflict, `render(string, string)`;
- per-template actions;
- `params:` objects and dynamic maps;
- the nested family block of spec v1.

template2 generates one `render(=> "path", …) is HtmlRendering` per `.tok` in `target/generated/template2.ok`
(module `template2`, imported explicitly). Keys are file paths under the glob root. Unsafe segments are encoded
in the internal module names only. `% params`, `% layout "name"` and `include "name"` resolve by path. The
language server's "Add key" creates the `.tok`.

Measured: render(=>) is equal to a direct page call within spread; Mustache is about 4.1x slower per render.
Related: objects with many actions compile in linear time (#1631); index narrowing #1630; cyclic defaults
are an error (#1638).

## Behavioral representations (owner, 2026-12-22; #1644, #1646)

- `Representation.describe(Receiver)` is the common std protocol; `Fields` and
  `Items` recursively offer behavior, without a kind/member getter on domains.
  `describe`/`Receiver` replace the experimental print/writer names because a
  consumer need not produce output.
- `Field`, `Record`, `Sequence`, `Rows<T>` keep the common controller path short.
  Rows defer projection until the record is entered. No required page class,
  builder, reflection, universal payload or normalized JSON document.
- Receivers are synchronous loans. Retained references do not extend resource
  lifetime; their owner must encompass use. CheckedRepresentation validates
  callbacks and entered structural bounds, not arbitrary provider code.
- JSON traversal lives in representation/json; the existing Json model is
  adapted without changing its public API. HTML/template policy stays with
  consumers. SQL parameter binding and multi-service consistency stay outside
  this representation protocol.
- Lands in develop (owner, 2026-12-22, #1646), not in a release cut from main: 0.14 comes from develop.
- Two template lines (owner, 2026-12-22): `template2` in std (generated, compiler-checked) and the package
  `Okkama-lang/okkama-templates` (Template Toolkit syntax, dynamic data through this protocol). The Mustache
  `std/template` is expected to go (#1647, pending the owner's final yes).
- #1647 (owner, 2026-12-23): `std/template` is EPL-lite — Mojolicious defaults (`<%= %>` escapes in
  HtmlTemplate, `<%== %>` raw), keys are identifiers, values `%string:string`, includes from v1. Shipped filters
  html, url, json, js, safe_url plus custom TemplateFilter objects, left to right before the tag's escaping.
  No rules by HTML context and no implicit checks, in template and template2 alike: values may go into href,
  src, event attributes and scripts; checking is an explicit filter. template2 shares the filter syntax;
  bitwise OR inside a tag needs parentheses.

## std `archive`: one module, one entry role (#1675, 2026-12-25)

- An entry answers every question itself (`kind`, `bytes`, `text`, `target`, `device`) and refuses the ones its kind has no
  answer to with `ArchiveError.wrong_kind`. A visitor or an object per kind makes every reader write six actions or a cast.
- A path is a `string` checked once, where the entry is made or read; `ArchivePath` is for taking one apart.
- The target of a link is checked when it is asked for: a link that leads out is legal in an archive and common in real
  ones, and refusing the archive for it keeps its other files from being read.
- Defaults never read a clock: 1980-01-01, the first time ZIP can write, so equal entries make equal bytes.
- `archive/tar` and `archive/zip` stay two modules: a program that reads one does not load the other.

## Bytes cross into the shared natives packed (#1674, 2026-12-25)

An `@byte` of `okkama-runtime-core` may be `Repr::Bytes`, a `Vec<u8>`; the first thing that needs values unpacks it. Natives
take bytes with `support::bytes` (a `Cow`) and give them back with `byte_array`, never as a `Vec<Value>`.

## std `cli`: help and mistakes are failures of `invocation` (#1695, 2026-12-25)

- `CliFailure.help(usage)` and `CliFailure.mistake(report, index)` carry finished text; the program prints it and chooses the
  exit status. A `bool` for help can be forgotten, and then `drop --help` drops.
- `--help` belongs to every command and cannot be declared; `-h` is help unless the command takes the letter.
- The name of an option or an operand reads its value; a name nothing declares is `InvalidArgument`.
- No limits on the process's own arguments: the system has already passed them.
