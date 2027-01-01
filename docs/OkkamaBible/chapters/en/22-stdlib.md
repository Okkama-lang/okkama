# Chapter 22. The standard library and its style

A language is learned from its grammar and lived in through its library.
Most of the code a programmer reads in Okkama is not `match` and `once let`
but calls into `std`: a file opened, a request answered, a date printed. If
those calls disagree with each other in shape, every module has to be learned
from scratch, and the economy the language bought with its small grammar is
spent again in the library. This chapter is about the shape the Okkama
library takes, why, and what it costs.

## 22.1 Why a library needs a style

By the end of 0.5.3, `std` had grown to 537 modules and 6.7 MB of source. Of
those, 404 were ordinary code, 64 were the substrate that talks to the
runtime (`std/runtime` and the natives), and 69 were generated tables of
locale data. The library worked, and every module had tests, but its owner's
verdict before the 0.5.4 review was blunt: it was awkward to use, with
objects nested in "matryoshkas" that were hard to read and harder to find
one's way in, and it was inefficient, with odd structures and detours.

The review that followed (issue #352) did not add features. It read every
module against one written set of principles, `docs/std-principles.md`, and
kept, simplified or rewrote it in place; nothing was removed from the
library or moved into a package. The principles are the subject of this
chapter. They are not a style guide in the sense of where braces go; they
say what an object in the library is for, how it answers, and how much a
caller should have to write.

Libraries have always been where a language's ideas are tested. Smalltalk-80
shipped its class library as part of the system and taught the language
through it [@goldberg1983]. Java's first collections, `Vector`, `Hashtable`
and `Enumeration` in 1996, were joined two years later by a Collections
Framework designed as one piece, and the two styles have lived side by side
ever since. Python codified the tone of its library in a short list of
aphorisms [@peters2004], and the standard book on Go teaches the language
largely through its standard packages [@donovan2015]. Okkama's principles are its own, but the problem they answer
is old: a library that grows module by module, by different hands, drifts
into many small dialects unless something holds it together.

## 22.2 The reference: `json`

Three modules were rewritten first, as exemplars for the rest: `json`,
`fs` and the HTTP client. `json` is the one this chapter returns to,
because it is small enough to read in full and touches every principle.

{{example:22-json}}

Everything a caller does with a JSON document is in those twenty lines.
`ParsedJson(text).root()` parses once; the result is a `Json`, one immutable
value whatever its kind. Reading asks the value a question and gets an
Okkama value back: `order.int("id")` is an `int`, `order.get("customer")` is
another `Json`, `order.list("items")` an array of them. There is no cast and
no intermediate "node" object to unwrap. An optional member is read with
`maybe(name)`, which answers a `Maybe` for each kind, so the default is
written where the value is used: `order.maybe("note").text() else "none"`.

Writing uses the same object built in code: `Json(JsonField("id", 4711), …)` holds members in order; an array of scalars is written as one, `JsonField("tags", ["new", "vip"])`; `string()` returns compact text and `pretty()` indents it. A changed copy is made by operators, as with a map: `order + JsonField("state", "paid") - "tags"`. A number is kept as it was written, and the reader chooses: `int()` returns an integer of up to 4096 bits, `number()` an exact `Decimal`, `float()` the nearest `float`.

The module's errors are `JsonError` values. Read failures name the value
by its RFC 6901 pointer [@rfc6901]; parse failures instead carry a source
offset, line and column.
Asking for text where the
document has a number is `JsonError.wrong_kind("/id", …)`, a missing member
is `JsonError.missing`, a fraction where an integer is asked for is
`JsonError.invalid_number`. Parsing is strict RFC 8259 [@rfc8259]: member
order is kept, a repeated name is an error rather than a silent overwrite,
and nesting stops at 128 levels unless the caller allows more.

## 22.3 Objects are mechanisms, not records

The first principle is stated in the owner's own words in the document that
governs the library: write object code, avoid accessors and mutators,
delegate to an object its own actions, and do not turn an object into a
nominal structure of data; it should be a working mechanism, a box that does
something and hands out a result.

Five rules follow from it.

- **Tell, don't ask.** Code that reads three fields of an object and
  computes something from them belongs inside that object, as an action.
  The idea is older than Okkama: it is the "Law of Demeter" of Lieberherr
  and Holland [@lieberherr1989], and the core of the object style the
  language takes from Elegant Objects [@bugayenko2016].
- **An object knows what it gives, and in what form.** A caller never wraps
  an answer in a decoder or a formatter to use it. A captured process
  answers its output as text through a view, `done::Captured::output`, and
  as exact bytes through another, `done::Bytes::output`; an instant answers
  `instant.string()`; a date answers `date.days_until(other)`. Decoders and
  formatters still exist for the rare explicit case, and the object uses
  them inside its own actions.
- **An object reveals itself through a view** (Section 12.8). What callers
  may see of an object is a view of computed fields, named for the part it shows:
  `page::Head::status`, `date::Calendar::year`, `range::Bounds::start`. A
  view holds only what is already computed or trivially computable; work —
  opening a stream, parsing a body — stays an action: `file.text()`,
  `response.body()`.
- **Constructors bind; actions compute.** A constructor checks its
  arguments with `confirm`, so that an invalid object never exists, and
  binds them. Sorting, parsing and counting move into a hidden action whose
  `once let` keeps the answer (Chapter 13): `Sorted(xs)` binds `xs` and
  sorts on the first question. Argument validation, the object's own runtime
  state and canonical forms needed by equality stay in the constructor.
  Other computation and external work belong in actions. Explicit infrastructure
  policies, such as the `StderrLogs` host-buffer limit, are documented exceptions.
- **No mutators, no records.** A "with" action that changes one field is a
  mutator in disguise; the library prefers the action the change was for,
  `money.plus(other)` rather than `money.with_cents(…)`. An object whose
  actions are mostly accessors is a record with a constructor, and the
  review either gave it behaviour or folded it into the object that used it.

Data that really is data still answers questions rather than exposing
columns: a parsed `Accept-Encoding` header answers
`AcceptedCodings("gzip;q=0.8, br").preferred("gzip", "br")` with the coding to
use, `br`, not with a list of tokens and their weights.

## 22.4 Flat, short, one way

The second principle is about how much the caller writes. A common task
takes one to three lines; if it takes more, the module is missing an entry
point. Before 0.5.4, reading an integer argument took four constructors
nested in one expression:

```typescript okkama
Number(Utf8Arguments(ProcessArguments()).item(0)).int()
```

After the review the command-line module hands the program a parsed call,
and the same question is one action, `call.int("port")`, which answers
`Maybe<int>`. Three or more constructors nested to do one thing is what the
principles call a matryoshka, and it is treated as a missing object, not as
a style to put up with.

Several rules keep the surface flat.

- **One way to do each thing.** A second way needs a reason written in the
  module's comment. The one second way allowed everywhere is a shortcut for
  a common verb, and a shortcut builds the general form and nothing else:
  `client.get(url)` is `client.response(Request(url: url))`.
- **Fold what only forwards.** An object that only passes calls on, or a
  view with two actions, joins its neighbour, and one constructor with
  defaults replaces a family of overloads. The rule has a limit: an object
  with twenty-five actions is no improvement.
- **Named arguments and safe defaults.** Constructors in std take named
  arguments, `TemporaryFile(directory: reports, prefix: ".report-")`,
  except a constructor of a single value, where a name adds nothing:
  `File("notes.txt")`. Every part with a sensible default has one, and the
  defaults are the safe ones. `HttpClient()` works as written, reaches only
  public endpoints and follows no redirects; a special case names only what
  differs.
- **Named numbers are enums.** An HTTP status with a registered name is a
  case, `Status.not_found`; the rest of 100–599 is `Status.other(418)`. One
  converter, `StatusCode`, goes to and from the wire, and it refuses `other`
  for a number that has a name, so every status has exactly one spelling.
- **`for`, not closures.** A sequence is walked with `for source -> item`.
  There is no `each(fn)`: a JSON object is walked by its names,
  `for doc.names() -> name { … }`, and rebuilt with `map`.
- **One name, one meaning.** An action never returns an iterator in one
  module and an array under the same name in another. Actions that answer
  are nouns, `lines()`, `text()`; verbs are commands that answer
  nothing, `write`, `close`. An object that computes one thing has no
  `value()` or `result()`: its action names the answer,
  `Today(zone).date()`, `Crc32(bytes).checksum()`, or is
  an adjective when the answer is yes or no, `FileEncoding(name).supported()`.
  When the review started, 406 actions answered under a generic name; they
  were renamed module by module.
- **No dependency cycles.** A domain's errors live in the module that
  throws them, or, when several do, in one below them all, and a lower concept
  never imports a higher one.

Each of these rules alone would be a matter of taste. Together they make
the library predictable: a reader who has met `json` can guess the shape of
`http` or `time` before opening them, which is the reason to have a style at
all.

## 22.5 Readable and efficient

Two shorter principles keep the library honest about what it costs to read
and what it costs to run.

The editor and `okkama fmt` use the same 100-column limit. The count includes
indentation and the final semicolon. A short action, computed view field or collection
block can fit on one line, as in `values.map() -> value { value * 2; }`. Longer
chains break before a call's dot. A `match` keeps its arms on separate lines and
preserves each arm's colon or braces. A short arm can read `else { throw InputError.duplicate; }`.
Internal comments, multiline literals and nested control flow keep a body expanded.

**Readable.** Every module is formatted by `okkama fmt`, so a reader never
meets a module written as one long line. Each public object carries a
comment with a short example of its common use, and the examples are
checked to compile. Names say what an object does and what an action does
to the world or returns; there is no `Manager`, `Helper` or `Util`, the
words a library reaches for when it has not decided what an object is for.
The comments are also the source of `okkama man`, described later in this
chapter, so a
module that is documented in its source is documented everywhere.

**Efficient.** The library is the code most programs spend their time in,
so its costs are everyone's costs. Four rules govern them.

- *No quadratic growth.* Build collections with builders or `reduce`; `acc + [x]` in the supported accumulator pattern has amortized constant append cost (Section 8.5).
- *Measured.* Measure hot paths on release builds.
- *Natives where needed.* Use them for host services or demonstrated performance needs; keep ordinary parsing in Okkama unless measurements justify otherwise.
- *No fixed cost per call.* Parse a table, pattern or template on its first question and keep the answer, rather than parsing at every use.

## 22.6 Explicit authority, no global state

Chapter 21 showed the mechanism: a directory, an environment and a clock
are objects, and code can touch only the ones it was given. For the
library this is a rule with four parts.

- What a module may touch arrives as a value: a `DirectoryLocating` for
  where it writes, an `Environment` snapshot for what it reads from the
  process, a `Timing` for what time it is.
- No process-wide mutable application state. A module keeps nothing between calls that
  another module could change: no registry of handlers, no default locale
  set from somewhere else, no cache another part of the program can fill.
  The shared host logging buffer is an explicit infrastructure exception
  (Section 22.17): its limit and dropped-line count are process-wide.
- No `chdir`-like operations, nothing that changes what a relative name
  means for everyone at once.
- Tests can pass fakes and manual clocks, because nothing in a module
  reaches past its parameters for the real ones.

The common case stays short through a default, not through an ambient
source. More than thirty constructors in std, across the HTTP client and
server, TLS, TCP, helper ports, PostgreSQL, JWT, logging, mail, web
sessions, static files and `Now` and `Today`, take a clock as
`clock is Timing = SystemClock()`: the JWT token checks its expiry with
it, the mail message stamps its date, the HTTP client measures its
timeouts. A program writes `HttpClient()` and gets the system's clock; a
test writes `HttpClient(clock: ManualClock(…))` and gets one it controls.
The default is visible in the signature, and `okkama man` prints it, so
the authority is still a value: it is just one the caller did not have to
spell.

The rule is the library's, not the language's (Section 21.4): a program
can still construct a `SystemClock()` anywhere it likes. The library itself
does so only in its own tests and in defaults its signatures show.

## 22.7 Failures and asynchrony

A library speaks to its caller twice: in what it returns and in what it
throws. The second voice gets the same care as the first.

**One error type per domain.** Each domain has one error enum, declared as
`enum X is Error = (…)`, whose cases say what went wrong: a missing file is
`FileError.not_found(path)`, a JSON value of the wrong kind is
`JsonError.wrong_kind(pointer, …)`, a status number with a registered name
given as `other` is `HttpError.status(code)`. The cases carry what the
caller needs to act — the path, the pointer, the refused value — and never
only a message to be parsed. The enum lives in the module that throws it,
or, when several modules do, in one below them all: `fs/watch` and `fs/root`
take `FileError` from `fs`, so throwing it never creates an import cycle.

**Natives are translated at the border.** The runtime reports a failed
host call as a `NativeFailure` with a short code such as `"not_found"` or
`"would_block"`. Domain wrappers catch it and throw their own domain's error,
or, when the code
means something ordinary, turn it into an ordinary answer. `OpenFile.lock`
does both: `"would_block"`, another lock in the way, becomes `Maybe.none`;
anything else goes through `FileFailure`, in `fs`, which turns it into
the `FileError` that names the path. Low-level standard-stream writes and
flushes deliberately expose `NativeFailure` of `core.stdio` instead.

**Async only where something waits.** An action is `async` when it waits
for I/O, a timer or another task, and only then; a parser or a formatter is
never `async`, however large its input. Releasing a resource at the end of
a scope where the close waits is an `async destroy` object since 0.6.2,
where that costs no more than the deferred close `defer await
guard.close()` it replaces (issue #329).

## 22.8 Tests

The library is tested where it is written. Every public object has at least one inline `test` (Chapter 15). Before a module changes, characterization tests pin its current behaviour, so a simplification that changes a public result is caught by a test.

Network and asynchronous code is tested against itself rather than against
the outside world: a test opens a `TcpListening` on 127.0.0.1, port 0, and
plays the peer in the same program. Such tests run in a container, like the
gate, so that a test that misbehaves cannot reach the machine around it.

Modules people use directly also have small task examples under `examples/`, each with expected output checked by `examples/check.py`. A test checks correctness; an example checks usability and the documented way to use the library.

## 22.9 Scope: what the library holds

The standard library of Okkama is large on purpose. It holds an HTTP client
and server, a mail stack, TLS, SQLite and PostgreSQL, templates, archives,
locales and a terminal toolkit, beside the collections and the text. A
language this young could have kept its library small and left the rest to
packages; Okkama decided the other way, for a reason specific to it. The
style of this chapter is only worth something if it holds across the code
a program actually calls, and a library that stops at `json` would leave
most of that code to be written in whatever style its authors chose.

The modules fall into two layers.

- **The foundation** is what everything stands on: `encoding`, `io`,
  `collections`, `compare`, `error`, `async`, `numbers`, `strings`, `time`,
  `fs`, `os`, `cli`, `url`, `json` and `regex`. It is imported most: in
  the release this book describes, `encoding/utf` is imported by 149 of
  std's 506 modules and `collections/sequence` by 116. A mistake here is everyone's mistake,
  so the foundation was reviewed first.
- **The domains** are the large areas built on it: `http`, `mail`, `mime`,
  `i18n`, `cli`, `testing`, `db` and the rest. Before the review they were
  in the worst shape: `http` alone had 102 modules and 543 accessors, `mail`
  236.

One decision shapes the whole review, and it was the owner's, made at its
start: nothing leaves std. No module was deleted or moved into a package;
the long tail — `mail`, `plist`, `xmlrpc`, `archive`, `xml`, `html`,
`template`, `diff`, `statistics`, `calendar` — was improved in place like
everything else. Two modules that did the same thing were merged, keeping
what each could do. A program written against std before the review finds
every capability it used still there, under the shape this chapter
describes.

## 22.10 Reading like json, everywhere

The `json` reference of Section 22.2 did more than fix one module. Its way
of reading — ask a value for a member by name, get back an Okkama value of
the kind you asked for, with `maybe(name)` for what may be absent — became
the vocabulary of every structured source in std.

| source | a required value | an optional one | when it is missing |
|---|---|---|---|
| JSON | `doc.int("id")` | `doc.maybe("note").text() else "none"` | `JsonError.missing` |
| URL query (#134) | `query.int("page")` | `query.maybe("limit").int() else 20` | `MissingQueryParameter` |
| TOML (#140) | `config.get("server").int("port")` | `config.maybe("debug").boolean() else false` | `MissingTomlMember` |
| INI (#1709) | `ini.get("server").int("port")` | `ini.get("server").maybe("debug").boolean() else false` | `IniError.missing` |
| settings (#1709) | `settings.int("server.port")` | `settings.maybe("server.debug").boolean() else false` | `SettingError.missing` |
| plist (#1834) | `info.text("CFBundleIdentifier")` | `info.maybe("LSUIElement").boolean() else false` | `PlistError.missing` |
| CSV (#202) | `record.int("age")` | `record.maybe("note").text() else ""` | `CsvError.missing` for an empty field; `CsvError.missing_column` for an unknown name |
| environment | `env.text("HOME")` | `env.maybe("PORT").int() else 8080` | `EnvironmentError.missing` |

The readers share a vocabulary: `text`, `int` and `boolean` ask for typed
values, and invalid reads use domain errors. CSV's `text` returns `""` for
an empty or short field; its numeric and boolean reads instead throw
`CsvError.missing`. Where the source supports them, `list` reads a collection
and `get` steps into a nested value. A `maybe` reader answers a `Maybe`, so
the default sits where the value is used. Each domain keeps
what is its own — a query parameter may be given twice and `list` reads
every occurrence, a CSV field that is empty reads as absent, TOML has
arrays of tables walked with `for config.tables("replica")` — but none of
them invents a second word for the same act.

The payoff is the one Section 22.4 promised. A reader who has seen
`doc.maybe("note").text() else "none"` reads a configuration file, a query
string and an environment the same way, without opening a manual.

## 22.11 Whole or in pieces

A source that can be read whole and in pieces says so with the same words
everywhere. A whole text file is `content()`, its lines are `lines()`, and
`for file.text() -> batch` walks it in batches; a reply is
`await page.text()`, `bytes()` or `json()` whole and `reading()` in pieces.
The words do not change from module to module, and neither do the rules
behind them.

**One loop for every stream.** A source can offer the role
`Batching<T>`: it hands out its items a batch at a time, an
array per batch, and an empty array ends it. `for`, `map`, `filter` and
`reduce` walk such a source as they walk an array, asking for the next
batch when one runs out (#465). A file of text, a socket and a stream of
directory entries are all walked with the same `for`, and none of them has
to allocate an object per item, as a cursor would.

**Read to the end, carry across.** Two objects in `io` replace the read
loop modules used to repeat (#130): `ReadUntilEnd(origin: reader,
limit: …)` reads a source to its end and refuses one longer than the
limit, and `Copy(from: reader, to: writer)` carries every byte across, 64
KiB at a time, and answers how many it carried. Both accept a synchronous
or an asynchronous source; neither flushes nor closes anything it was not
asked to.

**Structured data in pieces.** `json` reads a stream item by item with
bounded memory (#136): `for JsonItems(file) -> item`, or `for await` over a source that
is waited for, walks
the elements of one top-level array or a sequence of values (NDJSON), each
item parsed whole and read as in Section 22.10, and a line is
written with `file <- item <- "\n"`. A broken stream is a `JsonError` at the byte offset
where it broke, so a log of a million records fails at the one that is
wrong, not at an offset nobody can find.

**Writing is one operator.** `writer <- part` accepts a string, an `@byte`,
or an object that does `ByteSource`, such as `Utf8Encoded`.
A chain such as `writer <- "header: " <- payload <- "\n"` reads left
to right and stops at the first failed write. A write takes the whole
source or throws `IoError.incomplete(written)` with the number of bytes
taken; it never retries, flushes or closes behind the caller's back.

## 22.12 `okkama man`: the reference lives in the source

The library is documented where it is written. A module's comments are
plain `//` lines in CommonMark, placed above what they describe: the
module's opening comment explains what it is for and shows the common use,
and each public object and action carries a sentence or two of its own.
There is no second copy of the reference to keep in step. `okkama man`
reads the comments and the declarations together and prints a page (#512):

```text
$ okkama man json
NAME
    json - JSON values: one immutable Json, parsed or built in code, read
    without casts and written by the runtime in one call.

VERSION
    v1.0.0

SYNOPSIS
    let order = ParsedJson(text).root();
    order.int("id");                                // 4711
    …
```

A page has the parts a Unix manual page has: the name and its one-line
summary, the version, a synopsis taken from the module's own example, the
description, the public API — every object, role and action with its
signature, defaults included — and the errors the module throws. `okkama
man json Json.int` narrows the page to one action; `okkama man` alone lists
std; `--format markdown` gives the same page as Markdown, and a module of
the program's own, `okkama man ./src/app.ok`, is documented the same way.
A builtin type has a page too: `okkama man string` (or `char`, `int`, `@T`,
`%K:V`, `Future`, `range`) lists its builtin actions with their signatures,
from the very table the compiler checks a call against, and the forms that
take a block; `okkama man string slice` shows one. The language server shows the same text on hover, from the same comments,
so a programmer meets one description of an action whether they read the
source, the terminal or the editor.

The rule this sets for the library is short: a public name without a
comment is a defect, and an example in a comment is code that must
compile. Section 22.5 asked for both; `okkama man` is what makes the asking
worth it.

## 22.13 Other libraries, other answers

Every library answers the same few questions, and comparing the answers
shows what Okkama's are for.

*How does a caller read structured data?* Go's `encoding/json` decodes
into a struct whose fields carry tags, when the caller chooses that form
instead of generic maps and slices [@donovan2015]. Python's `json`
returns dictionaries and lists, so the shape is never declared and every
read is a lookup that may fail anywhere. Okkama sits between: `Json` is one
value of any kind, and the caller declares the shape at the point of each
read — `int("id")`, `list("items")` — with the error naming the pointer
where the shape did not hold. There is no struct to keep in step with the
data, and no untyped dictionary to cast.

*Where do defaults live?* Java's libraries long answered with overloads
and, later, builders [@bloch2018]; Python with keyword arguments and
defaults in the signature. Okkama took Python's answer and made it the
rule: named arguments with defaults, so the common case is the empty
constructor and a special case names only what differs (Section 22.4).

*How does the library reach the world?* Most libraries reach it directly:
`time.Now()` in Go, `datetime.now()` in Python, `System.currentTimeMillis()`
in Java. Testing such code means patching the world. Okkama's library asks
for the world as a value (Section 22.6), which is the object-capability
answer, and it is the one place where std is stricter than all three.

*How many ways are there to do a thing?* "There should be one — and
preferably only one — obvious way to do it" is a line of the Zen of Python
[@peters2004], which the Python library itself does not always keep.
Okkama writes the rule into the library's principles and makes a second
way justify itself in the module's comment, which turns a slogan into a
review checklist.

*What is an object for?* Here Okkama is furthest from the mainstream and
closest to Smalltalk [@goldberg1983] and to Elegant Objects
[@bugayenko2016]: an object is a mechanism that answers questions, not a
record with getters (Section 22.3). The mainstream libraries are full of
data carriers, and they work; Okkama's bet is that a library without them
reads better and changes more safely, and the review of 0.5.4 was the
first large test of that bet.

## 22.14 What the style costs

A style that removes accessors, overloads and second ways has costs, and
they should be named.

- **More objects.** A question that another library answers with a
  function becomes an object with an action: `Crc32(bytes).checksum()`
  where Python writes `crc32(bytes)`. Each is small, but there are more of
  them to name and to find, and `okkama man` is part of the answer to the
  finding.
- **Less familiar shapes.** A programmer arriving from Java looks for
  `getStatus()` and finds a view, `page::Head::status`, or an action named
  for its answer. The shape is learnt once, but it is learnt.
- **Renames have a price.** Making one name mean one thing renamed 406
  actions across std in one review. Programs written before 0.5.4 had to
  follow; the library pays this kind of cost in bursts rather than in
  small drifts, and it is why the review happened before a 1.0 that would
  have frozen the names.
- **The rules are a discipline, not a proof.** The compiler enforces the
  language — private fields, no downcasts, typed failures — but not that a
  module asks for its clock or reads like `json`. Those hold because the
  library is reviewed against written principles, and a module written
  outside std can ignore them.

None of these costs is large next to the alternative, a library that every
programmer has to learn one module at a time. But they are the reason the
principles are written down: a style that is only remembered drifts, and a
library of five hundred modules drifts fast.

## 22.15 Codecs: one object per direction

The encoding modules show the style at its smallest. Every codec is two
objects, named for what they hold once the work is done:
`Base64Encoded(bytes).string()` is the text, and
`Base64Decoded(text).bytes()` the bytes; `Utf8Encoded`,
`Utf8Decoded`, `QuotedPrintableEncoded`, `Base85Decoded` and the rest
follow the same shape. Choices that vary — an alphabet, the padding, a byte
order — are arguments (`Base64Alphabet.url`, `padding: false`,
`ByteOrder.little`), never a second family of objects. What has a usual
answer defaults to it: Base64 to the standard alphabet with padding, UTF-16
and UTF-32 to big-endian. Base85 has none, and requires an alphabet.

Decoding is strict. Input that is not exactly the encoding fails with the one
error of the domain, carrying the name of the encoding and the offset of the
first violation: `EncodingError.malformed(encoding, offset)`. Offsets count
Unicode scalars for text inputs and bytes for byte inputs, so they point at
what a person sees in the input. No decoder repairs, skips or replaces on its
own: one that guesses produces data nobody asked for. The single exception is
asked for by name — `Utf8Decoded(bytes).lenient()` puts U+FFFD where the bytes
are not UTF-8, for a log or a stream whose damage must not stop the reader.

The objects are thin; the work is done by natives, and how it is done is
not part of the API. 0.5.8 rewrote most of them without changing a single
result: base64, base32 and base85 decode through a lookup table in one pass
instead of searching the alphabet for every character, quoted-printable
encodes a line in one pass instead of moving every token of it, and the
validity checks no longer decode into a buffer they throw away. Each rewrite
was first pinned by tests that pass on the old code: the published
behaviour, byte for byte, was the specification. That is the library's
efficiency principle at work: the surface stays put while the
implementation underneath it changes.

## 22.16 A worked example: time zones without the host

Time zones show the library's rules under the most pressure. The rules change
by government decree, the host's database may be out of date, and local
times can be missing or repeated. `time/zone` answers every question from a
database bundled with the toolchain and never from the machine it runs on.

{{example:22-zones}}

- **Deterministic answers.** `Zone("Asia/Qostanay")` reads the bundled IANA
  database (2026c) and never the host's configured zone or files. The same
  program gives the same answer on every machine, and
  `TimeZoneDatabaseVersion()` says which rules it used. That matters here:
  Kazakhstan moved Qostanay and Almaty from UTC+6 to UTC+5 on 1 March 2024,
  a change shipped in tzdata 2024a [@iana2024a]. A host with older data
  would place the 19:00 call an hour off. With the database bundled, the
  rules change only when the toolchain does, and the change is visible.
- **The zone is a value.** Converting an instant to local time takes a
  `Zone` argument. There is no "local" default to read from an environment
  variable (Section 22.6).
- **A missing local time is a failure, not a guess.** On 8 March 2026,
  New York's clocks jump from 02:00 to 03:00, so 02:30 does not exist that
  day. `instant` throws `TimeError.skipped` instead of choosing a nearby
  moment. A repeated time in autumn takes the earlier instant unless the
  call says `fold: Fold.later`, so the choice is written in the code.

Other libraries make other choices on each of the three points.

- **Python.** `zoneinfo` reads the system database, or the `tzdata`
  package where the system has none [@pep615]. A wall time in a gap is not
  an error: PEP 495's `fold` attribute picks the offset from before or
  after the transition [@pep495].
- **Java.** `java.time` ships its own copy of tzdb with the runtime, updated
  with the JDK. `ZonedDateTime.of` resolves a gap by shifting the local time
  forward by the length of the gap [@javazdt].
- **Go.** `time.LoadLocation` reads the host's zoneinfo. A program that
  imports `time/tzdata` embeds a copy instead [@gotzdata].

Okkama takes Java's bundled database and refuses Java's and Python's
silent adjustment of a gap. The cost is a `try` around conversions of user
input, and a toolchain update to receive new rules. What it buys is the
library's promise in a domain where it is hardest to keep: an answer that
does not depend on where the program happens to run.

## 22.17 The families on tasks

The rules of this chapter hold across the whole library. This section shows
the families one task at a time, each with the smallest program that does
something useful with it. Every family answers in the form people use and
reports its failures as its own named errors.

### Tables: `csv`

{{example:22-csv}}

`CsvRecords` reads a document with a header, and each record answers by
column name (`record.int("qty")`), so the program never counts columns.
`Csv` writes rows, each value by its own `string()`, and quotes only what
needs quoting: the field with a comma, and the field with a quote, whose
quote doubles. The dialect (separator, quote and line end) is a value. A
document that is read may end its lines with LF or CRLF; a written one ends
them with CRLF, as RFC 4180 does, unless the dialect says otherwise. A
malformed document is refused whole: `CsvError.invalid` names the line, the
column and the reason, and no record of it is given. `CsvReading` reads a
file or an upload as it comes, in the same words, with `for` or `for await`;
it has already given the earlier records when it meets a mistake.

### Addresses: `url`

{{example:22-url}}

`Url(text)` is a URL, checked when it is made and kept in one spelling. Its
parts are read through a view (Section 12.8): `page::Parts::host` is a
`Maybe<string>`, because a URL may have no host. `port()` is the port to
connect to, the written one or that of the scheme. `query()` gives the
parameters, a `UrlQuery` read by name like a json object. `resolved` follows
RFC 3986: `../api/ref` from `/docs/guide/intro` climbs out of `guide`, and the
authority stays. A parameter is added with `page + QueryParameter("v", 3)`, and
`page - "v"` takes every one of that name away; both give another URL. What is
no URL is `UrlError.malformed`, with the offset and the reason.

### Bytes: digests and encodings

{{example:22-bytes}}

A digest is a value over an ordered history of bytes. `state(more)` returns
a successor over the longer history and leaves the digest it came from
unchanged, so hashing in pieces gives the digest of the whole without a
mutable hasher. Text is hashed as UTF-8. The encodings come in pairs, one
object per direction (Section 22.15): `Base64Encoded` turns bytes into text
and `Base64Decoded` turns the text back into bytes. Text to bytes is itself
an explicit step (`Utf8Encoded`); no encoding guesses a character set.

### Configuration: `toml`

{{example:22-toml}}

`ParsedToml(text).root()` is a table read like a json object: `text`, `int`
and `get` name a key and the type the program wants there, and a key that
may be missing goes through `maybe`, whose answer is a `Maybe` the program
settles with `else`. An array, of tables too (`[[mirror]]`), is `list(name)`,
which the loop takes one by one. Nothing is parsed when the object is made:
`root()` reads the text, and a mistake in it (here a key given twice) is
`TomlError.malformed` with the offset, the line and the column. Dates and times
are those of `time`. TOML's `inf` and `nan` are read by `special(name)`, never
as a float, because Okkama's floats are finite. A table changes by member, as a
json object does, `server + TomlMember("port", 9090)` and `server - "port"`, and
`string()` writes the document; comments are not kept.

### Documents: `xml`

{{example:22-xml}}

An element answers by name in the same way: `text("title")` for the text of
the first element with that name, with the entities already decoded (`&amp;`
reads as `&`), `int`, `float`, `number` and `boolean` for a value of that kind,
`list("item")` for all the elements with the name. An attribute is asked for
with an `@` before its name, `text("@version")`. What may be absent is asked
through `maybe`: `item.maybe("price").number()` is a `Maybe`. Everything that
does not fit is an `XmlError`; `XmlError.malformed` has the offset, the line
and the column.

Writing goes the other way, from values: an element is a name and its parts,
or a name and a value, and `string()` is its text with the escaping done.
`pretty()` puts an element on a line. An element changes by part, as a json
object does by member: `note + XmlElement("count", 3)`, `note - "sum"`.

A name in a namespace is asked for as the document writes it, `text("dc:title")`,
or by the namespace itself, `text("{http://purl.org/dc/elements/1.1/}title")`,
and then the prefix in the document does not matter. An element cut out of a
larger document declares the namespaces that it uses, so it keeps its meaning.
Limits on depth, on size and on the number of items are constructor arguments,
as for json.

### Pages: `html`

{{example:22-html}}

`ParsedHtml` reads a page the way a browser splits it into tags and text, by
the tokenizer of the HTML standard, so there is no malformed page and no
error to catch: the attribute without quotes, the tag in capitals and the
paragraph that nobody closed are all in order. The page is walked with `for`,
and each step is a case of `HtmlEvent`: a start tag, the name of an end tag,
text with its references read, `raw` for the contents of a script or a style,
in which `<a href=x>` is not a tag, a comment, a doctype, an instruction. The
common question has a shorter form, `tags("a")`, and a tag answers by the name
of an attribute with a `Maybe`, since any may be missing. What the module does
not do is build a tree: it does not close the paragraph for you. In the other
direction `HtmlTag` writes a tag from values and `EscapedHtml` makes any text
safe between tags and inside a quoted attribute; whole pages are the work of a
template (Section 22.18).

### Identifiers and media types: `uuid`, `mime`

{{example:22-ids}}

A UUID read from text answers in canonical form, lower case, and tells its
version and variant. Two are equal when their bits are, however they were
made. A UUID made from a name, `Uuid(namespace:, name:)`, is the same on every
machine; that is the one to use for keys derived from data. `RandomUuids()`
draws one that tells nothing. `OrderedUuids()` makes keys that sort by the time
they were made, each after the one before it, so a table grows at its end;
`time()` reads that time back, as a `Maybe`, for most UUIDs hold none. Both
makers take a source of randomness, the system's unless told (Section 22.6). A
media type is read into its type,
subtype and parameters; the values keep their case, all but a charset, whose
name has none and is given in lower case. Mapping a
file name to a media type is a table the program chooses: `MediaTypes()` is
the library's built-in table, `MediaTypes(["okk": "text/x-okkama"])` one of
the program's own, the same constructor reads the text of a `mime.types` file,
and `+` joins them, the later one first. A name that no table knows has no
type, so `type` answers a `Maybe`, and the program says what such a file is.

### Numbers: `math`, `statistics`, `locale`

{{example:22-numbers}}

Money is a `Decimal`: adding, subtracting and multiplying keep every digit,
and the two operations that must drop digits, `divided` and `rounded`, take
the scale and the `Rounding` as arguments, so no rounding mode is a hidden
default (`half_even` and `away_from_zero` part ways on `2.5`). `+`, `-` and
`*` take another decimal or an integer. A decimal's `string()` is its
shortest text, one spelling per value: `1.20` is written `1.2`, and
`string(2)` writes both digits. Showing an amount to people
is a separate step through a locale: the same number is `€60,070.00` in
English and `60.070,00 €` in German, with the grouping, the separator and the
symbol's place taken from the locale data. `Sample` gives the usual summary
of a sample (mean, median, deviation, quantiles) and `Pairs` a least-squares
line. A float's `round()` takes no scale and returns an integral `float`, so the example rounds to
hundredths by hand. `Numbers.accurate_sum()` keeps the terms a plain float
sum loses: `1e16 + 1 - 1e16` is `0` in floating point and `1` exactly.

### Secrets: `crypto`

{{example:22-crypto}}

For password storage, keep the Argon2id hash: `PasswordHash` draws a salt of
its own for every password, and `PasswordCheck` compares an attempt with the
stored text in constant time, so how long the check takes says nothing about
how close the attempt was. Both are slow on purpose, some 15 ms, and run on a
thread of their own: that is why they are awaited, and why a server answers
others while somebody logs in. When the cost is raised one day,
`PasswordCheck(…).outdated()` tells which hashes to renew at the next login.

Keys and passwords travel as `SecretBytes`, a resource that never shows its
bytes when printed or compared; `close()` overwrites them, though a copy the
program took with `bytes()` may remain. `SecretBytes(32)` is a new random key.
`Hmac` signs a message with a key, and `matches` checks a tag, as bytes or as
hex, again in constant time.

`AesGcm` encrypts data. It draws a fresh nonce for every message and puts it in
front, so the program has nothing to keep but the key. Opening verifies the tag
before releasing plaintext: a single changed byte is
`CryptoError.authentication_failed`, never a quietly different plaintext. The
second argument, `sealed(text, "order 7")`, is a context that is not secret and
not stored but must be the same at opening, so a message cannot be moved to
another place.

Keys that sign are in `crypto/key`, read from the PEM files that OpenSSL writes,
and `crypto/jwt` makes and checks JSON Web Tokens with them.

### Packing: `compression`, `archive`

{{example:22-packing}}

Every decompressor has a `limit` on what it may produce, 1 GiB unless told
another, so a small input cannot unfold without end (a decompression bomb): going
over the limit is `CompressionError.over_limit`, without returning output beyond
it. Text goes in as it is, `GzipCompressed("tea")`, and comes out with `text()`. A
stream goes through a codec: `CodedReading(file, GzipDecompressor())` reads what a
`.gz` file holds, and `CodedWriting(file, GzipCompressor())` writes one. The limit
bounds output size, not all codec working memory. What goes into an archive
is an entry, `ArchiveFile`, `ArchiveDirectory` or `ArchiveLink`, the same for ZIP and TAR:
`ZipArchive(entries).bytes()` makes the whole archive at once, and the example writes
one entry by entry to any `Writing`, here a buffer in memory; the list of the entries goes out
when the writer closes. `ParsedZip` reads the list at once and unpacks a file when its
`bytes()` or `text()` is asked for, all of it within `ArchiveLimits`, which have defaults
and take a named argument where a program wants less. Everything that goes wrong is an
`ArchiveError`. An entry's path is checked when it is made and when it is read:
`../escape.txt` is `ArchiveError.unsafe_path`,
which blocks textual parent traversal. This is lexical path validation;
safe extraction must also enforce destination containment and prevent
symlink traversal or races.

### Languages: `i18n`, `locale`

{{example:22-locale}}

A message with a number in it has as many forms as the language has plural
categories: English has two, Russian has four, and which one a number takes
is a rule of the locale, not of the program (`21` takes the same form as
`1` in Russian, and `1.5` takes a form of its own). `Translations`
holds the messages of a language, `PluralForms` the forms of one of them, and
the count given to `text` picks the form; `PluralNumber("1.5")` is a count that
keeps its fraction. Several `Translations` make one, in which the later wins,
and a `GettextCatalog` read from a `.po` or `.mo` file can be one of them. The locale data is CLDR's, pinned
in the library, so the output does not depend on the host: a list is joined
as the language joins it (an Oxford comma in English, `и` in Russian, `、`
in Japanese), and a date is written in its words. Two things do come from the
host: the system's locale, which the program asks for explicitly, and
locale-aware sorting (`LocaleSorting`), which needs the pinned ICU library
and says so with `LocaleError.unavailable` when it is missing. The words of the
list are not translated: the program translates them, as its messages.

### Settings and logs: `config`, `logging`

{{example:22-config}}

Settings come from several sources: defaults, a document (TOML, JSON or
INI), the environment, the command line. `Settings` takes them in order, a
later one winning key by key, and every value remembers its source, so a
program can say that the port came from `$APP_PORT` and not from
`app.toml`. A key is a dotted name, a table and its member. Only the
environment variables listed with a key are read, and the environment is
itself a value: `Environment()` copies the run's host-session snapshot, and
`Environment(values: ...)` gives exactly the ones listed, which is how a test
or an example stays independent of the host. Reads are those of every
structured source (Section 22.10): `int(key)` requires the setting,
`maybe(key).int()` answers a `Maybe`, `get("server")` steps into a group,
and `list(key)` returns every value. Whatever is wrong is a `SettingError`
that names the key and the source, or the document and the line.

A logger writes to a destination, and a destination is a role: the
library's text and JSON streams, a file with rotation, syslog, or, as here,
the program's own object. A record below the logger's level costs one
question inside the logger and builds no record. Call arguments are still
evaluated first; guard costly fields with `log.enabled(LogLevel.debug)`.
Destinations wrap one another: `RedactedLogs` writes
the named fields as `[redacted]`, at any depth, before anything reaches the
destination it wraps, so those fields never reach the log in clear text.
Messages and other fields are not redacted by that field-name policy. The
example's own destination leaves out the time and the process id, so its
output is the same on every run.

`Logger("shop")` defaults to `StderrLogs()`: it formats the same text
lines, then gives their UTF-8 bytes to a bounded host buffer whose writer
runs off the task scheduler. Servers and async code can use it directly;
`StderrLogs(json: true)` selects JSON. `log + JsonField("request", id)` is a
logger whose every record has the field, and `log.child("db")` is called
`shop.db`. After the tasks that log have settled,
call `await log.drain()`; the host waits at most two seconds, and
`WebApplication.listen()` does this at shutdown. A full buffer drops whole
lines and reports their count in the stream; `dropped()` reads the shared
process-wide total. EPIPE is silent. `limit:` defaults to 1 MiB and sets the
process-wide limit once at construction. `Stderr()` stays synchronous, and
`QueuedLogs` is for asynchronous deliveries: it cannot make a synchronous
stream write non-blocking. Custom `LogWriting` destinations implement
`async drain() is void`, a no-op when writes already finish synchronously.

### The network's formats: `mail`, `net`

{{example:22-net}}

The protocol families come in two halves: the formats, which are values,
and the sessions, which need a connection and authority (Chapter 21).
The formats work with no network at all, so they can be tested and used
offline. A mail message is read from its wire form, CRLF line ends
included. It answers with its `subject()`, its `addresses("From")`, its
`date()`, its `text()` and its `attachments()`; any other field is read by
name from `headers()`. An address has a `name()` and an `address()`. Writing
goes through `MailMessage(from:, to:, subject:, text:)`, which stamps the date
and a fresh `Message-ID`; a test passes its own clock and randomness for a
fixed result. Several addresses are one text with commas, and `content:` in
place of `text:` takes a message of several parts. An `IpNetwork` is a
collection of addresses: `address in network` asks whether one is inside, and
`for network -> address` walks them. An address knows what it is for:
`private()`, `loopback()`, `global()` and the like.
The public suffix list, pinned in the library, says which part of a host
name an organization registered: `example.co.uk` under `co.uk`, and the whole
of `ada.github.io`, because `github.io` is a suffix under which anyone may
register. A suffix itself belongs to nobody, and `registrable()` gives `none`
for it. A host name with letters outside ASCII keeps them for people
(`unicode()`) and travels as IDNA (`ascii()`).

## 22.18 Templates

{{example:22-template}}

`template` renders text at run time in the style of Mojolicious templates.
`TextTemplate` and `HtmlTemplate` take the source, named `includes` (name to
source) and custom `filters`, and fill the template from a `%string:string`
map: a template takes text in and gives text out, with no expressions and no
access to objects. `<%= key %>` inserts a value, `<%== key %>` inserts it raw,
`<%= include "footer" %>` inserts another source with the same values, and
`<%# … %>`, `<%%` and `=%>` mean what they mean in `template2`. Keys are
identifiers; `keys()` lists the ones a template needs, through its includes, and
a missing one fails with `TemplateError.missing_value(name)`.

The only difference between the two objects is the default for `<%= %>`:
`HtmlTemplate` escapes the value for HTML (`& < > " '`), `TextTemplate` leaves
it as it is. `<%== %>` is raw in both. There are no rules about where a value
may go: a value in `href`, `src`, an event attribute or a script is written
there like any other, escaped by `<%= %>` and nothing more.

Everything else is a filter, written after the value and applied from left to
right before the tag's own escaping: `<%= query | url %>`, `<%= name | f("a", 3) %>`.
`template/filter` ships five: `html` (entities, for HTML assembled in a
`TextTemplate` or a raw tag), `url` (percent-encodes a query or path
component), `json` (a JSON string literal), `js` (the content of a quoted
JavaScript string) and `safe_url` (keeps relative references other than
`//host` and `http`, `https`, `mailto`, `tel` URLs, and replaces anything else
with `about:invalid#unsafe`). A filter of your own is a name and an action,
`TextFilter("shout", …)`. One that takes arguments is an object that does
`TemplateFilter`: a `name()`, a `validate(arguments)` that refuses bad arguments
when the template is parsed, and a pure `apply(value, arguments)`.

Every failure is a `TemplateError`, and it says where: `syntax`, `wrong_filter`,
`missing_include`, `include_cycle` and `over_limit` begin with the source, the
line and the column. The source is `<template>` or the names of the includes on
the way to it, `page > footer`. `TemplateLimits` bounds source size, tokens, includes, depth,
filter work and output. `HtmlTemplate.rendering(values)` returns an
`HtmlRendering`, which `HtmlReply` sends.

Loops, sections and typed values are `template2`'s job: `template` is for text
whose shape is fixed and whose values arrive as strings, such as mail, messages
kept in a database and pages edited by users.

### Typed templates (`template2`)

Write `.tok` templates and pass typed parameters to `Template2().render`.
A Blade `[[generate]]` step with `inputs = ["views/**/*.tok"]` and
`generator = "std:template2/generate"` names templates relative to `views/`,
without the extension: `views/admin/users.tok` is `"admin/users"`.

```html
% import "blog" take Post;
% params (posts is @Post::Card);
% layout "layouts/main", title: "Posts";
% for posts -> post {
<%= include "card", post: post %>
% }
```

The parameter declaration is optional for pages without parameters. Imports
precede parameters; a layout follows them, before the body. Layouts declare
`content is Html` and insert the page with `<%= content %>`. Includes and layouts
resolve by name during generation; unknown names and invalid parameters are errors.
A template may include itself, as a comment with its replies does.

```okkama,ignore
import "template2" take Template2;

let page = Template2().render(=> "posts", :posts);
page.write(destination);
// In a web handler: HtmlReply(Template2().render(=> "posts", :posts))
```

The explicit project import is `"template2"`; standard modules such as
`"template2/html"` remain available. `render` returns `HtmlRendering`, which
provides `write(destination)` and `html()`. Each template becomes one flat keyed
action: the literal key selects its signature before ordinary parameter checking.
Different templates may have identical parameter types or different parameter
names. Defaults retain their source-module scope and may be omitted. Unknown
keys are compile errors; no template path is looked up at runtime.

The syntax follows Mojo::Template: `<% code %>` and `% code` execute Okkama;
`<%= expression %>` and `%= expression` insert escaped values; `<%== expression %>`
and `%== expression` insert raw values in text. `<%# comment %>` and `%# comment`
emit nothing. `<%%` and `%%` emit literal delimiters, `=%>` trims surrounding
whitespace, and a trailing backslash continues a text line. Code lines consume
their newline. `% let fragment = begin` captures HTML until `% end`.
`<%= include "panel", title: "Posts" begin %> … <% end %>` passes captured HTML
as `content`; blocks nest.

`<%= %>` escapes strings and scalars for HTML, quotes included, wherever they
land; `<%== %>` inserts them raw. `Html.trusted(text)` admits trusted markup,
and `Html` and rendered pages are inserted as they are. The generator does not
refuse values by place: `href`, `src`, event attributes, scripts and unquoted
attributes take values like text does. Filters are the same as in `template`
and run left to right before escaping: `<%= link | safe_url %>`,
`%= title | url`. A project filter is declared once in the template, after its
import: `% filter slug = filters.Slug();`. A `|` at the top level of a tag
starts a filter, so bitwise OR goes in parentheses, `<%= (a | b) %>`. Built-in
filter arguments are checked during generation and custom ones on the first
rendering; a filter takes strings and scalars, and anything else is a compile
error at the expression.

Generation performs no runtime template parsing. Build artifacts live under
`target/generated/`; ignore `target/` in version control. The language server
maps template diagnostics to `.tok`, completes keys in `render(=> "…")`, shows
the selected signature and opens the `.tok` on definition. A near typo offers a
spelling fix. “Add key” creates a new `.tok` in the configured template root and
regenerates normally; it never edits `target/generated`, overwrites an existing
file or escapes the template root. A `% params` declaration uses named arguments
only when their types are known; otherwise complete the declaration yourself.
See `examples/blog-template2` for a complete project.
