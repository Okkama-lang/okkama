# Chapter 21. Processes, natives and capabilities

Everything the earlier chapters built computes. An object holds values, an
action derives new ones, a future waits for a result that another part of
the program will produce. None of it reaches outside the program. The world
outside — files, sockets, clocks, other processes, the terminal — is reached
in one way only: through a *native*, a function supplied by the host and the
program declares. This chapter is about that boundary: how a native is
declared and answered, what a program holds when it holds a file or a
socket, how authority over the host is passed around as an ordinary value,
how work moves into another process, and what an embedder can deny.

## 21.1 One door to the host

An Okkama program cannot open a file by itself. `io/stdout`, `fs`,
`net/tcp`, `time/clock` and the rest of the library that touches the host
are written in Okkama, and each of them ends, a few calls down, in a
declaration such as this one from `runtime/time`:

```typescript okkama
native monotonic_clock() is int;
```

A native declaration has a signature and no body. Calling it requests the provider registered for that module and name. The `runtime/*` modules are where the standard library declares natives; the layers above them are ordinary Okkama that can be read, tested and faked.

Any module may declare a native. Declaring one does not create it:

{{example:21-unregistered}}

The program compiles and starts. `before the call` is printed; the call
fails with `RuntimeError: Native symbol "bible/unregistered@1::vault_open/1"
is not registered`, and the run ends with status 1. A native's name is its
module, the module's major version, its own name and its arity, and only a
provider registered under exactly that name answers it. A program cannot
reach the host by inventing a declaration: the set of doors is the set the host provides (Section 21.6).
`--ext` is how a host adds doors from a trusted extension (Section 21.5.4).

The rule has a cost that the next sections pay off. Every effect supplied by std
has a name in `runtime/*`, so the list of what a
program might do is short and fixed: it is the list of natives its imports
reach. That list is what the native groups of Section 21.6 restrict.

## 21.2 What a native may take and return

The native ABI is deliberately narrow. The natives of the standard library
take and return `int`, `float`, `bool`, `string`, arrays and maps of such
values (`@byte`, `@string`, `%string:int`) and *native objects*; a few
diagnostic ones take `any`. No native takes or returns an action value, so
none can call back into Okkama. A native declaration has no body, no
defaults and no variadic parameters.
What crosses is data, copied or encoded; what comes back is data or a
handle.

A native may be `async`. `runtime/network` declares thirteen of them, among
them DNS lookups and socket reads and writes:

```typescript okkama
native async dns_addresses(host is string, port is int) is @@string;
native async udp_receive(origin is SocketState, limit is int) is @byte;
```

A call returns a lazy future like any async action. When awaited or spawned,
the host operation starts without blocking the scheduler, other tasks run meanwhile, and
the future settles when the host reports (Chapter 20). The program never
sees the host's threads or callbacks.

This is narrower than most foreign-function interfaces, on purpose. A C
library called through an FFI can keep a pointer into the caller's memory,
call a function it was given at any later time, or run on a thread the
caller does not know about. None of that is possible here: when a native
returns, or its future settles, it holds nothing of the program's.

## 21.3 Native objects: handles

A file, a socket, a timer or a database connection is represented in the
program by a *native object*:

```typescript okkama
native object FileHandle;
native open(path is @byte, flags is int, mode is int) is FileHandle;
native close(handle is FileHandle) is bool;
```

A `native object` is a type with no fields, no actions and no constructor.
Only its provider can make one. The program can store it, pass it and give
it back to natives whose signatures accept that handle type, and nothing else: it cannot be
compared, used as a map key, put into `any`, printed or taken apart. What
stands behind it — a file descriptor, a socket, a TLS session — never
becomes a value the program can see.

Closing a handle is idempotent, and using a closed handle fails safely:

{{example:21-handle}}

- `close` returns `true` both times. Closing is idempotent, and the
  resource behind the handle is released exactly once.
- Writing through the closed handle does not reach a reused descriptor or
  crash: it fails with a `NativeFailure` whose code is `already_closed`,
  which an ordinary `catch` takes.
- If the program forgot `close`, the runtime would close every remaining
  handle when the run ends, however it ends.

Programs rarely hold handles directly. Many std wrappers, including files
and connections, have a `destroy` (Chapter 11), so they close when their
owner's scope ends; the handle is a private field. Check each wrapper's
lifecycle: `Process` and `Port` require explicit `close()` for release before
the run ends.

## 21.4 Authority is a value

A program run from the command line has the authority of the user who ran
it: it may read any file that user may read. Okkama does not change that
(Section 21.7). What std does is make the authority *visible*. Wherever a
library could act on an ambient, process-wide notion — the current
directory, the environment, the standard streams — it asks instead for an
object that names what it may use:


{{example:21-directory}}

{{figure:authority|Figure 21.1. Authority is a value: the program reaches the host only through the objects it was given, and the embedder decides which native groups exist.}}

`Reports` is given a `DirectoryLocating`, a role with one action, `path()`,
and builds its file names inside that directory. It has no way to name
another one: there is no `chdir` in std, no global "current directory" that
some other code could change behind its back, and `WorkingDirectory()`, the
process's own directory, is just one more object that does the role and has
to be passed like any other. Two `Reports` with two directories are two
writers with two different authorities, side by side in one program.

`FileRoot` takes the same idea down to the operating system. It opens its
directory once, as a descriptor, and resolves every later path relative to
it, segment by segment, so a name like `../../etc/passwd` or a symbolic
link planted by another process cannot lead outside: "coordinates never
become joined ambient paths", as its module says. The children it returns
hold descriptors of their own and stay valid after the root is closed.

This is the *object-capability* discipline, named by Mark Miller in his
work on the E language [@miller2006] and older than it: Dennis and Van Horn
described capabilities as unforgeable references that carry the right to
use what they designate [@dennis1966]. In a capability system a function
can affect only what it was given, so reading its parameters tells you what
it can do. Okkama's std follows the discipline where it costs nothing and
the language keeps it honest — objects cannot be forged, fields are
private, roles cannot be downcast (Chapter 14) — but it is a discipline of
the library, not a guarantee of the language: a program may still import
`runtime/fs` and open a path by name, as the example of Section 21.3 did.

### 21.4.1 The environment and the clock

The same discipline covers the two other things a program usually reaches
for without asking: its environment variables and the time.

`Environment` is a snapshot, not a window. `Environment()` copies the run's
host environment when it is constructed, and from then on
the object answers from its own copy; nothing another part of the program
does to the process can change what it says. Variables are text: one whose
name or value is not UTF-8 is not in the snapshot (#1467). `Environment(values: …)` makes
one that never looked at the process at all. `addition(name, value)` and
`difference(name)` return new snapshots and leave the receiver as it was,
which is how a child process gets an environment of its own (Section 21.5)
without the parent's changing. A variable is read like a json value (#134):
`text(name)` gives it as a string and throws `MissingEnvironmentVariable`
when it is not set, `int`, `boolean` and `list` read it typed (`list`
splits `PATH`-like values at the platform's separator), and
`maybe(name).text() else "stranger"` reads an optional one in one line. A
variable that is missing and one that is empty are different answers:
`membership` asks the first question, `text` the second. A name with `=`
or NUL in it is refused before any snapshot can hold it.

Time comes through a role. `Timing` has three actions — the wall-clock
`instant()`, the `monotonic_instant()` that only moves forward, and an
`async wait` — and `SystemClock` is the object that does it with the host's
clocks. Code that measures or waits asks for a `Timing`; a test gives it the
`ManualClock` of Chapter 20, which advances only when the test says so, and
a program can write its own:

{{example:21-authority}}

`Greeting` can read exactly two things outside itself, and both are its
fields. Run it twice with two snapshots and one fixed clock, and it prints
two lines that do not depend on who runs it or when. That is the practical
payoff of authority as a value: the parameters of an object are a complete
list of what it can observe, so a test needs no mocking framework and a
replay needs no patched system calls.

The clock keeps one more promise. A monotonic instant carries the *domain*
of the clock that made it, and subtracting or comparing instants of two
domains throws `IncompatibleClock` instead of returning a number that means
nothing: a reading of the manual clock and a reading of the system clock
are not on one line, and std will not pretend they are. An instant made
directly, as `FixedClock` makes its own, belongs to the `explicit` domain.

As with directories, this is the library's discipline, not the language's.
`Environment()` and `SystemClock()` can be constructed anywhere. For time,
std keeps the discipline (issue #1460): every std object that waits,
measures or checks a date takes its clock from its caller, with the
system's as a default the signature shows, and hands it to the parts it is
made of, so a test gives a whole HTTP client, TLS handshake or helper port
one manual clock. `InheritedCommand` and `Run` read `Environment()` because inheriting it is
what they are for. Making every module take its clock and its environment as
values is a principle of the standard library's review (issue #352).

## 21.5 Running other programs

A program that runs another one describes it first, as a value:

```typescript okkama
let status is Commanding = Command(
    program: Path("/usr/bin/git"),
    arguments: ["status", "--short"],
    environment: environment,
    directory: repository,
);
```

`Command` (`os/command`) holds the program, the exact arguments, the
environment and the directory, and nothing reads the process's own state
behind its back. No shell is involved at any point: each argument reaches
the child as one string, so a file name with a space, a quote or a
semicolon is a file name and not a second command. `Path("git")` without a
directory asks the runtime to look the program up in the `PATH` of the
command's *own* environment. A program that does want to inherit says so
with `InheritedCommand`, which reads the process environment and working
directory when it runs and only then.

`Process` (`os/process`) owns the child of a command: its standard streams,
`signal`, and `async exit()`, which waits for the child without blocking
the other tasks. Constructing a `Process` does not start it. `streams()`,
`id()`, `running()`, `exit()`, `signal()` or an actual stream operation start
it exactly once; merely obtaining a synchronous stream view does not.
`close()` never starts an unstarted child and is idempotent: it stops and reaps a
running child and discards what was left unread. A process handle still
open when the run ends is closed by the runtime like any other
(Section 21.3), so no child outlives the program by accident.

The common case needs neither object spelled out. `Run` (`os/run`, issue
#197) runs a program found on `PATH` with this process's environment and
directory, and gives back what it printed:

```typescript okkama
let branch = await Run("git", ["rev-parse", "--abbrev-ref", "HEAD"]).text();
let finished = await Run("make", ["test"]).completion();   // any exit code
```

`text()` and `bytes()` want exit code 0. A nonzero exit is
`CommandFailed.exited(code, errors)`; termination by a signal is
`CommandFailed.stopped(kind, errors)`. Both carry what the program wrote to
standard error, so a tool that failed cannot pass for one that printed
nothing. Each stream is kept up to 1 MiB; more is `CaptureLimitExceeded`,
not a silent cut. `Run` inherits the way `InheritedCommand` does, and its
documentation says so; code that must not hand the process's environment to
a child builds a `Command` and captures it with `CommandCapture`, which also
sets the input, the directory and the limit.

A child that has to be talked to rather than waited for is driven through
`Process.streams()` (issue #196). Its input does `AsyncWriting` and
`Closing`; its outputs do `AsyncReading`, with `lines()` for `for await`.
A slow child then holds up only the task that talks to it:

```typescript okkama
let child = Process(command: InheritedCommand(program: Path("sort")));
await child.streams().input().write("pear\napple\n");
child.streams().input().close();
for await child.streams().output().lines() -> line {
    Stdout().writeln(line);    // apple, then pear
}
```

The design leaves out what the shell gives for free and what most process
APIs inherit by default: globbing, word splitting, redirection syntax, an
implicit environment. Each of them is a way for data to become code or for
one part of a program to act with another part's settings. A command
built from values carries exactly what it was given.

### 21.5.1 Process workers

Section 20.4 introduced process workers: `spawn` of a synchronous action runs it in another process, in parallel with the program. The process boundary determines what it can receive and return.

**The worker runs the same program.** It runs one action instead of `main`, with the parent’s environment and working directory. It receives a receiver and arguments but no objects, open handles or tasks from the parent.

**Only values cross.** The receiver's fields and the arguments are encoded in
the parent and decoded in the child: `int`, `float`, `string`, `char`,
`byte`, `bool`, and arrays and maps of them. An object cannot cross, because
an object is an identity (Chapter 12), and an identity does not survive a
copy into another address space; a future, a closure or a native handle is
the same kind of thing, and the compiler refuses a `spawn` given one, or
given an `any` that might hold one: `spawn cannot transfer value of type
P`. A worker that
needs a file gets the path, not the open `File`. It opens the file itself,
with the authority it was started with.

**An error comes back as itself.** What the action throws, `await` throws in
the parent: the same case of the same error enum, with its payload. A handler
does not need to know where the action ran, so `catch e is ParseError` takes a
`ParseError` thrown in a worker. This does not contradict the rule above. The
payload of an error is made of scalars and enums only (Chapter 10), so an
error is a value, and a value can be copied. Every `await` of the future
throws the same error.

A worker can also end without an error of the program: the action panics, it
divides by zero, the process is killed. `await` then throws a `NativeFailure`
of the domain `core.worker`:

| `code()` | The worker |
|---|---|
| `panic` | panicked; `message()` is the panic's text |
| `runtime` | ended with a runtime failure, such as a division by zero |
| `exit` | ended without an answer: it was killed, or it exited |
| `transport` | could not be started, or its answer could not be read |

A panic ends a program because its state can no longer be trusted. A worker's
panic ends the worker, and the parent shares no state with it, so the parent
may catch the failure and go on.

**Cancellation kills the worker.** Unlike an async task, a synchronous worker has no suspension points for cooperative cancellation. Cancelling its future kills it; the future settles as `Cancelled` only after the worker has ended. A worker cancelled before starting is never started. Its `defer`s and `destroy`s do not run. If cleanup matters, pass it a deadline and let it finish cooperatively instead.

**Output is passed on whole.** What the action prints reaches the parent's
standard output and error when the worker reports back, before its result,
so the output of one worker is never interleaved with another's line by
line. A killed worker reports nothing, and its output is dropped with it.

The narrowness is deliberate, and other languages show what the wider
designs cost. Python's `multiprocessing` pickles arbitrary objects across the
boundary, which makes an object in the child a
look-alike of one in the parent: equal-looking, separately mutable, and
silently out of date. Erlang processes share nothing and exchange only
values, as Okkama's workers do, but they live inside one runtime and are
cheap enough to create by the million [@armstrong2003]; an Okkama worker is
an operating-system process, costs what one costs to start, and is meant for
CPU-bound or blocking work, not for modelling every concurrent activity.
Concurrency inside a run is Chapter 20's tasks; workers are for using
another core.

### 21.5.2 The program's own streams

The streams a program is born with are handles too, and two of their
defaults changed in 0.5.5.

Standard output is buffered (issue #132). A terminal receives complete lines; pipes and files receive blocks of 64 KiB. `Stdout().flush()` writes pending output. Pending output is also flushed before writing standard error, reading terminal input, starting a child process, writing to the terminal and ending the program. Use `flush()` when a reader must see a partial line promptly.

Standard input is read by lines (issue #221):

```typescript okkama
for Stdin() -> line {
    if line.starts_with("#") { next; }
    Stdout().writeln(line.upper());
}
```

A line loses its LF and the one CR before it. Invalid UTF-8 fails by default; `Stdin(lenient: true)` replaces bad sequences with U+FFFD. `Stdin().line()` gives one line as a `Maybe<string>`, `Stdin().text()` everything that is left, and `Stdin().chunks(size: 65536)` reads bytes. All `Stdin()` values share one input position, so a program may read a header by lines and then the remaining bytes without losing intervening data.

### 21.5.3 Helper processes: ports

Sooner or later a program needs code that is not written in Okkama: an image
codec, a tokenizer, a model, a crate that took someone years. `os/port`
(issue #1081) calls such code without linking it into the program. The code
runs in a **helper**, a separate program in any language. The helper reads
requests on its standard input and writes replies on its standard output,
in frames of a small protocol. This is Erlang's *port*
[@armstrong2003]. Erlang keeps C code outside the virtual machine the same
way, so that a crash in it cannot take the machine down.

```typescript okkama
let images = Port(command: InheritedCommand(program: Path("bin/image-helper")), instances: 2);
defer images.close();
try {
    let reply = await images.call(
        method: "resize",
        payload: Json(JsonField("width", 200)),
        bytes: photo,
        timeout: Duration(seconds: 2.rat()),
    );
    Stdout().writeln("thumbnail: ", reply.bytes().size(), " bytes, ", reply.json().text("format"));
}
catch failure is PortFailure {
    match failure {
        case PortFailure.refused(method, code, _message) {
            Stdout().writeln(method, " refused: ", code);
        }
        case PortFailure.timed_out(method) {
            Stdout().writeln(method, " took too long");
        }
        else {
            Stdout().writeln("the helper failed; the next call starts a new one");
        }
    }
};
```

- **The payload is JSON or CBOR.** `call` takes a `Json` or a `Cbor`, and
  the reply comes back in the same codec: `reply.json()` or `reply.cbor()`.
  Raw bytes, such as the photo here, travel beside the payload in frames of
  their own, and `reply.bytes()` returns the helper's bytes. Nothing is
  base64'd. The common case needs only `await images.call("words",
  Json(JsonField("text", text)))`; options are named, and then all
  arguments are.
- **A helper starts with the first call.** Making a `Port` starts nothing.
  Calls carry ids, so several can be in flight on one helper, and the
  replies may come back in any order. `instances: 2` keeps up to two
  helpers, and each call goes to the one with fewer calls in flight.
- **Helper failures have a type.** Operational failures of the helper are
  `PortFailure` values. Invalid arguments can instead raise `InvalidArgument`,
  and cancellation remains `Cancelled`. `refused` is the helper's own answer, with its code and
  message, and the helper keeps serving. `crashed` says how the helper ended
  and what it last wrote on its standard error. `malformed` is a helper that
  broke the protocol. `timed_out` is a call that took longer than its
  timeout, 30 seconds unless the call says otherwise. Timeouts run on the
  port's clock: the system's, unless `Port(command:, clock:)` is given one,
  so a test drives them with a `ManualClock`. `unavailable` is a helper
  that could not be started, and `closed` is a port that was closed. `incompatible`, `unsupported` and `wrong_codec` are a helper that speaks
  another protocol version, does not accept the codec, or answered in the
  other one.
- **A failed helper is replaced.** A helper that crashed, broke the protocol
  or did not answer in time is stopped. A hung helper would hold up every
  call after it, so a timeout stops the helper too. The calls in flight on
  it fail, and the next call starts a fresh helper. The program itself
  goes on.

**The guarantee comes from the process boundary.** A helper cannot corrupt
the program's memory, whatever language it is written in and however it
fails. A segfault, an abort or a panic in it is only an exit status. The
program's own budgets of time, memory and steps keep holding on the Okkama
side. What the helper does with its own memory and threads is the
operating system's business. The authority is explicit too. A helper is a
`Command` like any other (Section 21.5): the program names its path,
arguments and environment. An embedder that denies the `Process` group
(Section 21.6) denies helpers with it. Blade does not carry helper
binaries: a project builds its helper and names the path.

**A helper can be written in any language.** `docs/port-protocol.md`
specifies the protocol:
- frames with a 4-byte length;
- a hello that names the protocol version;
- requests and replies with ids;
- what happens when a frame is malformed, a helper crashes or a helper
  hangs.

A helper can be written from that page alone; the repository has one in
Python. A helper in Rust is a few lines with the crate `okkama-port`:
`okkama_port::serve(|call| …)` hands every call to one function, reads the
payload into a serde type and sends a reply or a failure back.

**The price.** Every call is encoded, written to a pipe and answered the
same way, and data is copied both ways. That suits work such as resizing an
image or asking a model, not an inner loop over numbers. The playground
cannot start processes, so it has no helpers either. For code that must
share the program's memory and calls, the answer is a native extension
(issue #1083). A native extension needs no process boundary, but the
program has to trust it completely.

### 21.5.4 Native extensions

Sometimes std has no operation a program needs, and a helper process, with
a round trip through a pipe for every call, does not suit frequent small
calls or a typed interface to a library. A **native extension** (issue #1083) supplies that interface inside
the program's process. The package declares its natives in its own module;
it does not add declarations to std. Here is part of imagekit's
`src/native.ok`:

```typescript okkama
module imagekit/native;

native object Image;
native async decode(bytes is @byte) is Image;
native width(image is Image) is int;
native release(image is Image) is void;
```

The names follow Section 21.1: `module@major::name/arity`. A package module
without a version has major 0, so these functions are
`imagekit/native@0::decode/1`, `imagekit/native@0::width/1` and
`imagekit/native@0::release/1`. The declaration describes a call; only a
loaded provider can answer it. `Image` is an opaque native object, not an
Okkama view of the library's image data.

**The wrapper owns the resource.** As with std handles (Section 21.3), the
package puts the native object in an ordinary object and releases it in
`destroy`. The shape of imagekit's `src/image.ok`, with just one operation,
is:

```typescript okkama
module imagekit/image;

import "native" take Image, width, release;

object Picture {
    has state is Image;
    Picture(:state);
    destroy { release(state); }
    width() is int { width(state); }
}
```

The full package's `Png.picture()` awaits `decode` and gives the new state
to `Picture`; resizing returns another owned `Picture`. Ordinary scope
exit, failure and cancellation run the owner's cleanup (Chapter 11).
Keeping a bare `Image` does not give it this ownership rule. The wrapper
also translates `NativeFailure` codes into its own `ImageError` cases, so
callers work with the package's vocabulary. These listings show the
interface; running its calls requires the extension library. The complete
package and its thumbnail application are in `examples/extensions/`.

**Loading is the host's decision.** An import cannot choose or load a
library. The command line names each trusted library explicitly:

```sh
okkama run --ext path/to/library.so main.ok
okkama run --no-native --ext path/to/library.so main.ok
```

On macOS the library normally ends in `.dylib`. `--ext` may be repeated;
`--no-native` suppresses extension loading regardless of option order,
without disabling std natives. A declaration without a provider still
fails only when called.

Blade carries the same decision through packages (Chapter 19). The
package's manifest names its source crate:

```toml
[native]
crate = "native"
```

The root project's manifest explicitly allows the native packages it
trusts, including any transitive dependencies:

```toml
[native]
allow = ["imagekit"]
```

`blade sync` records native packages without building them. `blade build`
builds the allowed libraries; `blade run` builds as needed and passes their
paths to Okkama. `blade run --no-native` skips both native builds and
loading. Adding a dependency alone grants no permission to load its code.

**An extension from scratch.** The Rust SDK, `okkama-ext`, turns ordinary
Rust functions into natives. It is published on crates.io, so a crate names
it as `okkama-ext = "0.1.0"`; a checkout of the Okkama repository at a
release tag works too, by path. A minimal library is one `cdylib` crate:

```toml
# native/Cargo.toml
[package]
name = "greet"
version = "0.1.0"
edition = "2024"

[lib]
crate-type = ["cdylib"]

[dependencies]
okkama-ext = "0.1.0"
```

```rust
// native/src/lib.rs
use okkama_ext::{extension, native, Failure};

#[native]
fn add(a: i64, b: i64) -> i64 {
    a + b
}

#[native]
fn greeting(name: &str) -> Result<String, Failure> {
    if name.is_empty() {
        return Err(Failure::new("empty_name", "a greeting needs a name"));
    }
    Ok(format!("Hello, {name}!"))
}

extension!("greet", [add, greeting], states: []);
```

`#[native]` derives each signature from the Rust types (`i64` is `int`,
`&str` and `String` are `string`, `Result<T, Failure>` returns a `T` or
fails) and wraps the function so that a panic never crosses into Okkama.
`extension!` names the Okkama module (`greet`), lists the exports and the
state types (none here) and writes the descriptor the host reads.
`cargo build --release` in `native/` leaves the library in
`target/release/`: `libgreet.dylib` on macOS, `libgreet.so` on Linux.

`okkama ext declare` loads the library, reads that descriptor without calling
any of its natives, and prints a module to start from:

```sh
$ okkama ext declare native/target/release/libgreet.dylib > greet.ok
$ cat greet.ok
module greet;

native add(a is int, b is int) is int;

native greeting(name is string) is string;
```

The symbols are `greet@0::add/2` and `greet@0::greeting/1`: a module
without a version has major 0, and a library of `module@N` gets
`module greet vN.0.0;`. A program imports the module like any other:

```typescript okkama
module hello;

import "io/stdout" take Stdout;
import "greet" take add, greeting;

main() is int {
    let out = Stdout();
    out.writeln(add(2, 40));
    out.writeln(greeting("Okkama"));
    0;
}
```

```sh
$ okkama run --ext native/target/release/libgreet.dylib main.ok
42
Hello, Okkama!
$ okkama run main.ok
RuntimeError: Native symbol "greet@0::add/2" is not registered
```

A `Failure` reaches the program as an ordinary `NativeFailure`:
`greeting("")` fails with code `empty_name`, domain `greet` and operation
`greet@0::greeting/1` (the host sets the last two), and `catch` handles it
like any other failure.

To ship the library in a Blade package, keep the crate as the package's
`native/` together with its `Cargo.lock` (`blade build` builds with
`--locked`), name the module after the package (`extension!("greet/native",
…)` and `module greet/native;` in `src/native.ok`), declare
`[native] crate = "native"` in the package and `allow = ["greet"]` in the
root project. The program then imports `pkg/greet/src/native`; `blade build`
builds the library and `blade run` loads it.

A state behind a `native object`, a `#[native(blocking)]` function that runs
off the scheduler, and failure codes turned into a package's own error enum
are shown by `examples/extensions/imagekit` (decode, resize and encode on
the `image` crate) and its `thumbs` project; `docs/extensions.md` is the
full reference for the SDK and the C ABI. The small library above is
trusted code all the same: what follows applies to it in full.

**The boundary is checked; the library is trusted.** At load and binding,
the host validates the library's descriptor and compares the signatures of
its bound natives with the program's declarations. A mismatch refuses the
run before any extension native is called. This does not mean loading is
inert: the operating system may run library constructors during loading,
and building a crate may run build scripts.

On the Okkama side, calls remain typed, native objects remain opaque, and
wrappers obey the usual ownership and cleanup rules. Those guarantees do
not extend into C or Rust code. The extension runs in the same process,
with the user's authority. A crash or a memory error there can end or
corrupt the whole program; `catch` cannot contain it. Its own allocations
and work are not bounded by the program's memory and step budgets, and
cancellation requires its cooperation. The playground and restricted runs
refuse extensions. For code that may crash or needs isolation, use a port
(Section 21.5.3) and operating-system isolation.

**The price.** A call crosses the same boundary as a std native call: the
library receives values for the length of the call and gives values back,
and holds nothing of the program's once the call has returned.
Ports pay for communication between processes and keep failures separate;
extensions save that communication and give up that separation. For
writing an extension in C or Rust, its interface and packaging, see
`docs/extensions.md`.

## 21.6 What an embedder can deny

A program run by `okkama run` may use every native. A host running plug-ins or user scripts may restrict the native groups available to a run:

| group | what it reaches |
|---|---|
| `Fs` | files, directories, file snapshots, SQLite databases |
| `Net` | sockets, TLS, PostgreSQL |
| `Process` | child processes, and the process workers of Chapter 20 |
| `Env` | environment variables, users and groups, host facts, the preferred languages, the system's certificates |
| `Clock` | wall and monotonic clocks, sleeping |
| `Random` | secure random bytes |
| `Terminal` | the controlling terminal and standard input |

Every native of `runtime/*` belongs to one group or to none. The ones in
none compute without reaching the host — UTF-8, hashing, number parsing —
or write to standard output and standard error, and they are always
allowed. A call to a native of a group the host did not allow fails the
program at that call: `Native runtime/time@1::wall_clock/0 needs the Clock
permission`. Because every
effect passes through some native (Section 21.1), the list of groups is
the whole list of what the program can do outside itself; an embedder that
allows only `Clock` has a program that can read the time and print, and
nothing else.

A host may also set step, memory and output budgets and interrupt a run. Exhaustion or interruption stops it with an uncatchable report (Chapter 10); cleanup does not run after a budget stop.

A host restricting native groups refuses unclassified natives too. Library
code expresses finer authority by taking a `FileRoot` (21.4). Passing one
does not remove access to other paths when the `Fs` group is allowed.

## 21.7 The command line keeps the user's authority

From the command line Okkama does not sandbox anything. A program has the
authority of the user who runs it, as a Python, Perl or Go program does,
and the security model says so plainly. The native groups are an
embedding feature; there is no `--allow-read` flag.

Other systems put the boundary elsewhere. Deno runs a script with no
access at all and asks for flags such as `--allow-read=./data` and
`--allow-net=example.org` [@deno]. WebAssembly's system interface gives a
module only the directories the host pre-opens for it, as descriptors, the
way `FileRoot` works [@wasi]. Java went the opposite way: its Security
Manager, which checked permissions on every sensitive call inside one
process, was deprecated for removal in Java 17, because few programs used
it and every library had to be written for it [@jep411]. Okkama's choice
sits between them. Inside the language, std passes authority as values
(Section 21.4), and a host that embeds the runtime can cut whole groups.
Below that, the operating system does the isolating: a container, a jail,
a user without rights. The boundary is drawn there because an
interpreter-level sandbox is only as strong as its least careful native,
and each native must respect the host’s policy.

## 21.8 Limits

- **Authority is a library discipline.** `DirectoryLocating`, `FileRoot`
  and `Command` make authority explicit, but `runtime/fs` and the other
  substrate modules can be imported directly. Nothing in the language stops
  a module from reaching a native its parameters did not grant.
- **No per-call permissions.** A native group is allowed or not for the
  whole run; there is no "this directory only" at the embedding level. A
  library that needs that discipline takes a `FileRoot`; this does not impose
  a per-directory restriction on other `Fs` natives.
- **Process workers need `Process`.** A host that denies child processes
  also denies the `spawn` of a synchronous action (Chapter 20.4).
- **Natives are looked up at the call.** A program that declares a native
  nobody provides starts and fails only when it calls it (Section 21.1).
- **Extensions are trusted code.** There is no sandbox inside the process;
  a fault in an extension can corrupt or end the program (Section 21.5.4).

## 21.9 What this design costs

The narrow native boundary can cost copies when large strings or byte arrays cross by value. Explicit authority costs parameters: code reading a file takes an object that names where it may read. The command line’s full authority leaves isolation to the host.

The design gives a short answer to “what can this program do”: the natives its imports reach, filtered by the groups its host allows.
