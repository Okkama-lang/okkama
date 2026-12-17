# Chapter 18. Anonymous actions and closures

Sometimes the piece of behaviour a caller wants to hand over is too small to
deserve a name: a key to sort by, a check to apply, one step of a pipeline.
Okkama lets an action be written where it is used, as a value, without a
name. Such an *anonymous action* remembers the values it saw when it was
created, so it can be returned, stored and called long after the code that
made it has finished. That memory is what makes it a *closure*.

{{example:18-closures}}

- `make_adder` is an anonymous action that returns another one. The inner
  action uses `amount`, a parameter of the outer one, and keeps it:
  `add_ten(5)` is 15 after `make_adder` has returned.
- `Apply.value` takes an action as a parameter, typed `(int) is int`, and
  calls it like any action.
- An anonymous action can be passed by name, `operation: (value is int) is int { … }`,
  like any other argument.
- `Pipeline` stores a list of actions of one type and applies them in order.

This chapter covers the syntax and types of anonymous actions, captures, equality, action values as data, resources, failure reports, history and comparisons with other languages.

## 18.1 Writing an anonymous action

An anonymous action uses the declaration syntax of a named action with the
name left out:

```typescript okkama
() is int { 42; }
(value is int) is int { value * 2; }
(left is int, right is int) is int { left + right; }
(message is string) is void { log.write(message); }
```

Every parameter has a type, and the result is always declared, `void`
included. Nothing is inferred from the body: the declaration is the whole
contract. A list of parameter names followed by `is`, or an empty `()`
followed by `is`, starts an anonymous action; ordinary parentheses still
group expressions, so `(value)` and `(a + b)` mean what they always did.

The type of an anonymous action is its signature without the names:

```typescript okkama
() is int
(int) is int
(int, int) is string
((int) is int) is (int) is int     // takes an action, returns an action
```

Such types appear wherever types do: in fields, parameters, results,
collections (`@(int) is int`) and type arguments.

An action value is called with parentheses and positional arguments, exactly
as many as its type has parameters. A named call is rejected, because the
names belong to the anonymous declaration and not to the type:

{{example:18-positional-rejected}}

### Not the blocks of `map` and `for`

The arrows in `map` and `for` belong to other constructs. Their blocks cannot be stored or returned. An anonymous action is a value with its own call boundary: `next` and `last` cannot leave a surrounding loop from inside it, even when it is created there:

{{example:18-escape-rejected}}

A call of an action value is a boundary for control flow, as any action call
is. A `throw` inside it travels out to the caller, and a `defer` inside it
runs when that call ends.

## 18.2 What a closure remembers

When an anonymous action is evaluated, it captures the bindings it uses from
the scope around it: locals, parameters, and `self` if it reads the
receiver. It does not capture the scope itself.

{{example:18-capture}}

{{figure:capture|Figure 18.1. A capture is a snapshot: rebinding the name later changes nothing inside the closure.}}

The example shows the three rules.

- **A capture is a snapshot.** `early` is created while `counter` holds a
  count of 1. `counter = counter.bumped()` then rebinds the local to a
  successor (Chapter 13), and `late` captures that one. Calling `early` later
  still sees the count it captured: rebinding a name outside the action does
  not reach into it.
- **Objects keep their identity.** The snapshot holds the object, not a copy
  of it. Capturing preserves the object, including any authority it has over
  changing state. A captured `Atomic` or resource can answer differently later;
  the snapshot rule fixes the captured value, not the state it can observe.
- **Reading a field captures the receiver.** `reader()` returns an action
  that reads `count`. The action keeps its `Counter` alive after `reader()`
  returns, as a closure over `self`.

Only the names the body actually uses are captured. A large local next to a
closure that never mentions it is not kept alive by the closure.

### Values, not variables

In many languages a closure captures *variables*. A JavaScript closure in a
loop over `var i` famously sees the last value of `i`, and Go before
version 1.22 shared one loop variable among all the closures made in a
loop [@gospec]. Kotlin and C# let a lambda assign to a captured local and
the change is visible outside. Java forbids that: a captured local must be
*effectively final*, never assigned after its declaration [@gosling2023].

Okkama goes further than Java. Its locals are immutable to begin with, and a
rebind (Chapter 13) is the only way a name gets a new value, so there is
nothing for a closure to share but values. A closure is equivalent to a
small immutable object that holds the captured values in fields and has one
action. The equivalence is old: Landin introduced closures as a pair of a
function and the environment it was created in [@landin1964], and Scheme
made them the basis of a whole language [@sussman1975].

Rebinding a captured name *inside* the action is an error: `Cannot rebind
captured variable "counter" inside an anonymous action`. Until 0.4.2 the
compiler accepted it, and the rebind changed a copy that lived for one call
(#321). The action's own parameters and locals, including one that shadows a
captured name, stay rebindable; state that must outlive a call goes back to
the caller as a successor.

### Closures made in a loop

The difference shows in the classic test: one closure created in each pass
of a loop.

{{example:18-loop}}

Each pass of the `map` block binds a fresh `n`, and each anonymous action
captures the value of its own pass, so the three actions answer 10, 20 and
30. In JavaScript with `var`, the same three functions would all answer 30,
because they share one variable that ends at the last value. Go behaved the
same way for its loop variables until version 1.22 changed the rule after
years of bugs [@gospec]. In Okkama there is no variable to share, so the
question does not arise.

### Captured successors

The result of a successor action (Chapter 13) must be used: a binding to it
that can leave its scope unused is an error. The rule follows the successor
into closures. A closure carries the obligation of each captured successor
that its body uses on every normal path. Creating the closure, or binding it
to a name, does not use the successor; calling the closure does, and
returning it, passing it or storing it hands the obligation on with it:

{{example:18-successor}}

`alias` and `show` are one closure, so one call through either name uses
`later`. A closure that is never called, returned, passed or stored keeps
the obligation, and the error names the successor and the action value that
carries it:

{{example:18-successor-rejected}}

Two refinements keep the rule honest. A body that uses the successor on one
branch only does not carry it, since a call might not use it; the successor
must then be used elsewhere. And handing a closure on is a transfer, not a
call: like a successor passed as an argument, it moves the responsibility
without proving that the receiver ever calls it. Until 0.4.2 the compiler
did not look inside closures at all, so even a called closure left its
successor unused (#322). A bound action, `later.count` without the call,
follows the same rule since 0.4.2: it carries its receiver's obligation until
it is called or handed on, while a direct call `later.count()` uses the
receiver at once (#324).

When the closure needs only what the successor knows, capturing that is
still the simpler program: `let count = later.count();` and then
`() is int { count; }` holds a number, not an object with an obligation.

## 18.3 Types are exact

An action value has exactly the type it was declared with. A `() is Square`
is not a `() is Shape`, even though every `Square` is a `Shape`:

{{example:18-exact-rejected}}

This is the same rule as for generic types in Chapter 17: no variance, in
either the parameters or the result. A caller that wants a `() is Shape` has
to write one, `() is Shape { Square(side: 2); }`, and the wrap to the role
happens inside.

Action types take part in everything else types do. Generic inference reads
them (`SortedBy` learns `K` from the key's declared result, Section 17.3),
overload resolution compares them exactly, and roles may declare actions
that take or return them.

Two boundaries stay closed. An action value cannot become `any`, and it
cannot cross the native ABI:

{{example:18-any-rejected}}

`any` is a box that may only be passed and stored (Chapter 4); a function in
such a box could be neither called nor compared, and a native provider has no
way to call back into Okkama code. The second rule may relax when natives
get callbacks.

There is also no automatic conversion from an action to a role. A role with
one action, such as a `Comparing<T>`, is not satisfied by a matching
anonymous action; it needs an object that `does` it. Java's lambdas, which
become instances of any *functional interface* with one abstract method, are
the opposite choice.

### Equality is identity

Two action values are equal only when they are the same value:

{{example:18-identity}}

`one` and `alias` are one closure under two names, so they are equal.
`another_one` was made by the same action from the same argument, and `twin`
has the same text as `literal`, but each is a closure of its own, and
neither equals its look-alike. Objects are the opposite case: two `Maker()`
are equal, because objects compare by type and fields (Chapter 12). An
object that holds an action in a field compares that field by identity too:
two objects holding the same closure are equal, two holding different but
identical-looking closures are not.

Futures follow the same identity rule. Whether two functions return the same result for every argument is undecidable in general [@rice1953]. Action values are not map keys: keys are scalars, enums, value objects and variants of key types (Chapter 8), and a map refuses an action type as its key type.

## 18.4 Action values as data

Action types are ordinary types, so action values go where values go: into
arrays, maps, fields, generic objects and `Maybe`, and in and out of other
actions.

{{example:18-table}}

- `operations` maps strings to actions of type `(int, int) is int`. The
  type is written `%string:(int, int) is int`, with the action type in place
  of the value type. Picking an action is an ordinary lookup, and a missing
  key takes the `else` branch like any map read (Chapter 8), here with a
  fallback action written in place. A table of actions is how dispatch by
  name is written without a chain of `if`s.
- `Rule` keeps a predicate in a field and calls the field like an action,
  `accepts(value)`. The predicate was created in `main` and captured
  `limit`, so the rule carries that limit with it.

Generic objects take action types the same way. A
`let box is Box<(int) is int> = Box(item: …)` holds one action, and a
`Maybe<(int) is int>` holds one or none; `chosen else (value is int) is int
{ value; }` falls back to the identity action. Inference reads the declared
signatures, as in Chapter 17.

An action can also take actions and return one:

{{example:18-compose}}

`then` returns a closure over its two arguments. `up_then_square(4)` is
`(4 + 1)²`, 25, and `square_then_up(4)` is `4² + 1`, 17. Haskell writes
composition as one operator, `.`; in Okkama it is an action of an object
with a full signature, `((int) is int, (int) is int) is (int) is int`. That
is longer, and it leaves nothing to infer.

## 18.5 Bound actions: an object's action as a value

An action of an object can be taken as a value without calling it.
`retail.of` is a *bound action*: the action `of` together with the
receiver `retail`, so calling it later uses that object's rate.

{{example:18-bound}}

- **It goes where an action type is written.** `pick` is declared
  `(int) is int`, the map's value type is `(int) is int`, and so is
  `Report`'s field. A bound action fits any of them, because its signature
  is the action's signature without the receiver.
- **The type must be written before it can be called.** Without the
  declared type on `pick`, the compiler refuses:

{{example:18-bound-rejected}}

  The rule keeps the action's full signature visible at the point where
  the value is made. The same holds for every action value in Okkama
  (Section 18.3). The obligation belongs to the value, not to its first
  name: `let other = pick;` with no type, an array `[retail.of]` with no
  written element type, a branch or a generic result that passes the
  value on, can be called only after a written action type, at a `let`,
  a parameter, a field, an element type or a result.
- **It carries its receiver.** `rules["wholesale"]` computes with
  `wholesale`'s rate, 9, though `Report` never sees a `Price`. The receiver
  is borrowed like any capture (Section 18.2), and an action whose
  receiver must be consumed carries that obligation too (Section 18.2,
  #322).
- **Equality is identity.** `pick == retail.of` is `false`. Each `.of`
  makes a new value, and two action values are equal only when they are
  the same value (Section 18.3).
- **An async action binds the same way.** `endpoint.fetch` of an `async`
  action is a value of type `async (int) is string`. Section 20.11 passes
  one to a retry policy.

Other languages bind methods too, and differ on the points above.

- **JavaScript** detaches: `const f = obj.method` loses `this`, and calling
  `f()` reads `undefined` fields unless the code writes `obj.method.bind(obj)`.
- **Python** binds automatically: `obj.method` is a bound method object.
  Unlike Okkama, two bound methods of the same object and function compare
  equal with `==`, though they are different objects.
- **Java and Kotlin** write a method reference, `retail::of`, and need a
  target type, a functional interface or a function type, much like
  Okkama's written action type.
- **C#** converts a method group to a delegate only where a delegate type
  is expected (`Func<int, int> f = retail.Of;`).

Okkama's rule is the Java and C# one: a bound action exists only where its
type is written. Its receiver travels with it, as in Python.

## 18.6 Closures in the standard library

The library asks for behaviour in a few places, and it takes it as an
action value. The most common is a sort key.

{{example:18-std}}

- **A key written in place.** `SortedBy(origin: jobs, key: (job is Job) is
  int { job.hours(); })` sorts by hours. The key's type is written in the
  parameter, `(T) is K`, so the anonymous action needs no annotation beyond
  its own signature.
- **A key that captures.** The `quick` key compares each job's hours with
  `limit`, a local of `main`, and puts the quick jobs first. The capture is
  a snapshot (Section 18.2): changing `limit` later would not change this
  sort. The sort is stable, so jobs with equal keys keep their input order:
  `deploy` before `refund`, `reindex` before `backup`.
- **A bound action as the key.** `priorities.of` passes an object's action,
  and the parameter's written type is the boundary the bound action needs
  (Section 18.5). The ranking lives in an object with a name and a test,
  and the sort call stays one line.
- **A `Cell` gathers the names.** `Listing.names` walks any `Iterating<Job>`
  and appends to a `Cell`, the mutable value of synchronous code. `for` and
  the six functional operations (`map`, `filter`, `reduce`, `any`, `all`,
  `find`) execute blocks in the current frame; those blocks may use a Cell.

An action that captures a Cell, a collection containing one, or another such
local action is **frame-bound**. A bound action on a Cell, such as
`count.value`, has the same restriction. It may be called synchronously,
bound to a local name, or captured by another frame-bound action. Repeated
local calls are allowed:

{{example:18-cell-local}}

Every other use is rejected: returning it, passing it to any action (even a
synchronous callback), storing it in a field, enum payload or collection,
boxing it into `any` or a role, awaiting it, or spawning it. A synchronous
forwarder could return or retain its callback, so it cannot receive one:

{{example:18-cell-escape-rejected}}

The Cell itself cannot be hidden in `any`, a role or a generic parameter.
This includes inferred parameters, even those inferred from an action's
signature. `Cell<T>` itself and builtin collections keep Cell types visible;
ordinary synchronous Cell use remains valid. Object fields, enum payloads
and cached `once let` values cannot hold a Cell. For state retained by an
object or shared between tasks, use `Atomic`. Closures with ordinary
immutable captures and Atomic captures keep their usual behavior.

The same shape recurs across the library: keys in `SortedBy`, mappings
and conditions in the lazy views of `collections/views`, and the condition
a test check such as `Eventually` polls. Where the behaviour needs state, a
name or its own tests, the library takes a role instead, and Section 18.7
gives the rule for choosing.

## 18.7 Closures or objects

An anonymous action and a small object can do the same job. The pipeline of
the first example could hold `Step` objects with an `apply` action instead
of `(int) is int` values. Which one to write?

A named object costs a declaration and gives back a name, a place for
documentation, the ability to implement roles, structural equality, and a
`destroy` if it owns a resource. A closure costs nothing to declare and is
right where it is used. The guidance that falls out of the language:

- **A closure for a parameter of behaviour.** A sort key, a predicate, a
  transformation passed to one call. Its type says everything there is to
  say.
- **An object when the behaviour has a name in the domain.** A discount
  policy, a retry strategy, a parser. It will be passed around, compared,
  tested with a fake (Chapter 15), or given a second action.
- **An object when there is state over time.** A closure is a snapshot; an
  object can have successors.

*Elegant Objects* argues for objects everywhere [@bugayenko2016], and Okkama
mostly agrees: a closure is created inside an action (including `main`) or
an initializer and is often handed to an object. The anonymous
action is the escape hatch for behaviour too small to name.

Closures also carry authority. An action that can write to a log, created
where the log is in scope and handed to code that cannot see the log, gives
exactly that ability and no other. This is the object-capability pattern of
Miller's thesis, where a reference is the only way to an effect [@miller2006];
in Okkama a closure is one more kind of reference.

### Behaviour that waits says `async`

An anonymous action is synchronous unless it says otherwise, and an `await`
inside a synchronous one is rejected even when the closure is created inside
an async action:

{{example:18-await-rejected}}

The closure is an action of its own, and a synchronous one, so the `await`
has no async action around it. Written `async () is int { … }`, the same
closure may wait (since 0.10.0, #1499):

{{example:18-async-closure}}

Its type carries the word too: `async (int) is string`. That is the type a
bound async action has (Section 18.5), so `Loader` takes a closure here and
could take `table.fetch` just as well. A call gives a `Future`, and the body
starts when something awaits it (Chapter 20). Capturing follows the rules of
Section 18.2 with one addition: an async closure cannot capture a `Cell`,
because a cell stays in synchronous code (Chapter 13).

The two kinds do not convert into each other. Where `() is int` is wanted, an
`async () is int` is a type error, and the other way round. A synchronous
closure remains welcome in async code:

{{example:18-async}}

This `Loader` takes a role and a closure. Its source is a `Fetching`, with an async
`fetch`; its label is a plain `(string) is string`. In `load` the closure
runs after the `await`, with the immutable string `prefix` it captured in
`main`. That string stays the same during the wait. A closure capturing an
`Atomic` or a resource still needs to account for changes made through that
shared authority by other tasks.

Explicit `await` belongs to an async action, named or anonymous, or to an
`async destroy`; scope exit can also wait implicitly for async cleanup
(Chapter 20). A type such as `(int) is int` promises that calling the value
does not suspend. Kotlin draws the same line with `suspend` function types.
JavaScript has `async` arrow functions, but nothing at the call says whether
the function passed in is one of them.

## 18.8 Resources and failure reports

### Closures and resources

A closure capturing a resource carries its ownership (Chapter 11). Returning the closure moves the resource out of the creating scope; it is released when the scope that owns the closure ends. Capturing plain values does not create resources to release.

### In a failure report

A failure raised inside an anonymous action is reported like any other
(Chapter 10). Here `main` hands a checking closure to `Runner.run`, which
calls it:

```typescript okkama
module bible/closure_report v1.0.0;

enum Bad is Error = (too_big(value is int));

object Runner {
    Runner();
    run(step is (int) is int) is int { step(3); }
}

main() is int {
    let check = (value is int) is int {
        if (value > 2) { throw Bad.too_big(value); }
        value;
    };
    Runner().run(check);
}
```

```text
Bad: Bad.too_big(3)
  --> report.ok:12:26
   |
12 |         if (value > 2) { throw Bad.too_big(value); }
   |                          ^^^^^^^^^^^^^^^^^^^^^^^^^
Stack trace (most recent call first):
  at lambda#0 (report.ok:12:26)
  at Runner.run (report.ok:7:40)
  at main (report.ok:15:5)
```

The report identifies the anonymous action as `lambda#0` and points into its body. It shows where the failure occurred, not where the closure was created; the creating call may have returned long before.

## 18.9 Where closures came from

Closures are older than objects. Church's lambda calculus of 1936 already
treated functions as values [@church1936], and McCarthy built LISP on it in
1960 [@mccarthy1960]. LISP then met the question every language with function
values has to answer: when a function uses a name it did not declare, which
binding does it see, the one where it was created or the one where it is
called? Early LISPs looked the name up where the function was called, and a
function passed as an argument could see the wrong variable. This became
known as the *funarg problem*. Moses argued in 1970 that it should be called
the environment problem, because the cure is to give the function the
environment it was created in [@moses1970]. Landin had done exactly that in
1964: his SECD machine paired a function with that environment and called
the pair a closure [@landin1964]. Scheme made lexically scoped closures the
basis of a whole language in 1975 [@sussman1975].

Object-oriented languages took the idea in through blocks. Smalltalk-80
blocks are closures, and the library builds every control structure on
them, conditionals and loops included [@goldberg1983]. A `^` inside a block
returns from the method that created the block, which is what lets a block
act as the body of a loop. The mainstream came later: C# 2.0 added anonymous
methods in 2005, and Java 8 added lambdas in 2014, typed by functional
interfaces and limited to effectively final locals [@gosling2023].

Okkama follows Landin and Scheme in what a closure is, a function together
with what it saw, and departs from all of them in that what it saw is values
only. It also keeps apart the two jobs Smalltalk gave to blocks. The blocks
of `for` and `map` are control structures and are not values; anonymous
actions are values and are not control structures, so a `return` inside one
returns from that action, and `next` and `last` cannot reach an outer loop
(Section 18.1). Since Okkama locals are never assigned, the later form of the
funarg problem, which variable a closure shares with its creator, has no
room to arise.

## 18.10 Okkama among other languages

| | Captures | Assigning a captured name | Typing |
|---|---|---|---|
| Java | values of effectively final locals | rejected | functional interfaces, target-typed |
| Kotlin | variables (boxed `Ref` when written) | allowed, visible outside | function types, with variance |
| C# | variables (a shared display class) | allowed, visible outside | delegates, with variance |
| Go | variables (per-iteration loop variables since 1.22) | allowed, visible outside | function types, exact |
| Rust | by reference, by mutable reference, or by value (`move`) | through `FnMut`, checked by the borrow checker | `Fn`, `FnMut`, `FnOnce` traits |
| Haskell | values (everything is immutable) | not applicable | inferred function types |
| OCaml | values; `ref` cells are values too | through a `ref` cell | inferred function types |
| Okkama | values of immutable locals, and `self` | rejected (#321) | declared, exact, no variance |

Okkama sits with Haskell and OCaml on what is captured, a value and never a
variable, and with Java on the declaration being explicit. It is stricter
than all of them on types: an action value has exactly its declared
signature, and nothing converts it to a role or to a wider function type.

## 18.11 Limits

- **No recursion by name.** A `let` becomes visible only after its
  initializer, so an anonymous action cannot call itself through the `let`
  that holds it; the compiler reports an undefined action. The Book once
  promised otherwise, and 0.4.2 settled on the rule (#318). Recursion
  belongs to named actions, which get constant-stack self tail calls and the
  compiler's check for recursion that cannot end.
- **Equality by identity only**, and an action value is never a map key.
- **Positional calls only**, exactly the declared number of arguments; no
  variadic anonymous parameters, no defaults: `(n is int = 1) is int { n; }`
  is the syntax error "Anonymous action parameters cannot declare default
  values" (issue #958).
- **No currying or partial application.** `make_adder` has to be written
  out.
- **No conversion between synchronous and async actions.** `() is R` and
  `async () is R` are different types (Section 18.7).
- **No `any`, no native ABI, no conversion to a role.**

## 18.12 What this design costs

Explicit signatures make short closures longer than in languages that infer
them: `(value is int) is int { value * 2; }` where Kotlin writes `{ it * 2 }`.
Capturing values instead of variables rules out the closure that counts its
own calls in a captured local; that state has to live in an object with
successors, or in a `Cell` (Chapter 13). Exact function types without
variance sometimes need a small wrapper action.

In return, a closure is predictable. What it captures is visible at the
place it is written, rebinding an outer name cannot replace a capture, and its
type is the line that declares it. A closure is a small immutable object
that the language writes for you, and that keeps closures inside Okkama's
object model instead of opening a second, functional one beside it.
