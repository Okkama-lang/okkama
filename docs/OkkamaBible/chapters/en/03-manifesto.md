# Chapter 3. The Manifesto, Rule by Rule

Chapter 1 gave the razor; Chapter 2 gave the history it cuts through. This
chapter states Okkama's rules one by one. For each rule it says what the rule
removes, why — with the strongest argument from the literature — what the
compiler answers when a program breaks it, and what the rule costs. The
later chapters teach each construct in detail; here the aim is to see the
whole design at once and to see that it is *one* design: the rules support
each other, and removing one would weaken several others.

Every rejected program in this chapter is real. `build.py --check` compiles
each one and compares the compiler's message with the text printed here.

## 3.1 Rule one: objects expose behaviour, not state

An object's fields are visible only inside the object. There is no syntax to
read another object's field, no `public` modifier to open one, and no getter
generated from a field. An object is used through its actions.

{{example:03-field-rejected}}

**Why.** Information hiding is the oldest principle of modular design:
Parnas showed in 1972 that a module should hide the decisions most likely to
change, and that the representation of data is the first among them
[@parnas1972]. Cook's analysis of objects adds that an object is defined by
its interface alone; two objects with different representations that offer
the same actions are interchangeable [@cook2009]. If a field can be read from
outside, its representation becomes part of every reader's contract, and it
can never change again.

Getters do not solve this — they restate it. A getter for every field is a
public field with a function call around it. *Elegant Objects* argues that an
object should be asked to *do* something with its data, not to give it away
[@bugayenko2016]: not `invoice.total()` followed by formatting in the caller,
but `invoice.printed(format)`. Okkama does not forbid an action that returns a
field's value — `cents() is int { cents; }` is legal and common — but it makes
that a decision written in the object, not a default.

**Cost.** Some objects really are just data: a point, a date, a row from a
database. For them, actions that return fields are boilerplate. Okkama's
answer today is to write them; a future shorthand is discussed in Chapter 27.

## 3.2 Rule two: state is bound at construction, and constructors guard it

An object's state is declared with `has` and bound when the object is
constructed; after that it never changes. A constructor's job is to bind
fields and to check that together they make sense. If they do not, the
construction does not complete.

{{example:03-invariant}}

**Why.** Successful construction establishes the checked invariant, so
actions need not re-check it. Successors must preserve it themselves. A
constructor may publish `self` early, but calling its actions before
construction completes fails at run time (Section 12.10). Meyer's *Design by
Contract* made class invariants the centre of object-oriented correctness
[@meyer1992]. Alexis King's "parse, don't validate" gives the modern form of
the same advice: turn an unchecked value into a type that *cannot* hold an
invalid value, once, at the boundary, so that the rest of the program never
asks again [@king2019]. A `Percent` in the program above is not an `int` that
someone hopefully checked; it is a value that cannot be 150.

`confirm condition else throw Error` is the tool: without `else`, a failed
`confirm` is an uncatchable runtime error — a bug in the program; with `else throw`, it is a
typed error that a caller can handle (Rule eight).

**Cost.** Validation in constructors means construction can fail, so code
that creates objects from untrusted input must be ready for a typed error.
That is the point of the rule, but it moves work to the edges of a program
where Java code would often skip it.

## 3.3 Rule three: change is a new object

An action that "changes" an object declares the successor type `^T` and
returns a new object of the same kind with some fields re-bound
(`^opened = true`). The old object is unchanged and still usable. A caller
that drops the successor has almost certainly made a mistake, so dropping it
is an error.

{{example:03-discard-rejected}}

**Why.** Moseley and Marks identify mutable shared state as the main source
of accidental complexity [@moseley2006]; Bloch's first advice about classes is
to minimise mutability, because immutable objects are simple (one state),
thread-safe without locks and freely shareable [@bloch2018]. Successors give
the convenience of "changing" an object — `cart.addition(item)` reads like a
mutation — without the aliasing: whoever held the old cart still holds the
old cart. The must-use rule closes the most common bug of immutable APIs in
other languages: calling `date.plusDays(1)` and forgetting that it returns
the answer instead of changing `date`.

Purely functional data structures show that this need not be slow: persistent
lists, trees and maps share most of their structure between versions, so a
"new" version costs logarithmic work, not a full copy [@okasaki1998].

**Cost.** Performance and vocabulary. A new object per change costs an allocation; repeatedly rebuilding a collection can be quadratic (Chapter 8). Every state the program cares about must be named and returned, so long update chains are more verbose than assignments.

## 3.4 Rule four: there is no null

No value stands for "nothing". `null`, `nil` and `none` are not values; the
words `null`, `nil` and a bare `none` do not even parse.

{{example:03-null-rejected}}

A value that may be absent has a type that says so — `Maybe<T>`, with cases
`some(value)` and `none` — and the program must open it before using the
value inside: with `else` for a fallback or with `match`. A map
lookup that may miss takes an explicit fallback; an action that cannot answer
throws a typed error, and `try?` turns such an error into a `Maybe` when
absence is the honest answer.

{{example:03-absence}}

**Why.** Tony Hoare, who introduced the null reference in ALGOL W in 1965,
called it his "billion-dollar mistake": it was easy to implement and has
caused innumerable errors, vulnerabilities and crashes since [@hoare2009]. A
null reference is a value of *every* reference type that supports *none* of
that type's operations — a hole in every type of the program. Languages of the
ML family never had it: absence is a separate type, `option` or `Maybe`, and
the type checker forces the programmer to handle it [@pierce2002]. Okkama
takes the ML answer and makes the handling syntax short, so that the honest
version costs no more typing than the dangerous one.

**Cost.** Code that ports a design built on null must decide, at each place,
what absence *means*: a default, an error, or an explicit `Maybe`. That is
work. It is work that the original design skipped, and that its users paid for
later.

## 3.5 Rule five: conditions are booleans

`if`, `confirm`, `&&`, `||` and `!` accept exactly `bool`.
There is no truthiness: zero, the empty string and the empty array are
present values, not "false".

{{example:03-truth-rejected}}

**Why.** Truthiness merges two questions — "is it there?" and "is it true?" —
into one, and the merge is different in every language: `0` is false in C and
Python but true in Ruby; `"0"` is false in PHP and Perl and true in Python; an
empty array is false in Python and true in JavaScript. A condition should say
what it tests. `if count > 0` says it; `if count` makes the reader recall a
convention.

**Cost.** A few characters per condition, and occasionally an explicit
`.size() > 0` where other languages write the collection alone.

## 3.6 Rule six: numbers are exact, and categories never mix silently

Okkama has four numeric categories — `int`, `byte`, `rat` and `float` — and
does not convert between them implicitly. `int` arithmetic is exact: it never
overflows, because a result that does not fit 64 bits becomes a big integer.
Dividing two integers gives an exact rational (`7 / 2` is `7/2`, not `3`).
Comparing an `int` with a `float` is an error, not a guess.

{{example:03-mixed-rejected}}

**Why.** Silent overflow has caused famous failures: the Ariane 5 maiden
flight was lost in 1996 because a 64-bit floating-point value was converted to
a 16-bit integer that could not hold it [@lions1996]. Silent truncation in `7 / 2 == 3`
and silent rounding in `0.1 + 0.2 != 0.3` are among the most common surprises
of new programmers, and Goldberg's classic survey shows how subtle
floating-point reasoning is even for experts [@goldberg1991; @ieee754].
Okkama keeps `float` for when binary floating point is what the problem
wants — physics, graphics, statistics — and makes the exact categories the
default for counting and money. Mixing them is a decision the programmer
writes down: `int(x)`, `x.float()`, `x.rat()`.

**Cost.** Speed and ceremony. Exact integer arithmetic must preserve results beyond fixed-width bounds; rationals are slower than floats. Explicit casts such as `int(amount * percent / 100)` take characters other languages do not ask for. Chapter 5 explains these costs.

## 3.7 Rule seven: roles instead of inheritance

There is no class inheritance. Behaviour is shared by *composition* — an
object holds other objects in its fields — and abstracted by *roles*: named
sets of actions that an object declares it performs with `does`. Roles are
nominal: an object that happens to have the right actions does not perform a
role unless it says so.

**Why.** Chapter 2 told the story: inheritance breaks encapsulation
[@snyder1986], produces fragile base classes [@mikhajlov1998], and is safe
only when subclasses preserve behaviour, which compilers cannot check
[@liskov1994]; the standard advice is to prefer composition and program to
interfaces [@gamma1994; @bloch2018]. Okkama keeps the interface and drops the
implementation inheritance. Roles are nominal rather than structural because
a shared method name is not a shared contract: an object with `close()` that
closes a file and one with `close()` that closes a deal should not be
interchangeable by accident.

**Cost.** Forwarding. A decorator must implement every action of its role,
even the ones it only passes on. Default action bodies in roles would remove
that, and were declined on purpose (issue #146): a role with code in it is a
base class again.

## 3.8 Rule eight: failures are typed, and bugs are not exceptions

A failure the caller may handle is a *thrown error*: a value of an error
enum, caught by naming its type or case. A failure that means the program is
wrong — a failed `confirm` without `else`, an impossible state — is an
uncatchable bug failure, reported as a runtime error or an explicit *panic*. There is no catch-all handler and no
`finally`; cleanup is `defer` and `destroy` (Rule nine).

**Why.** Goodenough's 1975 paper set out the questions every exception
mechanism must answer — which failures a caller sees, whether execution can
resume, how cleanup happens [@goodenough1975]. Forty years of practice gave
an answer that Joe Duffy summarised from the Midori project: *recoverable*
errors — a missing file, a refused connection — belong in the type of an
operation and must be handled by its callers; *bugs* — a broken invariant, an
index out of range — cannot be meaningfully handled by the code that hit them
and should stop the computation ("abandonment") [@duffy2016]. Erlang's "let it
crash" reaches the same conclusion from fault-tolerant systems: a component in
an unknown state should stop, and a supervisor should decide what to do
[@armstrong2003]. A catch-all handler mixes the two kinds and tempts the
program to continue in a state nobody understands.

**Cost.** Programs must name what they catch, and wrapping errors from one
layer into another's vocabulary is explicit — sometimes repetitively so.
Named handlers shared by several `try` blocks were proposed for it and
declined (issue #148, Chapter 10).

## 3.9 Rule nine: resources are released deterministically

An object whose type declares `destroy` is a *resource*: an open file, a
socket, a database connection, a lock. Resources initially belong to the scope that
created them; returning a resource can transfer ownership. `destroy` runs
when the current owning scope exits — normally, by
`return`, or by failure — in reverse order of creation. `defer` registers
cleanup for the current block. There are no finalizers and nothing to forget
in a `finally`.

Stroustrup’s RAII ties resource release to scope exit [@stroustrup1994]. Automatic memory management alone does not guarantee timely release of files or connections. Okkama guarantees deterministic destruction of resources (Chapter 11).

**Cost.** A resource must have a clear owner. Programs that share a resource
between independent owners must make one of them responsible, or use the
library's pools and leases; Chapter 11 explains the rules, and they take
practice.

## 3.10 Rule ten: authority is explicit

Code reaches the outside world — files, network, processes, environment,
clock, randomness, terminal — only through natives, and natives are grouped
by the authority they need. An embedding program can run Okkama code with
only some groups allowed, with budgets on steps, memory and output, and can
request interruption; a native outside the allowed groups fails the
program.

**Why.** Saltzer and Schroeder's principle of least privilege says every
part of a system should run with the smallest authority it needs
[@saltzer1975]. Capability systems, from Dennis and Van Horn's design in 1966
to Mark Miller's object-capability model, make authority something a program
must *hold* rather than something it has by default [@dennis1966;
@miller2006]. Okkama's object model is close to capabilities already — an
object can only use what it was given — and the native groups extend the idea
to the boundary with the host.

**Cost.** The command-line tools still give programs the full authority of the
user who runs them; finer, per-object capabilities for the standard library
are future work (Chapter 21).

## 3.11 Rule eleven: concurrency is structured

Asynchronous work is written with `async` actions and `await`; work started
inside a scope belongs to it, and a scope does not finish until its children
have finished or been cancelled. CPU-parallel work runs in isolated worker
processes started with `spawn`, which share nothing with their parent.

**Why.** Nathaniel Smith compared unstructured `go` and `spawn` statements to
the `goto` that Dijkstra removed: once a function can start work that
outlives it, a caller can no longer reason about what the function does by
looking at its call [@smith2018; @dijkstra1968]. Structured concurrency
restores the block structure — every task has a parent that waits for it — so
errors propagate and cancellation reaches everything that was started.
Process isolation for parallelism follows Hoare's communicating sequential
processes: independent processes that share nothing and communicate by
messages [@hoare1978].

**Cost.** Sharing memory between parallel workers is impossible by design, so
parallel algorithms must be expressed as messages; and the async standard
library needs more structure — groups, settlements, deadlines — than a
fire-and-forget API. Part of it is in the language already: an `await`
carries cancellation to the work it awaits and waits for that work to settle
(issue #147, Chapter 20).

## 3.12 Eleven rules in one program

The rules are easiest to judge together, in a program small enough to read
at once. Here is a money transfer between two accounts.

{{example:03-together}}

Nearly every rule of this chapter is at work in it:

- **Rules one to three.** `Account` hides its balance; a caller asks for
  `amount()`. Its constructor refuses a negative balance, so no account in
  the program can hold one. `withdrawn` and `deposited` return new accounts,
  and the bank's map still holds the old ones: the transfer computes a
  result, it does not edit the bank.
- **Rule four.** `bank.find(name)` returns a `Maybe<Account>`. The teller
  decides what absence means at this point, with `else throw`, and the
  missing account becomes the typed error `Refused.unknown`.
- **Rule five.** Every condition, `balance >= 0.rat()` and
  `sum <= balance`, is a `bool`; there is no truthiness to misread.
- **Rule six.** A third of a hundred is `100/3` exactly. The two balances
  print as `200/3` and `115/3`, and together they still make exactly 105.
- **Rule seven.** `Teller` depends on the role `Accounts`, not on
  `Branch`. A test can hand it a fake bank (Chapter 15) without touching
  `Teller`.
- **Rule eight.** An overdraft is `Refused.overdrawn`, carrying the balance
  and the amount asked for. The caller catches it by case and builds its
  own message. A bug, such as an index out of range, would not be caught by
  this `catch`.
- **Rule nine.** Each transfer opens a `Session`, a resource. It is closed
  when `transfer` ends, on the normal path and on both refusals, before the
  caller's `catch` runs. There is no `finally` to forget.
- **Rule ten.** `Teller` is given the bank it may use. It uses no global
  registry or static lookup for the bank; its locally constructed `Session`
  also writes to stdout.

Only Rule eleven, structured concurrency, is absent, because nothing here
waits. Section 20.6 shows a teller and a ledger again, with the ledger as a
task that owns its state and answers through a channel.

## 3.13 The weaknesses each rule removes

A rule earns its place by the mistakes it makes impossible, or at least
impossible to make by accident. MITRE's Common Weakness Enumeration
catalogues such mistakes by class [@cwe]. The table maps the rules of this
chapter to the classes they address, and it says what is left, because no
rule removes a class entirely.

| Rule | Weakness class | What the rule does | What is left |
|---|---|---|---|
| 2. Constructors guard state | CWE-665 Improper Initialization | Every field is bound, and every check has run, before construction succeeds | A `self` handed out of a constructor can be unfinished; calling an action before construction completes fails at run time (Section 12.10) |
| 3. Change is a new object | CWE-362 Concurrent Execution using Shared Resource with Improper Synchronization | Values are never edited, so two tasks cannot race on one | `Atomic` and `Cell` are mutable on purpose (Sections 13.11, 20.8) |
| 3. Change is a new object | CWE-252 Unchecked Return Value | A successor that is never used is a compile error (Section 13.6) | Other ordinary results may be dropped; directly discarding an async call's Future is also refused |
| 4. No null | CWE-476 NULL Pointer Dereference | Absence has an explicit type, such as `Maybe` or `Presence`; the present value must be extracted | The decision about absence still has to be right (Chapter 7) |
| 6. Exact numbers | CWE-190 Integer Overflow or Wraparound | `int` grows instead of wrapping | A number too large for the run's memory budget is refused (Section 5.2) |
| 6. Exact numbers | CWE-681 Incorrect Conversion between Numeric Types | Categories never mix silently, and a narrowing conversion checks its range | — |
| 6. Exact numbers | CWE-1339 Insufficient Precision or Accuracy of a Real Number | `rat` is exact; `float` is approximate by declaration and never holds NaN or an infinity | A `float` computation still rounds (Section 5.12) |
| 8. Typed failures | CWE-396 Declaration of Catch for Generic Exception | `catch e is Error` catches thrown errors only; a bug passes through it | A handler can still lose the error it caught |
| 8. Typed failures | CWE-390 Detection of Error Condition Without Action | A failure is thrown, not returned, so ignoring it takes a written `catch` | A `catch` that does nothing can be written |
| 9. Deterministic release | CWE-404 Improper Resource Shutdown or Release; CWE-772 Missing Release of Resource after Effective Lifetime | The scope that owns a resource destroys it on every way out | A resource held by a long-lived owner lives as long as the owner |
| 9. Deterministic release | CWE-672 Operation on a Resource after Expiration or Release | Nothing outlives the owner it borrows from | A resource closed early must refuse its own actions (Section 11.10) |
| 10. Explicit authority | CWE-250 Execution with Unnecessary Privileges | Code reaches files, network and processes through natives, and an embedder can deny native groups (Section 21.6) | A command-line program keeps its user's authority (Section 21.7) |

Rules one, five, seven and eleven do not appear. They are about the shape
of programs rather than a class of weakness: hidden state, booleans
without truthiness, composition and structured tasks make programs easier
to read and to change, and they support the rows above (structured tasks,
for one, are why a failure is never lost in a task nobody awaits), but no
catalogue entry corresponds to them alone.

The table is a claim about the language. It holds as long as the
implementation keeps the language's promises, which is a separate subject
and the business of a separate book.

## 3.14 One design, not eleven

The rules are not a list of independent prohibitions; each makes the others
work. Immutability (Rule three) makes hiding state (Rule one) cheap, because
there is nothing to protect from concurrent writers. Constructors that guard
invariants (Rule two) are only meaningful because state cannot change later
(Rule three). The absence of null (Rule four) is what lets a constructor
promise that every field is bound. Typed failures (Rule eight) let
constructors report refused input to callers. Deterministic destruction
(Rule nine) follows one current owning scope for each resource, with explicit
transfer and borrowing rules. Explicit authority (Rule ten) is enforced at
the native boundary, where the embedder chooses the allowed groups. And structured concurrency (Rule eleven) is
the same block structure as destruction, applied to time.

Remove any one rule and several others weaken. Add null back, and
constructors can no longer promise bound fields. Add setters, and invariants
need re-checking in every method, sharing needs locks, and destruction needs
to know who else holds a reference. This is why Okkama adopts the rules as a
whole rather than as options: as *Elegant Objects* argued for Java, the
discipline works only when it is complete — and only a language can make it
complete.
