# Chapter 14. Roles: nominal contracts and composition

Without inheritance, two things that other languages get from a base class
have to come from somewhere else. The first is a contract: "anything that
can be opened and labelled". The second is shared behaviour. Okkama
answers the first with **roles** and the second with composition. This
chapter is about both, and about the third thing a role does that most
interfaces do not: it limits what its holder may do.

{{example:14-roles}}

- `Package` is a role: two signatures and no bodies.
- `Bottle` and `Crate` each declare `does Package` and implement both
  actions.
- `Shelf` holds `@Package`. It never knows which objects it holds.
- `opened()` is a successor on the role. Each object implements it with its
  own `^Bottle` or `^Crate`, and the caller gets a `^Package` back.
- `poured()` exists on `Bottle`, but nothing holding a `Package` can call
  it.

## 14.1 Declaring a role

```typescript okkama
role Package {
    label() is string;
    opened() is ^Package;
}
```

{{figure:roles|Figure 14.1. Roles are nominal: an object performs a role only when it says does.}}

A role is a list of action signatures: names, parameters and results. It
has no fields, no constructors and no bodies. (The one exception is a
`fake` block, a ready implementation of the role, the subject of
Chapter 15.) A role may declare
several signatures with one name, as long as their parameter types differ;
like the overloads of an object (Section 13.3), they may declare different
results. Parameter names alone do not make two signatures, in a role or in
its fake.

An object implements a role by saying so:

```typescript okkama
object Bottle does Package { … }
object Wallet does Account, Labelled { … }
```

The compiler checks the claim:

- every action of the role exists on the object;
- parameter types, and the fixed or variadic shape, match *exactly*;
- result types are compatible: `^Bottle` satisfies `^Package` because
  `Bottle does Package`.

"Exactly" means exactly. A role action that takes `int` is not implemented
by one that takes `float`; the numeric categories are separate:

{{example:14-mismatch-rejected}}

Function subtyping can allow a broader input type, since parameters are
contravariant [@pierce2002]. Okkama keeps parameters invariant for the same
reason it keeps overloads strict (Chapter 13): a call through the role and
a direct call must select the same code, with no conversion in between.

## 14.2 Nominal, not structural

An object that has the right actions but does not declare the role does not
satisfy it:

{{example:14-nominal-rejected}}

`Invoice` has `label() is string`, exactly what `Presentation` asks for.
It still cannot be used as one, because nobody said it was. Go makes the
opposite choice: a type satisfies an interface whenever its method set
contains the interface's methods, with no declaration at all [@gospec].
TypeScript does the same. Java, C# and Rust are nominal: a class
`implements` an interface, a type has an `impl Trait` [@klabnik2023]. Pierce
sets out the trade-off: structural typing is more flexible, while nominal
typing makes the type names carry intent and gives the checker
something to report against [@pierce2002].

Okkama's reason is the one behind Liskov and Wing's behavioural subtyping.
A contract is more than a set of signatures. It includes what the actions
*mean*: their preconditions, their results, the states they lead to
[@liskov1994]. Two `label()` actions with the same signature may promise
different things. `does Presentation` is the author's statement that this
object keeps the role's promises, and the compiler holds them to the parts
of it that it can check.

The cost is ceremony at the boundary between modules. An object written
before a role existed cannot satisfy it after the fact. A role can only be
implemented in the module that declares the object. To use a foreign
object as a role, wrap it in a small object that `does` the role and
forwards to it (§14.6).

## 14.3 A role reference limits what its holder can do

In Java, a variable of an interface type can be cast back to the class,
and `instanceof` tells which class it is. In Okkama a role-typed value is a
*restricted reference*. It points to the same object, nothing is copied,
and only the role's actions are reachable through it:

{{example:14-restricted-rejected}}

An object becomes such a reference only where the role is already the
expected type: a typed `let`, a field, a parameter of an action or of a
builtin (`shapes.replaced(0, Square(side: 2))` on a `@Shape`), a result, the
fallback of a `Maybe<Shape>` or of `find()`, and the branches of an `if`,
`match` or choice whose value has a declared role type. Okkama never looks
for a role two values happen to share. `shape == Square(side: 2)` is
rejected: the operands keep their exact types. Two role-typed values do not
compare either, because a role promises actions and not what equality would
look at (Section 4.7); compare what the role answers. `if c { Rect(w: 1, h: 2); } else { Square(side: 2); }`
with no declared type is rejected too, even though both objects do `Shape`.
The conversion happens where the program states the contract, and nowhere
else.

There is no way back to the concrete type:

{{example:14-downcast-rejected}}

A `match` is no way back either: a variant pattern on a role value is
refused, `Variant pattern Kind.sq(s) cannot take apart a value of role type
Shape; match on a value of the enum type Kind` (Section 16.5).

The restriction holds through everything a reference can pass through:

- aliases, parameters, fields, results and collections;
- bound actions, `Maybe` and `Presence`, enum payloads;
- generic inference: a `T` inferred from a role reference is the role, not
  the hidden class;
- boxing into `any`. `any` never narrows, so the box keeps the
  restriction.

The implementation still runs with its full `self`. `Bottle.label` reads
`volume` and `open` as usual. The restriction is on the *holder*, not on
the object.

The restriction is shallow. A result of an allowed action is accessible
according to its own declared type. If `Package` had an action returning
`Bottle`, the holder could use that `Bottle` fully. A role restricts
exactly what its signatures expose.

This makes a role reference a capability in the sense of object-capability
security. Holding a reference is the permission to use it, and handing out
a narrower reference hands out fewer rights. That is attenuation, Mark
Miller's term for building least authority into a program
[@miller2006; @saltzer1975]. A function that receives a `Labelled` can print
a label. It cannot learn the balance, even with a cast, because the
language has no cast to try.

A role limits what a holder may *do*. To let a holder only *see* part of
an object's state, the object shows a view (Section 12.8) with computed
fields and no actions.

Exceptions do not reopen the restriction either. Objects cannot do `Error`:

{{example:14-error-rejected}}

User-defined errors are enums (Chapter 10). Built-in failures such as
`NativeFailure` and `Cancelled` are catchable too, but cannot recover a
user's concrete object from a role.

## 14.4 Moving between roles

A role reference may cross into another role on two conditions:

- the underlying object *nominally* does the target role;
- every action of the target role is already reachable through the current
  role.

That is narrowing: going from more rights to fewer.

{{example:14-narrowing}}

`Account` has `label` and `balance`; `Labelled` has only `label`. A
`Wallet` does both, so an `Account` reference passes as `Labelled` to
`Printer.print`, and binds to a `Labelled` local. The reverse is widening,
and it is rejected even though the object behind the reference does
`Account`:

{{example:14-widen-rejected}}

If `Wallet` did only `Account`, the narrowing would be rejected too, with
the same message for `Labelled`. A role is a nominal contract, and a
subset of signatures is not a contract the object signed.

The two conditions are checked at different times. The second, that the
target role asks for nothing the current role does not give, is a fact
about the two roles, and the compiler checks it. The first is a fact about
the object behind the reference, so it is checked when the program runs:
narrowing is an explicit conversion, written as a binding or an argument of
the target role. The compiler accepts it when an object of the program
could be both, and refuses it otherwise. At run time, a reference whose
object does not do the target role fails the conversion with `Cannot
initialize variable "tag" of type Labelled with Account`, at that line.

A generic bound is stricter (§17.4). A role argument meets a bound only by
being that role, because the bound is a promise about every value of the
type argument, not about one object. To pass an `Account` where `T:
Labelled` is required, narrow it first: `let tag is Labelled = account;`.

## 14.5 Successors through a role

A role may declare successor actions. `opened() is ^Package` says: calling
this gives the next state, and it is still a `Package`. Each implementation
returns its own type, `^Bottle` or `^Crate`. The caller holding a
`Package` receives a restricted `^Package`. The must-use rule of
Chapter 13 still applies through the role.

On an object, a successor always returns the object's own type. `is
^Package` on `Bottle` is an error. The role decides what a caller sees; the
object decides what it builds.

Successors on roles make roles into **state views**. Give each state of a
protocol its own role, exposing only what is valid in that state, and
let each transition return the role of the next state:

{{example:14-states}}

- `Payments.open` returns a `Created`. The only things a caller can do with
  it are `id()` and `authorize(...)`.
- `authorize` returns an enum whose two cases carry *different* views: an
  `Authorized` or a `Declined`. The `match` must handle both.
- `capture()` exists only on `Authorized`, and returns `^Captured`.
  `refund()` exists only on `Captured`.
- One immutable object, `Payment`, implements all five roles. A private
  `stage` field records the real state, and each transition checks it with
  `confirm`.

Skipping a state does not compile:

{{example:14-state-rejected}}

Strom and Yemini named this idea **typestate** in 1986: the operations
allowed on a value depend on its state, and the compiler tracks the state
[@strom1986]. Typestate in Rust and similar languages relies on move
semantics, so that an old state cannot be used after the transition.
Okkama does without them. The old state is an immutable object and remains
valid: `authorized.capture()` can be called twice on the same
`Authorized`, and each call returns a `Captured`. Whether the second
capture should succeed is a question about the outside world (has the
money moved?), and it belongs in durable state with idempotency keys, not
in the type system. The `confirm` in each transition is the second line of
defence inside the module.

In a real program, `Payment` and `Stage` are declared `hidden`, so that
other modules cannot name the class at all. They only ever hold one of the
five views.

## 14.6 Composition instead of inheritance

A role is a contract; it carries no code. Shared behaviour comes from
objects that hold other objects. The **decorator** is the basic form: an
object that does a role, holds another implementation of the same role,
and adds one behaviour around it [@gamma1994].

{{example:14-decorators}}

`Catalog` knows prices. `Discounted` takes 15 percent off whatever its
`origin` says. `Rounded` rounds down to ten. Each is a few lines, each can
be tested alone, and they combine in any order. The caller holds a
`Pricing` and cannot tell how many layers it has. `sale.price("tea")` goes
through three objects: 345, then 294, then 290.

Compare a class hierarchy for the same job: `Catalog`, `DiscountedCatalog`,
`RoundedDiscountedCatalog`. Every new behaviour multiplies the classes, and
every subclass depends on the details of its parent, which is the fragile
base class problem of Chapter 12. "Favor object composition over class
inheritance" is the Gang of Four's own advice [@gamma1994]. Okkama makes it
the only option. Elegant Objects leans on such decorators throughout:
small objects, each wrapping another behind a shared interface
[@bugayenko2016].

The cost is forwarding. A role with ten actions needs ten forwarding
actions in every decorator, even when the decorator changes one of them.
Okkama has no delegation shorthand ("implement `Pricing` by forwarding to
`origin`"). The forwarding code is plain to read and tedious to write.
Keeping roles small keeps it short: a role with one or two actions is the
common case in the standard library.

## 14.7 Operators are roles

Arithmetic on objects goes through roles as well. The standard module
`operators` declares one role per operator (#215). The first type parameter
is the right operand, the second the result:

| Role | Action | Operator |
|---|---|---|
| `Adding<T, R>` | `plus(other is T) is R` | `a + b` |
| `Subtracting<T, R>` | `minus(other is T) is R` | `a - b` |
| `Multiplying<T, R>` | `times(other is T) is R` | `a * b` |
| `Dividing<T, R>` | `divided(other is T) is R` | `a / b` |
| `Remaindering<T, R>` | `remainder(other is T) is R` | `a % b` |
| `Negating<R>` | `negated() is R` | `-a` |
| `Membership<T>` | `membership(value is T) is bool` | `v in c` |

{{example:14-operators}}

With an object on the left, `a + b` means `a.plus(b)` through its declared role. The right operand gets no implicit conversion: it must already have the type the role names, so an object is not wrapped into a role operand and a value is not boxed into an `any` operand (#215). Ordering uses `compare.Comparing<T>`: `a < b` means `a.order(b) == Order.less`. `==` stays structural (Chapter 12).

`Membership<T>` is the one role whose operator asks the right operand: `v in c`
means `c.membership(v)`, through the role `c` declares. The value must already
have exactly the type `T` names. The sets of `collections/set` do
`Membership<T>`; a reference held as the role `Set<T>` does not, because
`Set<T>` does not include it, so `v in set` on such a reference is an error
that suggests `set.membership(v)` or holding the set as `Membership<T>`.
Iterating a value does not make it answer `in`.

The roles are nominal, like every role (§14.2). An action named `plus` does
not give an object `+`:

{{example:14-operator-undeclared-rejected}}

One role may be declared several times with different arguments. `Instant`
does `Subtracting<Duration, Instant>` and `Subtracting<Instant, Duration>`:
an instant minus a duration is an instant, an instant minus an instant is a
duration. Its two `minus` actions are overloads with different results,
which §13.3 allows because their parameter types differ. In the standard
library `Decimal` adds, subtracts and multiplies with another `Decimal` and
with an `int`, and compares with both; `Duration`, `Instant` and
`MonotonicInstant` do the roles time arithmetic needs.

Other languages find operators in one of three ways. C++ and Python look
them up by name: a function `operator+` [@stroustrup1994], or a method
`__add__`. Haskell puts them in a class, and `Num` bundles `+`, `-`, `*`,
`negate`, `abs`, `signum` and `fromInteger` together [@haskell2010]. A type
that can be added but not multiplied, such as a duration, cannot be a `Num`
honestly. Rust has one trait per operator, `Add`, `Sub`, `Mul`, each with
the right operand as a parameter and the result as an associated type
[@klabnik2023]. Okkama is closest to Rust: a role per operator, the result
spelled out, conformance declared. Lookup by name was ruled out because
nothing in a name says that `plus` means addition, which is the argument
of §14.2. One class for all arithmetic was ruled out because a contract
should not ask for actions the object cannot keep.

## 14.8 A collection of your own: `Iterating` and `Cursor`

Generic roles are where roles meet the rest of the language. A collection
becomes usable by `for`, `map`, `filter` and `reduce` by doing one standard
role, `Iterating<T>` from `collections/iteration`, whose only action hands
out a `Cursor<T>`.

{{example:14-iterating}}

The contract is small and every part of it is a value:

- **`cursor()`** returns the position of the first item. Each call starts a
  new walk, which is why the last line can read the first item, step to the
  second, and read the first again: nothing moved.
- **`available()`** answers whether there is an item here. The end is an
  ordinary `false`, not a sentinel and not an exception.
- **`item()`** returns the item, and throws `IterationEnded` if asked at the
  end; a well-behaved loop never asks.
- **`successor()`** returns the next position as a new cursor. The cursor is
  immutable, so a walk can be resumed from any position kept in a variable.

`Weekdays` holds two numbers and computes its items on demand, yet `filter`,
`reduce` and `for` with `last if` treat it exactly like an array. The role is
nominal (§14.2): a collection must say `does Iterating<int>`; having actions
with the right names is not enough, and the type argument says what the
loop's binding will be. A source that is consumed as it is read — a file, a
socket — does the other standard role, `Batching<T>` (Chapter 8).

## 14.9 Async actions in a role

A role may promise an action that waits. Exchange rates come from a slow
source in production and from a table in a test, and the code that converts
money should not know which:

{{example:14-async-role}}

- **The caller awaits through the role.** `Converter` holds a `Rates` and
  writes `await rates.rate(code)`. It does not know whether a desk, a table
  or a decorator answers.
- **A decorator is an implementation like any other.** `Fallback` holds two
  `Rates`. It asks the first and, when that one throws `Unknown`, the
  second. The euro comes from the desk at 1.17. The tenge is not quoted by
  the desk, so it comes from the table. Gold is known to neither, and the
  error from the table reaches the caller.
- **The test double is a role implementation too.** `Converter(rates:
  table)` converts at the table's 1.2, and no desk is involved. Chapter 15
  builds whole suites this way.

**Async is part of the action's shape.** An implementation that answers at
once still writes `async`, as `Table` does. A synchronous `rate` does not
conform:

{{example:14-async-shape-rejected}}

The rule is the same as for parameters (§14.1): the implementation repeats
the role's parameters and async shape exactly, with a compatible result. The colour follows the role to its callers
(Chapter 20). An action that holds a `Rates` and wants a rate must itself be
async:

{{example:14-async-caller-rejected}}

The languages that have both interfaces and `async` disagree about the
direction of conformance:

- **Swift.** An `async` protocol requirement may be satisfied by a
  synchronous function, but a synchronous requirement may not be satisfied by
  an `async` one [@swiftse0296]. A synchronous answer is a special case of
  an asynchronous one.
- **Kotlin.** An override must repeat `suspend` exactly, in both
  directions, because a suspending function takes a hidden continuation
  parameter and the two are different signatures on the JVM.
- **Rust.** `async fn` in traits arrived only in Rust 1.75, at the end of
  2023 [@rust175]. An implementation may also write the desugared form, a
  function that returns `impl Future`, and do synchronous work before it
  builds the future.
- **C#, TypeScript and Java's `CompletableFuture`.** The interface returns
  a task or a promise, and `async` is an implementation detail. A method
  that returns `Task.FromResult(x)` conforms like any other.

Okkama takes Kotlin's side, and it costs `Table` one word, `async`. In
return, parameters and async shape match exactly, while results must be compatible
with the role (§14.1). A reader who sees one
implementation knows how every call through the role looks. Section 20.11
gives the scheduler's side of the rule: an implementation cannot answer
synchronously where the role promised to wait.

## 14.10 Where roles came from

The idea of a contract separate from its implementations has a short and
traceable history.

- **CLU (1977).** Liskov's clusters gave a type a set of operations and
  hid its representation behind them [@liskov1977]. A cluster was one
  implementation; there was not yet a way to say that two clusters offered
  the same contract.
- **Type classes (1989).** Wadler and Blott proposed type classes for
  Haskell: a class names operations, and an *instance* declares that a type
  provides them [@wadlerblott1989]. Conformance is declared, as in Okkama,
  but an instance may be written in any module, so a type can join a class
  after the fact. Okkama does not allow that (§14.2): the object's module
  is the only place that can say what the object does.
- **Interfaces (1995).** Java made a contract a type of its own: an
  `interface` lists method signatures, and a class `implements` any number
  of them while inheriting implementation from one superclass
  [@gosling2023]. Java 8 later let interfaces carry default methods, and
  with them part of what interfaces had been introduced to avoid.
- **Traits (2003).** Schärli, Ducasse, Nierstrasz and Black proposed traits
  as units of reusable *behaviour*: a trait supplies method bodies, a class
  composes several traits, and conflicts between them must be resolved
  explicitly [@scharli2003]. Scala, PHP and Rust use the name; what they
  mean by it ranges from Schärli's composable behaviour to something close
  to Haskell's type classes.

Okkama's role takes the contract from this line and leaves the code. A role
has signatures, successor results and an optional fake, and never
a method body. With no bodies there is nothing to compose and nothing to
resolve: the question traits answer, which of two inherited methods wins,
does not arise. Shared behaviour lives in an object that others hold
(§14.6), which is where Chapter 2 argued it belongs.

## 14.11 Roles elsewhere

| | Okkama role | Java interface | Go interface | Rust trait |
|---|---|---|---|---|
| Conformance | declared (`does`) | declared (`implements`) | implicit, by method set | declared (`impl`) |
| Default method bodies | no | yes | no | yes |
| Downcast from the contract | impossible | cast, `instanceof` | type assertion, type switch | only through `Any` |
| Parameter matching | exact | exact (overriding) | exact | exact |
| Successor (next-state) results | yes (`^Role`) | no | no | a method that consumes `self` and returns a new type |
| Conformance of a foreign type | no; wrap it | no | automatic, if the methods match | if the trait or the type is local |
| Operators on user types | through roles (`Adding`, …) | no | no | through traits (`Add`, …) |

Two rows matter most. **Default bodies**: Java and Rust let an interface
carry code, which brings back part of inheritance, including the question
of which default wins when two interfaces supply one. A role carries none;
shared code lives in an object. **Downcasting**: every other language in
the table has a way back from the contract to the concrete type. Okkama
has none, and that is what makes a role reference a capability rather than
a type annotation.

## 14.12 What this design costs

- **Forwarding code.** Decorators repeat every action of the role. No
  delegation syntax shortens it (§14.6).
- **No retroactive conformance.** A role cannot be added to an object from
  outside its module. The usual fix, an adapter object, is one more object.
- **No downcast, ever.** Code that "just needs to check what this really
  is" has to be redesigned: an action on the role that answers the
  question, or an enum that carries the alternatives.
- **Invariant parameters.** An implementation cannot accept more than the
  role asks for. Usually it does not need to.
- **Operators look only to the left.** `price * 3` works; `3 * price` does
  not, because `int` cannot be given a role. Python asks the right operand
  through `__rmul__`, and Rust allows `impl Mul<Money> for i64` in Money's
  crate. Okkama has neither (no retroactive conformance, above).

In return:

- a contract states intent, not an accident of shape;
- a reference can be narrowed, and narrowed is final;
- behaviour composes from small objects instead of growing down a
  hierarchy;
- protocols can be typed by state, with no linear types.
