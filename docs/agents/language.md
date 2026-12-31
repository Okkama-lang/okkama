# Okkama for agents: the language

**This guide is 95 KB, more than many tools show of one command.** Read it in
steps, one command per tool call and no filter: start with
`okkama agents language 0-2`, each step ends with the command of the next one.
`okkama agents language --index` lists the steps and every section with its size;
`okkama agents language 3.5` prints one section alone.

A compact reference of Okkama for a reader who has never seen it. Every
example here is compiled, and run where it shows output, by
`docs/agents/check.py` against the compiler it ships with; a block marked
`okkama,fail` shows code the compiler rejects, followed by its exact
diagnostic. The reasons behind each rule are in the Okkama Bible
(`docs/OkkamaBible/` of the Okkama repository; you do not need it to write code).

This reference is what the compiler accepts. How to write it well is
`okkama agents style`, how objects work together `okkama agents design`, where
code lives `okkama agents layout`, the commands `okkama agents workflow`.
Sections 1 to 8 are the basics to read before writing code.

Okkama is an object language without classes, inheritance, null, mutable
fields, free functions or implicit conversions. These rules are where code
written from habit fails:

- **No free functions.** Every action belongs to an object; the only action
  at module scope is `main`. An object calls its own action as
  `self.name(…)`, never `name(…)`.
- **Fields are private and immutable.** Nobody outside reads a field; only a
  constructor binds one. A change is a *successor*, an action `is ^T` that
  returns a new object.
- **Names are bound once.** `let x = 1; x = 2;` is an error. There is no `+=`,
  `++` or `while`. Accumulate with `reduce`, a successor or `cell.Cell`.
- **Nothing converts silently.** `1 + 1.0`, `"n = " + 1` and `1 == 1.0` are
  compile errors. `7 / 2` is the exact rational `7/2`; `int(7 / 2)` is `3`.
- **No null.** Absence is `Maybe<T>`. A missing index or key is a failure
  unless the expression gives a fallback: `xs[9] else 0`.
- **Errors are enums** (`enum E is Error = (…)`). There is no `Exception`,
  no catch-all and no `finally`.
- **A block's value is its last expression.** `return` is for early exits.
- **Resources are released by scope.** `destroy` runs when the owning scope
  ends, `defer` when the current block ends.

```typescript okkama,run
module hello;

import "io/stdout" take Stdout;

main() is int {
    Stdout().writeln("Hello, Okkama");
    0;
}
```
```output
Hello, Okkama
```

## 1. Lexical structure

**Source text.** Outside literals and comments only ASCII is allowed.
Spaces, tabs and line breaks separate tokens.

**Comments.** `//` to the end of the line; `/* … */` does not nest. The `//`
lines directly above a declaration are its *doc comment*, in CommonMark,
shown by `okkama man` and the editor. The module's own overview is a
comment after the `module` line (before or after the imports) that no
declaration owns: leave a blank line between it and the first declaration.
A comment above the `module` line is not documentation. In a doc comment a fence marked
`okkama` must compile, `okkama,run` runs and must print the `output` fence
after it, and `okkama,ignore` is only shown; `okkama run -t` checks them.

```typescript okkama
module docs/price;

// A price in whole cents.
//
// ```okkama
// let price = Price(cents: 250);
// ```
object Price {
    has cents is int;
    Price(:cents);  /* a shorthand constructor (3.2) */
}
```

**Identifiers** are `[A-Za-z_][A-Za-z0-9_]*`. Case depends on position:
objects, roles, enums, type parameters and constructors start upper-case;
fields, parameters, actions, enum cases, module segments and import aliases
start lower-case or with `_`; locals (`let`, `for`, `catch`) and constants
may have either case. Standalone `_` cannot name a variable or parameter;
use a name such as `ignored`. Wildcard/remainder patterns and `_name` remain valid.

**Keywords** (never names, except as a member name after `.` or an action
name): `as async await case catch confirm const defer destroy does else enum
false fake for has if import is last let loop match module native next object
panic return role self spawn take test throw true try`. Contextual: `hidden`,
`shows`, `once`, `void`, `main`, `_`. The parser rejects, with a message:
`null`, `nil`, `none` as a value, `super`, `abstract`, `protected`, `with`,
`finally`, `?`, `??`, `?.`, `**`, `class`, `interface`, `while`, `do`,
`x += 1`, `x++`. An action may not be named `with` or `with_…`.

| Literal | Examples | Notes |
|---|---|---|
| `int` | `42`, `1_000_000`, `0xFF`, `0b1010` | exact and unbounded in every base (`0x8000_0000_0000_0000` is 2^63); `_` only between digits; no octal |
| `float` | `3.14`, `6.022e23`, `1.5E-3` | digits on both sides of `.`: no `.5`, no `1.` |
| `string` | `"a\tb\n"`, `"caf\u{e9}"` | escapes `\n \r \t \\ \" \u{H…}`; may span lines; no interpolation |
| raw `string` | ` ```C:\new "q"``` ` | no escapes; the first ` ``` ` closes it |
| `string` | `endl` | exactly `"\n"` |
| `char` | `'x'`, `'\u{41}'`, `'\''` | one code point |
| `bool` | `true`, `false` | |
| `Regex` | `qr/^\d+$/i`, `qr{^/usr/}` | checked at compile time; `m/…/` and `s/…/…/` stand only after `=~` (4.1) |
| `@string` | `qw/GET POST/`, `qw{/a /b}`, `qw//` | words split on whitespace at compile time (#1566); punctuation is part of a word; escapes only `\/`, `\{ \}`, `\\`; `qw/` and `qw{` always start one |

**Interpolation (#1811).** Single backticks yield a string. Use `{{` and
`}}` for literal braces and a backslash before a literal backtick. Standard
escapes work and line breaks and spaces are preserved. Each expression runs
once in scope, from left to right. A failure stops the remaining substitutions.
A view access such as `customer::Public::name` or a named argument can appear
before the format colon.

```typescript okkama,run
module receipt;

import "io/stdout" take Stdout;
import "math/decimal" take Decimal;

main() is int {
    let id = 31;
    let price = Decimal("2.665");
    Stdout().writeln(`{{order {id:06}}} {price:.2f} {1 / 8:.2%}`);
    0;
}
```
```output
{order 000031} 2.66 12.50%
```

Use plain substitutions for strings and values accepted by a variadic
`string` parameter. Use `strings/format.Formatted` for a runtime pattern.
The compiler checks each literal spec against the static type.

- `<N`, `>N`, `^N` align left, right or centre with spaces. Width is a
  minimum of 1 to 10000 Unicode scalar values. Extra space goes on the right
  when centring. Longer text stays whole.
- `x` is lowercase hexadecimal for `int`. `0N` or `0Nx` pads an integer
  with zeroes after its sign.
- `.Pf` and `.P%` print fixed point and percentage for `int`, `rat`, `float`
  and `math/decimal.Decimal`. Precision is 0 to 100. Round ties to even
  after scaling, keeping the minus sign for negative values rounded to zero.
  Decimal stays exact. Expansion by more than 10000 whole digits fails.
  Prefix a numeric spec with alignment, e.g. `>12.2f`. Write width and
  precision without leading zeroes.

`byte` and `rat` have no literals: write `byte(255)`, `1 / 3`, `rat(1, 3)`.

```typescript okkama,run
module lexical;

import "io/stdout" take Stdout;

main() is int {
    let out = Stdout();
    out.writeln(1_000_000.string(), " ", 0xFF.string(), " ", 0b1010.string());
    out.writeln(6.022e23.string(), " ", 1.5E-3.string(), " ", 2.0.string());
    out.write("first line", endl);
    out.writeln('A'.code().string(), " ", ```C:\new "quoted"```);
    0;
}
```
```output
1000000 255 10
6.022e+23 0.0015 2
first line
65 C:\new "quoted"
```

## 2. Modules and imports

**A file is a module.** It starts with `module name/path [vX.Y.Z];`, then
its imports, then declarations in any order. A file has no executable top
level, so importing never runs code. Only the major version reaches the
types: `v1` and `v2` of one module declare different types.

**Imports** come before every declaration. The path is a file path without
`.ok`, looked up in the importing file's directory, the package root (the
nearest directory with `blade.toml`), `OKKAMA_IMPORT_DIRS`, then the bundled
standard library. Without a `blade.toml` there is no package root: a file in a
subdirectory cannot import a sibling directory by its project path. The
package root is the directory of `blade.toml`, not `src/`: from
`src/shop/cart.ok`, the module in `src/stock/count.ok` is
`import "src/stock/count"` (or `"../stock/count"`), while `src/main.ok` may
write `"stock/count"`, relative to its own directory. An imported
module is one file; the other files of the same module are not joined to it.

| Form | Brings in |
|---|---|
| `import "shop/basket";` | namespace `basket`: `basket.Basket(…)`, type `basket.Basket` |
| `import "shop/money" as cash;` | namespace `cash` |
| `import "shop/money" take Money, RATE;` | the bare names, no namespace |
| `import "io/stdout" as out take Stdout;` | namespace `out` holding only `Stdout` |
| `import "io/*";` | a folder as one module (0.10.0): `io.Stdout()`, `io.Stdin()`; `as` and `take` work as above |

`"DIR/*"` gives a name exactly as the import of the one file that declares it
would. It sees only the files directly in the folder, of every place the
lookup has (your `db/` does not hide std's); a name two files declare is an
error where it is used; only the files whose names are used are loaded. `*` is
only the whole last part of a path.

There is no `take *`, no re-export (a module exports only what it
declares) and no import cycle. A std declaration can also be named in place
by a `std.` path (`std` is reserved).

```typescript okkama,run
module modules;

import "strings/buffer";
import "io/stdout" as console take Stdout;

main() is int {
    let page = buffer.TextBuffer();
    page.write("built ", "in pieces");
    console.Stdout().writeln(page.string());
    std.io.stdout.Stdout().writeln("no import needed");
    0;
}
```
```output
built in pieces
no import needed
```

**Visibility.** A module-level declaration is public unless `hidden`
(before `object`, `role`, `enum` or `const`). A public signature cannot name
a hidden type, and a public constant's type, inferred or written, cannot hold
one: `const D = [Secret.a];` with a hidden `Secret` needs `hidden const`. A hidden object may do a public role: a public role, a hidden
implementation and a public action returning the role is the usual way to
hide an implementation.

**One module, several files:** `okkama run main.ok part.ok` joins files that
declare the same module and version; each file keeps its own imports, and they
see each other's `hidden` declarations. `check`, `run -t` and `build` take all
the files too, and in a Blade project `[build] entry` may list them. Only the
module being run or built can be split this way. A file of such a module does
not check on its own.

## 3. Declarations

### 3.1 Objects and fields

An object holds fields (`has`), optional constructors, actions, at most
one `destroy`, views and tests. The header takes no parameters and there is
no `extends`: behaviour is shared by holding another object, contracts by
roles (3.5).

- `has a, b is int;` declares fields of one type; `has n is int = 0;` gives
  a default; `has label = "x";` takes its type from the initializer.
- A field is **private**: no code outside the object reads it, not even in
  the same module. Ask the object for behaviour.
- A field **never changes** after construction.
- Inside the object a field is read by its bare name or as `self.name`. An
  action may share a field's name: `size() is int { size; }`.

### 3.2 Constructors

A constructor has the object's name. With no constructor declaration an
ordinary object takes all its fields by name, just like an all-fields
shorthand. Supply each field without a default exactly once. Others may be
omitted or overridden. A stateless `object Marker {}` accepts `Marker()`.
This exposes field names and types to callers, without generating accessors.
To keep a default private, write a shorthand listing only the public inputs.
Any explicit constructor disables the automatic one, even on an overload miss.

- **Full:** `Name(params) { … }` binds every field without a default, as
  `self.field = value;` or `field = value;`, and may validate with
  `confirm … else throw …`. It cannot call the object's own actions.
- **Shorthand:** `Name(:a, :b);` takes one *named* argument per listed field
  and may have a body. `Name();` is the constructor of a stateless object.
- Constructors overload by parameter count and types. A full constructor
  accepts positional arguments followed by named ones, as in
  `Cash(3, cents: 25)`. Field constructors take names only.
- `confirm` in a constructor states an invariant of the object: a refused
  construction produces no object. It holds for constructors only; a successor
  (3.4) does not run one.

```typescript okkama,run
module cash;

import "io/stdout" take Stdout;

enum InvalidCash is Error = (negative(cents is int));

object Cash {
    has units is int;
    has cents is int = 0;
    has currency = "USD";

    Cash(units is int, cents is int = 0) {
        self.units = units;
        self.cents = cents;
        confirm units * 100 + cents >= 0 else throw InvalidCash.negative(units * 100 + cents);
    }
    Cash(:units, :currency);

    total() is int { self.in_cents(units) + cents; }
    shown() is string { self.total().string() + " " + currency; }
    hidden in_cents(count is int) is int { count * 100; }
}

main() is int {
    let out = Stdout();
    out.writeln(Cash(3, 25).shown(), "; ", Cash(3).shown(), "; ", Cash(units: 2, currency: "EUR").shown());
    out.writeln((Cash(1, 0) == Cash(units: 1, cents: 0)).string());
    0;
}
```
```output
325 USD; 300 USD; 200 EUR
true
```

Objects compare **structurally**, field by field; there is no reference
equality. Typical mistakes, each reported:

```typescript okkama,fail
module mistakes;

import "cell" take Cell;

object Counter {
    has count is int;
    has cache is Cell<int>;
    Counter(:count, :cache);
    doubled() is int { twice(count); }
    twice(n is int) is int { n * 2; }
}

main() is int {
    let counter = Counter(5, Cell(0));
    Counter(count: 1, cache: Cell(0)).count;
    0;
}
```
```error
example.ok:7:9: semantic error: Field "cache" cannot hold a Cell: a cell stays in synchronous code; state an object shares with tasks is an Atomic
example.ok:9:24: semantic error: Undefined action "twice"
example.ok:14:19: semantic error: Constructor of "Counter" takes named arguments only: write Counter(count: …, cache: …)
example.ok:15:39: semantic error: Field "count" of object "Counter" is private; call an action instead
```

### 3.3 Actions

`name(params) is Result { body }`. The result is mandatory: a type, or `void`
for an action called for its effect. The value is the last expression.
`hidden` keeps an action inside its object.

- `a, b is int` shares a type. Trailing parameters may have defaults,
  evaluated at each call in the declaring module.
- Positional arguments fill consecutive parameters from the first. After
  the first name, including `:name`, use only names, in any order. For
  example, `hello.greet("Ada", mark: "?")` binds each parameter once.
  Supplied arguments run once as written, followed by omitted defaults in
  declaration order. Each overload must accept the bindings independently.
- `:name` is the named argument `name: name` (#1567), legal wherever that is:
  `Article(:id, :title, published: true)`, `mailer.send(:to, body: text)`. It
  is one plain name (`:a.b`, `:42` and `: a` are syntax errors) and resolves as
  the long form's value would. fmt keeps either form as written.
- Overloads differ by parameter count, parameter types or variadic shape;
  names and result types never tell them apart. A tie is an error.
- One last parameter may be variadic, `values is ...T`, called positionally;
  inside, it is only unpacked with `values...`. A `...string` parameter
  accepts any value that has `string()`, also one computed in place:
  `out.writeln(xs.reduce(0) -> a, b { a + b; })`.
- Recursion is an ordinary `self.` call; a self tail call runs in constant
  stack. An action whose every path calls itself is a compile error.
- Returning the receiver is written `same() is Name { self; }`.
- `by store { count() is int; close() is void; }` delegates only the listed actions. Each signature follows the single-action rules.
- `name(params) is T by field;` (#1586) replaces a body that only forwards
  to a direct field: it means `{ field.name(params); }`. The target is the
  same-named public action of the field's declared type (a role too); names,
  order and types of the parameters, the result and `async` must match
  exactly (`Delegation signature mismatch on Counter: expected …; actual …`).
  The wrapper's defaults apply and every argument is passed on. Ordinary and
  hidden actions, sync and async, may delegate; constructors, `destroy` and
  successors may not. Only one field name follows `by`; elsewhere `by` is
  an ordinary name.

```typescript okkama,run
module actions;

import "io/stdout" take Stdout;

object Greeter {
    Greeter();
    greet(name is string, mark is string = "!") is string { "Hello, " + name + mark; }
    total(values is ...int) is int {
        let all = values...;
        all.reduce(0) -> sum, value { sum + value; };
    }
    describe(value is int) is string { "int"; }
    describe(value is string) is string { "string"; }
    factorial(n is int) is int { if n <= 1 { 1; } else { n * self.factorial(n - 1); } }
}

main() is int {
    let out = Stdout();
    let hello = Greeter();
    out.writeln(hello.greet("Ada"), " ", hello.greet(mark: "?", name: "Alan"));
    out.writeln(hello.total().string(), " ", hello.total(1, 2, 3).string(), " ", hello.describe("x"));
    out.writeln(hello.factorial(20).string(), ", ready: ", true);
    0;
}
```
```output
Hello, Ada! Hello, Alan?
0 6 string
2432902008176640000, ready: true
```


#### Actions selected by a static key

An object family consists of all flat keyed actions with the same name,
wherever they appear in the object. Each declaration gives its own parameters
and explicit result. All keys in the family have one type and all results agree:

```typescript okkama,run
module keys;

import "io/stdout" take Stdout;

const NOT_FOUND = 404;

object Messages {
    Messages();
    text(=> "hello", name is string) is string { "Hello, " + name; }
    text(=> "debug" as key, message is string) is string { key + ": " + message; }
    text(=> "pair", left is string, right is string) is string { left + right; }
    text(=> "empty") is string { ""; }
    status(=> NOT_FOUND as code) is int { code; }
    status(=> 200) is int { 200; }
}

main() is int {
    let messages = Messages();
    let name = "Ada";
    Stdout().writeln(messages.text(=> "hello", :name), " ", messages.status(=> 0x194));
    Stdout().writeln(messages.text(=> "pair", "Hi ", right: name));
    0;
}
```
```output
Hello, Ada 404
Hi Ada
```

The static receiver, name and canonical key select one action before ordinary
argument checking. Parameter names and shapes do not select keys. Every body
is checked, including unused actions, with ordinary access to fields and `self`.

Keys are `string`, arbitrary precision `int` (including negatives and all
integer bases), `char`, `bool`, or qualified cases of an enum without payloads.
A visible `const`, including an imported one, may supply any of these values.
Expressions belong in the const initializer, never directly at a key site.
Variables, fields, calls, conversions, other types and entire enums with any
payload are refused. Enum identity belongs to its declaration. There is no
coercion between `1`, `"1"`, `'1'` and `true`, and no path normalization.
`404`, `0x194` and a const equal to 404 denote the same key; declaring them
twice reports both positions, even when the parameter lists differ.

Only a declaration may give the optional `as name` binding. It is an immutable
local constant of the exact key type, cannot clash with a parameter and is
substituted in the body. Without `as` there is no implicit name. The binding
adds no argument, arity or public API parameter.

The key consumes no parameter. After it, positional arguments may precede
named ones. Once a name appears, all later arguments need names. Shorthand `:name`,
reordered names, trailing defaults and the ordinary evaluation order remain:
receiver and explicit expressions once in source order, then omitted defaults
in declaration order. An ordinary same-name action may coexist; the arrow
selects the family and its absence selects the ordinary action. A missing
arrow when only a family exists gets a fix-it hint. Families exist only on
objects and cannot be passed as action values. Calls lower to direct methods,
with no hidden key parameter, runtime lookup or new VM instruction.

Short declarations and calls stay on one line; a split list keeps `=> key,`
on its own line. Formatting preserves flat declaration order and comments.
Editor completion distinguishes strings, characters and enum cases, signature
help and navigation use the selected action, and unknown keys offer a spelling
fix and an editable separate action stub. Documentation shows flat signatures.

### 3.4 Successors and rebinding

An object successor can declare `is ^Self` or name its own type explicitly.
In `Box<T>`, `^Self` means `^Box<T>`. A role signature still names the role. It stages new field values
with `^field = value;`; the result is a new object with those fields
replaced and the rest copied. The receiver is untouched, and reads in the
body see its old values.

`^count += 1;` stages the same value as `^count = self.count + 1;`.
The three forms are `+=`, `-=` and `*=`. Each reads the original field and
evaluates the right operand once. If the field started at 4, `^count *= 10;`
followed by `^count += 3;` gives 7. A failing operand leaves the receiver
unchanged. Calls such as `^count.update();` are invalid. The body's last expression is discarded.

- The result **must be used**: returned, passed, stored, called on or
  rebound.
- **Rebinding** `name = expr;` (no `let`) is allowed only for a local whose
  type has a `^` successor. Scalars, arrays, maps and enums are never
  rebound. A rebind inside a loop body updates the outer local.
- A failing successor produces nothing; the receiver stays as it was.
- A successor does **not** run a constructor: it copies the object and
  replaces the staged fields. Check every invariant in the action itself.
- A local of a role type cannot be rebound, even when the role declares a
  successor: bind the next state to a new name.
- Name it after the event (`ordered`), not as a setter; `with…` is rejected.

```typescript okkama,run
module tab;

import "io/stdout" take Stdout;

enum TabError is Error = (over_limit(total is int));

object Tab {
    has limit is int;
    has items is int = 0;
    has total is int = 0;
    Tab(:limit);
    ordered(price is int) is ^Tab {
        confirm total + price <= limit else throw TabError.over_limit(total + price);
        ^items = items + 1;
        ^total = total + price;
    }
    summary() is string { items.string() + " items, " + total.string(); }
}

main() is int {
    let empty = Tab(limit: 100);
    let tab = empty;
    for [10, 20, 30] -> price {
        tab = tab.ordered(price);
    }
    Stdout().writeln(tab.summary(), "; still ", empty.summary());
    0;
}
```
```output
3 items, 60; still 0 items, 0
```

```typescript okkama,fail
module unused;

object Tab {
    has total is int = 0;
    Tab();
    ordered(price is int) is ^Tab { ^total = total + price; }
}

main() is int {
    let tab = Tab();
    tab.ordered(5);
    let n = 1;
    n = 2;
    0;
}
```
```error
example.ok:13:5: semantic error: Cannot rebind variable "n": type "int" has no successor actions
example.ok:11:5: semantic error: Successor action result must be used
```

### 3.5 Roles

A role is a nominal contract: action signatures, no fields, no bodies. An
object implements it only by declaring `does`; matching names are not
enough. Parameter types must match exactly, and `^Object` satisfies
`^Role`. A role-typed value is a restricted reference: only the role's
actions are reachable and nothing casts it back. A value becomes one only
where the role is the declared type (a typed `let`, field, parameter, result
or `@Role` element). A role may have `async` actions (implementations repeat
`async`), type parameters, successors and one `fake` block (3.12). A role
value does not compare (#1351): `==`, `!=`, `contains`, `index_of`, array
`-` and `test.is` refuse a role, and so do objects, collections and enum
payloads that hold one. Compare what the role answers (`a.area() ==
b.area()`) or a canonical value chosen for the purpose. A payload-free
constructor on either side stays a tag test: `found == Maybe<Shape>.none`.

```typescript okkama,run
module roles;

import "io/stdout" take Stdout;

role Shape {
    area() is rat;
}

object Square does Shape {
    has side is int;
    Square(:side);
    area() is rat { (side * side).rat(); }
}

object Triangle does Shape {
    has base, height is int;
    Triangle(:base, :height);
    area() is rat { base * height / 2; }
}

main() is int {
    let shapes is @Shape = [Square(side: 3), Triangle(base: 5, height: 3)];
    let total = shapes.reduce(0.rat()) -> sum, shape { sum + shape.area(); };
    let first is Shape = Square(side: 2);
    let second is Shape = Square(side: 2);
    Stdout().writeln(total.string(), " ", (first.area() == second.area()).string());
    0;
}
```
```output
33/2 true
```

**Operators are roles** of the std module `operators`: `Adding<T, R>`
(`plus`, `+`), `Subtracting` (`minus`), `Multiplying` (`times`), `Dividing`
(`divided`), `Remaindering` (`remainder`), `Negating<R>` (`negated`, unary
`-`), `Membership<T>` (`membership(value) is bool`, `v in c`, asked of the
right operand). Ordering comes from `compare`'s `Comparing<T>` (`order(other) is
Order`). An object has no operator it does not declare; `==` is always
structural. The right operand has exactly the operand type of a declared
role instance: it is not wrapped into a role or boxed into `any`.

```typescript okkama,run
module money;

import "io/stdout" take Stdout;
import "operators" take Adding;
import "compare" take Comparing, Order;

object Money does Adding<Money, Money>, Comparing<Money> {
    has cents is int;
    Money(:cents);
    plus(other is Money) is Money { other.raised(cents); }
    order(other is Money) is Order { other.ranking(cents); }
    raised(by is int) is Money { Money(cents: cents + by); }
    ranking(of is int) is Order { of.order(cents); }
    string() is string { cents.string(); }
}

main() is int {
    let sum = Money(cents: 250) + Money(cents: 100);
    Stdout().writeln(sum.string(), " ", (Money(cents: 1) < sum).string());
    0;
}
```
```output
350 true
```

```typescript okkama,fail
module nominal;

role Labelled {
    label() is string;
}

object Invoice {
    Invoice();
    label() is string { "invoice"; }
}

object Fault does Error {
    Fault();
    text() is string { "fault"; }
}

main() is int {
    let labelled is Labelled = Invoice();
    0;
}
```
```error
example.ok:12:19: semantic error: Object "Fault" cannot do Error: errors are enums, declare `enum Fault is Error = (...)`
example.ok:18:32: semantic error: Cannot initialize variable "labelled" of type Labelled with Invoice
```

### 3.6 Enums and variants

`enum Name = (a, b, c);` lists lower-case cases, always written with the
type: `Unit.celsius`. An enum value has no number, no order and no actions;
it has equality and can be a map key (sorted in declaration order). A case
may carry fields: the enum is then a *variant* (tagged union). Payloads are
positional and read only through a `match` pattern. A variant may be
generic; a case without payload needs its type arguments where nothing else
gives them (`Reading<int>.missing`). `Maybe<T>` and `Presence<T>` are
built-in variants; `is Error` makes an error enum (6).

A variant may carry itself, directly or through an array, `Maybe`, an
object or another variant; it needs a case that ends the recursion, an
error enum cannot contain itself, and a generic one cannot grow its type
arguments. `==` compares such values at any depth. A payload pattern is a
name, `_`, a variant pattern (nested up to the parser's depth limit), a
payload-free enum case (`Op.add`) or a literal: an int (decimal, hex or
binary, with a leading `-`), a string, a char, `true` or `false`, matched by
the scalar `==`. The first case whose whole pattern matches, and whose guard
holds (below), runs. Refused inside a variant pattern: a float (`Float
patterns are not supported; compare in the case body`), grouping (`(x)`),
and a constant's name (`Constant "zero" cannot be rebound by a pattern; bind
another name`: a name in a pattern always binds); a `catch` pattern binds
names and `_` only and takes no guard. An int, string or char payload is
covered only by `_` or a name, a bool by `true` and `false`, an enum by its
cases. A gap is named by a witness (`_` for an uncovered int, string or
char), and a case earlier cases cover is an error:

```typescript okkama,run
module eval;

import "io/stdout" take Stdout;

enum Expr = (num(value is int), add(left is Expr, right is Expr), neg(inner is Expr));

object Calc {
    Calc();
    eval(e is Expr) is int {
        match e {
            case Expr.neg(Expr.neg(inner)) { self.eval(inner); }
            case Expr.add(Expr.num(0), right) { self.eval(right); }
            case Expr.add(Expr.num(a), Expr.num(b)) if a > 0 { a + b; }
            case Expr.add(left, right) { self.eval(left) + self.eval(right); }
            case Expr.neg(inner) { 0 - self.eval(inner); }
            case Expr.num(value) { value; }
        }
    }
}

main() is int {
    let e = Expr.add(Expr.neg(Expr.neg(Expr.num(4))), Expr.add(Expr.num(1), Expr.num(2)));
    Stdout().writeln(Calc().eval(e).string());
    0;
}
```
```output
7
```

```typescript okkama,fail
module gaps;

enum Pair = (both(first is Maybe<int>, second is int), none);

main() is int {
    let p is Pair = Pair.none;
    match p {
        case Pair.both(Maybe.some(x), y) { x + y; }
        case Pair.both(Maybe.some(_), _) { 0; }
        case Pair.none { 0; }
    }
}
```
```error
example.ok:9:14: semantic error: Unreachable case: earlier cases already cover Pair.both(Maybe.some(_), _)
example.ok:7:5: semantic error: Non-exhaustive match: missing Pair.both(Maybe.none, _)
```

```typescript okkama,run
module enums;

import "io/stdout" take Stdout;

enum Unit = (celsius, kelvin);
enum Reading<T> = (missing, single(value is T), range(low is T, high is T));

object Sensor {
    has unit is Unit;
    has reading is Reading<int>;
    Sensor(:unit, :reading);
    text() is string {
        let suffix = match unit { case Unit.celsius: " C"; case Unit.kelvin: " K"; };
        match reading {
            case Reading.missing { "no data"; }
            case Reading.single(value) { value.string() + suffix; }
            case Reading.range(low, _) { "from " + low.string() + suffix; }
        };
    }
}

main() is int {
    let sensors is @Sensor = [
        Sensor(unit: Unit.celsius, reading: Reading.single(21)),
        Sensor(unit: Unit.kelvin, reading: Reading.range(280, 290)),
        Sensor(unit: Unit.celsius, reading: Reading<int>.missing)
    ];
    for sensors -> sensor { Stdout().writeln(sensor.text()); }
    0;
}
```
```output
21 C
from 280 K
no data
```

### 3.7 Constants

`const NAME [is T] = expr;` at module scope is computed by the compiler from
literals, payload-free enum cases, `rat(n, d)`, scalar casts, operators,
other constants, and arrays and maps of those, in any order. Calls are
rejected. Constants are public unless `hidden const`. There is no
module-level `let`, static field or singleton: build shared objects in
`main` and pass them in.

```typescript okkama,run
module limits;

import "io/stdout" take Stdout;

const MB = 1024 * KB;
const KB = 1024;
const LIMITS = ["upload": 10 * MB, "header": 64 * KB];
hidden const HALF = 1 / 2;

main() is int {
    Stdout().writeln(LIMITS["upload"].string(), " ", HALF.string());
    0;
}
```
```output
10485760 1/2
```

### 3.8 `once let`

`once let name = expr;` in an object's action computes `expr` on the first
call and keeps it for that object. It stands only at the top level of an
action body, reads fields, `self`, constants and earlier `once let`s (no
parameters), and must be free of effects (no clock, files, `Cell`, `await`).
If it throws, the next call tries again; a successor computes its own.

```typescript okkama,run
module once;

import "io/stdout" take Stdout;

object Words {
    has items is @string;
    Words(:items);
    longest() is string {
        once let found = items.reduce("") -> best, word { if word.length() > best.length() { word; } else { best; }; };
        found;
    }
}

main() is int {
    let words = Words(items: ["a", "abc", "ab"]);
    Stdout().writeln(words.longest(), " ", words.longest());
    0;
}
```
```output
abc abc
```

### 3.9 Anonymous actions, closures and bound actions

An anonymous action is an action without a name:
`(value is int) is int { value * 2; }`. Parameters are typed and the result
is declared. Its type is the signature without names: `(int) is int`,
`() is void`, `((int) is int) is int`. It is called with positional
arguments only.

- It captures the **values** it uses, as a snapshot, and `self` when it reads
  a field. Rebinding a captured name inside it is an error.
- `async (value is int) is int { … }` is an async one (0.10.0): its body may
  `await`, its type is `async (int) is int`, a call gives a lazy `Future`
  (3.10). It cannot capture a `Cell`. A synchronous and an async action never
  convert into each other.
- It cannot be variadic, take defaults or recurse by name;
  `next`/`last` cannot leave a loop around it.
- Action types are exact (no variance) and never go into `any`. Two action
  values are equal only when they are the same value.
- A **bound action** `object.action` (without a call) carries its receiver;
  it is allowed only where its action type is written.

```typescript okkama,run
module closures;

import "io/stdout" take Stdout;

object Price {
    has rate is int;
    Price(:rate);
    of(amount is int) is int { amount * rate; }
}

main() is int {
    let make_adder = (amount is int) is (int) is int {
        (value is int) is int { value + amount; };
    };
    let triple is (int) is int = Price(rate: 3).of;
    let steps is @(int) is int = [make_adder(10), (value is int) is int { value * 2; }, triple];
    let result = steps.reduce(1) -> current, step { step(current); };
    Stdout().writeln(make_adder(1)(4).string(), " ", result.string());
    0;
}
```
```output
5 66
```

### 3.10 Async, `await` and `spawn`

- Calling an `async` action gives a `Future<T>`. The call is **lazy**: the
  body starts at the first `await` (or at `spawn`). A future runs at most
  once and keeps its outcome.
- `await` is allowed only in an `async` action, `async main` or `async test`.
  It returns the value or rethrows the failure. `await x + 1` is
  `(await x) + 1`.
- A `Future<T>` has only `done()`, `cancel()` and `cancelled()`. A
  statement that drops a future is a compile error, since the call is lazy
  and its body would never run: `Worker().run();` is refused (#1194). Await
  it, hand it on (return, pass, store) or `spawn` it; the result of `spawn`
  may be dropped. A successor action's future must be awaited or handed on
  even when bound to a name (it carries the receiver's next value); any other
  future bound to a name and never used compiles, and its body never runs.
- `spawn Receiver(…).action(…)` starts a call now. An async action becomes a
  task of the run: one scheduler, tasks switch only at `await`. A
  synchronous action runs in a worker process; only scalars, arrays and maps
  cross. `await` throws the error the worker threw, with its type and payload.
  A worker that panics, hits a runtime failure or dies throws a `NativeFailure`
  of the domain `core.worker`, code `panic`, `runtime`, `exit` or `transport`.
- The other spawn target is a typed bound action value (3.9). An object made
  earlier and shared, such as a batch processor whose loop starts later, is
  spawned that way: `spawn batch.run()` is refused, so bind the action first,
  `let run is async () is void = batch.run; let exporting = spawn run();`
  (second example below).
- `future.cancel()` unwinds the task like a failure; its awaits throw the
  built-in `Cancelled`. Cancelling a task also cancels the future it awaits.
- `for await source -> item { … }` walks anything with
  `async next() is Maybe<T>`, such as a channel's receiving end.
- State shared between tasks is `async/atomic`'s `Atomic<T>`; channels,
  events, locks and groups live under `async/`.

```typescript okkama,run
module bakery;

import "io/stdout" take Stdout;

object Oven {
    has name is string;
    Oven(:name);
    async baked() is string {
        Stdout().writeln("baking " + name);
        name + " bread";
    }
}

object Bakery {
    Bakery();
    async both() is string {
        let rye = spawn Oven(name: "rye").baked();
        let wheat = Oven(name: "wheat").baked();
        Stdout().writeln("ordered");
        (await rye) + ", " + (await wheat);
    }
}

async main() is int {
    Stdout().writeln(await Bakery().both());
    0;
}
```
```output
baking rye
ordered
baking wheat
rye bread, wheat bread
```

```typescript okkama,run
module exporter;

import "io/stdout" take Stdout;

object Batch {
    has name is string;
    Batch(:name);
    async run() is void {
        Stdout().writeln(name + ": exporting");
    }
    described() is string {
        "batch " + name;
    }
}

object Tracer {
    has batch is Batch;
    Tracer(:batch);
    described() is string {
        "tracer over " + batch.described();
    }
}

async main() is int {
    let batch = Batch(name: "spans");
    let tracer = Tracer(batch: batch);
    // `spawn batch.run()` is refused: bind the action, then spawn the call.
    let run is async () is void = batch.run;
    let exporting = spawn run();
    Stdout().writeln(tracer.described());
    await exporting;
    0;
}
```
```output
spans: exporting
tracer over batch spans
```

### 3.11 Generics

Objects, roles and enums take type parameters (`object Box<T>`,
`role Echo<T>`, `enum Slot<T>`); actions take none of their own. Type
arguments are inferred from constructor arguments or from the declared type
of the receiving place: write `let b is Box<int> = Box(…);`, never
`Box<int>(…)`. In one specialization `T` is one exact type, so
`Least(1, 2.0)` is rejected. A bound `object Least<T: Comparing<T>>` (objects
only, one per parameter) is what lets the body call `order` on a `T`; an
unbounded `T` answers no action, not even `string()`. `Box<Square>` is not a
`Box<Shape>`.

```typescript okkama,run
module generics;

import "io/stdout" take Stdout;
import "compare" take Comparing, Order;

object Pair<K, V> {
    has key is K;
    has value is V;
    Pair(:key, :value);
    entry() is %K:V { [key: value]; }
}

object Least<T: Comparing<T>> {
    has first is T;
    has rest is @T;
    Least(first is T, rest is ...T) {
        self.first = first;
        self.rest = rest...;
    }
    smallest() is T {
        rest.reduce(first) -> best, item { if item.order(best) == Order.less { item; } else { best; }; };
    }
}

main() is int {
    let empty is @int = [];
    let typed is Pair<string, @int> = Pair(key: "none", value: empty);
    Stdout().writeln(typed.entry().keys()[0], " ", Least(3, 9, 1).smallest().string(), " ", Least("pear", "fig").smallest());
    0;
}
```
```output
none 1 fig
```

### 3.12 Tests and fakes

`test "name" { … }` stands at module scope, in an object or in a role.
`okkama run -t file.ok` runs the tests (not `main`) in order: those of the
files named on the command line, never those of imported modules (`okkama
agents workflow` shows how to run them all). A test has no `self` and cannot
call a `hidden` action. Inside, the
binding `test` offers `test.ok(bool)`, `test.is(actual, expected)`,
`test.isnt`, `test.close(a, b, tolerance)`, `test.text`, `test.bytes`,
`test.fail(reason)`, `test.skip(reason)`, `test.throws(Type) { … }` (returns
the caught error) and `test.case(name) { … }` (a named sub-case). A failed
check does not stop the test. `async test` may await. A role's `fake { … }`
block is a working implementation, made with `Role.fake()` in any build
(tests and production code alike); its fields need defaults, and changing
state lives in an `Atomic`.

```typescript okkama,test
module library;

import "async/atomic" take Atomic;

enum Refused is Error = (because(reason is string));

role Books {
    remember(id is int, title is string) is void;
    has(id is int) is bool;
    fake {
        has shelf is Atomic<%int:string> = Atomic([:]);
        remember(id is int, title is string) is void { shelf.replace(shelf.value() + [id: title]); }
        has(id is int) is bool { shelf.value().has(id); }
    }
}

object Library {
    has books is Books;
    Library(:books);
    shelve(id is int, title is string) is void {
        confirm !books.has(id) else throw Refused.because("id " + id.string() + " is taken");
        books.remember(id, title);
    }
    test "a shelved id is known" {
        let books = Books.fake();
        Library(books: books).shelve(7, "Dune");
        test.ok(books.has(7));
    }
}

test "an id cannot be shelved twice" {
    let library = Library(books: Books.fake());
    library.shelve(3, "Emma");
    let refused = test.throws(Refused) { library.shelve(3, "Persuasion"); };
    test.is(refused, Refused.because("id 3 is taken"));
}

main() is int { 0; }
```
```output
=== RUN   Library :: a shelved id is known
--- PASS: Library :: a shelved id is known
=== RUN   an id cannot be shelved twice
--- PASS: an id cannot be shelved twice
PASS
```

### 3.13 Views

An object shows a **view**, a named set of read-only computed fields.
The declaration starts with `shows`, for example
`shows Card { name is string { … } }`. `object::Card` acquires it (type
`Object::Card`) and `card::name` reads a field. A view body reads the owner's
fields but has no `self` and calls no owner action. A view has no equality. It
is taken from a reference of the object's own type, not of a role. It may call
actions of composed objects, and the compiler does not stop one with effects:
keep a view free of them. A view may also be declared outside its object, in the
same module, as `shows Customer::Label { … }`; its body then writes a field as
`Customer::given`.

`let (:id as key, :name) = customer::Card;` binds `key` and `name` with their
field types. The source must be a view, possibly stored in a local. It runs once.
Only the selected computed fields run, once each from left to right until
a read fails. Each field and each local name may appear only once.

```typescript okkama,run
module views;

import "io/stdout" take Stdout;

object Customer {
    has given, family, card_number is string;
    Customer(:given, :family, :card_number);
    shows Card {
        full_name is string { given + " " + family; }
    }
}

main() is int {
    let card is Customer::Card = Customer(given: "Ada", family: "Lovelace", card_number: "4111")::Card;
    let (:full_name as label) = card;
    Stdout().writeln(label);
    0;
}
```
```output
Ada Lovelace
```

## 4. Types

| Type | Values | Notes |
|---|---|---|
| `int` | `42`, `-7` | exact, unbounded; bit operations use a 64-bit two's-complement window |
| `rat` | `1 / 3`, `rat(2, 6)` | exact, always reduced; `6 / 2` prints `3` |
| `float` | `3.14` | binary64, always finite: overflow or NaN is a runtime failure |
| `byte` | `byte(255)` | 0..255; `byte(256)` fails; `byte + byte` is an `int` |
| `bool` | `true`, `false` | `string()` gives `"true"`/`"false"` |
| `char` | `'x'` | one code point; `code()`, `string()`; no `<` |
| `string` | `"text"` | immutable code points; `+` joins strings only; no `<` |
| `@T` | `[1, 2]`, `@@int` | immutable array |
| `%K:V` | `["a": 1]`, `[:]` | immutable map, iterated in sorted key order |
| range | `0..3`, `1..=5` | a value; start ≤ end; no chaining |
| `Maybe<T>` | `Maybe.some(1)`, `Maybe<int>.none` | absence (5) |
| `Presence<T>` | `Presence.some(v)`, `Presence<T>.none`, `Presence<T>.missing` | set, clear or leave a value |
| `Future<T>` | an async call | 3.10 |
| `(A, B) is R` | an anonymous or bound action | `async (A) is R` when async |
| `any` | any value but an action | opaque: store and pass only |
| object, role, enum | `Rect`, `Shape`, `Unit` | nominal |

**Guarded parts of a literal (#1569).** `["build", "--release" if release]`,
`["Accept": json, "Authorization": token if signed]`, `[0, 1..=3 if wide]`:
the guard (a `bool`) runs first; when false the part is absent and none of it
is evaluated (key, value, range bounds). Parts run left to right, each at
most once. The type comes from every part, kept or skipped (`["x" if no]` is
an empty `@string`). Regex groups of a guard are names in its part only. A
constant key twice is an error whatever the guards; computed keys repeat only
if both entries are kept, and then fail the literal. A conditional value
before a guard is parenthesized: `[(if v: "-v" else: "-q") if logging]`.

**Spread in an array literal (#1600).** `[0, middle..., 9]` adds the
elements of an array or a variadic binding in order, one level; spreads go
anywhere, as often as needed, and each source runs once in its place. A guard
covers the whole spread, `[flags... if release]`, and a skipped source is not
evaluated. Elements join as they are: they already have the array's element
type (an `@int` into `@float` or `@any` is an error). A string is not an
array: `s.characters()...`. A map literal takes no spread.
`[Color...]` (#1602) is every case of a payload-free enum in declaration order
(`for [Color...] -> c`); a guard is evaluated once; an enum with any payload
case (`Maybe` too) or another type is refused; only inside an array literal.

**Arithmetic stays in its category.** `+ - * %` keep it, `/` on two `int`s
gives a `rat`, `%` has the sign of the dividend, division by zero is a
runtime failure, and there is no `**` (use `pow`). Mixing categories is a
compile error everywhere, comparisons included.

**Conversions are named:** `n.float()`, `n.rat()`, `x.int()` (toward zero),
`byte(n)`, `n.char()`, `c.code()`, `v.string()`; also `int(x)`, `float(x)`,
`string(x)`, `char(n)` and `rat(a, b)`. Text becomes a number through
`strings/parse`: `Number(text).int()` is strict and throws `InvalidInteger`.

```typescript okkama,run
module numbers;

import "io/stdout" take Stdout;

main() is int {
    let out = Stdout();
    let half = 7 / 2;
    out.writeln(half.string(), " ", int(half).string(), " ", (-7 % 3).string(), " ", (2).pow(64).string());
    out.writeln((1 / 10 + 2 / 10).string(), " ", (0.1 + 0.2).string(), " ", (1.rat() + 1 / 2).string());
    out.writeln((3.float() * 1.5).string(), " ", (byte(250) + byte(10)).string(), " ", (1 << 63).string());
    0;
}
```
```output
7/2 3 -1 18446744073709551616
3/10 0.30000000000000004 3/2
4.5 260 -9223372036854775808
```

**Strings:** `length()` (code points), `slice(start, end)`, `split(sep)`,
`replace`, `trim`, `contains`, `starts_with`, `find(part)` (`Maybe<int>`),
`lower()`, `upper()`, `characters()`, `less(other)`, `order(other)`. They take
text literally; patterns are regexes (4.1). Long text is built with `strings/buffer`'s `TextBuffer` or `strings/format`.

**Arrays `@T`:** `size()`, `xs[i]` (fails out of range; `xs[i] else v`),
`first()`, `last()`, `slice`, `take(n)`, `drop(n)`, `reversed()`,
`replaced(i, v)`, `removed_at(i)`, `contains(v)`, `index_of(v)`, `join(sep)`,
`ordering()` (stable sort; import `compare`'s `Comparing`; by a key
`SortedBy(xs, key)`, with `Descending(k)` and `Keys(a, b)` of `compare`), `+`
(concatenate), `-` (remove equal elements). A range inside a literal is
spread: `[0, 2..=4]` has four elements. An empty literal needs a declared
type, `let empty is @string = [];`, and a mixed one an `@any` boundary.

**Array selection (#1599):** `xs[i]` returns `T`; a range or several
selectors (`xs[..3]`, `xs[1..=3]`, `xs[0, 2..4, #]`) returns `@T`, even
empty or singleton. Bounds are exact `int`s. Half-open bounds obey
`0 <= start <= end <= size`, defaults 0 and size; inclusive ends are required
valid element indices at or after start, checked before adding one. No
negative wrapping, clamping or reversal. Written order, duplicates, overlaps,
element types and identity are preserved; only the outer array is opened.
`#` is size minus one of the nearest enclosing subscript receiver (`-1` on
an empty typed array); arithmetic and captured uses in anonymous actions work.
`matrix[#][#]` binds the second `#` to the row; `xs[indices[#]]` to `indices`.
The receiver runs once, selectors once left to right. Both explicit bounds
of the current range run before its check; a miss skips later selectors.
`else` runs once on failure only and replaces the whole result with the same
type, or terminates with `throw`/`panic`; a valid empty slice succeeds.
Its own selection's `#` scope excludes the fallback (an outer one may apply).
No side effects are undone; unrelated errors and the 4,294,967,295-element
limit are not bounds misses. `confirm … else` keeps its parsing rules.
Strings use `slice`/`characters`, maps single-key lookup. Unbound `#`, other
bound types, a missing inclusive end and a mismatched fallback are errors.

**Maps `%K:V`:** `size()`, `has(key)`, `keys()`, `values()`, `m[key]` (fails
when missing; `m[key] else v`), `m + ["k": v]` sets, `m - ["k": v]` removes
by key. Keys are expressions: `[name: 1]` uses the variable `name`. A key is
a scalar (not `byte` or `any`), a payload-free enum, a value object (only
scalar, enum, value-object or key-variant fields, no `destroy`, no views) or a
variant whose every payload of every case is a key type, recursively (#289):
`[Reading.value(1): "one"]`. Variant keys order by case declaration, then by
payloads. A repeated key in a literal is an error.

**Roles as types:** `@Shape` holds any objects that `does Shape`. A role
reference narrows to another role its object does whose actions it already
offers; it never widens or casts back. **Equality** is by value everywhere:
`1 / 2 == 2 / 4`, collections element by element, objects field by field.
Comparing two different concrete types is a compile error, not `false`.
Roles do not compare, nor does anything that holds one (3.5).

```typescript okkama,fail
module types;

object Box<T> {
    has value is T;
    Box(:value);
}

enum Stage = (draft, paid(amount is int));

main() is int {
    let box = Box<int>(value: 1);
    let n is int = Maybe.some(1);
    let shown = match Stage.paid(5) { case Stage.draft: "draft"; };
    let mixed = [1, "two"];
    let same = 1 == 1.0;
    let total = 3 * 2.5;
    let label = "n = " + 1;
    0;
}
```
```error
example.ok:11:15: semantic error: A type is not a value
example.ok:12:20: semantic error: Cannot initialize variable "n" of type int with Maybe<int>
example.ok:13:17: semantic error: Non-exhaustive match: missing paid
example.ok:14:17: semantic error: Array elements have incompatible types int and string; declare an explicit @any boundary to allow heterogeneous values
example.ok:15:16: semantic error: Cannot compare int and float
example.ok:16:17: semantic error: Operator * cannot be applied to int and float
example.ok:17:17: semantic error: Operator + cannot be applied to string and int
```

### 4.1 Regexes

`text =~ m/…/` looks for a match, `text !~ m/…/` is true when there is none,
`text =~ s/…/…/` gives the new string and `qr/…/` is a `Regex` value
(`regex/pattern`). No import is needed. The command is always written: `/…/`
alone is a compile error. Braces are the other delimiter, for patterns with
slashes: `m{^/usr/}`, `s{a}{b}`, `qr{…}`. A pattern is checked at compile time,
and no pattern takes more than linear time.

**The pattern alone gives the type of a match:**

| Pattern | Value | Use |
|---|---|---|
| no group | `bool` | `if text =~ m/^\d+$/ { … }` |
| one group without a name | its text, `Maybe<string>` | `let age = text =~ m/(\d+)/ else "0";` |
| named groups | `bool`, and a variable for each group | `if text =~ m/(?<key>\w+)=(?<value>\w+)/ { key; }` |
| any, with the flag `g` | every match, walked lazily | `for text =~ m/\d+/g -> found { found.text(); }` |

Several groups without names, or a mixture, are an error; parentheses that
only group are `(?:…)`.

**A group is a variable where its match is certain:** in the branch of the
`if`, to the right of the match in `&&`, after `confirm … else …`, in the
statement before a postfix `if`, in the body of a guarded `case`, in the guard
and body of a regex case. It is not
visible in `else`, under `||` or `!`, or after the `if`. It is a `string` when
every match has the group and a `Maybe<string>` when it may be missing
(`(?<n>a)?`, `(?<x>a)|(?<y>b)`). Its name must be free: a variable with that
name in scope is an error.

**A regex case** (#1580): in a `match` over a string, `case m/…/ [if guard]`
is `case _ if subject =~ m/…/ && guard` on the subject evaluated once. The
search is that of `=~` (no anchors added); cases are tried in order; on a hit
the named groups are variables of the guard and the body; a false guard goes on
to the next case with no second search. The regex stands alone in its case,
binds named groups only (an unnamed group is an error; group with `(?:…)`),
takes any flag but `g`, and proves no coverage: a valued match still needs
`case _`. A non-string subject is an error. After `case`, `m/` and `m{` always
start a regex (`case m / 2` divides).

```typescript okkama,run
module routes;

import "io/stdout" take Stdout;

main() is int {
    for ["/users/42", "/users/0", "ab", "/health"] -> path {
        let page = match path {
            case "/health": "health";
            case m{^/users/(?<id>\d+)$} if id != "0": "user " + id;
            case m/(?<c>.)/ if c == "b": "starts with b";
            case _: "not found";
        };
        Stdout().writeln(path, " ", page);
    }
    0;
}
```
```output
/users/42 user 42
/users/0 not found
ab not found
/health health
```

**Substitution** returns a new string; the old one stays. Without `g` it
replaces the first match. In the replacement `$1` and `${name}` are groups
(empty when they took no part), `$0` the whole match and `$$` a dollar sign; a
group the pattern does not have is an error. Escapes: `\n \r \t \\ \/ \{ \} \"
\u{…}`. To compute a replacement use `RegexSubstitution` of `regex/replace`.

**Flags:** `i` ignore case, `m` `^` and `$` at every line, `s` `.` matches a
line break, `x` spaces and `#` comments in the pattern, which may then span
lines, `a` ASCII classes, `g` every match (not on `qr`).

**The dialect:** `.`, `[a-z]`, `\d \w \s \D \W \S`, `\p{Greek}`, `\x{41}`, `^`,
`$` (the very end), `\b \B`, `|`, `(…)`, `(?:…)`, `(?<name>…)`, `* + ? {n,m}` and
the lazy `*? +? ?? {n,m}?`. As in Perl, the leftmost match wins, and among
those the first way to match. There are no backreferences and no lookaround: name
both groups and compare them, or test two patterns. A backslash before
punctuation is that character.

A pattern that is data, not source, is `Regex(expression)`; it and a `qr/…/` in a
variable are asked directly: `re.found(text)`, `re.first(text)`
(`Maybe<RegexMatch>`), `re.all(text)`, `re.parts(text)`, `re.replaced(text, by)`.

`=~` binds tighter than `*` and `+` and looser than a call:
`line.trim() =~ m/a/`, `"n: " + line =~ s/a/b/`. For a match `a + b =~ m/…/` is an
error, since it would take `b` alone: write `(a + b) =~ m/…/`.

```typescript okkama,run
module entries;

import "io/stdout" take Stdout;

enum BadEntry is Error = (line(text is string));

object Entry {
    has day is string;
    has note is string;

    Entry(line is string) {
        confirm line =~ m/^(?<date>\d{4}-\d\d-\d\d)(?:\s+(?<rest>.+))?$/ else throw BadEntry.line(line);
        day = date;
        note = rest else "-";
    }

    string() is string {
        day + ": " + note;
    }
}

main() is int {
    let out = Stdout();
    out.writeln(Entry("2026-12-17 ship it").string(), "; ", Entry("2026-12-18").string());
    let line = "size=10; color=red";
    if line =~ m/(?<name>\w+)=(?<value>\d+)/ && value != "0" {
        out.writeln(name, " is ", value);
    }
    out.writeln(line =~ m/color=(\w+)/ else "none", " ", line =~ m/shape=(\w+)/ else "none");
    out.writeln(line =~ s/(\w+)=(\w+)/$2 $1/g);
    for line =~ m/[a-z]+/g -> found {
        out.writeln(found.text());
    }
    let spaces = qr/\s*;\s*/;
    out.writeln(spaces.parts(line).size());
    0;
}
```
```output
2026-12-17: ship it; 2026-12-18: -
size is 10
red none
10 size; red color
size
color
red
2
```

```typescript okkama,fail
module mistakes;

main() is int {
    let line = "a=1";
    let first = line =~ m/(\w)=(\w)/;
    if line =~ m/(\w)/ {
        line.length();
    }
    line =~ s/a/b/;
    let same = line == qr/a/;
    0;
}
```
```error
example.ok:5:27: semantic error: A match with several groups gives each a name, and each is a variable where the match is certain. Write: m/(?<first>\w)=(?<second>\w)/. To keep the numbers, take the match itself: qr/(\w)=(\w)/.first(line)
example.ok:6:16: semantic error: If condition must be bool, and this match gives the text of its group, a Maybe<string>. To only test, do not capture. Write: m/\w/. To use the text here, name the group: m/(?<value>\w)/
example.ok:9:5: semantic error: The new string is not used: s/…/…/ returns it and leaves the old one as it was. Write: let changed = line =~ s/a/b/
example.ok:10:16: semantic error: A text is not compared with a regex, it matches one. Write: line =~ m/a/
```

Every mistake in a regex names the text to write instead, and the editor
offers it as a quick fix.

## 5. Expressions and control flow

**Blocks have values:** the last expression, with an optional final `;`.
`if`, `match`, `loop` and `try` are expressions; a bare `{ … }` is a scope
with no value. **`let`** declares and binds at once (`let x = e;`,
`let x is T = e;`); a name is not declared twice in one scope, and an inner
block may shadow it.

**Bracketed collection metaoperators** (#1571, #1661). A binary operator in
brackets before a collection: `[+] [a, b, c] else 0` is `a + b + c`,
`[<] [a, b, c]` is `a < b < c`. A flat `@T` or integer range may
use `[+]`, `[-]`, `[*]`, `[/]`, `[%]`, `[&]`, `[|]`, `[^]`: fold left from the
first element into `Maybe<T>` (empty: none; singleton: some(element), no
operator call). No implicit identity; `else` is lazy and only handles empty
input, never operator errors. Ordinary roles apply and `T op T → T` must
hold exactly, even for empty/singleton input: `@int` cannot use `[/]` because
`int / int → rat`. `[<]`, `[<=]`, `[>]`, `[>=]` compare adjacent elements
with ordinary ordering/`Comparing<T>`, return strict `bool`, give true for
empty/singleton input and stop at the first failed pair. Source once,
iteration order, one pass, constant auxiliary traversal space; no range
materialization. Maps need `.keys()`/`.values()`; nested collections, strings
as sources, `any` elements and arbitrary iteration sources are rejected.
`[+]` is one unit, without spaces or comments inside, and has unary prefix
precedence: `[+] matrix[0]` is `[+] (matrix[0])`, `![<] xs` negates, `else`
belongs to the reduction. `[-1]` and `[-x]` stay arrays, `xs[-1]` and
`xs[i + 1]` stay indexing. `@+ xs` and `xs[+]` are errors with a quick fix.
Equality, logical operators and shifts are not eligible. A seed uses the unchanged `.reduce(seed) -> acc, item { … }`;
operators are not action arguments.

```typescript okkama,run
module postfix_operators;
import "io/stdout" take Stdout;
main() is int {
    let empty is @int = [];
    Stdout().writeln(([-] [10, 3, 2] else 0).string(), " ", ([+] empty else 17).string());
    Stdout().writeln(([<] [1, 2, 2]).string(), " ", ([<=] [1, 2, 2]).string(), " ", ([>] empty).string());
    0;
}
```
```output
5 17
false true true
```

**Operators**, loosest first: `else` (fallback), `||`, `&&`, `<-` (write to a
stream), `== != in`, `.. ..=`, `< <= > >=`, `|`, `^`, `&`, `<< >> >>>`, `+ -`,
`* / %`, `=~ !~` (a regex, 4.1), prefix `@op ! - ~ await spawn panic`, postfix `.`, `::`, calls, `[selectors]`,
`...`. Bitwise operators bind tighter than comparisons. Comparisons chain one
way: `0 < x <= 9` is `0 < x && x <= 9` with `x` evaluated once, at any length;
`a < b > c` is a syntax error, and `==`/`!=` do not chain. **`v in c`** (#1568)
is a `bool`: an array by `==` on its elements, an int range by its bounds
(`status in 200..300`, never iterated), a map by its keys, an object through
`Membership<T>` (`c.membership(v)`, exact `T`); a string is refused (use
`text.contains(part)`), and so is a `Set<T>` reference (write
`set.membership(v)`). `in` does not chain with itself or `==`/`!=`; there is
no `not in`, write `!(v in c)`; elsewhere `in` is a plain name. Conditions must be
`bool`. Operands and arguments are evaluated left to right as written (named
arguments too, then left-out defaults in declaration order), once; only `&&`
and `||` short-circuit.

**`if`** has mandatory braces. As a value it needs `else` and one type in
every branch; `else if` chains work everywhere. The compact form
`if c: a else: b` has one expression per branch and does not mix with
blocks.

**`if let name = source { … } else { … }`** (#1604) is the statement form of
`match source { case Maybe.some(name) { … } case Maybe.none { … } }`: the
source must be a `Maybe<T>` and is evaluated once; the block sees `name` of
type `T` (one layer unwrapped); the optional `else` (or `else if [let]`) takes
`none`. The name is visible only in the block. No compact form, no type, no
value: `` `if let` is a statement, not a value ``. An ordinary `if` over a
`Maybe` is an error that suggests `if let`.

```typescript okkama,run
module binding;

import "io/stdout" take Stdout;

main() is int {
    let names is @Maybe<string> = [Maybe.some("ada"), Maybe.none, Maybe.some("")];
    for names -> found {
        if let name = found {
            Stdout().writeln("[", name, "]");
        } else {
            Stdout().writeln("nobody");
        }
    }
    0;
}
```
```output
[ada]
nobody
[]
```

**`let name = source else next|last [v]|return [v];`** (#1605) leaves when the
value is absent: the source is a `Maybe<T>`, or an index or key read written as
the whole value; it is evaluated once, and `name` gets the value (type `T`, one
layer unwrapped). When it is absent, the exit runs as the standalone statement
(the innermost loop for `next`/`last`, the action for `return`; its value is
computed only then). It is `match source { case Maybe.some(v): v; case
Maybe.none { exit; } }`. Only a whole `let` takes an exit: inside an
expression, an argument or a rebind it is a syntax error; any other source is
`` `let … else return` needs a Maybe or an index or key read as the whole
value ``.

```typescript okkama,run
module leave;

import "io/stdout" take Stdout;

main() is int {
    let stock is %string:int = ["tea": 3, "cake": 0];
    for ["tea", "soup", "cake"] -> item {
        let count = stock[item] else next;
        Stdout().writeln(item, " ", count);
    }
    let first is Maybe<int> = Maybe.none;
    let n = first else return 0;
    Stdout().writeln("unreachable ", n);
    1;
}
```
```output
tea 3
cake 0
```

**`match`** compares ordinary case values with the subject by `==`, or takes
an array or a variant apart with patterns (3.6; a `catch` pattern is one level deep). There is no fall-through. `case a, b`
lists values; `case _` or `else { … }` takes the rest; `case p: value;` is a
compact case. `case p, q if cond` adds a guard to the case: a `bool` checked
after a pattern matched, which sees the case's bindings (read, never moved);
when it is false, matching goes on with the next cases. A guard may call
actions and throw (the throw leaves the `match` like one in a case body), but
not await (`Guards cannot await; await before the match`). A guarded case
never counts toward covering, and like any case it is an error when earlier
cases cover it. `case _ if cond` is a guarded remainder: it takes any value
that reaches it when `cond` holds, may stand before other cases, and is an
error only when earlier unguarded cases already cover every value. In a
scalar `match` a name is a value compared by `==`, never a binding, so a
guard reads the subject itself: `case _ if n < 0`. In a pattern, `.name` (#1607)
is the case of the enum the pattern's place expects, the subject's or a payload
field's type after substitution: `case .north`, `case .received(.cash(amount))`,
`case .some(.some(n))`; it is the qualified case, and the spellings mix. A name
the enum lacks is `Direction has no case "up"; its cases: .north, .south`; a
place with no enum is `` Case `.x` needs an enum at this place … ``; outside a
pattern it is a syntax error. Over an `int`, a `char` or a `byte`, at the top
or in a payload field, a case may be an interval (#1603): `a..b` (a <= x < b),
`a..=b`, `..b`, `..=b`, `a..`. Bounds are constants of the subject's exact type
(literals, named constants, `byte(127)`; no int/char/byte conversion); a
variable bound is refused, use a guard. The range is never built, only compared.
Empty or reversed intervals (`10..10`, `20..10`, `..byte(0)`) are errors;
overlaps are legal and the first case wins; a case covered by earlier ones is
unreachable. Intervals and literals can cover the type (`..0`, `0`, `1..`; byte
0..255; char without the surrogates), and a value match with a gap names it:
`match over int does not cover 0`. Elsewhere `1..5` stays a range value, and
over a range subject `case 1..3` is `==`. A `match` used as a value,
or over a variant, must cover every case or have a remainder; `true` and
`false` cover a bool.

**Structural array patterns** (#1601): direct `case [x, y]` always binds,
even with outer names; normal collisions/shadowing and the ban on rebinding
constants apply. Compare values with `let expected = [x, y]; case expected`
or `case _ if xs == [x, y]`. Computed elements are refused with this migration.
Only arrays match, no string/map/iterator conversion. `[]` is empty only;
without rest the length is exact. One `name...` or `_...` per level may occur
anywhere: prefix from the start, suffix from the end, one contiguous ordered
remainder, possibly empty, type `@T` for `@T`; fixed names bind `T`.
`[a, rest...]` and `[rest..., z]` need one item, `[a, rest..., z]` two;
`[all...]`/`[_...]` take every length. No backtracking. Ignored rests do not
allocate, copy or traverse; unused named rests are not materialized; used
rests follow slice semantics and are extracted once for guard and body.
Literals, intervals, `_`, nested arrays and variants work in both directions
(`[[a, b], [c, d]]`, `[Token.number(n)]`, `Event.command(["run", file])`),
with usual type/nesting checks and no float patterns. No equality is needed
for a name or `_`. Subject once, arms in order, length before reads at every
level; mismatch falls through safely. Bindings live in guard/body only;
guard once after structural success, false continues. Compact/block forms
agree; commas inside arrays are items, alternatives keep binding restrictions.
`[]` plus `[_, _...]` is exhaustive; `[]` plus `[1, _...]` is not. Guarded
and named-value cases prove no coverage. Duplicates/shadowed arms are errors;
add `else` or `case _` when coverage is not proved.

```typescript okkama,run
module array_patterns;

import "io/stdout" take Stdout;

main() is int {
    let args = ["run", "main.ok", "--debug"];
    let line = match args {
        case ["run", file, options...] if file != "": file + ":" + options.join(",");
        else {
            "invalid";
        }
    };
    Stdout().writeln(line);
    0;
}
```

```output
main.ok:--debug
```

```typescript okkama,run
module choosing;

import "io/stdout" take Stdout;

object Grade {
    has score is int;
    Grade(:score);
    letter() is string {
        if score >= 90 { "A"; } else if score >= 75 { "B"; } else { "C"; }
    }
    verdict() is string {
        match self.letter() {
            case "A", "B" { "pass"; }
            case "C" if score >= 45 { "resit"; }
            case _ if score < 10 { "absent"; }
            else { "retake"; }
        }
    }
}

main() is int {
    for [95, 80, 40] -> score {
        let grade = Grade(score: score);
        let mark = if score > 50: "+" else: "-";
        Stdout().writeln(grade.letter(), " ", grade.verdict(), " ", mark);
    }
    Stdout().writeln(match 3 { case 0: "none"; case 1: "one"; case _: "many"; });
    0;
}
```
```output
A pass +
B pass +
C retake -
many
```

```typescript okkama,run
module shorthand;

import "io/stdout" take Stdout;

enum Payment = (cash(amount is int), card(amount is int, token is string));
enum Event = (received(payment is Payment), rejected(reason is string));

main() is int {
    let events = [Event.received(Payment.cash(5)), Event.received(Payment.card(7, "t")), Event.rejected("late")];
    for events -> event {
        let line = match event {
            case .received(.cash(amount)): "cash " + amount.string();
            case Event.received(.card(amount, _)): "card " + amount.string();
            case .rejected(reason): "rejected: " + reason;
        };
        Stdout().writeln(line);
    }
    0;
}
```
```output
cash 5
card 7
rejected: late
```

**Loops.** There is no `while`, `do` or C-style `for`.

- `for source -> name { … }` walks an array, a range, `m.keys()` or
  `m.values()`, `text.characters()`, or an object that does `Iterating<T>` or
  `Batching<T>` (`collections/iteration`). One binding; an index comes from a
  range: `for 0..xs.size() -> i`.
- `for users -> user if user.active() { … }` (#1576) is
  `for users -> user { if user.active() { … } }`: a `bool` guard once per
  element, before the body; the groups of a regex it matches are variables of
  the body. `for await` takes a guard too.
- `loop { … }` repeats until `last`, `return` or a failure; `last value;`
  gives the loop a value.
- `next;` and `last;` act on the nearest loop (no labels) and take a postfix
  condition: `next if x < 0;`, `last found if done;`. A postfix `if` also
  works on `return`, `throw`, expression statements and assignments:
  `x = v if c;` and `^field = v if c;` are `if c { … }` around the assignment.
  `let` takes none.
- Every iteration is a scope of its own.

**Functional operations** on arrays, ranges, maps and `Iterating` objects
take a block after `->`: `map`, `filter`, `reduce(initial)`, `any`, `all`,
`find` (a `Maybe` of the first match). They are eager and in order; maps
bind `key, value` in key order and `filter` gives a map. Their blocks cannot
hold `next`/`last`, and `return` in one leaves the enclosing action. No
other name is accepted. A functional call as a `for` source needs
parentheses.

For one-binding collection `map` and `filter`, one positional expression
using `$` replaces the block: `values.filter($ > 0).map($ * $)`. Arrays,
ranges and `Iterating<T>` follow the full form's rules; typed maps require
`-> key, value { … }` (or select `keys()`/`values()` first). `any`, `all`,
`find` and `reduce` require explicit blocks. Each nested shorthand binds `$`
inside its argument, not its receiver: `groups.map($.filter($ > 0))`.
Name the outer binding to use both levels. Ordinary calls/constructors do not
rebind `$`; user-defined `map`/`filter` actions keep ordinary call semantics.
The body must use its own `$`; a nested shorthand alone is insufficient.
The receiver runs once, repeated `$` reads the same element, repeated calls
still run, and boolean operators short-circuit. Results stay eager, without
fusion. `filter` needs exact `bool`; `map` keeps inference, target typing and
empty-source rules (`@int` empty mapped with `$.string()` gives `@string`).
An unbound `$`, named/extra arguments or a second block is an error; use a
named explicit block for a constant body. Regex anchors and `$1` replacements
keep their meanings. Standalone `_` cannot name a variable or parameter;
use `ignored`. Wildcard/remainder patterns and `_name` remain valid.

```typescript okkama,run
module loops;

import "io/stdout" take Stdout;

object Search {
    has items is @int;
    Search(:items);
    first_negative() is int {
        for items -> item {
            return item if item < 0;
        }
        0;
    }
}

main() is int {
    let out = Stdout();
    let squares = (1..=5).map($ * $);
    let odd = squares.filter() -> n { n % 2 == 1; };
    out.writeln(odd.map() -> n { n.string(); }.join(","), " ", squares.reduce(0) -> sum, n { sum + n; }.string());
    out.writeln((squares.find() -> n { n > 10; } else 0).string(), " ", squares.all() -> n { n > 0; }.string());
    out.writeln(["b": 2, "a": 1].map() -> key, value { key + value.string(); }.join(" "));
    out.writeln(Search(items: [3, -4, -5]).first_negative().string());
    let rolls = [4, 2, 6, 1];
    let at = loop {
        last rolls.index_of(6) else -1;
    };
    for 0..rolls.size() -> i {
        next if i % 2 == 0;
        out.write(rolls[i].string(), " ");
    }
    out.writeln("six at ", at);
    0;
}
```
```output
1,9,25 55
16 true
a1 b2
-4
2 1 six at 2
```

```typescript okkama,fail
module habits;

main() is int {
    let i = 0;
    while i < 3 { i = i + 1; }
    0;
}
```
```error
example.ok:5:5: syntax error at "while": Okkama has no `while`: write `loop { last if !(condition); ... }`.
  |
5 |     while i < 3 { i = i + 1; }
  |     ^^^^^
```

**Mutable state.** Prefer `reduce`; then a successor rebound in a loop
(3.4); then `cell.Cell<T>` (`Cell(0)`, `value()`, `replace(v)`), the one
mutable container of synchronous code, never a field and never in async
code; and `async/atomic.Atomic<T>` for state that objects or tasks share.

```typescript okkama,run
module cells;

import "io/stdout" take Stdout;
import "cell" take Cell;

main() is int {
    let lengths = Cell(0);
    for ["ab", "cde", "f"] -> word {
        lengths.replace(lengths.value() + word.length());
    }
    let seen is %string:int = [:];
    let counts = ["to", "be", "to"].reduce(seen) -> map, word { map + [word: (map[word] else 0) + 1]; };
    Stdout().writeln(lengths.value().string(), " ", counts["to"].string());
    0;
}
```
```output
6 2
```

**Absence.** `Maybe<T>` is `Maybe.some(v)` or `Maybe<T>.none` (the type
argument may be left out where the context gives it). There is no unwrap:
leave a `Maybe` with `else`, `match` or `try?`. The `else` after a `Maybe`,
an index or a key is lazy and has the payload's type; its right side may be
`throw …` or `panic "…"`, never `return`, `next` or `last`. Fallbacks chain:
`a else b else c`. Inside a branch of a compact `if`, write `(x else y)`.

```typescript okkama,run
module absence;

import "io/stdout" take Stdout;

enum Missing is Error = (user(id is int));

object Directory {
    has names is %int:string;
    Directory(:names);
    find(id is int) is Maybe<string> {
        if names.has(id) { Maybe.some(names[id]); } else { Maybe.none; }
    }
    require(id is int) is string { self.find(id) else throw Missing.user(id); }
}

main() is int {
    let users = Directory(names: [1: "Ada", 2: "Grace"]);
    let greeting = match users.find(1) {
        case Maybe.some(name): "hello, " + name;
        case Maybe.none: "hello, stranger";
    };
    Stdout().writeln(users.find(3) else "nobody", "; ", greeting, "; ", try? users.require(4) else "none");
    0;
}
```
```output
nobody; hello, Ada; none
```

**Set, clear or leave.** `Presence<T>` is `Presence.some(v)`,
`Presence<T>.none` (clear it) or `Presence<T>.missing` (say nothing about
it): the three answers of a partial update, which `Maybe` cannot tell apart.

```typescript okkama,run
module patching;

import "io/stdout" take Stdout;

object Note {
    has text is Maybe<string>;
    Note(text is Maybe<string>) {
        self.text = text;
    }
    patched(to is Presence<string>) is ^Note {
        match to {
            case Presence.some(value) {
                ^text = Maybe.some(value);
            }
            case Presence.none {
                ^text = Maybe<string>.none;
            }
            case Presence.missing { }
        }
    }
    shown() is string { text else "-"; }
}

main() is int {
    let note = Note(Maybe.some("a"));
    Stdout().writeln(
        note.patched(Presence.some("b")).shown(),
        note.patched(Presence<string>.none).shown(),
        note.patched(Presence<string>.missing).shown()
    );
    0;
}
```
```output
b-a
```

**`return value;`** leaves the action from any depth; it is not allowed in a
constructor, a `destroy`, a test body or inside a `defer` (`` `return` cannot
leave the action from a `defer`; … ``; an anonymous action inside a `defer`
returns from itself). `next`/`last` cannot leave a `defer` for a loop outside
it (`` `next` cannot leave a `defer` for a loop outside it ``); a loop inside the
`defer` keeps its own. **`defer expr;`** runs `expr` when
the current block ends (7).

## 6. Errors and failures

| Failure | Raised by | Catchable |
|---|---|---|
| expected | `throw`, `confirm … else throw`, std operations | yes, by type |
| bug | `panic "…"`, a bare `confirm` that fails, a `...` stub that runs, a runtime error (index out of range, division by zero, missing key) | no: the run unwinds, reports, exits 1 |
| budget | `--max-steps`, `--max-memory`, `--max-output`, `--timeout` | no |
| cancellation | `Cancelled`, thrown by `await` | yes |

**Error values.** Only an error enum, `enum E is Error = (…)`, is thrown and
caught; there is no `Exception`, and an object cannot do `Error`. Payload
fields hold scalars and enums (other error enums included), never objects,
collections or resources. Every error answers `text()`, which spells it as
source: `Refused.short(50, 80)`. The built-in role `Error` is also done by
`NativeFailure` (a host failure: `domain()`, `code()`, `message()`) and
`Cancelled`.

- `throw E.case(…);` raises, `throw e;` passes a caught error on, a bare
  `throw;` in a `catch` rethrows.
- `try { … } catch …` is an expression or a statement. Clauses are typed:
  `catch e is E { … }`, `catch e is A, B` (`e` is then an `Error`), or a
  pattern `catch E.case(a, _) { … }`; the first that fits wins.
  `catch e is Error` is the widest and never sees a panic. There is no
  catch-all, no guard and no `finally` (use `defer`).
- The body's scope is closed (defers run, resources are destroyed) before a
  clause runs.
- `confirm c;` is an invariant (a bug when false), `confirm c else throw e;`
  a precondition, `confirm c else panic "why";` an invariant with a sentence.
- `try? e` turns any thrown error into `Maybe.none`; `try! e` into a panic.
- An error raised in a `catch` keeps the handled one as its cause in the
  report; a failure during cleanup is attached as a secondary.

```typescript okkama,run
module errors;

import "io/stdout" take Stdout;

enum Refused is Error = (empty, short(have is int, need is int));

object Account {
    has balance is int;
    Account(:balance);
    withdraw(amount is int) is int {
        confirm amount > 0 else throw Refused.empty;
        confirm amount <= balance else throw Refused.short(balance, amount);
        balance - amount;
    }
}

main() is int {
    let out = Stdout();
    let account = Account(balance: 50);
    let left = try {
        account.withdraw(80);
    }
    catch Refused.short(have, _) {
        have;
    }
    catch e is Refused {
        0;
    };
    out.writeln(left.string());
    out.writeln(try { account.withdraw(0).string(); } catch e is Error { e.text(); });
    out.writeln((try? account.withdraw(99) else -1).string(), " ", try! account.withdraw(10));
    account.withdraw(500);
    out.writeln("not reached");
    0;
}
```
```output
50
Refused.empty
-1 40
exit 1
```

An uncaught error, a panic or a runtime error prints a report on stderr and
exits with status 1:

```text
Refused: Refused.short(50, 500)
  --> errors.ok:12:9
   |
12 |         confirm amount <= balance else throw Refused.short(balance, amount);
   |         ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
Stack trace (most recent call first):
  at Account.withdraw (errors.ok:12:9)
  at main (errors.ok:32:5)
```

```typescript okkama,fail
module catchall;

main() is int {
    try { 1; } catch e { 0; };
    0;
}
```
```error
example.ok:4:24: syntax error at "{": Expect "is" after catch error name.
  |
4 |     try { 1; } catch e { 0; };
  |                        ^
```

### 6.1 Stubs: `...`

`...` is a statement that stands for code not written yet, so a model and its
contracts can be sketched before every action is implemented. It stands
wherever a statement does: an action, `main`, a constructor, `destroy`, a
successor action, an anonymous action, a test or a fake. It is not a value
and not an argument, so where an expression is required it is a syntax
error: `let x = ...;`, `book(...);`, `defer ...;`, a compact `if` branch
(`if c: ... else: 1`) and a compact `case p: ...;`. Its `;` follows the rule
of an expression statement: it may be left out before the block's `}` and is
needed before another statement.

```typescript okkama,run
module shop;

import "io/stdout" take Stdout;

object Shop {
    Shop();

    book() is void {
        ...
    }

    available() is bool {
        ...;
    }

    price(known is bool) is int {
        if known {
            return 10;
        }
        ...
    }
}

main() is int {
    Stdout().writeln(Shop().price(true).string());
    0;
}
```
```output
10
```

- **Checking.** A path ending in `...` never completes normally, as one ending
  in `throw` does, so the action may declare any result. The other paths, the
  declaration and the rest of the program are checked as usual: a `return
  "ten";` in `price` above is still an error.
- **Startup warnings.** Every launch of a program (`okkama run`, `okkama
  exec`, `sparrow`) first writes one line to stderr for each distinct stub of
  the production code it loads, imported modules included, whether or not it
  can run: `unimplemented at "shop.ok" line 9`, with the file spelled as
  diagnostics spell it and the one-based line. A fake is code of every
  build, so its stubs are among them; `okkama run -t` also warns of the stubs
  in test bodies. The lines follow the modules' load order
  (imports first, the program's own files last), lines ascending within a
  file. The warnings do not change the exit status.
  A built `.spb` keeps the list, so a stub whose code the compiler left out
  (an imported action nothing calls) still warns.
- **Reaching one.** Control that arrives at a stub panics with the same text,
  `Panic: unimplemented at "shop.ok" line 20`, at that site. Entering an action
  whose stub is on a branch not taken does not. As any panic, it passes every
  `catch`, runs the `defer`s and destroys of the scopes it leaves, and the run
  exits 1.

Run as `shop.ok`, the program above prints `10` and exits 0; before that, its
stderr gets:

```text
unimplemented at "shop.ok" line 9
unimplemented at "shop.ok" line 13
unimplemented at "shop.ok" line 20
```

```typescript okkama,fail
module stub;

main() is int {
    let x = ...;
    0;
}
```
```error
example.ok:4:13: syntax error at "...": Expect expression.
  |
4 |     let x = ...;
  |             ^^^
```

## 7. Ownership and resources

Memory is automatic. *Resources*, objects with a `destroy`, are released
deterministically by scope; there are no finalizers and no manual `free`.
The rules follow objects, not names:

- **A scope owns what it creates.** Blocks, loop iterations, branches of
  `if`/`match`/`try`/`catch`, action calls and tasks are scopes. When one
  ends, on any exit (end, `return`, `throw`, panic), its reached `defer`s
  run newest first, then the objects it owns are destroyed newest first.
- **A binding owns a fresh object**; `let alias = a;` borrows it.
- **Parameters and receivers borrow.** A fresh argument that nobody owns
  (`use(Handle(…))`) is adopted by the called action and destroyed when it
  returns, unless the action returns it.
- **A returned object moves** to the caller with everything it reaches; so
  does a value produced by `last value`, a branch or `map`/`reduce`.
- **Containers carry what they hold:** whoever owns an array, map, field,
  closure, `Maybe` or view owns its contents. Removing a map entry builds a
  new map; the old one, still owned, keeps the resource.
- **An owner is destroyed before its fields**, and fields newest first.
- **A rebind does not destroy the old value early**; it lives until its scope
  ends. In long-running code, replace a resource in a scope that ends (a
  `reduce` step, a loop iteration).
- **A rebind takes what the new value holds from nested scopes** (#1243): a
  successor that keeps a `match` payload, a lent object or an iteration's
  `let` moves it to the binding's scope, which destroys it when it ends.
- **An object whose constructor failed is never destroyed**; the fields it
  had bound are.
- An `Atomic` names an object but does not own it.
- `destroy { … }` is not an action: nothing calls it and it runs once. An
  `async destroy` may await and is owned only in async code. Std resources
  also offer an idempotent `close()` for early release.

```typescript okkama,run
module owners;

import "io/stdout" take Stdout;

object Tag {
    has name is string;
    Tag(:name);
    string() is string { name; }
    destroy { Stdout().writeln("  destroy " + name); }
}

object Desk {
    Desk();
    look(tag is Tag) is int { tag.string().length(); }
    make(name is string) is Tag { Tag(name: name); }
}

main() is int {
    let out = Stdout();
    let desk = Desk();
    {
        let a = Tag(name: "a");
        let alias = a;
        defer out.writeln("  defer sees " + alias.string());
        out.writeln("block");
    }
    let kept = Tag(name: "kept");
    desk.look(kept);
    desk.look(Tag(name: "adopted"));
    let made = desk.make("made");
    for ["x"] -> name {
        let t = Tag(name: name);
    }
    out.writeln("end of main");
    0;
}
```
```output
block
  defer sees a
  destroy a
  destroy adopted
  destroy x
end of main
  destroy made
  destroy kept
```

## 8. Program shape and tools

- The entry point is `main() is int` or `async main() is int` in the module
  that is run. It takes no parameters; its result is the exit status.
  `okkama run` of a module without one is refused before anything runs
  (`semantic error: Program requires main() declaration`); `okkama check`
  accepts such a module, which is only imported, and `okkama run -t` runs its
  tests.
- Arguments: `cli` declares options, operands and subcommands and reads them (`command.invocation()`);
  `cli/arguments`'s `ProcessArguments().strings()` are the raw ones, without the program name.
- Output: `io/stdout` has `Stdout` and `Stderr`, whose `write(…)` and
  `writeln(…)` take any number of values with `string()`, and the stream
  operator `Stdout() <- "text" <- endl`.

```typescript okkama
module tool;

import "io/stdout" take Stdout, Stderr;
import "cli/arguments" take ProcessArguments;

main() is int {
    let arguments is @string = ProcessArguments().strings();
    if arguments.size() == 0 {
        Stderr().writeln("usage: tool NAME");
        return 2;
    }
    Stdout() <- "hello, " <- arguments[0] <- endl;
    0;
}
```

| Command | Does |
|---|---|
| `okkama run app.ok [ARGS…]` | compile and run `main` |
| `okkama run -t [--filter TEXT] app.ok` | run the tests and doc examples instead of `main`; options go before the file |
| `okkama check app.ok` | report every compile-time error; run nothing |
| `okkama fmt -w app.ok` | format in place (`--check` prints the diff instead) |
| `okkama lint app.ok` | errors, warnings and lint findings |
| `okkama man [module [Name.action]]` | the reference of std or of your own module |
| `okkama man string [action]` | a builtin type's actions (`char`, `int`, `@T`, `%K:V`, `Future`, …) |
| `okkama build app.ok -o app.spb`, `okkama exec app.spb` | compile to bytecode, run it |
| `okkama run --max-steps N --max-memory 64M --timeout 5 app.ok` | run under budgets |

A good loop: `okkama check`, `okkama fmt -w`, `okkama lint`, then
`okkama run -t` for every module that has tests (`okkama agents workflow`).

## 9. Grammar summary

EBNF: `[ ]` optional, `{ }` repeated, `|` alternatives, `"…"` terminals;
`Name` is upper-case, `name` lower-case, `NAME` either. The checker adds the
rules of the sections above.

```okkama,ignore
program     = "module" path [ "v" INT "." INT "." INT ] ";" { import } { item } ;
import      = "import" STRING [ "as" name ] [ "take" NAME { "," NAME } ] ";" ;
item        = [ "hidden" ] ( object | role | enum | const ) | test | main | native
            | "shows" Name "::" NAME "{" { NAME "is" type block } "}" ;
native      = "native" "object" Name ";" | "native" [ "async" ] name params "is" result ";" ;
main        = [ "async" ] "main" "(" ")" "is" "int" block ;
const       = "const" NAME [ "is" type ] "=" expression ";" ;

object      = "object" Name [ generics ] [ "does" type { "," type } ] "{" { member } "}" ;
delegated   = [ "hidden" ] [ "async" ] name params "is" result ";" ;
member      = "by" name "{" delegated { delegated } "}"
            | "has" name { "," name } ( "is" type [ "=" expression ] | "=" expression ) ";"
            | constructor | [ "hidden" ] action | [ "async" ] "destroy" block
            | "shows" NAME "{" { NAME "is" type block } "}" | test ;
constructor = Name params block | Name "(" ")" ";"
            | Name "(" ":" name { "," ":" name } ")" ( ";" | block ) ;
action      = keyed_action | [ "async" ] name params "is" result ( block | "by" name ";" ) ;
keyed_action = [ "async" ] name "(" "=>" key [ "as" name ] [ "," group { "," group } ] ")" "is" result block ;
key         = STRING | [ "-" ] INT | CHAR | "true" | "false" | NAME { "." NAME } ;
result      = "void" | "^" type | type ;
params      = "(" [ group { "," group } ] ")" ;
group       = name { "," name } "is" type [ "=" expression ]   (* the default is the last name's *)
            | name "is" "..." type ;
role        = "role" Name [ generics ] "{" { [ "async" ] name params "is" result ";"
                                         | "fake" "{" { member } "}" | test } "}" ;
enum        = "enum" Name [ generics ] [ "is" "Error" ] "=" "(" name [ params ]
              { "," name [ params ] } [ "," ] ")" ";" ;
generics    = "<" Name [ ":" type ] { "," Name [ ":" type ] } ">" ;
test        = [ "async" ] "test" STRING block ;

block       = "{" { statement } "}" ;
cap_binding = ":" NAME [ "as" NAME ] ;
statement   = "let" "(" cap_binding { "," cap_binding } [ "," ] ")" "=" expression ";"
            | [ "once" ] "let" NAME [ "is" type ] "=" expression [ "else" ( "next" | "last" [ expression ] | "return" [ expression ] ) ] ";"
            | name "=" expression [ "if" expression ] ";"              (* successor rebind; field bind in a constructor *)
            | "self" "." name "=" expression [ "if" expression ] ";"   (* constructors only *)
            | "^" name ( "=" | "+=" | "-=" | "*=" ) expression [ "if" expression ] ";"          (* successors only *)
            | "for" [ "await" ] expression "->" NAME [ "if" expression ] block
            | "loop" block | if | "if" "let" NAME "=" expression block [ "else" ( if | block ) ]
            | match | try | block
            | ( "next" | "last" [ expression ] | "return" [ expression ]
              | "throw" [ expression ] ) [ "if" expression ] ";"
            | "defer" expression ";"
            | "confirm" expression [ "else" ( "throw" | "panic" ) expression ] ";"
            | "..." ";"                            (* a stub, §6.1 *)
            | expression [ "if" expression ] ";" ;

expression  = binary [ "else" fallback ] ;               (* a Maybe fallback: the loosest *)
fallback    = "throw" expression | expression ;
binary      = matched { operator matched } ;
matched     = unary { ( "=~" | "!~" ) REGEX } ;             (* REGEX: m/…/ or s/…/…/ with flags, 4.1 *)
unary       = "[" collection_op "]" unary | ( "!" | "-" | "~" | "await" | "spawn" ) unary | "panic" expression | postfix ;
postfix     = primary { "." name | "::" name | "[" selector { "," selector } "]" [ "else" fallback ] | "..."
                      | "(" [ call_args ] ")" [ "->" name { "," name } block ] } ;
call_args   = "=>" key [ "," arguments ] | arguments ;
arguments   = argument { "," argument } [ "," ] ;
argument    = ":" name | [ name ":" ] expression ;
selector    = bound | [ bound ] ".." [ bound ] | [ bound ] "..=" bound ;
part        = expression [ "if" expression ] ;          (* false: the part is absent *)
entry       = expression ":" expression [ "if" expression ] ;
bound       = expression ;  (* outer .. / ..= separate bounds *)
collection_op = "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^" | "<" | "<=" | ">" | ">=" ;
primary     = "#" | literal | "qr/…/" | NAME | "self" | "$" | "(" expression ")"
            | [ "async" ] "(" [ group { "," group } ] ")" "is" ( "void" | type ) block    (* anonymous action *)
            | "[" [ part { "," part } ] "]"
            | "[" ":" "]" | "[" entry { "," entry } "]"
            | if | match | "loop" block | try | ( "try?" | "try!" ) binary ;
if          = "if" expression block [ "else" ( if | block ) ]
            | "if" expression ":" expression "else" ":" expression ;
match       = "match" expression "{" { "case" ( "_" [ "if" expression ] | expression { "," expression } [ "if" expression ] | MATCH [ "if" expression ] )   (* in these patterns "." name is a case, #1607; MATCH: m/…/ over a string, #1580 *)
                ( block | ":" [ "throw" ] expression ";" ) | "else" block } "}" ;
try         = "try" block catch { catch } ;                   (* at least one catch *)
catch       = "catch" ( NAME "is" type { "," type } | expression { "," expression } ) block ;
type        = "@" type | "%" type ":" type
            | [ "async" ] "(" [ type { "," type } ] ")" "is" ( "void" | type )
            | NAME { "." NAME } [ "<" type { "," type } ">" ] [ "::" Name ] ;
```
