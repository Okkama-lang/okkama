# Chapter 15. Fakes, tests and properties

A language that forbids mutation, setters, downcasts and inheritance also
forbids most of the tricks that testing frameworks are built on. There is
no monkey-patching, no mocking library that rewrites a class at run time,
and no way to reach into an object and set a field. Okkama's answer is
not a framework. It is three pieces of the language and a small library:

- tests are declared next to the code they test;
- every role can carry its own **fake**, a working implementation that tests
  use and other code may use too;
- assertions are a binding that exists only while a test runs;
- `testing/property` checks a claim against generated inputs and shrinks
  the first counterexample.

{{example:15-library-tests}}

## 15.1 Tests live next to the code

```typescript okkama
test "a bad id is refused" {
    let refused = test.throws(Refused) { Library(books: Books.fake()).shelve(0, "x"); };
    test.is(refused, Refused.because("non-positive id"));
}
```

A `test` block has a name and a body. It may stand at module level, inside
an object or inside a role. `okkama run -t` runs the tests of the file it
is given, in declaration order, and does not call `main`:

```text
=== RUN   Library :: a shelved title can be read back
--- PASS: Library :: a shelved title can be read back
=== RUN   a bad id is refused
--- PASS: a bad id is refused
…
PASS
```

- A test inside an object or a role is shown as `Owner :: name`. That is
  only a namespace. The test gets no `self` and no access to the owner's
  hidden actions or fields; it uses the object like any other caller.
- Names are unique within a module, and per owner for object and role
  tests. A duplicate is a compile error before any test runs.
- Each test uses the imports of the file that declares it.
- In a normal run, the parser skips test blocks without building them.
  Their bodies are not parsed or semantically checked, and do not execute
  in production. Lexing still covers the whole file: a malformed string in
  a skipped test can still prevent compilation. A fake is not skipped: it
  is code of every build (§15.4).

Without `--workers`, tests run in the runner's own process (Section 15.9).
`okkama run -t --filter TEXT` runs only the tests whose names contain
`TEXT`; with several `--filter`s, those that contain any of them. A test
may stand anywhere among an object's members, between hidden actions too;
it is still a test of the object. The standard library can
render a test report as human text, TAP, JSON or JUnit (`testing/report`),
and the command line writes human text, JSON or JUnit with `--report`
(Section 15.9).

In a Blade project (Chapter 19) `blade test` runs every test of the project, and
there is no list of files to keep. It looks through the `.ok` files under the
project's root and runs each module that has a test or a checked documentation
example, once, however many modules import it. The files of one module run
together: those of an entry, and a file that nothing imports with the module it
declares beside it, so a `value_test.ok` can test what `value.ok` hides. A
failure does not stop the other modules; the last lines name every test that
failed:

```text
=== MODULE src/main.ok
=== RUN   entry
--- PASS: entry
PASS
=== MODULE src/inner/value.ok
=== RUN   inner
--- FAIL: inner
    expected 0, got 42
FAIL

FAIL: 1 failure, 2 tests in 2 modules
    src/inner/value.ok: inner
```

The status is 1 when a test failed or a module did not run, and 4 when the
project has no tests. `blade test APP` runs the tests of the modules that one app
imports, and of the suites that import those modules. Hidden directories,
`target/`, `pkg/` and directories with a `blade.toml` of their own are not
searched. Files that are broken on purpose are left out in `blade.toml`:

```toml
[test]
exclude = ["tests/broken/**"]
```

## 15.2 The `test` binding

Inside a running test, the name `test` is bound to the current case. It is
not imported; using its assertions outside a running test fails at run time:

- `test.ok(condition)` requires an exact `bool`;
- `test.is(actual, expected)` and `test.isnt(actual, expected)` use the
  language's structural equality, deep through collections and objects,
  with its limits: a value that holds a role, a view or `any` is refused at
  compile time, as `==` refuses it (Section 4.7);
- `test.close(actual, expected, tolerance)` compares two floats: they pass
  when equal or no further apart than the tolerance, and a NaN is never
  close;
- `test.text(actual, expected)` compares two strings and names where they
  part: the scalar, its line and column in the expected text, and the text
  around it;
- `test.bytes(actual, expected)` compares two `@byte` arrays and names the
  first offset where they differ, or their sizes;
- `test.fail("explanation")` records a failure;
- `test.skip("reason")` ends the test and reports it as skipped;
- `test.throws(Type) { … }` requires the block to throw a `Type`, and
  returns the caught error for further checks.

`test.skip` is for a test that cannot run here: a missing volume, a
service that is not configured. The code after it does not run, and no
`catch` takes it, so a helper that skips cannot be overruled by its
caller. Cleanup runs as for any failure. A skipped test does not fail the
run, unless an assertion had already failed; a skip does not erase a
failure. The example also puts a test among the hidden actions:

{{example:15-skip-tests}}

A failed assertion does not stop the test. The remaining assertions still
run, and every failure is reported:

```text
=== RUN   a failing one
--- FAIL: a failing one
    expected 3, got 2
FAIL
```

An uncaught throw, a panic or a failure in cleanup ends only the current
case. Its `defer`s and `destroy`s run, and the next case starts. The
process exits with 0 when no case failed; a skipped case does not fail.

`test.throws(Refused) { … }` means exactly `try { …; panic …; } catch e is
Refused { e; }`. The error it returns is an ordinary enum value, so
`test.is(refused, Refused.because("non-positive id"))` compares the case
and the payload. There is no `test.panics`. A panic is a broken invariant,
not an outcome to assert (Chapter 10), and nothing catches it.

The binding follows the whole dynamic extent of the test, so a helper
object in another module can call `test.is` on behalf of the test that
called it. The checks of `testing` build on that (Section 15.9).

## 15.3 Why a fake and not a mock

Meszaros sorts test doubles into five kinds: dummy, stub, spy, mock and
fake [@meszaros2007]. A **mock** is programmed with expectations: "expect
`remember(7, "Dune")` to be called once". The test then verifies that the
calls happened. A **fake** is a working implementation that takes a
shortcut, such as keeping data in memory instead of a database. Fowler's
essay draws the consequence. Mocks make a test check *how* the code under
test talks to its collaborators, and such tests break when the
conversation changes even if the result does not [@fowler2007].

Elegant Objects goes further: every interface should ship its own fake, so
that tests never build ad-hoc mocks [@bugayenko2016]. Okkama makes that a
language feature. A role may contain one `fake` block:

```typescript okkama
role Books {
    remember(id is int, title is string) is void;
    title(id is int) is string;
    has(id is int) is bool;

    fake {
        has shelf is Atomic<%int:string> = Atomic([:]);
        remember(id is int, title is string) is void { shelf.replace(shelf.value() + [id: title]); }
        title(id is int) is string { shelf.value()[id]; }
        has(id is int) is bool { shelf.value().has(id); }
    }
}
```

`Books.fake()` makes one. The fake is a `Books`. Code that takes a
`Books`, like `Library`, cannot tell it from the real thing, and it has no
reason to. The test then checks *results*: the title comes back, the
second shelving of an id is refused. It does not check which calls were
made in which order.

The fake lives with the role, written once by the role's author, and
every test of every user of the role shares it. When the role changes,
the compiler checks the fake against the new contract like any other
implementation.

## 15.4 Writing a fake

- A role has at most one `fake` block.
- Its actions implement the role as an object would: exact names,
  parameter types, fixed or variadic shape, and async marker; compatible results.
- It may declare fields with `has`, and every field needs a default. A fake
  takes no constructor arguments, so nothing else could set them. Defaults
  are evaluated for each `Role.fake()`.
- It may stage successors with `^field`, like an object's successor
  (§15.5).
- An action of a fake, like a test body, may be a stub `...` (Section
  10.4) while it is not written yet. `okkama run -t` lists its line among
  the `unimplemented at` warnings before the tests start, and a test that
  reaches it fails with the panic while the other tests still run. A fake
  is code of every build, so a normal run warns of its stubs too; only the
  stubs in tests wait for `run -t`.

`Role.fake()` works in every build, not only in tests. Production code may
choose a fake where a real implementation is not wanted: a local run
without the database, a demo, a default until the real backend exists:

{{example:15-fake-in-production}}

The choice is explicit and visible: `Clock.fake()` stands at the call site,
and the fake is checked against the role like any other implementation.
Before 0.10.0 the language kept fakes out of production code
(`Clock.fake() is available only in test mode`). The fence was dropped
(#1494): a fake is a working implementation, and keeping it from the code
that needs one bought nothing. A role without a `fake` block has none, and
`Role.fake()` on it is an error: `Role "Clock" has no fake`. Mistakes inside
the fake block are reported in terms of the role and at the fake's own
code: `Fake field "value" of role "Counter" needs a default: a
fake takes no constructor arguments`, `Action "count" of the fake of role
"Counter" must return int, got string`. Before 0.5.0 they named the
generated object `Counter$fake` (#276).

## 15.5 State in a fake

A fake that only returns constants is a stub. A useful fake often has to
remember something: what was stored, how many times a door was opened. It
has two places to keep it.

**Fields and successors.** A fake's fields are ordinary immutable fields,
and its successors make new fakes, exactly as for objects:

```typescript okkama
role Door {
    opened() is ^Door;
    open() is bool;

    fake {
        has times is int = 0;
        opened() is ^Door { ^times = times + 1; }
        open() is bool { times > 0; }
    }
}
```

`Door.fake().opened().open()` is `true`; the original fake still says
`false`. This suits state that the role's own successors carry.

**A field that holds an `Atomic`.** A fake that emulates a repository
needs state that changes while the test runs, and a fake keeps it the way
production code does: in a field that holds an `Atomic` (`async/atomic`), as
`Books` above does with `shelf`. `value()` reads it and `replace(…)` puts a
new value; the map inside is an ordinary immutable value, replaced whole.

- Each `Role.fake()` gets its own `Atomic`, because a field's default is
  evaluated for each fake. Two fakes in one test never see each other's
  data.
- A successor copies the fields, and with them the reference to the same
  `Atomic`, so a fake and all its successors share one state, and data
  survives a transition without being copied.
- The field cannot be a `Cell`. A cell stays inside one piece of synchronous
  code and cannot be a field of anything (Section 25.3); a fake is an object
  like any other, and the rule is the same.
- A missing key reads as it does anywhere else: `shelf.value()[id]` on an
  absent id is a runtime error, and `has` asks first.

Until 0.6.0 the language had a separate key–value store for fakes,
`fake.storage`. It was removed (#583): it was the one place with hidden
mutable state, and a fake that keeps its state in a typed field needs no
special rules and reads like the production code it stands in for.

## 15.6 Properties

An example-based test checks the cases its author thought of. A property
states a claim about *every* input and lets the machine look for a
counterexample. Claessen and Hughes's QuickCheck made the idea practical:
generate random inputs, run the claim, and when it fails, *shrink* the
input to a minimal one before reporting it [@claessen2000].

`testing/property` follows that design:

{{example:15-property-tests}}

A property is a generator and a condition that should be true for every
value it makes:

- `AnyInteger(-100000, 100000)` makes integers from the first to the second,
  both included.
- There are 100 cases unless `cases` says otherwise. The first value is the
  simplest there is, here zero; the distance from it grows during the run,
  and the last cases come from the whole range.
- `seed` chooses the values, 42 unless told. The same seed gives the same
  values in every run.
- When a case fails, simpler values are tried until none of them fails: for
  an integer the nearest to zero, for an array the shortest with the simplest
  items. `reductions` bounds how many are tried, 1000 unless told.

The second property is false. `Cents(total: -1).rest()` is `-1`, because
`int(...)` truncates toward zero (Chapter 5): the digit of −1 cents is 0,
and the rest is −1. The report gives everything needed to see it again: the
value, the case and the seed. The value is `-1`, the simplest counterexample
there is.

A condition that throws counts as false and is reduced the same way; the
report says what it threw. Values of other types are made out of these:
`AnyMapped(AnyInteger(1, 99), …)` turns each number into an object,
`AnyArray(…)` makes arrays, `AnyFiltered(…)` keeps the values that meet a
condition, and what they make is reduced through them. `AsyncProperty` takes
an async condition.

## 15.7 A worked suite: a service with a clock and a store

A service that depends on time and on storage is the classic case for test
doubles, and the one where mocks do the most damage. Here the service
`Reminders` sees a `Clock` and a `Store` only through their roles, and each
role ships the fake its tests need.

{{example:15-service-tests}}

Three things carry the suite.

- **The clock is a constant.** `Clock.fake()` answers 10:00 every time. A
  test that needs another moment does not wind a mock; it computes its
  inputs relative to the one moment the fake defines (`remind(30, …)` is
  due at 630). Time-dependent code becomes arithmetic.
- **The store is a working store.** The fake keeps reminders in an `Atomic`
  map, answers `texts(until:)` by real filtering, and enforces a real limit.
  The second test saves two reminders directly through the fake before the
  service adds a third, and the order of the answer, by minute, comes from
  the map, not from the test's script.
- **Failures are part of the contract.** The third test fills the store,
  catches the fourth `save` with `test.throws(Unsaved)`, compares the error
  value structurally, and then checks that nothing was half-saved. A mock
  would have been told to throw; the fake throws because it is full.

No test names a call count or an argument list. If `Reminders` later caches
`due()`, or saves in a different order, the suite still passes as long as the
behaviour is the same: what the tests pin is the service's contract, not its
conversation with its collaborators.

## 15.8 Waiting without waiting: a retry policy

Some code exists to wait. A retry policy tries, waits, and tries again with
a longer wait. Section 20.11 builds a retry over a bound async action; this
one adds the waits, and this section tests them. A suite that really waits for it would take seconds per
test, and a flaky one at that. The policy below takes its clock as a
`Timing` role, so the suite replaces the clock:

{{example:15-backoff-tests}}

- **The clock writes waits down.** `Recording` does `Timing`, and its
  `wait` records the duration in a `RecordedCalls` and returns at once. The
  three tests avoid real waiting, and the second test proves that a first
  answer costs no wait at all.
- **The source follows a script.** `Stub(["down", "down", "ready"])` hands
  out its answers in order, and `Scripted` turns `"down"` into the typed
  failure the policy catches. A stub that runs out throws `TestingError.no_answer`,
  so a policy that tried once too often would fail loudly instead of
  reading a stale answer.
- **The last failure is the caller's.** With three attempts the policy waits
  twice and then rethrows `Down.unavailable(3)`. The fourth answer in the
  script is never read.

This suite counts calls, which Section 15.7 avoided, and here that is
correct. A retry policy is its schedule: one second, then two. The waits
are what it promises, not a conversation with a collaborator, so recording
them is the specification and not a mock in disguise. The test still does
not say how the policy is built. It could be a loop, recursion or a table
of delays, and the suite would not change.

`Recording` returns at once, which is right for code that waits in
sequence. Code that waits *while* other tasks run, a timeout racing an
answer for example, needs a clock that holds its waiters until the test
moves it. That is `ManualClock` from `testing/time`, and Section 20.11
uses it to time out a courier after thirty seconds that never pass.

A failed comparison of two `Duration`s reports both values by their
fields, `expected Duration(nanoseconds: 2000000000), got Duration(nanoseconds: 1000000000)`. Before 0.6.0 it printed heap identities (#756).

## 15.9 The rest of the toolbox

The standard library adds a few more pieces. Checks, fakes' parts and
manual clocks require a running test; generators and reports do not:

- **`testing`**: checks with readable failure output. `TextEquals` shows the
  lines that differ, `SequenceEquals` the first item that does, `CloseTo`
  compares floats within a tolerance, `MatchingRegex` matches text,
  `Throwing` expects a certain error and not only its type, and `Eventually`
  looks at a condition again and again until it is true or a second has
  passed. Beside them stand two parts that fakes are made of:
  `RecordedCalls<T>` keeps values in order, and `Stub<T>` hands out given
  answers one by one. There are deliberately no generated mocks, no reset and
  no implicit expectations.
- **`testing/time`**: `ManualClock`, a clock a test advances by hand. It
  does the `Timing` role, so code that takes a `Timing` instead of reading
  the host's clock can be tested without sleeping.
- **`testing/property`**: besides the property itself the generators
  `AnyBoolean`, `AnyInteger`, `AnyFloat`, `AnyText`, `AnyOf`, `AnyArray`,
  `AnyMapped` and `AnyFiltered`.
- **`testing/snapshot`**: compares a text, a JSON value or bytes with a file:
  `Snapshot(page, "snapshots/page.html").check()`. `check()` never writes,
  and a file that is not there fails the test; `update()` writes it, and
  stands in the test only for the run in which the change is wanted.
- **`testing/report`**: reads what `okkama run -t --report json` writes and
  gives it as text, TAP or JUnit.

Async code is tested with `async test "…" { … }`. The runner waits for the
body and its cleanup before it records the result. Tasks still pending at
the end are cancelled and drained. There is no implicit timeout, so a test
that may hang should bound itself with a budget or a deadline.

A table of cases is one test with named sub-cases. `test.case(name) { … }`
runs one row as a case of its own, in the same block shape as
`test.throws`: a failed check or a thrown error fails that sub-case, and the
rows after it still run. A panic or a runtime error cannot be caught
(Chapter 10): it fails the sub-case it happened in and ends the test, so
the rows after it do not run and are not in the report.

```typescript okkama
test "postage at every boundary" {
    for cases -> row {
        test.case(row.name()) { test.is(row.got(tariff), row.wanted()); };
    }
}
```

The report shows each sub-case as `Test/name`, and `--filter "postage/50 g"`
runs only the matching rows.

The runner itself has three more switches:
- **`--report json` or `--report junit`** writes one report of the run for a
  machine, the tests in declaration order. What the tests print then goes to
  standard error, so the report owns standard output.
- **`--seed N`** runs the tests in a reproducible shuffled order. A
  property's generator keeps its own seed.
- **`--workers N`** runs every test in a process of its own and captures
  what it prints. **`--test-timeout SECONDS`** then stops a test that passes
  its deadline and reports it as timed out.

### Examples in documentation are tests too

A doc comment (Section 22.12) may show code in fenced examples, and
`okkama run -t` checks them with the tests:

{{example:15-doc-examples-tests}}

- A fence marked `okkama` must compile, with the module's own declarations
  in scope, so an example cannot quietly rot when an action is renamed.
- A fence marked `okkama,run` runs in a process of its own, and the
  `output` fence right after it is its exact standard output. Change
  `2.50` to `2.51` and the run fails with `expected stdout "2.51\n", got
  "2.50\n"`. If the required process isolation is unavailable, the runner
  explicitly reports a compile-only check instead of executing the example.
- A fence marked `okkama,ignore`, and an indented or other-language block,
  only illustrates: it is shown, never compiled.

## 15.10 Okkama among other languages

Every language with a test culture answers the same four questions: where a
test lives, how the runner finds it, what stands in for a collaborator, and
whether the machine can invent inputs.

| Language | Where tests live | How they are found | Test doubles | Generated inputs |
|---|---|---|---|---|
| Java, JUnit 5 [@junit5] | separate test classes, by build-tool convention in a separate source tree | the `@Test` annotation | libraries outside the language | libraries |
| Go [@gotesting] | `_test.go` files in the package | functions named `TestXxx` | hand-written implementations of interfaces | coverage-guided fuzzing, `FuzzXxx` |
| Rust [@klabnik2023] | a `#[cfg(test)]` module in the same file; integration tests in `tests/` | the `#[test]` attribute | crates outside the standard library | crates outside the standard library |
| Python [@pydoctest; @pymock] | separate modules; examples inside docstrings (`doctest`) | the runner's naming rules | `unittest.mock`, which patches objects at run time | libraries |
| D [@dunittest] | `unittest` blocks in the module | compiled in with `-unittest` | hand-written | — |
| Okkama | `test` blocks in a module, an object or a role | `okkama run -t` | one `fake` per role, checked against the role | `testing/property`, with shrinking |

Okkama's nearest relatives are D and Rust. All three keep tests in the module
they test and leave them out of a production build: D compiles `unittest`
blocks only when asked, Rust compiles the `cfg(test)` module only in
test configurations, and Okkama's parser skips test blocks in a normal run
(Section 15.1).

Two things in the last row have no counterpart above. The fake belongs to
the role: it is written once, next to the contract, and the compiler checks
it against that contract whenever the role changes. Elsewhere this is a
convention a team may follow [@bugayenko2016]. And there is no run-time
patching: what Python's `unittest.mock.patch` does, replacing an attribute
of a module while a test runs, has nothing to act on in a language whose
objects never change. A collaborator is replaced the way it is in
production, by passing a different object that does the role.

## 15.11 Limits of the runner

- TAP is not a report format of the command line, only of `testing/report`,
  and a per-test deadline needs `--workers`: a test running in the runner's
  own process cannot be stopped from outside. The runner of #339 and #938
  is built with these limits on purpose.

A successor passed to `test.is` is an ordinary argument, and the call uses
it: `test.is(bottle.open().close(), bottle)` compares the two bottles.

## 15.12 What this design costs

- **A fake must be written.** A mocking library generates a double from an
  interface in one line. A fake is code, and for a large role it is a lot
  of code. The author of the role writes it once; every user saves the
  work.
- **No interaction testing.** "Was `flush` called before `close`?" has no
  direct answer. A fake can record calls with `RecordedCalls`, and a test
  can check the record, but nothing is generated for it. Most such
  questions are better asked of the result.
- **No access to private state.** A test sees an object as its callers do.
  If something cannot be tested through the public actions, the object is
  doing too much, or the role is missing an action. That is the intended
  pressure, and sometimes it is just inconvenient.
- **Properties need thought.** A good property is harder to write than an
  example. The library makes running one cheap; it cannot invent the claim.

In return:

- tests sit beside the code and vanish from production;
- a role can carry a double, maintained with the role and checked by the
  compiler;
- a failed property comes back as a seed and a reduced failing input that
  reproduce it.
