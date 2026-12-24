# Chapter 9. Expressions and Control Flow

Okkama's control flow fits in one sentence. It has two conditionals, `if` and
`match`, and `match` has a compact case form for one-line choices. It has two loops: `for` over a
source and an unbounded `loop`. It has three exits — `next`, `last` and
`return` — and a postfix condition. There is no `while`, no `do`, no `switch`
with fall-through, no `goto`, no labels, no `+=` and no `++`. Most of what is
left are expressions: they produce values.

This chapter covers those constructs, the operators, and the order in which an
expression is evaluated. Other chapters cover the rest:

- failure (`throw`, `try`) — Chapter 10;
- cleanup (`defer`) — Chapter 11;
- patterns over enums — Chapter 16;
- `for await` — Chapter 20.

The program below uses nearly all of it.

{{example:09-expressions}}

## 9.1 Blocks have values

The value of a block is the value of its last expression, so an action needs
no `return` to produce its result. `letter` above is a single `if` chain:
whichever branch runs supplies the string. The semicolon after the last
expression is optional. `{ "A" }` and `{ "A"; }` are the same block, and the
formatter keeps whichever spelling the author chose.

The idea is older than most languages in use today:

- McCarthy's LISP introduced the conditional *expression* [@mccarthy1960].
- Landin's "The Next 700 Programming Languages" argued for building a language
  from expressions, with a statement as the special case of an expression
  whose value nobody uses [@landin1966].
- ML, Haskell, Scala, Kotlin and Rust followed that line.

C and Java followed ALGOL 60 instead. In them `if` is a statement, and since
programs still need a conditional value, both languages added a second
construct for it, `cond ? a : b`. Two spellings of one idea are exactly the
multiplication Chapter 1 argues against.

`if`, `match`, `loop` and `try` (Chapter 10) produce values, and so does a
call with a non-void result. A bare block `{ … }` does not. It is a statement
that opens a scope, and
`let v = { … };` is a syntax error. A scope that has to produce a value
becomes an action, which gives it a name, a type and a test.

## 9.2 Names are bound once

`let` binds a name to a value, with an optional declared type:

```typescript okkama
let limit = 60;                 // inferred: int
let names is @string = [];      // declared: a typed boundary (Chapter 4)
```

A name cannot be declared twice in the same scope. A nested block may shadow
it, and the outer meaning returns when the block ends. A name also cannot be
pointed at a new value:

{{example:09-rebind-rejected}}

The rule comes from the manifesto (Chapter 3): a name means what it was bound
to, so a reader never has to search forward for the assignment that changed
it. Scalars and collections are values, and there is no such thing as "the
same total, now bigger". The loop above has three idiomatic replacements:

- **`reduce`**, when the loop computes one value from a collection:
  `(1..=3).reduce(0) -> sum, n { sum + n; }` (Chapter 8).
- **A successor object**, when the changing state is a thing in the program's
  domain. A local whose type declares a successor action *may* be rebound to
  its successor (section 9.5 and Chapter 13).
- **A `Cell`**, an explicit mutable container for synchronous locals, which is allowed only in
  synchronous code (Chapter 13).

Without reassignment, compound assignment has nothing to abbreviate. So `+=`,
`-=` and the rest do not exist, and neither do `++` and `--`.

## 9.3 Operators

Operators, loosest first:

| Operators | Meaning |
|---|---|
| `else` | fallback for a `Maybe`, a missing index or key |
| `\|\|` | boolean or |
| `&&` | boolean and |
| `<-` | write to a stream |
| `==  !=  in` | equality, membership |
| `..  ..=` | range |
| `<  <=  >  >=` | ordering |
| `\|`  `^`  `&` | bitwise or, exclusive or, and (in this order) |
| `<<  >>  >>>` | shifts |
| `+  -` | addition, concatenation, collection `+` and `-` (Chapter 8) |
| `*  /  %` | multiplication, division, remainder |
| `=~  !~` | a match against a regex (Chapter 6) |
| `[op]  !  -  ~` | collection metaoperators (`[+] xs`), not, negation, bitwise complement |
| postfix | calls, member access, indexing and array selection, unpacking `...` |

The table departs from C in two places:

- **Bitwise operators bind tighter than comparisons.** `flags & mask != 0`
  means `(flags & mask) != 0`, which is what the programmer meant. In C the
  same text means `flags & (mask != 0)`. Ritchie traced the C rule to B, where
  `&` also served as logical *and*, and wrote that in hindsight moving `&`
  above `==` would have been better [@ritchie1993].
- **Writing to a stream has its own operator**, `<-`. As a result `<<` is
  always a shift.

Comparisons chain, as in mathematics: `0 < x < 10` means `0 < x && x < 10`,
and `10 > x > 0` means the same thing read from the other end. A chain may be
longer, `low <= a < b <= high`. Each operand is evaluated once, left to right,
and nothing after the first false comparison is evaluated. A chain goes one way:
`<` and `<=` together, or `>` and `>=`. `a < b > c` is a syntax error, because
it says nothing about `a` and `c`. `==` and `!=` do not chain, and parentheses
end a chain: `(a < b) < c` compares a `bool`, which is an error.

`value in collection` asks the collection whether it holds the value and gives
a `bool`. An array answers by `==` against its elements, an integer range by
its bounds without walking it (`status in 200..300`, `day in 1..=31`), a map by
its keys; an object answers when it does `Membership<T>` (§14.7). A string is
not a collection of its parts: `"ell" in text` is an error that points to
`text.contains("ell")`. Both operands are evaluated once, left to right. `in`
sits with `==`, so ranges and arithmetic bind tighter (`n + 1 in 0..10`) and
`&&` looser. It does not chain with itself or with `==` and `!=`:
`a in b in c` and `a == b in c` are syntax errors that ask for parentheses.
There is no `not in`: write `!(method in allowed)`. Outside an expression `in`
is an ordinary name.

{{example:09-membership}}

{{example:09-membership-chain-rejected}}

{{example:09-membership-string-rejected}}

Every operator requires operands of the right category and converts nothing:

- `&&`, `||`, `!` and every condition take a `bool`. That includes the
  conditions of `if`, `next if` and `confirm`. `if count { … }` is an
  error, not a test for zero.
- `==` and `!=` compare values of one category. `1 == 1.0` is rejected
  (Chapter 5), and so is comparing an `int` with a range.
- `<` and the other builtin orderings require matching scalar categories.
  `1 < 2.5` is rejected; write `1.float() < 2.5`.
- `+` adds numbers, joins strings and concatenates collections, and never
  mixes them: `"n = " + 1` is an error (Chapter 6).
- `/` on two integers gives an exact `rat`. There is no `**`; powers are
  written with `pow` (Chapter 5).
- An object takes part in arithmetic and ordering only through roles it
  declares: `a + b` is `a.plus(b)` when the type of `a` does `Adding`, and
  `a < b` asks `a.order(b)` through `Comparing` (§14.7). An object without
  those roles has no operators.

### Bracketed metaoperators: reductions and collection comparisons

A binary operator in square brackets, written before a collection, applies to
its elements the way the plain operator applies to operands written out one by
one:

| Written out | Over a collection | Result |
|---|---|---|
| `a + b + c + d` | `[+] [a, b, c, d] else 0` | `Maybe<T>`, then the fallback |
| `a * b * c * d` | `[*] [a, b, c, d] else 1` | `Maybe<T>`, then the fallback |
| `a < b < c < d` | `[<] [a, b, c, d]` | `bool` |
| `a <= b <= c <= d` | `[<=] [a, b, c, d]` | `bool` |

The notation comes from Raku. Only the notation: Okkama has the twelve
operators below, invents no identity value and defines no operators of its own
this way.

`[+] values` folds a flat array or an integer range from left to right, using
its first element as the accumulator: `[-] [10, 3, 2]` computes `(10 - 3) - 2`.
The reduction operators are `+`, `-`, `*`, `/`, `%`, `&`, `|` and `^`; `+`
also joins string elements. The result is `Maybe<T>`: an empty input gives
`Maybe.none`, a singleton gives `Maybe.some(element)` without calling the
operator, and a longer input gives `Maybe.some(result)`. No identity is
invented. `[+] values else 0` supplies an explicit, lazy fallback; it handles
only empty input, and an operator's errors propagate normally.

{{example:09-metaop-reduce}}

Every step must satisfy `T op T → T` by the ordinary operator rules,
including `Adding<T, T>` and the other operator roles (§14.7). There is no
promotion: `int / int` gives `rat`, so `@int` cannot use `[/]`. Type checking
still applies to empty and singleton inputs; the element type must be known
and must not be `any`.

{{example:09-metaop-division-rejected}}

`[<] values`, `[<=]`, `[>]` and `[>=]` give a strict `bool`. They compare
adjacent elements, like `a < b < c`, never a boolean with the next element.
Empty and singleton inputs satisfy all four orderings. Repeated values fail
strict ordering but may satisfy non-strict ordering: `[<] [1, 2, 2]` is false,
`[<=] [1, 2, 2]` is true. Ordinary ordering rules apply, including
`Comparing<T>`. Traversal stops at the first failed pair.

{{example:09-metaop-order}}

The source expression is evaluated once, and traversal follows its iteration
order in one pass with constant auxiliary traversal space. A non-empty
reduction makes exactly `n - 1` operator calls; a comparison makes at most
`n - 1`. No pairs or intermediate collections are built, ranges are not
materialized, and operations are neither reordered nor reassociated.

Only flat arrays and integer ranges are sources. A string itself, a map,
a nested collection or an arbitrary iteration source is rejected. Select
`[+] entries.keys()` or `[+] entries.values()` explicitly for a map, or process
flat rows with `matrix.map() -> row { [+] row else 0; }`.

{{example:09-metaop-map-rejected}}

Metaoperators have unary prefix precedence; indexing and calls bind more tightly:
`[+] order.prices() else 0`, `![<] timestamps`, `([+] prices else 0) > budget`.
`[+] matrix[0]` is `[+] (matrix[0])`. The brackets and the operator are one
unit: `[ + ] prices` is an error. Other brackets keep their meaning: `[-1]` and
`[-value]` are arrays, and `numbers[0]`, `numbers[index + 1]` and `numbers[-1]`
are index expressions.
The reduction's `else` is the ordinary `Maybe` fallback, not an index fallback.
Equality, logical operators and shifts are not collection metaoperators.

{{example:09-metaop-operator-rejected}}

An explicit initial accumulator still uses
`values.reduce(100) -> sum, value { sum + value; }` (§8.2). There is no seed
in the metaoperator, and operators are not action values
or arguments such as `values.reduce(0, +)`.

## 9.4 Choosing

### `if`

The condition of `if` is a `bool`, and the braces are mandatory: there is no
`if (c) statement;`. The brace-less form is behind one of the best-known
security bugs of the last decade. In 2014 Apple's TLS code had two consecutive
`goto fail;` lines under one unbraced `if`. The second line always ran, so the
signature on the server's key exchange was never verified [@langley2014]. With
mandatory braces, indentation cannot misrepresent which lines a condition
guards.

As an expression, `if` must have an `else`:

{{example:09-if-rejected}}

Kotlin and Rust reject this too. If the arm that is not written were allowed,
it would need a value, and Okkama has no such value to supply (Chapter 7).

An `else if` chain works in every position: as a statement, as the tail of an
action (as in `letter`) and as a value after `let x =`. When the chain
produces a value, it must end in an
`else`, and all branches have one type (issue #257). As a statement it may
omit the final `else`, and its branches need not produce values of one type.

### Compact `if`

When each branch is one expression, `if` can be written with colons:

{{example:09-if-compact}}

`if c: a else: b` is not a second conditional. The parser builds the block
form from it, each branch a block holding its expression, so the checker and
the runtime never learn which form was written (issue #921). Both branches are
required, a branch is an expression and never a block, and the two forms do
not mix: `if c: a else { b; }` is a syntax error. This does not reopen the
`goto fail` door. A compact branch cannot hold a statement, and the `else` is
always there, so no line can sit under a condition without its being visible.

An `else:` belongs to the nearest `if`, as in `shown`. A `value else fallback`
inside a branch needs parentheses, as in `kitchen`: `else` followed by `:` is
always the conditional's, never a fallback.

### `match`

`match` compares ordinary case values with its subject using `==`, or tests
a structural pattern. A case may list several values, and `else` takes the rest. There is no fall-through and no
`break`: each case is its own block, and cases that share a body list their
values in one `case`, as `case "A", "B"` does above.

Ordinary case values are compared; intervals and structural patterns test
the subject (see below). A condition on a value is a *guard*, written
after the case: `case _ if n < 0` (issue #1242). The case is chosen when its
value matches and its guard is `true`; otherwise the next case is tried. A
guard is a `bool`, it cannot `await`, and a guarded case never counts toward
covering every possibility. A `match` that produces a value needs an `else`,
unless its cases cover every possibility, which enums and `bool` can do:
`case true` and `case false` need no `else` (issue #1241, Chapter 16). All
its branches must have one type.

### Interval cases

Over an `int`, a `char` or a `byte` a case may name an interval (issue #1603):

| Pattern | Matches `x` when |
|---|---|
| `a..b` | `a <= x && x < b` |
| `a..=b` | `a <= x && x <= b` |
| `..b` | `x < b` |
| `..=b` | `x <= b` |
| `a..` | `x >= a` |

```typescript okkama
let sign = match number {
    case ..0: -1;
    case 0: 0;
    case 1..: 1;
};
let kind = match character {
    case 'a'..='z': "lower";
    case 'A'..='Z': "upper";
    case '0'..='9': "digit";
    case _: "other";
};
let ascii = match octet {
    case byte(0)..=byte(127): true;
    case byte(128)..=byte(255): false;
};
```

The bounds are constants of the subject's own type: literals in any spelling,
named constants (imported ones too), and constant expressions such as
`byte(127)` or `LIMIT * 2`. There is no conversion between `int`, `char` and
`byte`, so `case 0..='9'` over an `int` is an error. A variable is refused: a
limit known only at run time is a guard, `case _ if x < limit`. The subject is
evaluated once and compared with the bounds. The interval is never built and
never walked, so `case 0..100000000000000000000` costs two comparisons. A
`char` is ordered by its Unicode scalar value, with no case folding or
collation. A `byte` runs from 0 to 255.

An interval that holds no value is an error: `10..10` excludes its only
value (write `10..=10` for it), `20..10` runs backwards, and `..byte(0)` has
nothing below it. Cases are tried in order, so overlaps are legal and the
earlier case wins: `case 204` before `case 200..300` takes 204 alone, and
`50..150` after `0..100` still takes 100 to 149. A case that the earlier
unguarded cases cover in full is unreachable and an error, as `0..100` is after
`0..50` and `50..100`. Intervals and literals together can cover every value,
so `sign` and `ascii` above need no `else`; `kind` needs its `case _`, since
letters and digits leave other characters out. Coverage of `char` skips the
surrogates U+D800 to U+DFFF, which are not `char` values: `..='\u{D7FF}'` and
`'\u{E000}'..` cover every `char`. When a match that produces a value leaves a gap, the
error names it: with only `..0` and `1..` it is "match over int does not
cover 0". An interval also works in a payload field,
`case Response.status(200..300)`, and as one of several patterns in a case.

The forms with one bound exist only in a case pattern, and a closed range
keeps its meaning everywhere else: `1..5` is a range value, `for 0..n` walks
it, and over a range subject `case 1..3` compares two ranges with `==`.

### Structural array cases

A bracketed case is an array pattern (#1601): `case [x, y]` binds two
items rather than comparing an array value. **This changes the meaning of
direct array cases.** Names inside the brackets always bind, even when an
outer variable has the same spelling; ordinary collision and shadowing rules
apply, and a constant cannot be rebound. There is no per-item `let`.
To compare existing values, write `let expected = [x, y]; case expected`,
or `case _ if numbers == [x, y]` to compare when that case is reached.
Computed items such as `[x + 1]` are refused with these migration forms.

Without a rest, the length must match exactly: `[]` takes only an empty
array, `[x]` one item, `[2, 2]` two equal literals. A wrong length or a
failed item test tries the next case. Length is checked before reading an
item, including in nested arrays; a mismatch never causes an indexing error.
Only arrays match: strings, maps and iterators are not converted. For `@T`,
a plain name binds a `T`; `_` ignores an item. Literals and intervals use
the usual pattern rules (float patterns are refused). Names and wildcards
alone require no equality comparison of the array or its items.

One postfix `name...` or `_...` may appear at any position **per array
level**. Fixed items before it match from the start, those after it from the
end. The rest is the one contiguous span between them, in order, possibly
empty, of type `@T`; there is no search or backtracking:

| Pattern | Required length | Remainder |
|---|---|---|
| `[first, rest...]` | at least 1 | after the first item |
| `[rest..., last_item]` | at least 1 | before the last item |
| `[first, middle..., last_item]` | at least 2 | between the two ends |
| `[first, _..., last_item]` | at least 2 | ignored |
| `[all...]` or `[_...]` | any, including 0 | the whole array |

Two rests at one level are an error, even if one is ignored. An ignored
rest does not copy, allocate or walk the skipped span; an unused named rest
is not materialized. A used rest follows ordinary array slice semantics and
is extracted once for the guard and body together.

{{example:09-array-patterns}}

Arrays and variants nest both ways: `[[a, b], [c, d]]`,
`[Token.identifier(name), Token.assign, Token.number(value)]` and
`Event.command(["run", file])`. Each level checks its own length and type.
Commas inside the brackets separate items, not case alternatives. Existing
restrictions on bindings in alternatives still apply.

The subject is evaluated once and cases are tried in order. After the whole
pattern succeeds, its bindings are visible only in that case's guard and
body. The guard runs once; false continues to the next case without leaking
bindings. Compact and block cases have the same rules. Coverage includes
lengths and item tests: `[]` and `[_, _...]` cover every array, but `[]` and
`[1, _...]` do not. A guarded case proves no coverage; duplicates and cases
hidden by earlier unguarded cases are errors. Where coverage cannot be
proved, add `else` or `case _`.

{{example:09-array-patterns-rejected}}

### Compact cases

A `match` case can give its value in one line instead of a block:
`case pattern: value;`. The two forms mix in one `match`, and `case _` stands
for the remainder, like `else`:

```typescript okkama
let greeting = match users.find(1) {
    case Maybe.some(name): "hello, " + name;
    case Maybe.none: "hello, stranger";
};
let size = match count { case 0: "none"; case 1: "one"; case _: "many"; };
```

It is the same `match`: the subject is evaluated once, only the chosen case
runs, a binding exists only in its case, and, when a value is required,
all cases have one type. A compact
`match` nests like any other expression, though a nested one usually reads
better as a named local.

Until 0.6.0 Okkama also had `cond ?? a !! b` and `x ?? .some(v): v !! _: 0`, a
separate notation for the same choices. It was removed (issue #893): two
spellings of one idea cost more than the brevity they bought, and `??` is now a
syntax error that points to the compact case. A two-way choice on a `bool` is an
`if` expression: `if ready { "yes"; } else { "no"; }`.

Until 0.4.1 `true.string()` was `"1"` and `false.string()` was `"0"`, a rule
inherited from the first implementation, written in Perl, where truth prints
as `1` and falsehood as an empty string. It was exact, stable and surprising
to every reader of output who expected a word, so programs chose the words
themselves, as the order example below still does. Since 0.4.1 `string()`
gives `"true"` and `"false"` (issue #262); an `if` expression remains the way to
say `"yes"` and `"no"`, or `"on"` and `"off"`.

## 9.5 Loops

### `for`

`for source -> name { … }` runs its body once per element. The source can be:

- an array;
- a range;
- an object that performs `Iterating<T>` or `Batching<T>` (Chapter 8).

A map is walked through `keys()` or `values()`, in sorted key order. A string
is not a source by itself, but its characters are:
`for text.characters() -> letter` (Chapter 6). There is exactly one binding. An index comes from a range:
`for 0..names.size() -> i`.

A guard after the binding picks the elements the body sees:
`for users -> user if user.active() { user.notify(); }`. It is exactly
`for users -> user { if user.active() { … } }`: the guard is a `bool`, it runs
once per element, after the binding and before the body, and a false guard goes
on to the next element. Nothing is filtered ahead of time, so `last` in the body
stops before the next guard runs. The named groups of a regex the guard matches
are variables of the body (Chapter 6):
`for lines -> line if line =~ m/^(?<key>\w+)=(?<value>.*)$/ { … }`. A guard
says which elements take part; `next if` still serves to give up on an element
halfway through its body.

### `loop`

`loop { … }` repeats until `last`, `return` or a failure leaves it. It is an
expression: `last value` leaves the loop with that value. Each iteration runs
in a fresh scope, and the tail value of the body is ignored. A bare `last`
gives no value, so an exit through `last` from a value-producing `loop`
must carry a value; an infinite loop or an exit through `return` needs no `last`.
A bare `last` here makes the compiler report "Bare `last` cannot produce the value of this
loop".

{{example:09-dice}}

The die is the second replacement from section 9.2. It never changes:
`rolled()` returns its successor, and the local `die` is rebound to that
successor. The rebinding is allowed because `Die` declares a successor action
(`is ^Die`). The rebinding inside the loop body updates the `die` declared
outside it, and the loop's value is the number of rolls.

There is no `while`, because `loop` already covers it:

- `while c { body }` is `loop { last if !c; body }`;
- `do { body } while c` is `loop { body; last if !c; }`.

Knuth's survey of structured programming discussed the loop whose exit is in
the middle [@knuth1974]. Neither `while` nor `do` can express that loop without
duplicating code; `loop` with `last if` writes it directly, and the two
classic loops become special cases of it. One construct does the work of
three.

### `next`, `last` and the postfix condition

`next` starts the next iteration and `last` leaves the loop. Both take a
postfix condition, and `last` can also carry a value. In `last value if found;`
the condition is evaluated first, and the value only if the condition holds.
A postfix `if` also works on an expression statement,
`out.writeln(line) if verbose;`, and on `return` and `throw`:
`return found if done;`, `throw Empty.list if items.size() == 0;`
(issue #258). Right after `return`, `if c;` is the bare form with a
condition, while `return if a { 1 } else { 2 };` returns an `if` expression.

An assignment takes a postfix `if` too: `x = v if c;` means
`if c { x = v; }`. When the condition is false the value is not evaluated, and
the name keeps its object; after `^field = v if c;` the successor keeps the old
field. The line below moves one pointer only when the sum is too small:

```okkama
pointers = pointers.advanced_left() if total < target;
```

`let` takes no postfix `if`, because the name would have no value when the
condition is false. Give it an `if` expression with both branches.

`next` and `last` act on the nearest `for` or `loop`; there are no labels. To
leave two loops at once, move the inner loop into an action and `return` from
it, or make the inner loop a `loop` whose value tells the outer one what to
do.

`next` and `last` are also rejected outside a loop and directly inside a
functional block. A `map` visits every element, and searches have their own
operations, `any`, `all` and `find` (Chapter 8). These checks happen at
compile time, even in code that never runs.

### Unbounded loops and budgets

A `loop` without a `last` runs until something stops it. The step budget counts function entries and loop iterations. `okkama run --max-steps N` therefore stops an unbounded loop with a budget report.

## 9.6 `return`

`return value;` leaves the action from any depth. Most actions never need it,
because the tail value is the result. `return` is for early exits: a search
that has found its item, like `first_below` in the first example, or a guard
with nothing more to do.

A functional block is part of its call, not a function of its own
(Chapter 8). So `return` inside a `map` or `filter` block leaves the
*enclosing action*, just as a return inside a Smalltalk block leaves its home
method, or a `return` inside a Kotlin inline lambda leaves the calling
function.

## 9.7 Order of evaluation

{{example:09-order}}

An expression is evaluated by these rules:

- the receiver first, then the arguments left to right as written (named
  ones too, whatever the parameters' order), then the defaults the call
  leaves out, in declaration order; each exactly once, all before the call;
- the left operand, then the right one, for every binary operator. Only `&&`
  and `||` may skip their right operand, as soon as the answer is known;
- for `if` and `match`, the condition or subject once, then one branch;
- for array selection, the receiver once, then selectors in written order;
  both explicit bounds before the current check, no later selectors after a
  miss (§8.1);
- for `else`, the fallback only when the value is missing;
- for `last value if c` and `x = value if c`, `c` first, and `value` only if
  `c` holds.

C leaves the order of operands and arguments unspecified. `f() + g()` may call
either function first, and a program whose output depends on the order is
legal and unpredictable. Java fixed the order as left to right [@gosling2023],
and Okkama does the same.

## 9.8 A worked example: a small calculator

The constructs of this chapter combine into programs without loops that
mutate a variable. A reverse Polish calculator reads tokens left to right:
a number is pushed, an operator replaces the top two numbers with their
result.

{{example:09-rpn}}

- **The loop is a `reduce`.** The stack is the accumulator: each step
  returns a new array, `items + [number]` or `rest + [result]`, so no
  variable is ever reassigned (§9.2). The empty starting stack needs a
  declared type, `let start is @int = [];`, because `[]` alone has no
  element type.
- **Every branch is a value.** The operator case ends with an array built
  from a nested `if` expression; the number case ends with an array built
  from a `try` expression. Neither branch "assigns the result somewhere".
- **Failures carry their reason.** A missing operand is `confirm … else
  throw Bad.underflow(t)`; a token that is not a number turns the parser's
  `InvalidInteger` into `Bad.token(t)` inside the `try`; leftovers at the
  end are a third case. The caller's `try` matches each case of the error
  enum and prints its own message, so the calculator never decides how an
  error is shown.

The program is short not because it is clever but because there is nothing
to keep in sync: no index variable, no stack pointer, no flag for "an error
happened". Each token's effect is the value of one block.

## 9.9 A worked example: binary search

Binary search is short, classic and famously easy to get wrong. Bentley
reports that most professional programmers he asked to write it handed in a
program with a bug [@bentley2000], and Bloch later found that the midpoint
computation `(low + high) / 2` in the Java library's binary search, and in
the version Bentley had published, overflows on very large arrays, a bug
that went unnoticed for years [@bloch2006]. Here it is in Okkama, twice.

{{example:09-search}}

{{figure:loop-exit|Figure 9.1. One loop with its exits where the decision is made: the binary search of Section 9.9.}}

- **The loop exits in the middle.** `find` is one `loop` with two exits:
  `last Maybe.none if window.empty()` when nothing is left to search, and
  `last Maybe.some(middle) if …` when the probe hits. The loop's value is
  the action's result, so there is no flag, no `found` variable and no code
  after the loop. This is the loop Knuth described, with its exit where the
  decision is made (Section 9.5).
- **The bounds are one value.** `Window` holds both bounds and knows the
  two facts the algorithm needs: whether it is empty and where its middle
  is. Narrowing is a successor, `above(middle)` or `below(middle)`, and
  `window = window.above(middle)` rebinds the local to it, which is allowed
  because `Window` declares successor actions (Section 13.7). The invariant
  "the answer, if any, is in `low..high-1`" lives in one object, not in two
  integers that must be updated together.
- **The midpoint cannot overflow.** `(low + high) / 2` divides two integers,
  which gives an exact rational, and `int(...)` truncates it (Chapter 5).
  The sum is an `int`, and Okkama integers grow instead of wrapping, so
  Bloch's bug has nothing to stand on. The second search makes the point
  with numbers: it finds the integer square root of 10^40, where `yes + no`
  is far beyond 2^64, with the same textbook midpoint.
- **A bracket states the invariant.** `Bracket` keeps a value known to pass
  the test (`yes`) and one known to fail it (`no`); the search is over when
  they are adjacent. The `loop` produces the answer as its value, and
  `root` is bound once.

The program is longer than the same search in C, by the two small objects.
In return each state of the search is a value with a name, the invariant has
a home, and the overflow that broke the library version cannot happen.

## 9.10 Expressions in other languages

Whether `if` is a statement or an expression looks like a matter of
syntax, but it decides how often a program declares a name before it knows
the value.

- **Statement languages add an expression form later.** C has the
  conditional operator `?:` beside `if`. Go has no conditional expression, so a value that
  depends on a condition is declared first and assigned in both branches
  [@gospec]. Python added a conditional expression, `a if c else b`, in
  2.5 [@pep308], and an assignment expression, `:=`, in 3.8 [@pep572].
  Java made `switch` usable as an expression in Java 14 [@jep361].
- **Expression languages start from values.** In Rust a block's last
  expression is its value, and `if`, `match` and `loop` produce values;
  `break value` leaves a `loop` with one [@klabnik2023]. In Kotlin, `if`,
  `when` and `try` are expressions [@kotlinspec].

Okkama is in the second group. A block has a value (Section 9.1), `if`,
`match` and `try` produce one, and a loop gives one through `last value`
(Section 9.5), much as Rust's `break value` does. What Okkama adds is the
other half of Section 9.2: the name a value is bound to is bound once, so
the pattern "declare, then assign in each branch" has nothing to assign to,
and the expression form is the only one.

## 9.11 What is not there

| Elsewhere | In Okkama |
|---|---|
| `while (c) { … }` | `loop { last if !c; … }` |
| `do { … } while (c)` | `loop { …; last if !c; }` |
| `break`, `continue` | `last`, `next` |
| `break outer` (labels) | an action and `return`, or a loop value |
| `x = x + 1`, `x += 1`, `x++` | a new name, `reduce`, a successor or a `Cell` |
| `c ? a : b` | `if c { a; } else { b; }` |
| `switch` with fall-through | `match`, several values per `case` |
| `goto` | none [@dijkstra1968] |
| `if (c) statement;` | braces always |

The compiler knows this table. `while`, `do`, `+=` and its kin, `++`, `--`,
`break` and `continue` are rejected with a message that names the Okkama form
(issue #256):

```text
syntax error at "while": Okkama has no `while`: write `loop { last if !(condition); ... }`.
syntax error at "=": Okkama has no compound assignment: a name is bound once; bind a new name, or use `reduce` or a successor.
semantic error: Undefined variable "break"; Okkama leaves a loop with `last`
```

## 9.12 Limits

- **One binding per `for`.** An index comes from a range, not from a second
  binding.
