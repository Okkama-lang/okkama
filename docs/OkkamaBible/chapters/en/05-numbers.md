# Chapter 5. Numbers

Numbers are where programming languages lie most often. A machine integer is
not an integer: it is a residue modulo 2⁶⁴ that pretends to be one until it
overflows. A floating-point number is not a real number: it is the nearest of
a finite set of binary fractions, and `0.1` is not among them. Most languages
expose these representations directly and leave the programmer to remember
where they differ from arithmetic. Okkama does the opposite: its default
numbers *are* the mathematical objects they look like, and the machine
representations are used only where the program asks for them.

## 5.1 Four categories

Okkama has four numeric categories, and they never convert into each other
silently.

| Category | What it is | Literal | Exact? |
|---|---|---|---|
| `int` | an integer of any size | `42`, `-7`, `0xFF`, `0b1010` | yes |
| `rat` | a fraction of two integers, always reduced | `1 / 3`, `rat(2, 6)` | yes |
| `float` | an IEEE 754 binary64 number, always finite | `3.14` | no |
| `byte` | an octet, `0..255` | `byte(255)` | yes |

Arithmetic takes two operands of the same category. The result may have a
different category: division of two `int`s or two `byte`s gives a `rat`, and
other byte arithmetic gives an `int`. So `+`, `-`, `*`
and `%` on two `int`s give an `int`, on two `rat`s a `rat`, on two `float`s a
`float`, and two `byte`s add up to an `int`. Mixing categories is an error —
`1 == 1.0`, `1.5 + 1`, even `1 + 1 / 2` — and the program converts
explicitly: `1.rat() + 1 / 2`. The rule has no exceptions by design: even the
step from `int` to `rat`, which loses nothing, is written down (issue #230
records the decision).

{{example:05-exact}}

Every line of this output differs from at least one mainstream language.
Adding one to a signed 64-bit maximum wraps to a negative number in Java
and Go when operating on values of that type; in C signed overflow is
undefined behaviour. In Okkama it is the next integer. `30!` needs more than
64 bits and is exact. `1/3 +
2/3` is exactly `1`, and `1/10 + 2/10` is exactly `3/10`, while the same sum in
`float` shows the binary rounding every programmer meets eventually. `-7 % 3`
is `-1`: the remainder has the sign of the dividend, as in C and Java (Python
gives `2`). `int(-3.9)` truncates toward zero.

## 5.2 Exact integers

An Okkama `int` behaves as a mathematical integer: results do not wrap at a fixed-width boundary. Larger results take more time and memory as their digit count grows.

**Why.** Overflow is a correctness failure that type checking does not catch.
The loss of the first Ariane 5 in 1996 came from converting a value into a
16-bit integer too small for it [@lions1996]; countless security
vulnerabilities come from a size computation that wrapped around. Languages
that care about correctness have been moving away from silent wrapping: Python
decided in 2001 to unify its integer types into one arbitrary-precision type,
a change completed in Python 3 [@pep237], Scheme has long distinguished exact from inexact numbers in its
numeric tower [@r7rs2013], and Rust panics on overflow in debug builds. Okkama
goes all the way: there is no wrapping integer type to choose by mistake.

A product that cannot fit in the run’s memory budget is refused before computation. Powers are exact too: `(2).pow(100)` is `1267650600228229401496703205376`. An `int` cannot be raised to a negative power; `rat.pow` accepts one and inverts (issue #228).

**Cost.** Exact arithmetic must preserve results beyond fixed-width bounds. Once results become big, their cost grows with the number of digits.

## 5.3 Integer operations

{{example:05-integers}}

**Division and remainder.** `/` on two integers never truncates: `7 / 2` is
the rational `7/2`, with `numerator()` 7 and `denominator()` 2. An integer
quotient is a decision, so it is written: `int(7 / 2)` truncates toward zero
and gives 3, and `int(-7 / 2)` gives −3. `%` is the remainder that goes with
that quotient, so it has the sign of the dividend: `-7 % 3` is −1 and
`7 % -3` is 1, and `a == int(a / b) * b + a % b` holds for every `a` and
every nonzero `b`. Dividing by zero, with `/` or `%`, is a runtime error, a
bug in the program rather than a thrown `Error` (Section 10.4).

**Powers.** `pow` takes a non-negative exponent and is exact at any size:
`(2).pow(64)` is 18446744073709551616, one more than the largest unsigned
64-bit value printed on the next line. A negative exponent belongs to `rat`
(Section 5.4).

**Bits: a 64-bit window.** The bitwise operators work on a bit pattern, and a
bit pattern needs a width. Okkama gives every bitwise operation the same one:
the 64-bit two's complement view of an `int`, the width that hash functions,
checksums and network protocols use.
- **The operators.** `&`, `|`, `^` and `~` work bit by bit; `~5` is −6, as in
  every two's complement language.
- **Shifts.** `<<` shifts left, `>>` shifts right copying the sign bit, and
  `>>>` shifts right filling with zeros, so `-8 >> 1` is −4 and `-1 >>> 60`
  is 15. A shift count must be in `0..63`.
- **Methods.** `bit_count`, `leading_zeros`, `trailing_zeros`,
  `rotate_left`, `rotate_right`, `reverse_bits` and `swap_bytes` use the same
  window on an `int` and an 8-bit one on a `byte`.

Inside the window, a shift drops the bits that leave it: `1 << 63` is the
lowest 64-bit value, not 2⁶³. This is the one place where an Okkama integer
operation is modular, and it is deliberate. A shift asks for a bit pattern,
not for a number, and the result is the pattern a hash or a checksum expects.
Arithmetic never does this, and neither does an operand outside the window.
`(2).pow(70) & 1` is not silently truncated to 64 bits; it is a runtime error,
"Bitwise operand is outside signed-64 range". A literal is a number like any
other, in every base: `0x8000_0000_0000_0000` is 2⁶³, exact, so
`0x8000_0000_0000_0000 & 1` fails the same way. The high bit of the window is
`1 << 63`.

**Comparisons.** `==`, `!=`, `<`, `<=`, `>` and `>=` compare two values of one
category, and so do the methods `less`, `greater`, `less_or_equal` and
`greater_or_equal`. On `int` and `float`, `min`, `max` and `clamp` give one
of their operands back: `7.min(3)` is 3 and `7.clamp(0, 5)` is 5. Comparing an `int` with a `float` or
a `byte` is a compile-time error, like adding them. The program converts one
side, and that conversion says which comparison was meant (Section 5.7).

## 5.4 Exact rationals

Dividing two integers gives a `rat`, an exact fraction kept in lowest terms
with a positive denominator. Rationals add, subtract, multiply and divide with
other rationals; an integer joins them through `.rat()`. `rat(2, 6)` and `1 / 3` are the same value and
print as `1/3`; a fraction whose denominator reduces to one prints as an
integer, so `6 / 2` prints `3`.

Rationals are the right numbers for quantities that must add up exactly:
shares, proportions, money before rounding. The program below divides a bill
between three people without losing a cent — and makes the rounding rule,
which every real system needs and most hide, an explicit line of code.

{{example:05-money}}

`bill.share(3)` is `10000/3` cents, exactly. `int(...)` truncates it to 3333,
and the remainder goes to the first payer. The three payments add up to the
bill because every step before the explicit rounding was exact.

**Why.** Exact rationals are standard in Scheme and Lisp [@r7rs2013] and in
computer algebra systems, and absent from most industrial languages, where
`1 / 3` silently becomes `0` or `0.333…`. Okkama's choice follows from the
categories: if integer division must not lose information, its result cannot
be an integer.

**Cost.** Numerators and denominators can grow: repeatedly adding fractions
with unrelated denominators makes them large, and arithmetic slows down with
them. Programs that iterate thousands of times over rational quantities should
round deliberately at known points, as the bill example does.

## 5.5 Floating point, kept finite

`float` is an IEEE 754 binary64 number [@ieee754] — the `double` of C and
Java — with one deliberate difference: an Okkama float is always *finite*. An
operation whose result would be infinite or not a number is a runtime failure
("Float value must contain a finite number"), not a special value that
spreads through later computations.

**Why floats at all.** Binary floating point is the right tool for
measurements: physics, geometry, statistics, signal processing, where inputs
are approximate anyway and speed matters. Hardware does it in one
instruction. Goldberg's survey explains its rules and its traps
[@goldberg1991]: `0.1 + 0.2` is `0.30000000000000004` because neither `0.1` nor
`0.2` is representable in binary; addition is not associative; subtracting
nearly equal numbers loses precision. Okkama keeps floats for the problems
that want them and makes them a separate category so they cannot leak into
counting and money by accident.

**Why finite.** IEEE 754 defines infinities and NaN (not-a-number) so that a
long computation can continue past an exceptional operation and the program
can check the result at the end. William Kahan, the standard's principal
architect, defends this design: stopping at the first exception is often
worse than producing ∞ or NaN and letting the program decide [@kahan1996].
Okkama takes the other side of this argument deliberately. NaN breaks
equality (NaN ≠ NaN), breaks ordering, and propagates silently into places
far from its cause; infinities turn into NaNs at the next subtraction. In a
language whose rules say that values are what they look like and failures are
reported where they happen, a value that is not equal to itself has no
place. A failure at the operation that overflowed points at the cause.

This is a trade-off, not a free win. Numerical code that relies on IEEE
special values — for example, using ∞ as an initial minimum — must be written
differently, and a single overflow stops the computation instead of letting
the program inspect a partial result. Such code can check magnitudes before
the operation; Chapter 27 discusses whether an explicit non-finite type should
exist.

**Literals.** A float literal has a fraction, an exponent or both: `3.14`,
`6.022e23`, `1.6e-19`, `2E+10`. An exponent always makes a `float` — the
exact categories have no scientific notation, because `1e3` as an `int` would
hide the difference between a count and a measurement. Literal checking rejects `1e400` rather than admitting an infinity,
and also rejects `1e-400`, a nonzero literal that would become `0.0`.
Arithmetic underflow may still produce a finite zero.

## 5.6 Bytes

`byte` is an octet, `0..255`: the unit of binary data — file contents,
network packets, encoded text. It is a separate category, not a small `int`:
`byte(256)` fails rather than wrapping, `byte(255.9)` is 255 (truncation, then
the range check), and `+`, `-`, `*` and `%` on bytes produce `int`, while `/`
produces `rat`. Binary data is
`@byte`, an immutable array of octets; Chapter 6 shows how text and bytes meet.

## 5.7 Conversions

Every conversion between categories is written. The table lists them.

| From → to | Spelling | Meaning |
|---|---|---|
| `int` → `float` | `x.float()` or `float(x)` | nearest binary64; may lose precision above 2⁵³ |
| `float` → `int` | `int(x)` or `x.int()` | truncation toward zero; the result must fit signed 64 bits |
| `int` → `rat` | `x.rat()` | exact |
| `rat` → `int` | `int(x)` or `x.int()` | truncation toward zero |
| `rat` → `float` | `x.float()` | the nearest binary64 to the exact fraction, rounded once, ties to even; past the largest float it fails |
| `float` → `rat` | `x.rat()` | the float's shortest decimal value, as a fraction (`0.125.rat()` is `1/8`) |
| number → `byte` | `byte(x)` | truncation, then a check of `0..255` |
| number → text | `x.string()` | canonical text: `1/3`, `0.30000000000000004`, `42` |

Two choices in the table deserve a word. `float.rat()` converts the float's
shortest decimal spelling, not its exact binary value: `0.1.rat()` is
`1/10`, not the 55-digit fraction that `0.1` really stores, because the
decimal is what the programmer wrote and meant. And float-to-text produces
the shortest string that reads back as the same float, so printing never
invents digits.

## 5.8 Numbers from text

Numbers that come from outside, a file, a form or a command line, arrive as
text. The standard library's `strings` reads them strictly:

{{example:05-parse}}

- **Asking for a type.** `Number(text)` holds the text and reads nothing until
  it is asked for a type: `int()`, `rat()`, `float()` or `byte()`. That way
  the same text can be read as different categories, and the choice is
  visible where it is made.
- **Bases.** `int(base)` reads bases 2 to 36. Base 0 reads the prefixes `0b`,
  `0o` and `0x`. Integers of any size are read exactly.
- **Fractions.** `float()` takes the nearest float, with an exponent too:
  whatever a float prints, `1e+20` included, is read back. `rat()` is exact
  and reads `5/4`, `1.25` and `3`.
- **Strictness.** Nothing is trimmed, a leading `+` is not accepted, and
  digit separators such as `1_000` are not either. `" 17"` is not a number:
  the space is in the text, and a program that wants to accept it trims it
  first, in code that says so.
- **Errors.** A text that is not a number of the asked type throws
  a `StringsError`: `not_int`, `not_float`, `not_rat` or `not_byte`, each
  carrying the exact source text. They are ordinary errors a caller catches
  (Chapter 10), unlike a division by zero, which is a bug.

This is the opposite of the forgiving parsers of many scripting languages,
which read the longest numeric prefix and ignore the rest. A forgiving parser
turns `"12 apples"` into 12 and a typo into a wrong value; a strict one turns
both into an error at the boundary, where the input can still be rejected.

## 5.9 Numbers in other languages

Every mainstream language answers the same five questions about numbers.
Their answers differ more than their syntax does:

| | Integer overflow | `int / int` | `%` sign follows | Float ∞ and NaN | Mixed `int` and `float` |
|---|---|---|---|---|---|
| C | undefined behaviour | truncates | dividend | yes | converted implicitly |
| Java | wraps | truncates | dividend | yes | converted implicitly |
| Go | wraps | truncates | dividend | yes | compile error |
| Rust | panics in debug, wraps in release | truncates | dividend | yes | compile error |
| Python | none (arbitrary size) | float (`//` floors) | divisor | yes | converted implicitly |
| Haskell | `Int` wraps, `Integer` none | not defined (`div` floors) | `mod`: divisor, `rem`: dividend | yes | compile error |
| Scheme | none (exact integers) | exact rational | `modulo`: divisor, `remainder`: dividend | `+inf.0`, `+nan.0` | exact becomes inexact |
| Okkama | none | exact `rat` | dividend | runtime failure | compile error |

Okkama is closest to Scheme in what its numbers are: exact integers and
rationals, with floats as a separate, approximate category [@r7rs2013]. It
is closest to Go, Rust and Haskell in refusing to mix categories silently.
And it differs from all of them in keeping floats finite (Section 5.5). The
remainder follows the dividend, as in C, Java, Go and Rust. That is the
remainder of truncating division, which is the division `int(a / b)` writes.

## 5.10 A worked example: drift and exact money

The choice between `rat` and `float` is easiest to see when both compute the
same thing.

{{example:05-drift}}

- **Ten dimes.** Adding `0.1` ten times in binary floating point gives
  `0.9999999999999999`, because one tenth has no finite binary expansion and
  every addition rounds. The same sum in `rat` is exactly `1`. Neither
  result is a bug: `float` is fast and approximate by definition, `rat` is
  exact by definition, and the program chose.
- **Comparing floats.** A `float` result is compared with a tolerance,
  `(x - 1.0).abs() < 1e-9`, never with `==`. An exact result needs no
  tolerance, which is why money, ratios and anything a person will check by
  hand belong in `rat` or `int`.
- **Interest.** Twelve months at one-twelfth of a percent are computed
  exactly in `rat` and converted to `float` once, for display:
  `1010.045960887182`. Rounding happens at the edge, where a person reads
  the number, not twelve times inside the computation.
- **Integers grow.** `(2).pow(70)` is the exact 22-digit integer; there is
  no overflow to guard against (§5.2).

The cost of exactness is speed and size: a long chain of `rat` operations
can grow large denominators, and a numerical simulation with millions of
steps belongs in `float`. The language makes the choice explicit in the
type, so it is made once, where the number is created, not discovered later
in a rounding difference.

## 5.11 What exactness costs, in digits

Section 5.4 warned that the numerators and denominators of rationals can
grow. The program below measures the growth and shows the two usual answers
to it: use `float` where the result does not need to be exact, and round at
the points the domain defines.

{{example:05-growth}}

- **Harmonic numbers.** H(n) is 1 + 1/2 + … + 1/n, and H(10) is already
  `7381/2520`. The denominator of H(n) divides the least common multiple of
  1 to n, a number that grows exponentially with n, so the digits grow in
  proportion to n: the text of the fraction roughly doubles each time n
  doubles, from 9 characters at n = 10 to 136 at n = 160, and every further
  addition works on longer numbers. Over the same range the `float` sum
  never strays more than 2·10⁻¹⁵ from the exact value. For a quantity like
  this, exactness buys nothing and costs a growing amount of work, so it
  belongs in a `float`.
- **Daily interest.** A deposit at 5% a year earns 1/7300 of its balance a
  day. Kept exact, a year of daily growth multiplies the principal by
  (1 + 1/7300)³⁶⁵, and the balance becomes a fraction of 2,820 characters,
  about 1,410 digits above the line and as many below it. A bank does not
  book that number. It rounds every day to a cent, by a rule written in its
  terms, and the `booked` action states that rule in one line: half up, to a
  hundredth (for a balance that is not negative, since `int` truncates
  toward zero). The booked balance is still a fraction of eight characters
  at the end of the year, and it differs from the exact one by about 17
  cents. That difference is the bank's rounding, by design, not an error.

This is the pattern Section 5.4 recommended for the bill: exact arithmetic
between the points where the domain rounds, and a written rounding rule at
each of them. It keeps the numbers small, and it makes the rounding
something a reviewer can read and a test can check. What Okkama does not
offer is the choice most languages make by default: rounding after every
operation, in binary, by a rule nobody wrote down.

## 5.12 Floating point in practice: cancellation and compensated sums

Section 5.10 showed that `0.1` added ten times is not `1.0`. Two effects
behind that line decide whether a numerical program can be trusted, and
both can be written around in a few lines [@goldberg1991; @higham2002].

{{example:05-kahan}}

- **Rounding errors accumulate.** Adding `0.1` a hundred thousand times
  gives `10000.000000018848`. Every addition rounds its result to 53
  significant bits, and the errors do not cancel, because `0.1` is a little
  more than one tenth in binary. The exact sum in `rat` is `10000`.
- **Compensation removes most of the drift.** Kahan's summation keeps a
  second number, the part of each addition that rounding threw away, and
  adds it back into the next one [@kahan1965]. In Okkama the pair is an
  object and each step a successor, `added(x)`. Its result here is `10000`
  to the last bit, at the price of four operations per element instead of
  one.
- **Subtraction cancels significant digits.** `1.0 + 1e-15 - 1.0` is
  `1.1102230246251565e-15`, 11% away from the true `1e-15`: the operands
  agreed in their leading digits, and what remained after the subtraction
  was rounding noise. The textbook formula for the small root of
  x² − 10⁸x + 1 subtracts two numbers that agree in all but their last
  digits and
  returns `7.450580596923828e-09` instead of about `1e-08`. The stable form
  computes the large root, which has no cancellation, and divides `c` by it.

None of this is particular to Okkama: the same program in any language with
IEEE 754 doubles prints the same numbers. What Okkama adds is the choice in
the type. A computation that must be exact is a `rat` and pays for it in
digits (Section 5.11); a computation that is a `float` is approximate by
declaration, and its accuracy is the program's job, with the old remedies:
compensated sums, formulas rearranged to avoid cancellation, and
comparisons with a tolerance.

## 5.13 Randomness is a capability

A random number is an effect: two calls with the same arguments give
different answers. In most languages it hides behind a global function, and
a test that wants to repeat a run must find and reset that hidden state.
Okkama's library makes it an object that a program receives, like a clock or
a file.

{{example:05-random}}

- **The source is passed in.** `Table` takes a `Randomizing` and never asks
  where it came from. In production it gets `SecureRandom()`, and in a test
  it gets `PcgRandom(seed: 2026)`. The code that rolls the dice is the same
  in both.
- **A seed repeats the sequence exactly.** Two tables built with seed 2026
  produce equal counts, and seed 7 produces others. The sequence is part of
  the library's published contract: the generator is PCG-XSH-RR 64/32
  [@oneill2014], with its constants and the order in which it consumes
  outputs written down, so a recorded test keeps its numbers across
  versions.
- **Ranges are half-open and unbiased.** `int(1, 7)` gives 1 to 6.
  Reducing a 32-bit output modulo 6 would favour the small values slightly,
  so the source draws again until a sample falls in an exact multiple of the
  range (rejection sampling). The counts above sit around the expected 600
  sevens and fall off symmetrically to the ends, as two dice should.
- **A secure source has no seed.** `SecureRandom` reads the operating
  system's cryptographic generator and offers no way to make it repeat. A
  token cannot be made predictable by a constructor argument passed by
  mistake.

Other languages put the same pieces in other places.

- **Python.** The module-level functions of `random` are "bound methods of
  a hidden instance" of a Mersenne Twister, shared by the whole program, and
  the documentation warns that they "should not be used for security
  purposes"; `secrets` is the other module [@pyrandom].
- **Go.** `math/rand` once behaved "as if `Seed(1)` is called at startup",
  so every run repeated the same numbers. Go 1.20 seeded it automatically,
  and Go 1.22's `math/rand/v2` made ChaCha8 the default behind its global
  functions [@cox2024rand].
- **Java.** `java.util.Random` is a 48-bit linear congruential generator, and
  `SecureRandom` is a separate class with the same interface, so it is easy
  to reach for the wrong one.
- **Rust.** The standard library has no generator at all; the `rand` crate
  supplies them, seeded or from the operating system.

Okkama's choice follows from the rule against module-level state (Section 19.6): a
generator the program can reach without being given it would be a global
variable with a mutable stream. The cost is one more constructor argument
for every object that draws numbers. What it buys is a test that repeats,
and a security boundary that is visible in the types: a function that takes
a `Randomizing` says that it draws, and only `SecureRandom` is safe for
tokens. The distributions of the library, `Choices(colors)` or
`Shuffles(deck, random)`, take the source last and use `SecureRandom()` when
it is left out: what is forgotten makes a program slower, never guessable.

## 5.14 Limits

- **No non-finite floats.** Code that relies on IEEE infinities and NaN must
  be restructured (Section 5.5).
- **Decimal arithmetic lives in the library.** The standard library's
  `Decimal`, used for JSON numbers, adds, subtracts and multiplies exactly
  and divides and rounds to a scale (issue #191). What an `int`
  does not answer itself, such as a greatest common divisor or a power with
  a limit on its size, is `Integer` of `math/integer` (issue #1828).
- **Elementary functions.** Besides `abs`, `sign`, `pow` and `sqrt`, a
  `float` has `floor`, `ceil`, `round` (half away from zero), `trunc`,
  `exp`, `ln`, `log2`, `log10`, `sin`, `cos`, `tan` and `atan2`, and `int`
  and `float` have `min`, `max` and `clamp` (issue #192). A result that is
  not finite, such as `0.0.ln()`, is an error, as for every float.

The first is a stance (Section 5.5). The other two were gaps the standard
library audit found, and 0.5.5 closed them.
