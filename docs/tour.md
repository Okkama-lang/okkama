# A tour of Okkama

A longer look than the README: the model behind it, the main constructs, the typestate pattern, and the
runtime. For the full language, read [the Book](OkkamaBook.md) ([Russian](OkkamaBook-RU.md)); for every rule with its
reason, [the Bible](OkkamaBible/OkkamaBible.md).

## How the model works

A **role** is a named contract. In the payment example below, `Authorized` has `capture()` and `Captured` has `refund()`. The caller sees the contract for its current stage.

A **successor** is the value returned by a state-changing action. It represents the next state without modifying the old value, and the compiler requires the caller to use the result. The `^` in a signature such as `capture() is ^Captured` marks that obligation. The [workflow tutorial](https://okkama-lang.github.io/tutorial/) builds it up step by step.

Immutable objects and composition draw on Yegor Bugayenko’s *Elegant Objects*. See [The Okkama Book](OkkamaBook.md) for the design trade-offs and [state views](#state-views--typestate-without-new-syntax) for the detailed example.

## A taste of the language

These are illustrative fragments, not standalone files: declarations go at
module scope and statements inside `main() is int { ...; 0; }`. Names such as
`repo`, `patch` and `cache` stand for application objects; `report`,
`reconnect` and `log` in the error example are local action values. Supply
these application definitions when trying a fragment. The state-view program
below is complete. For standalone programs see [examples](../examples/).

### Enums with payloads — and the compiler counts the cases

```typescript
enum Shape = (
    circle(radius is float),
    rect(width is float, height is float),
    point
);

object Geometry {
    Geometry();

    area(shape is Shape) is float {
        match shape {
            case Shape.circle(radius) { 3.14159 * radius * radius; }
            case Shape.rect(width, height) { width * height; }
            case Shape.point { 0.0; }
        }                               // forget a case → "Non-exhaustive match: missing point"
    }
}
```

Variants are values: they compare by case and payload
(`Shape.rect(2.0, 3.0) == Shape.rect(2.0, 3.0)`), nest, and can be generic
(`enum Reading<T> = (empty, value(item is T));`).

### No null — absence is a type you have to open

```typescript
let name = user.nickname() else "anonymous";      // Maybe<string> → string, lazily

let prices is %string:int = ["apple": 120];
prices["fig"] else 0;                              // a missing key is never null

// PATCH semantics: "not sent", "sent as null" and "sent a value" are three states
match patch.email() {
    case Presence.some(value): "set to " + value;
    case Presence.none: "cleared";
    case Presence.missing: "unchanged";
};

let email = patch.email().fold() else "default";  // merge missing + none explicitly
```

`Maybe<T>` is `some | none`; `Presence<T>` adds `missing`. Nothing converts
implicitly: an empty string, `0` and `false` are present values, and
`Presence else …` is a compile error until you `fold()` it.

### Compact match cases

```typescript
let label = if stock > 0 { "in stock"; } else { "sold out"; };   // a typed if expression

let text = match cache.lookup(key) { case Maybe.some(hit): hit; case Maybe.none: "miss"; };

let shown = match order.status() {
    case Status.paid(amount): "paid " + amount.string();
    case Status.refunded(amount) {
        audit.note(amount);
        "refunded";
    }
    case _: "not paid";                                          // `_` covers the rest
};
```

`match` has one meaning and two case forms: a block, or `case pattern: value;`.
Only the chosen case runs, the subject is evaluated once, and the case types
must agree — no implicit common type, no truthiness.

### Regexes — a group is a variable, a typo is a compile error

```typescript
if line =~ m/^(?<key>\w+)=(?<value>.*)$/ { settings.put(key, value); }   // named groups: variables of this branch
let host = mail =~ m/@(\S+)/ else "localhost";                          // one group: its text, Maybe<string>
let date = "2026-12-17" =~ s/(\d+)-(\d+)-(\d+)/$3.$2.$1/;               // a new string
for text =~ m/\d+/g -> found { sum = sum.add(found.text()); }           // every match, lazily
```

The notation is Perl's, the traps are not: no `$1` survives from an earlier
match, no pattern can hang the program, and a wrong regex does not compile.
The message shows what to write instead, made from your own pattern.

### Errors are enums — catch by case, recover with `try?`

```typescript
enum DbError is Error = (
    connection(host is string),
    query(sql is string, code is int),
    closed
);
enum RepoError is Error = (db(cause is DbError), missing(id is int));

let user = try? repo.find(id) else "nobody";      // any thrown error → Maybe.none
let config = try! Config().parse(text);             // "cannot fail" → panic if it does

try {
    repo.find(id);
}
catch RepoError.missing(missing) { report(missing); }   // one case, payload bound
catch DbError.closed, DbError.connection(_) { reconnect(); }  // several cases
catch e is RepoError, DbError { log(e.text()); }   // several types: e is Error
```

`text()` is generated from the case: `RepoError.db(DbError.query("select", 42))`.
A thrown value of the right type but another case falls through to the next
`catch` of the same `try`. Panics are not errors and are never caught.

### Immutable objects and successors

```typescript
object Bottle {
    has opened is bool = false;
    Bottle();

    open() is ^Bottle {              // a successor: returns a NEW Bottle
        confirm !opened;             // fail fast — no partial results
        ^opened = true;              // stage the update; the original is untouched
    }

    is_open() is bool { opened; }
}

let opened = Bottle().open();        // `Bottle().open();` alone does not compile
confirm opened.is_open();
```

Successors are the only way to change state, and the compiler tracks their
results on every path: a dropped successor is a compile error. Combined with
roles they give [state views](#state-views--typestate-without-new-syntax).

<details>
<summary><b>Object views (`shows`): computed consumer contracts</b></summary>

```typescript
object Customer {
    has given_name, family_name is string;
    Customer(:given_name, :family_name);
    shows BusinessCard {
        full_name is string { given_name + " " + family_name; }
    }
}
// Select explicitly, then read a computed field:
let card is Customer::BusinessCard = customer::BusinessCard;
card::full_name;
```

The same contract can be declared at module scope as
`shows Customer::BusinessCard { full_name is string { Customer::given_name + " " + Customer::family_name; } }`.
External views require a local owner type and qualify private-field reads with
that type. Both declaration forms share the same nominal namespace.

Each read recomputes the field against the original immutable owner. Views
retain the owner safely and expose only their declared computed fields.
Owners never convert implicitly to views. See [the working example](../examples/bible/12-cap.ok)
and [the Book, §16.3](OkkamaBook.md#163-object-views-shows).

</details>

<details>
<summary><b>Roles: contracts that ship their own test double</b></summary>

```typescript
role Package {
    open() is ^Package;
    is_open() is bool;

    fake {                              // this contract carries its reference fake
        has opened is bool = false;
        open() is ^Package { ^opened = true; }
        is_open() is bool { opened; }
    }
}

object Bottle does Package {
    has opened is bool = false;
    Bottle();
    open() is ^Bottle { ^opened = true; }
    is_open() is bool { opened; }
}                                       // conformance checked at registration

test "a package can be opened" {
    let package is Package = Package.fake();   // the role's own fake — no mock libraries
    test.ok(package.open().is_open());
}
```

Passing an object as a role restricts that reference to the role's declared
actions and overloads. `let p is Package = Bottle();` cannot call an extra
`Bottle` action or read its fields. Implementations still run on the original
object, with full access to their own state. The restriction survives aliases,
returns, collections and bound actions; it does not copy the object.
See the role example and
[book section](OkkamaBook-RU.md#221-доступ-через-роль).

</details>

<details>
<summary><b>Functional collections — eager, immutable, deterministic</b></summary>

```typescript
let total = [0, 2..=4, 9]                     // ranges expand in literals
    .filter() -> value { value.greater(1); }
    .map()    -> value { value * 2; }
    .reduce(0) -> sum, value { sum + value; };
```

</details>

<details>
<summary><b>Anonymous actions — object-shaped lexical computations</b></summary>

```typescript
object Apply {
    has input is int;
    Apply(:input);

    value(operation is (int) is int) is int {
        operation(input);
    }
}

let double is (int) is int = (value is int) is int { value * 2; };

Apply(input: 10).value(double);                    // 20
Apply(input: 21).value((value is int) is int { value * 2; }); // 42
```

Anonymous actions are immutable values with lexical capture, modeled as
anonymous callable objects rather than a second global function system.

See anonymous actions and action types for the full syntax.

</details>

<details>
<summary><b>Deterministic cleanup — scope owns resources</b></summary>

Illustrative cleanup fragment: `File` and `report` are application-defined resources.

```typescript
{
    let file = File(path: "data.txt");
    defer report.flush();       // LIFO, on scope exit
}                               // file's destroy block runs HERE — not "eventually"
```

</details>

## State views — typestate without new syntax

A protocol like *created → authorized → captured → refunded* is usually
guarded by `if (status == ...)` checks at runtime. In Okkama the existing
pieces — **roles**, **successors** and **enums** — compose into a typestate
pattern where an invalid transition simply does not type-check.

```typescript
module payments;

// 1. One role per state: a state exposes only what is valid in it.
role Created {
    id() is string;
    authorize(approve is bool) is Authorization;
}

role Authorized {
    id() is string;
    capture() is ^Captured;
}

role Captured {
    id() is string;
    refund() is ^Refunded;
}

role Refunded {
    id() is string;
}

role Declined {
    id() is string;
    reason() is string;
}

// 2. Alternative outcomes are an enum whose payloads are different views.
enum Authorization = (approved(payment is Authorized), declined(payment is Declined));

// 3. The real state: a private field of this enum, checked by every transition.
hidden enum Stage = (created, authorized, captured, refunded, declined(reason is string));

enum PaymentError is Error = (invalid_transition(action is string));

// 4. One immutable class implements every view — hidden: other modules cannot name it.
hidden object Payment does Created, Authorized, Captured, Refunded, Declined {
    has key is string;
    has stage is Stage = Stage.created; // not in the constructor: unforgeable

    Payment(:key);

    capture() is ^Payment {
        // implements `capture() is ^Captured`
        confirm stage == Stage.authorized else throw PaymentError.invalid_transition("capture");
        ^stage = Stage.captured;
    }

    authorize(approve is bool) is Authorization {
        confirm stage == Stage.created else throw PaymentError.invalid_transition("authorize");
        if approve {
            Authorization.approved(self.approved());
        }
        else {
            Authorization.declined(self.rejected("declined"));
        }
    }

    refund() is ^Payment {
        confirm stage == Stage.captured else throw PaymentError.invalid_transition("refund");
        ^stage = Stage.refunded;
    }

    id() is string {
        key;
    }

    reason() is string {
        match stage {
            case Stage.declined(value): value;
            case _: "";
        };
    }

    hidden approved() is ^Payment {
        ^stage = Stage.authorized;
    } // internal transitions

    hidden rejected(reason is string) is ^Payment {
        ^stage = Stage.declined(reason);
    }
}

object Payments {
    Payments();

    open(key is string) is Created {
        Payment(key: key);
    }
}

main() is int {
    // 5. Callers only ever hold views.
    match Payments().open("p-1").authorize(true) {
        case Authorization.approved(payment) {
            payment.capture().refund().id();
        }
        case Authorization.declined(payment) {
            payment.reason();
        }
    }

    let declined = Payments().open("p-2").authorize(false);
    confirm match declined {
        case Authorization.declined(payment): payment.reason() == "declined";
        case _: false;
    };
    0;
}
```

The trick is a covariant successor: the role promises `capture() is ^Captured`,
the class implements it as `^Payment`, and a call through the role hands back a
**restricted `^Captured` view** of the new immutable object. Everything below
is rejected by `okkama check` — these are the compiler's primary messages
(paths, source excerpts and additional constructor notes omitted):

| You write | The compiler says |
|---|---|
| `created.capture()` | `Role "Created" has no action "capture"` |
| `authorized.authorize(true)` | `Role "Authorized" has no action "authorize"` |
| `authorized.capture();` (result dropped) | `Successor action result must be used` |
| `let a is Authorized = created;` | `Cannot initialize variable "a" of type Authorized with Created` |
| `let p is Payment = created;` (downcast) | `Cannot initialize variable "p" of type Payment with Created` |
| `let back is Authorized = boxed;` (via `any`) | `Cannot initialize variable "back" of type Authorized with any` |
| `Payment(key: "x", stage: Stage.captured)` | `No constructor of "Payment" accepts (key: string, stage: Stage)` |
| `Payment(key: "x").approved()` | `Action "approved" on object "Payment" is hidden` |
| a `match` without the `declined` case | `Non-exhaustive match: missing declined` |
| `payment.refund()` in the `approved` branch | `Role "Authorized" has no action "refund"` |
| `payments.Payment(key: "x")` in another module | `Type "payments.Payment" is hidden in module "payments"` |
| `open() is Payment` in a public object | `Public action "open" of "Payments" exposes hidden type "Payment"` |

No annotations, no linear types, one contextual word (`hidden`): nominal roles
stay restricted through aliases, parameters, generics, `Maybe`, enum payloads
and `any`, and the class behind them cannot be named outside its module. What it
deliberately does not do: an old immutable state stays valid, so "authorize
twice" is a job for durable state and idempotency.

## Sparrow

Sparrow is the only Okkama engine for source programs and inline tests
(`okkama run -t`), so there is nothing to select: `okkama run` has no
`--engine`. The IR interpreter and its REPL were removed (#584), and the JVM
backend in 0.6.0 (#585); its last frozen version is tag `v0.5.8`.

The compiler lowers Okkama to OIR, then generates Sparrow bytecode (SPB). The [conformance suite](../conformance/) checks output, errors and
exit status against the same expectations.

With the complete `hello.ok` program from [installation](install.md) saved locally:

```sh
okkama hello.ok                              # Sparrow JIT (default), in-process
okkama build hello.ok -o hello.spb && sparrow hello.spb
```

Sparrow (its current version, since 0.6.0, is called Tweed) compiles functions to machine code
(Cranelift) when needed; calls use the runtime's compiled entries, async frames are stackless and the collector is precise. The
interpreter runs the same bytecode where no machine code may be generated, such as the browser Playground.
