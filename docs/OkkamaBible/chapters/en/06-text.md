# Chapter 6. Text

Text looks like the simplest kind of data and is one of the hardest. A
programmer reading `"Привет".length()` expects one answer; a C programmer
counting bytes gets 12, a Java programmer counting UTF-16 units gets 6, a
Swift programmer counting what users see as characters also gets 6 — and for
`"👍🏽"` the same three programmers get 8, 4 and 1. Each answer is correct
for some definition of "length", and each language has chosen one definition
and let the others leak through its APIs. This chapter explains which
definition Okkama chose, why, and what that choice costs.

## 6.1 Three layers of text

Modern text has three layers, and most confusion about strings comes from
mixing them [@unicode16].

| Layer | Unit | Example: "é" written as e + combining accent |
|---|---|---|
| Bytes | an octet of an encoding | 3 bytes in UTF-8 (`65 CC 81`) |
| Code points | a Unicode scalar value | 2 code points (`U+0065 U+0301`) |
| Grapheme clusters | what a reader sees as one character | 1 cluster |

*Bytes* are what files and networks carry. Their meaning depends on an
encoding; the dominant one today is UTF-8, which encodes each code point in
one to four bytes and keeps ASCII unchanged [@rfc3629]. *Code points* are the
numbers the Unicode standard assigns to abstract characters — about 155,000 of
them in version 16.0. *Grapheme clusters* are sequences of code points that a
reader perceives as one character: a letter with combining accents, an emoji
with a skin-tone modifier, a flag made of two regional indicators. Their
boundaries are defined by rules that change between Unicode versions
[@uax29].

A language must pick one layer as the meaning of "a character of a string".

- **C, Go and Rust** index bytes. This is fast and honest about memory, but
  `s[0..3]` on non-ASCII text can cut a character in half, and Rust makes
  such slices a runtime panic.
- **Java, JavaScript and C#** index UTF-16 code units, an accident of history:
  they were designed when Unicode fitted in 16 bits. Characters outside the
  Basic Multilingual Plane, including most emoji, take two units, and
  `length` counts both.
- **Swift** indexes grapheme clusters. This matches what users see, but
  indexing is no longer a number — it is an opaque position that must be
  walked to — and the answer depends on the Unicode version of the runtime.
- **Python 3 and Okkama** index code points.

## 6.2 Okkama's choice: immutable code points

An Okkama `string` is an immutable sequence of Unicode scalar values. Its
`length()` is the number of code points; `slice(start, end)` takes code
points `start..end-1`; `split`, `replace` and the rest work on code points.
Strings are values: they are never modified, and two strings with the same
code points are equal.

{{example:06-text}}

The first line shows the difference between layers: six characters, twelve
bytes, because each Cyrillic letter takes two bytes in UTF-8. `slice(0, 3)`
gives the first three letters, never a broken byte sequence.

**Why code points.** They are the smallest unit that is stable — the same
text has the same code points in every encoding and every Unicode version —
and that cannot be cut into invalid pieces: every slice of a string is again
valid text. Bytes fail the second test, UTF-16 units fail both, and grapheme
clusters fail the first, because their rules change between versions. Code
points are not what a reader calls a character in every case, and
Section 6.8 shows the price; but they are the largest unit an operation can
rely on without consulting tables that change every year.

**Why immutable.** A string passed to another object keeps its code points. To assemble text piece by piece, use `TextBuffer` from `strings`: each `write` appends without copying all preceding text, and `string()` returns the finished immutable result [@gosling2023].

{{example:06-buffer}}

A `TextBuffer` is a `WritingText`, so it goes wherever text is written: a
report that prints to standard output in production prints into a buffer in
a test.

## 6.3 Writing strings

String literals are written in double quotes and support a small set of
escapes:

| Escape | Meaning |
|---|---|
| `\n`, `\r`, `\t` | newline, carriage return, tab |
| `\"`, `\\` | a quote, a backslash |
| `\u{H…}` | the Unicode scalar value with 1 to 6 hexadecimal digits, e.g. `\u{e9}` for é, `\u{1b}` for ESC |

An unknown escape or a lone backslash at the end is a lexical error, not a
literal backslash — a typo cannot silently change the text.

For text that contains quotes and backslashes — JSON, regular expressions,
Windows paths, SQL — Okkama has *raw* literals fenced by three backticks:

```typescript okkama
let document = ```{"name": "Ada", "path": "C:\new"}```;
```

Everything between the fences is kept exactly: no escapes, no interpolation,
no trimming of indentation. The first closing fence ends the literal, so a
raw literal cannot contain three backticks itself.

The operator `+` still takes two strings. For example, `"n = " + 1`
fails the type check. To put an expression directly in a message, use
interpolation.

### 6.3.1 Interpolated strings

In Okkama 0.13 a single backtick opens a string and another closes it.
Two backticks alone make an empty string. Newlines, spaces and indentation
stay in the result. The escapes of double-quoted strings work here too.
A backslash escapes a backtick. Write `{{` and `}}` for literal braces.
In double quotes, `"{id}"` still contains exactly four characters.

{{example:06-interpolation}}

The result is an ordinary `string`. The compiler reads a full expression
between braces in the surrounding scope. It recognises the format separator
only after that expression. In `{customer::Public::name:>12}`, the two
occurrences of `::` select a view and a field. Named arguments, map entries,
nested blocks and quoted braces work as they do outside the string.
Each expression and its conversion run once, left to right. If either fails,
evaluation stops before the next expression.

| Specification after the colon | Static type | Meaning |
|---|---|---|
| Omit the colon and specification | `string` or a value accepted by the `...string` tail of `Formatted` | Its text, using the value's own `string()` when needed |
| `<8`, `>8`, `^8` | Same as above | Pad with spaces on the right, on the left or on both sides |
| `06`, `x`, `06x` | `int` | Zero padding, lowercase hexadecimal, or both |
| `.2f`, `.2%` | `int`, `rat`, `float`, `Decimal` from `math/decimal` | Fixed point or a percentage, here with two fractional digits |

An alignment and width can precede `x`, `.2f` or `.2%`. The width is a
minimum of 1 to 10000 Unicode scalar values, including the sign and suffix.
Longer values stay whole. Centring puts the spare space on the right.
The minus sign comes before any zero padding. Precision is 0 to 100
fractional digits. Use decimal digits without leading zeroes in both
fields. In `06`, the first zero selects padding and the width is six.
The compiler rejects an empty substitution, an empty or unknown spec,
an out-of-range field or a type mismatch such as `{item:.2f}`.

The percentage form scales by 100 before rounding and adds `%`. Both
numeric forms round once to the nearest value, ties to even, and retain
trailing zeroes. A negative value keeps its sign even if it rounds to zero.
The exact decimal `2.665` prints as `2.66` and `2.675` as `2.68`.
The stored price remains unchanged. `Decimal` never passes through
`float`. A `rat` uses its exact ratio, a `float` its actual binary64 value.
If expanding a decimal exponent would append more than 10000 whole digits,
formatting fails at runtime. For a pattern that arrives as data, use
`Formatted` (§6.9).

## 6.4 What a string can do

The builtin actions of `string` cover measuring, cutting, searching,
trimming, case and repetition. Until 0.4.1 searching and case lived in the
standard library, which worked around their absence in about forty modules;
the most common ones are now builtins (issue #210).

| Action | Result | Note |
|---|---|---|
| `length()` | `int` | number of code points |
| `empty()` | `bool` | `length() == 0` |
| `slice(start, end)` | `string` | code points `start..end-1`; out-of-range indexes fail, never clamp |
| `split(separator)` | `@string` | literal separator; keeps empty fields; `""` splits into code points |
| `replace(target, replacement)` | `string` | every non-overlapping occurrence, left to right |
| `replace_first(target, replacement)` | `string` | the first occurrence |
| `trim()` | `string` | removes leading and trailing whitespace |
| `trim_start()`, `trim_end()` | `string` | removes it from one edge |
| `chomp()` | `string` | removes one trailing CRLF or LF; a lone CR stays |
| `contains(part)` | `bool` | literal search |
| `starts_with(part)`, `ends_with(part)` | `bool` | literal prefix and suffix |
| `find(part)`, `find_last(part)` | `Maybe<int>` | code point index of the first or last occurrence; `""` is found at the start, respectively the end |
| `lower()`, `upper()` | `string` | full Unicode case mapping, no locale: `"ß".upper()` is `"SS"` |
| `repeat(count)` | `string` | a negative count, or a result over 1 GiB, fails |
| `characters()` | `@char` | the code points, in one walk |
| `string()` | `string` | the string itself |
| `order(other)` | `Order` | code point order; `Order` comes from the std module `compare` |
| `less(other)`, `less_or_equal(other)` | `bool` | the same order: `order(other) == Order.less`, `!= Order.greater` (until 0.4.2 they compared lengths) |

Two design decisions recur in this table. Operations are *literal*: `split`,
`replace` and `contains` never interpret their argument as a regular
expression, so `"a.b".split(".")` splits on dots; a pattern is written as a
regex, `text =~ m/…/`, and cannot be taken for a string (section 6.11). And operations do not guess: a `slice` past the
end fails rather than returning a shorter string, because a caller who asked
for ten characters and silently got seven has a bug that will surface far
away; a search that finds nothing says so with `Maybe.none`, not with `-1`.

Case conversion is the one place where "no guessing" needs a qualification.
`lower()` and `upper()` apply the default case mapping of Unicode 18.0, which is the
same everywhere and needs no locale — but Turkish, Azeri and Lithuanian have
their own rules (in Turkish, `"I".lower()` should be the dotless `"ı"`). Those
rules live in the library, where the locale is an argument the reader can see:
`LocaleCase("tr").upper("istanbul")` from `locale/case` is `"İSTANBUL"`, and its `title()` capitalises words (issue #261).
The builtins stay locale-free, so `"I".lower()` is `"i"` on every machine.

## 6.5 Equality and normalisation

Two strings are equal when they contain the same code points. That is not
always what a reader means. "é" can be written as one code point (U+00E9) or
as "e" followed by a combining acute accent (U+0065 U+0301); both look the
same, and the example above shows that Okkama — like Python, Java and Rust —
considers them different strings until they are *normalised*.

Unicode defines four normalisation forms [@uax15]. NFC composes sequences
into precomposed characters where possible; NFD decomposes them; NFKC and
NFKD additionally replace *compatibility* characters — ligatures such as "ﬃ",
full-width letters, superscripts — by their plain equivalents. The standard
library's `unicode` implements all four for Unicode 18.0.0.

Okkama does not normalise implicitly, and the reason is the razor once more.
Implicit normalisation would make equality depend on tables that change with
Unicode versions, would make `length()` of a string differ from the length of
the text it was built from, and would hide a decision that belongs to the
program: an identifier comparison wants NFKC, a text editor wants to keep what
the user typed. The rule is: normalise at the boundary where text enters the
program, in the form the program needs, and compare normalised strings
afterwards — the same "parse, don't validate" principle as for numbers
[@king2019].

## 6.6 Text and bytes

Text crosses into bytes only through explicit encoders and decoders, and only
there:

```typescript okkama
let bytes is @byte = Utf8Encoded(word).bytes();
let back is string = Utf8Decoded(bytes).string();
```

`encoding/utf` provides UTF-8, UTF-16 and UTF-32 (the last two big-endian
unless the program says otherwise — serialised data never inherits the
machine's order), and `encoding/charset` provides ASCII, Latin-1 and any of
them by name, for text that arrives with a label: `Charset("iso-8859-1")`.
By name it also knows the older alphabets of one byte, such as
`windows-1251`, `KOI8-R` and `ISO-8859-2`, which mail and old files still use.
Decoding is *strict*: invalid input is an error naming the offset, never a
silent U+FFFD replacement character. A program that wants replacement — a log
viewer, for example — asks for it: `Utf8Decoded(bytes).lenient()`.

This separation is the lesson of two decades of encoding bugs. Python 2 let
byte strings and text mix implicitly, and code worked until it met its first
non-ASCII user; Python 3 separated them at the cost of a famously painful
migration. Okkama starts on the far side of that migration: there is no
implicit conversion in either direction, and a function's signature says
whether it takes text (`string`) or data (`@byte`).

## 6.7 Characters

`char` is a single code point, written in single quotes: `'x'`, `'Ж'`,
`'\u{1F44D}'`. A `char` literal must contain exactly one code point after
escapes, so `'é'` written with a combining accent is rejected. Characters
compare with `==` and have `order(other)`, by code point; unlike strings they
have no `less`, and no character has `<`.

A `char` converts in both directions: `letter.code()` is its code point as an
`int`, `letter.string()` (or `string(letter)`) its text, and `char(1046)`
makes one from a code point — a number that is not a Unicode scalar value
(above `0x10FFFF`, or a surrogate) is a runtime error, not a replacement
character. `text.characters()` takes a string apart into its `@char`, so a
loop over the characters of a string is `for text.characters() -> letter`.

Until 0.4.1 none of this existed: a `char` could be written and compared and
nothing else, and code — the standard library included — worked with
one-character strings (issue #231). The razor had left two half-entities
where one whole one would do; the cure was to finish the entity rather than
to remove it, because a code point and a one-code-point string are different
things — one is a number with a name, the other a sequence.

## 6.8 What text costs

Code-point indexing has a cost: code points have different byte lengths in
UTF-8, so a position counted in code points is not a byte offset, and
reaching an arbitrary one may need a walk through the text before it. One
pass over a string is linear; a loop that indexes from the start at every
step walks the same text again each time.

`characters()` walks a string once and returns its code points. Use it when a loop needs characters rather than positions.

The standard library audit of November 2026 found the same pattern —
character-by-character slicing — in about forty modules, from MIME header
parsing to template compilation, and filed an issue for each hot one. It is
the best example in this book of a cost that a design choice moved from the
language to its users, and of why the choice has to be paid for with the
right operation. Version 0.6.2 paid it: about two hundred such sites now call
`contains`, `starts_with`, `ends_with` and `find` (issue #260). The slicing
that remains is a parser's cursor moving through its input, which is what
slicing is for.

## 6.9 Laying out text

When the pattern comes from a file or a caller, `Formatted` from `strings` fills
its slots at runtime. The objects in `text` shape the result into
paragraphs.

{{example:06-layout}}

- **`Formatted(pattern, values...)`** fills each `{}` slot, left to right,
  with the next value's own `string()`. Other braces are literal, so `{x}`
  stays `{x}`. A pattern whose slots do not match its values is the error
  `StringsError.wrong_places`, with both counts, not a blank or a leftover `{}`.
- **`Wrapped(text, width)`** lays the words out anew in lines no wider than
  `width`, and keeps the empty line between two paragraphs. A word is never
  split; one longer than the width keeps a line of its own. `lines()` gives
  the lines one by one.
- **`Indented(text, prefix)`** puts the prefix, four spaces if none is given,
  before every line that is not blank and keeps the line endings;
  **`Dedented(text)`** removes the longest spaces-and-tabs prefix that every
  non-blank line shares.
- **`Shortened(text, width)`** puts the text on one line and keeps as many
  whole words as fit together with `…`, or with another `ellipsis`. A first
  word that has no room is divided, so a title without spaces is cut too.

A no-break space is part of its word: `10\u{a0}000` is never broken.

Widths count code points, consistently with `length()`: a width of 36 is 36
Unicode scalar values, which is what a terminal shows for text without wide
or combining characters, and an honest approximation otherwise. Each object
is a value, so a layout is built by nesting — `Indented(Wrapped(body,
36).string(), "  ")` — rather than by calling a chain of
methods on a mutable buffer.

## 6.10 A worked example: a slug from a title

A *slug* is the part of a web address made from a title: `creme-brulee` for
"Crème brûlée". Making one touches every layer of this chapter, and every
step is a decision that the program states.

{{example:06-slug}}

- **Case first.** `lower()` applies the Unicode default case mapping
  (Section 6.4). It needs no locale and gives the same result everywhere.
- **Spelling rules are explicit.** The German sharp s has no decomposition,
  so no Unicode normalisation form turns `ß` into `ss` (case folding can). The slug does it with a
  literal `replace`, and the comment says why. German readers would also
  expect `ä` to become `ae`; this slug does not do that, and a program for
  German titles would add one more `replace` in the same place.
- **Decompose, then drop the marks.** NFKD splits `è` into `e` and a
  combining grave accent, and it folds the ligature `ﬁ` into `f` and `i`
  (Section 6.5). The combining marks are recognised by their Unicode general
  category, *nonspacing mark*, through `unicode`, and removed.
  Nothing here guesses: the tables are Unicode's own, 18.0.0 for the
  decomposition and 17.0.0 for the categories.
- **Everything else separates words.** ASCII letters and digits are kept,
  and any other character becomes a space. `split(" ")` keeps the empty
  fields between repeated spaces (Section 6.4), so `filter` drops them
  before `join("-")`.
- **The edge is visible.** A title in a script without a Latin
  decomposition, such as `日本語`, gives an empty slug. Transliteration from
  Japanese to Latin letters is a separate problem with its own conventions,
  and a real program would fall back to an identifier. The example prints
  `[]` rather than hiding the case.

None of these steps is hidden in the string type or in a default of the
library. When the slug comes out wrong for some title, the missing rule is
missing from the program text, where a reader can find it and add it.

## 6.11 Patterns without catastrophe

Section 6.4 kept patterns out of the string's actions: `split(".")` splits on
dots. A pattern has its own notation, taken from Perl, and the first letter
says what is done with it: `m/…/` looks for a match, `s/…/…/` replaces and
`qr/…/` is the regex itself, a value.

{{example:06-patterns}}

- **The pattern decides the type of a match.** Without groups
  `text =~ m/…/` is a `bool`, and `!~` is its opposite. One group without a
  name makes it the text of that group, a `Maybe<string>`, so the case where nothing
  matched is handled where it arises. With named groups it is a `bool`, and
  the names become variables.
- **A group is visible only where the match is certain:** in the branch of
  the `if`, to the right of the match in `&&`, after `confirm`, in the guard
  and the body of a regex case. There is no
  `$1` that keeps its value from some earlier match, the oldest trap of
  Perl's regexes. A group that may take no part in a match,
  `(?<rest>.*)?`, is a `Maybe<string>`.
- **A match case may be a regex.** In a `match` over a string,
  `case m{^/users/(?<id>\d+)$} if id != "0": …` is tried in order with the
  other cases. The subject, evaluated once, is searched as `=~` searches:
  `m/world/` finds `"hello world"`, and a whole-text match writes its
  anchors, `m/^world$/`. A hit binds the named groups for the guard and the
  body; a false guard goes on to the next case, with no second search. The
  regex is the whole pattern of its case, binds named groups only and takes
  no `g`. It proves no coverage, even `m/.*/`, so a match that gives a value
  still ends with `case _`.
- **Substitution returns a new string**, as every action of an immutable
  string does. `$1`, `${name}` and `$0` stand for groups in the replacement
  only, and a group that the pattern does not have is a compile-time error.
- **Every match is a loop.** With the flag `g`,
  `for text =~ m/\d+/g -> found` walks the matches one by one, and `found`
  knows its text, its groups and its place.
- **A malformed pattern does not compile.** Only a pattern that arrives as
  data, `Regex(expression)`, can be wrong while the program runs. It is then
  a typed error with a position: the missing `)` is reported at offset 13,
  the end of the expression, counted in code points like everything else in
  this chapter.
- **`(?:a+)+$` is an ordinary pattern here.** It is matched in time linear in
  the text, like every other pattern of the dialect. That line is the reason
  for the dialect.

Regexes are easy to get wrong, so an error message shows the text to write
instead, made from the program's own pattern. An editor offers it as a quick
fix.

{{example:06-regex-rejected}}

The flags are `i` (ignore case), `m` (`^` and `$` at every line), `s` (`.`
matches a line break), `x` (spaces and comments inside the pattern), `a`
(ASCII classes) and `g` (every match). When a pattern is full of slashes,
braces serve better: `m{^/usr/(\w+)}`.

Regular expressions began as mathematics. Kleene described the "regular
events" a finite automaton can recognise [@kleene1956]. Thompson turned the
notation into a search command for the QED editor, and his algorithm
compiles a pattern into a nondeterministic automaton and runs every state
at once, in time linear in the text [@thompson1968]. The tools that came
later, Perl first and then the libraries of Java, Python, Ruby and
JavaScript, chose backtracking instead: they try one alternative, and on
failure go back and try the next. Backtracking makes backreferences and
lookaround easy. It also makes some patterns take exponential time. Russ
Cox measured a 29-character input that took Perl over sixty seconds and a
Thompson automaton about twenty microseconds [@cox2007].

The pattern in the example is the textbook case. A backtracking matcher
tries every way of dividing the `a`s between the inner and the outer `+`
before it gives up at the `b`, so each further `a` doubles its work, and
the example's forty are out of its reach. The failure has a CWE number,
CWE-1333, Inefficient Regular Expression Complexity [@cwe], and a history
of outages.

- **Stack Overflow, July 2016.** A post with about 20,000 whitespace
  characters in a row met a pattern that trimmed trailing whitespace. Its
  backtracking was only quadratic, but quadratic in 20,000 took the site
  down for 34 minutes. The fix replaced the pattern with a substring
  function [@stackexchange2016].
- **Cloudflare, July 2019.** One firewall rule containing `.*(?:.*=.*)` put
  the CPUs that serve HTTP at nearly 100% across the network for 27
  minutes. The remedy announced afterwards was a move to RE2 or Rust's
  `regex`, two engines with a linear-time guarantee [@cloudflare2019].

Okkama's dialect makes the same choice those engines made. It has
literals, classes, groups, alternation, word boundaries and the usual
quantifiers, greedy and lazy, and it finds the same match as Perl: the
leftmost one, and among those the first in the order the pattern tries them.
It has no backreferences, lookaround, conditionals or recursion, so every
pattern runs in linear time. Its classes know
Unicode: `\p{L}+` matches a run of letters from any script, `\p{Script=Greek}` a Greek
letter, and `\P{…}` the opposite. Its limits are explicit, typed failures:
4,096 code points of expression, 256 nested groups, 1,024 captures and
16,384 states. Its classes are those of Unicode
17.0, and `i` pairs the letters that `upper()` and `lower()` pair, by Unicode 18.0. A program that needs a
backreference names both groups and compares them: `first == second`. The cost of that
is a few lines. The cost of a catastrophic pattern is an outage.

## 6.12 Limits

- **Text assembly.** Extending a chain with `text + piece` costs the appended text rather than a copy of everything so far. A `TextBuffer` makes the intention to build one result explicit.
- **Case conversion in the builtins has no locale.** `lower()` and `upper()`
  follow the Unicode default; Turkish, Azeri and Lithuanian rules are a
  library call, `LocaleCase` (issue #261).
