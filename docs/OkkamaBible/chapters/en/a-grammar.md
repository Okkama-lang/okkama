# Appendices

# Appendix A. Grammar

This appendix gives the syntax that the parser of this release accepts, written in EBNF:
`=` defines a production, `|` separates alternatives, `[ … ]` is optional,
`{ … }` repeats zero or more times, and `"…"` is a terminal. Names in
CAPITALS are lexical tokens (A.1). A program that matches the grammar can still
be rejected by the checker. The chapters give those rules; where the parser
accepts a form the checker always refuses, a note says so.

## A.1 Lexical structure

**Source text and whitespace.** Spaces, tabs, CR and LF separate tokens.
Outside literals and comments only ASCII is allowed; any other character is a
lexical error.

```text
line_comment  = "//" { any character except LF } ;
block_comment = "/*" { any character } "*/" ;      (* does not nest: the first "*/" closes it *)
```

**Words.** Identifiers and keywords share one shape. The parser enforces
case by position, with three classes.

```text
WORD       = ( letter | "_" ) { letter | digit | "_" } ;   (* ASCII only *)
LOWER_NAME = ( "a"…"z" | "_" ) { letter | digit | "_" } ;  (* fields, parameters, actions, enum cases, aliases, module segments *)
TYPE_NAME  = "A"…"Z" { letter | digit | "_" } ;            (* objects, roles, enums, type parameters, constructors *)
BINDING    = WORD that is not a keyword ;                  (* let, for, catch, const, rebind, view and view-field names: any case *)
```

A standalone `_` cannot name a binding or parameter; `_name` and wildcard/remainder patterns remain valid.

- A member name after `.` and an action name may be a keyword: `test.ok()`,
  `xs.last()`, an action named `has(…)` or `is(…)`. A removed word may not.
- An action may not be named `with` or start with `with_`. The parser refuses
  such a name both in a declaration and after `.`.
- `<` after a type name opens type arguments only when the name contains a
  lower-case letter (`List<int>`) and what follows parses as type arguments
  closed by `>`. Otherwise `<` compares: `LIMIT < x`, and also
  `let Count = 2; Count < 3`. The first `>` of a shift does not close them:
  `Count < a >> 2` is `Count < (a >> 2)`.

**Keywords.** These words cannot be used as names (except in the member and
action positions above):

```text
as async await case catch confirm const defer destroy does else enum
false fake for has if import is last let loop match module native
next object panic return role self spawn take test throw true try
```

**Contextual words** are ordinary identifiers that mean something only in one
position:

| Word | Meaning |
|---|---|
| `hidden` | before `object`, `role`, `enum` or `const` at module scope; before an action in an object |
| `shows` | starts a view declaration when another identifier follows |
| `once` | only directly before `let` |
| `void` | result marker after `is` |
| `main` | the only action allowed at module scope |
| `_` | the remainder case in `case _` |

Words from other languages get a dedicated message instead of a generic one:
`class`, `struct`, `interface`, `trait` and `protocol` before a type name;
`extends`, `inherits` and `implements` after an object header; `static` and
`view` in an object; `while`, `until` and `do` as statements; `x += 1`, `x++`
and `x--`.

**Reserved (removed) syntax.** The lexer still recognises these spellings, and
the parser rejects every one of them with a message:

| Spelling | Message |
|---|---|
| `null`, `nil`, `none` | Null/none/nil values are not part of Okkama v1.0 syntax. |
| `isa`, `super` | Inheritance is not part of Okkama v1.0 syntax. |
| `abstract`, `protected`, `with`, `finally` | "…" is reserved and not part of Okkama v1.0 syntax. (`finally` after a `try`: finally is not supported.) |
| `?` | Single ? is not supported; use Maybe<T> or Presence<T> for optional types. |
| `??` | ?? / !! selection was removed; use a match with compact cases… |
| `?.` | Optional chaining is not part of Okkama v1.0 syntax. |
| `**` | Exponent operator is not part of Okkama v1.0 syntax. |

`none` is still accepted as a member name (an enum case or a field), so `Maybe.none` works. In a binding
position (a parameter, `let`, `for`, `catch`, a closure binding, a rebind) it is refused with the message above.

**Literals.**

```text
INT       = DIGITS                                       (* decimal, unbounded *)
          | ( "0x" | "0X" ) HEX { HEX | "_" }            (* "_" only between digits *)
          | ( "0b" | "0B" ) BIN { BIN | "_" } ;          (* exact, unbounded, like decimal *)
DIGITS    = digit { digit | "_" } ;                      (* "_" only between two digits *)
FLOAT     = DIGITS "." DIGITS [ EXPONENT ]
          | DIGITS EXPONENT ;                            (* 1e5, 1.5E-3, 2e+10; no ".5", no "1." *)
EXPONENT  = ( "e" | "E" ) [ "+" | "-" ] DIGITS ;
STRING    = '"' { char | ESCAPE } '"'                    (* may span lines; newlines kept *)
          | "```" { any character } "```"                (* raw: no escapes, CR kept; first ``` closes *)
          | "endl" ;                                     (* exactly "\n" *)
CHAR      = "'" ( char | ESCAPE ) "'" ;                  (* exactly one character, no newline *)
ESCAPE    = "\n" | "\r" | "\t" | "\\" | '\"' (string) | "\'" (char)
          | "\u{" HEX [HEX] [HEX] [HEX] [HEX] [HEX] "}" ;  (* a Unicode scalar value *)
BOOL      = "true" | "false" ;
REGEX      = "qr" DELIMITED { FLAG } ;                   (* a Regex value *)
MATCH      = "m" DELIMITED { FLAG } ;                    (* only after =~ or !~, or right after "case" *)
SUBSTITUTE = "s" ( "/" PATTERN "/" REPLACEMENT "/"
                 | "{" PATTERN "}" "{" REPLACEMENT "}" ) { FLAG } ;   (* only after =~ *)
DELIMITED  = "/" PATTERN "/"                            (* a / inside is \/; line breaks only with the flag x *)
           | "{" PATTERN "}" ;                          (* balanced; a lone brace is \{ or \} *)
FLAG       = "i" | "m" | "s" | "x" | "a" | "g" ;        (* "g": m, s *)
WORDS      = "qw" ( "/" { char } "/" | "{" { char } "}" ) ;  (* an @string of the words, split at compile time *)
```

There are no octal literals (`0o17` is the lexical error "octal literals are not supported", #968) and no `\0` escape. Writing `1.` leaves the dot for
member access, which is why `1..3` is a range.

**Operators and punctuation.** Operators are matched by longest match.

```text
+  -  *  /  %  &  &&  |  ||  ^  ~  !  <<  >>  >>>
==  !=  <  <=  >  >=  <-  =  ->  =~  !~
.  ..  ..=  ...  ,  ;  :  ::  @  #
(  )  {  }  [  ]
```

When the type parser closes generic arguments, it splits `>>`, `>>>` and `>=`,
so `Box<Box<int>>` parses. `#` appears only to report the removed action
directives.

## A.2 Modules and declarations

```text
program     = module_decl { import_decl } { module_item } EOF ;
module_decl = "module" LOWER_NAME { "/" LOWER_NAME } [ version ] ";" ;
version     = "v" INT "." INT "." INT ;                  (* written v1.2.3 *)
import_decl = "import" STRING [ "as" LOWER_NAME ] [ "take" name { "," name } ] ";" ;
```

A module segment may be a keyword-shaped lower-case word (`module test/more`).
In an import path `*` stands only as the whole last part, after a folder:
`"io/*"` (#1534). `"./*"` and `"../*"` need `as` or `take`: they give no name
for a namespace.
Imports must come before the first declaration ("Imports must appear before
module declarations."). A standard-library path such as
`std.io.stdout.Stdout()` is an ordinary expression (A.4), not an import form.

```text
module_item = [ "hidden" ] ( object_decl | role_decl | enum_decl | const_decl )
            | external_view
            | test_decl
            | native_decl
            | main_decl ;
const_decl  = "const" BINDING [ "is" type ] "=" expression ";" ;
main_decl   = [ "async" ] "main" "(" ")" "is" result block ;
```

The only action allowed at module scope is `main`, and it takes no parameters:
"Only main() may be declared at module scope.", "main() cannot declare
parameters." (rejected by the checker: a result other than `int`, "The module
entry point must be declared `main() is int`."). A module without `main`
checks as a library, and `okkama run` refuses it before anything runs:
"Program requires main() declaration" (#1436).

### Objects

```text
object_decl   = "object" TYPE_NAME [ generic_params ] [ "does" type { "," type } ] object_body ;
object_body   = "{" { object_member } "}" ;
delegation_group = "by" LOWER_NAME "{" delegated { delegated } "}" ;
delegated = [ "hidden" ] [ "async" ] LOWER_NAME parameter_list "is" result ";" ;
object_member = delegation_group | has_decl | constructor | action_decl | "hidden" action_decl
              | view_decl | destroy_decl | test_decl ;
has_decl      = "has" LOWER_NAME { "," LOWER_NAME } [ "is" type ] [ "=" expression ] ";" ;
destroy_decl  = [ "async" ] "destroy" block ;
```

- An object header takes no parameters: "Object headers do not accept
  parameters in v1.0."
- `hidden` may stand only before an action. Before a constructor, a field, a
  view, `destroy` or a test it is a syntax error. `hidden(` is an action named
  `hidden`, and `has(` is an action named `has`.
- A field without a type takes it from its initializer, at compile time:
  `has x = 1;` is `has x is int = 1;`. With neither a type nor an initializer
  (`has x;`) the checker asks for the type, and an initializer that settles
  no type (`[]`, `[:]`) needs it written.

```text
constructor = TYPE_NAME parameter_list block                      (* full *)
            | TYPE_NAME "(" ")" ";"                               (* zero-field shorthand *)
            | TYPE_NAME "(" ":" LOWER_NAME { "," ":" LOWER_NAME } [ "," ] ")" ( ";" | block ) ;
```

The constructor's name must match the object: "Constructor name must match
enclosing object." A shorthand cannot mix `:field` entries with typed
parameters. `Name() {}` and `Name();` are different forms. Full constructors
take parameter defaults like actions. Constructors and actions share one
overload identity, the name, the parameter count, the parameter types and the
variadic shape; a shorthand's types are those of its fields (§12.5, §13.3).

The six system type names `Error`, `Maybe`, `Presence`, `Future`,
`NativeFailure` and `Cancelled` cannot name an object, a role, an enum, a
native object or a type parameter: `"Maybe" is the name of a system enum`.
They remain free as binding names.

```text
action_decl    = [ "async" ] LOWER_NAME parameter_list "is" result
                 ( block | "by" LOWER_NAME ";" ) ;   (* by: an object action only *)
result         = "void" | "^" type | type ;
parameter_list = "(" [ param_group { "," param_group } [ "," ] ] ")" ;
param_group    = LOWER_NAME { "," LOWER_NAME } "is" type [ "=" expression ]
                                                   (* names share one type; the default is the last name's *)
               | parameter ;
parameter      = LOWER_NAME "is" [ "..." ] type [ "=" expression ] ;
```

- The result is mandatory: "Action requires an explicit result: "is <type>"
  or "is void"."
- `is ^T` declares a successor action.
- One variadic parameter is allowed, and it must be last. A variadic
  parameter cannot have a default, and a group of names cannot be variadic.
- In a group, only the last name takes the default: in `f(x, y is int = 5)`,
  `x` is required.
- Defaults are rejected by the checker in role signatures, enum payloads,
  natives (syntax error), and actions with a variadic parameter.

### Views

```text
view_decl     = "shows" BINDING "{" { view_field } "}" ;               (* inside an object *)
external_view = "shows" name "::" BINDING "{" { view_field } "}" ;     (* at module scope *)
view_field    = BINDING "is" type block ;                           (* no "^", no parameters *)
```

Inside an external view, `Owner::field` reads a private field of the owner.

### Roles, fakes and enums

```text
role_decl   = "role" TYPE_NAME [ generic_params ] "{" { role_member } "}" ;
role_member = signature | fake_decl | test_decl ;
signature   = [ "async" ] LOWER_NAME parameter_list "is" result ";" ;
fake_decl   = "fake" object_body ;
```

Role type parameters cannot have bounds: "Generic bounds are currently
supported only on object declarations." A view in a role or a fake is an
error. A fake body uses the object-member grammar without the
constructor-name check.

```text
enum_decl = "enum" TYPE_NAME [ generic_params ] [ "is" TYPE_NAME ] "="
            "(" [ enum_case { "," enum_case } [ "," ] ] ")" ";" ;
enum_case = LOWER_NAME [ parameter_list ] ;                        (* payload fields *)
```

- Enum type parameters cannot have bounds (syntax error).
- An upper-case case name is a syntax error: "Expect enum case name."
- An enum with no cases, `enum E = ();`, parses, and the checker rejects it:
  "Enum "E" has no cases; an enum needs at least one" (#966).
- `is Error` makes an error enum (rejected by the checker: type parameters on
  an error enum, and any role other than `Error`).

### Tests and natives

```text
test_decl   = [ "async" ] "test" STRING block ;
native_decl = "native" "object" TYPE_NAME ";"
            | "native" [ "async" ] LOWER_NAME parameter_list "is" result ";" ;
```

- A test may stand at module scope, in an object or in a role.
- In production parsing (`okkama ast --mode production`), test bodies are
  skipped as balanced braces; a fake's body is parsed, as it is code of
  every build.
- Natives are allowed only at module scope. They take no defaults, no
  variadic parameter and no body, and a native object takes no type
  parameters.

### Generic parameters

```text
generic_params = "<" type_param { "," type_param } [ "," ] ">" ;
type_param     = TYPE_NAME [ ":" type ] ;                          (* bound: objects only *)
```

A parameter may not repeat or shadow the declaration's own name.

## A.3 Statements

```text
block     = "{" { statement } "}" ;
statement = let_stmt | view_bindings | once_let | rebind | self_bind | successor_bind
          | if_stmt | match_stmt | for_stmt | loop_stmt | try_stmt
          | next_stmt | last_stmt | return_stmt | throw_stmt
          | defer_stmt | confirm_stmt | stub_stmt | block | expr_stmt ;
```

The final statement of a block may omit its `;` when it is an expression
statement, a compact `if` or a stub `...`. `if`, `match`, `loop` and `try` statements take
one optional `;`.

```text
let_stmt       = "let" BINDING [ "is" type ] "=" expression [ "else" let_exit ] ";" ;
view_bindings   = "let" "(" view_binding { "," view_binding } [ "," ] ")" "=" expression ";" ;
view_binding    = ":" BINDING [ "as" BINDING ] ;
let_exit       = "next" | "last" [ expression ] | "return" [ expression ] ;   (* checker: the value is a Maybe, or an index or key read *)
once_let       = "once" let_stmt ;                  (* checker: only at top level of an object's action *)
rebind         = BINDING "=" expression [ "if" expression ] ";" ;       (* local rebind, or constructor field bind: the names a binding takes *)
self_bind      = "self" "." LOWER_NAME "=" expression [ "if" expression ] ";" ;     (* checker: constructors only *)
successor_bind = "^" LOWER_NAME ( "=" | "+=" | "-=" | "*=" ) expression [ "if" expression ] ";" ;            (* checker: successor actions only *)
```

`other.field = value;` is a syntax error: "Only "self.field" may be assigned;
object fields are not mutable." A local's name may be upper-case (`let X = 1;`).

```text
if_stmt     = "if" [ "let" BINDING "=" ] expression block [ "else" ( if_stmt | block ) ]   (* "let": the source is a Maybe *)
            | compact_if ;                          (* compact form is an expression statement *)
compact_if  = "if" expression ":" expression "else" ":" expression ;
```

The two forms do not mix: `if c: a else { … }` and `if c { … } else: b` are
errors. A compact branch is one expression, never a block. A fallback inside a
branch needs parentheses: `if c: (x else y) else: z`.

```text
match_stmt = "match" expression "{" { match_arm } [ else_arm ] "}" ;
match_arm  = "case" ( pattern { "," pattern } | MATCH ) [ "if" expression ] case_body ;   (* "if": a guard; MATCH: alone, over a string subject *)
else_arm   = "case" "_" case_body | "else" block ;
case_body  = block | ":" [ "throw" ] expression ";" ;
pattern    = array_pattern | expression | interval ;     (* a value, "_", Enum.case, or Enum.case(subpattern, …); ".case" for Enum.case at any depth *)
array_pattern = "[" [ array_item { "," array_item } [ "," ] ] "]" ;
array_item = pattern | ( name | "_" ) "..." ;   (* at most one rest per array level; names bind in fixed positions *)
interval   = expression ( ".." | "..=" ) expression | ( ".." | "..=" ) expression | expression ".." ;   (* #1603 *)
```

- `case _` and `else` both name the remainder. A match has at most one of
  them, and it comes after every case: "Match else branch must come after
  every case."
- `else` always takes a block; `else:` is a syntax error.
- `if` after the patterns is a guard (§16.3, #1242): the case is taken only
  when it holds. One guard covers every pattern of its case, it cannot
  `await`, and a guarded case never counts toward exhaustiveness.
  `case _ if c` is a guarded case, not the remainder.
- Direct brackets denote an array pattern (§9.4, #1601), including inside
  a variant payload; they never denote an array value comparison. Other
  patterns are parsed as expressions. The checker accepts values, `_`, and
  variant patterns whose fields are names, `_`, literals (integers, also
  negative and `0x`/`0b` ones, strings, chars and bools), payload-free enum
  cases or variant patterns, up to the parser's nesting limit (#1241). Inside a variant payload pattern, a float literal is rejected, and
  a constant's name cannot be rebound. At the top level, floats and constants
  may be value patterns: they compare with `==`.
- An interval (#1603) matches an `int`, a `char` or a `byte`, at the top level
  or in a payload field: `a..b`, `a..=b`, `..b`, `..=b` and `a..`
  (Section 9.4). Its bounds are constants of the subject's type. The forms with
  one bound exist only in a case pattern. A bare `..` is refused: "An interval
  needs at least one bound: `..b`, `..=b` or `a..`; for any value write `_`."
  So is `a..=` without its last value, and so is a chain such as `1..2..3`.
  An `if` right after `a..` starts the guard, so an `if` expression as the
  upper bound of a range value is written in parentheses: `case 0..(if c: 5 else: 9):`.
  Over a subject of any other type a closed range is a range value, compared
  with `==`.

```text
for_stmt    = "for" [ "await" ] source "->" for_binding { "," for_binding } [ "if" expression ] block ;
for_binding = BINDING ;                            (* one name *)
loop_stmt   = "loop" block ;
next_stmt   = "next" [ "if" expression ] ";" ;     (* never a value *)
last_stmt   = "last" [ expression ] [ "if" expression ] ";" ;
```

- An arrow at the top level of the `for` source belongs to the `for`, so a
  functional call used as the source needs parentheses.
- A `for` without a source is an error: use `loop`.
- A binding is one name. `x[64]` is a syntax error: batching belongs to the
  source (a source that does `Batching<T>` returns `@T` batches; `for` binds
  one element of type `T` per iteration).

```text
return_stmt  = "return" [ expression ] [ "if" expression ] ";" ;
throw_stmt   = "throw" [ expression ] [ "if" expression ] ";" ;   (* bare: rethrow *)
defer_stmt   = "defer" expression ";" ;                           (* an expression, not a block *)
confirm_stmt = "confirm" expression [ "else" ( "throw" expression | "panic" expression ) ] ";" ;
stub_stmt    = "..." ";" ;                                        (* code not written yet, §10.4 *)
expr_stmt    = expression [ "if" expression ] ";" ;
```

- Right after `return`, `throw` or `last`, `if c;` is the bare form with a
  condition, while `if c { … } else { … }` is a value.
- In a `confirm` condition, an index's `else` belongs to the `confirm`; in
  `(xs[i] else 0)` it is a fallback.
- `panic;` is a syntax error: use `throw;`.
- `...` is a statement only: `let x = ...;` and `f(...)` are syntax errors.

```text
try_stmt     = "try" block catch_clause { catch_clause } ;
catch_clause = "catch" BINDING "is" type { "," type } block
             | "catch" pattern { "," pattern } block ;   (* Enum, Enum.case, Enum.case(a, _), ns.Enum.case *)
```

A lone lower-case name without `is` is an error ("Expect "is" after catch
error name."); there is no catch-all form, and `finally` is not supported.
A catch pattern takes no guard: "Catch patterns take no guard; test the
error inside the catch."

## A.4 Expressions

```text
expression = binary [ "else" fallback ] ;                              (* fallback, loosest *)
fallback   = "throw" expression | expression ;
binary     = matched { binary_op matched } ;                           (* by the table below *)
matched    = unary { ( "=~" | "!~" ) ( MATCH | SUBSTITUTE ) } ;
unary      = "[" collection_op "]" unary      (* one unit: nothing else inside *)
           | ( "!" | "-" | "~" ) unary
           | "await" unary
           | "spawn" unary                       (* operand must be a call *)
           | "panic" expression
           | postfix ;
postfix    = primary { "::" name | "." name | call [ functional ]
                     | "[" selector { "," selector } "]" [ "else" fallback ]
                     | "..." } ;
selector   = bound | [ bound ] ".." [ bound ] | [ bound ] "..=" bound ;
bound      = expression ;   (* outer .. / ..= delimit the selector; nested expressions keep their grammar *)
collection_op = "+" | "-" | "*" | "/" | "%" | "&" | "|" | "^"
              | "<" | "<=" | ">" | ">=" ;
call       = "(" [ argument { "," argument } [ "," ] ] ")" ;
argument   = [ name ":" ] expression | ":" name ;  (* ":" name is name ":" name *)
```

In a subscript, the outer `..` or `..=` separates bounds; commas in a nested call stay with that call. `#` has primary-expression precedence, and selection has postfix precedence (§8.1).

Precedence from loosest to tightest. Every binary level is left-associative
except ranges, which do not chain ("Range expressions cannot be chained.").

| Level | Operators |
|---|---|
| fallback | `else` (right side is a whole expression) |
| or | `\|\|` |
| and | `&&` |
| stream write | `<-` |
| equality | `==` `!=` `in` |
| range | `..` `..=` (one per expression) |
| comparison | `<` `<=` `>` `>=` |
| bitwise or | `\|` |
| bitwise xor | `^` |
| bitwise and | `&` |
| shift | `<<` `>>` `>>>` |
| additive | `+` `-` |
| multiplicative | `*` `/` `%` |
| regex | `=~` `!~` |
| prefix | `@op` `!` `-` `~` `await` `spawn` `panic` |
| postfix | `::name`, `.name`, call and functional block, `[selectors] else f`, `...` |

These levels have some consequences:

- A comparison whose left operand is a comparison without parentheses is a
  chain: `a < b <= c` is `a < b && b <= c` with `b` evaluated once. The
  operators of a chain are `<` and `<=`, or `>` and `>=` ("A chain of
  comparisons goes one way: < and <= together, or > and >=.").
- `in` does not chain with itself, `==` or `!=` ("`in` does not chain: write
  (a in b) in c, or test each membership on its own."); a membership is
  parenthesized to compare it.
- Comparisons are looser than bitwise operators, so `a & 3 == 1` is
  `(a & 3) == 1`.
- `1..n + 1` is `1..(n + 1)`.
- `await x + 1` is `(await x) + 1`, and `!a.b()` is `!(a.b())`.
- `try? e` and `try! e` cover the operand up to an `else`: `try? f() else 0`
  is `(try? f()) else 0`.
- An `else` followed by `{` or `:` never starts a fallback.

```text
primary = literal | interpolated | "self" | name | "$" | "#"   (* `#`: nearest enclosing array subscript only *)
        | generic_type                            (* Maybe<int>.none; Box<int>(…) is rejected by the checker: "A type is not a value" *)
        | "(" expression ")"
        | anon_action
        | array_literal | map_literal
        | array_cast
        | if_expr | match_expr | loop_expr | try_expr ;
literal = INT | FLOAT | STRING | CHAR | REGEX | WORDS | "true" | "false" ;

interpolated = "`" { text_char | ESCAPE | "\`" | "{{" | "}}" | substitution } "`" ;
substitution = "{" expression [ ":" format_spec ] "}" ;
format_spec = alignment width [ numeric ] | "0" width [ "x" ] | numeric ;
alignment   = "<" | ">" | "^" ;
numeric     = "x" | "." precision ( "f" | "%" ) ;
width       = nonzero { digit } ;                           (* 1..10000 *)
precision   = "0" | nonzero { digit } ;                     (* 0..100 *)
nonzero     = "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" ;
text_char   = (* a Unicode scalar other than a backtick, backslash or brace *) ;
```

```text
anon_action   = [ "async" ] "(" [ anon_group { "," anon_group } ] ")" "is" ( "void" | type ) block ;
anon_group    = LOWER_NAME { "," LOWER_NAME } "is" type ;   (* no defaults, no variadics *)
array_literal = "[" "]" | "[" element { "," element } [ "," ] "]" ;
element       = expression [ "if" expression ] ;
map_literal   = "[" ":" "]" | "[" entry { "," entry } [ "," ] "]" ;
entry         = expression ":" expression [ "if" expression ] ;
array_cast    = "@" ( "int" | "float" | "byte" | "string" ) call ;
```

- A `(` starts an anonymous action when it is followed by `)` or by
  `name is` / `a, b is`; otherwise it is a grouping.
- `if` after an element or an entry of a literal is a guard (§8.5, #1569):
  the part is there when it holds and is not evaluated otherwise. A
  conditional value before a guard stands in parentheses:
  "Put a conditional value in parentheses before its guard".
- `async` right before such a `(` makes the action async (#1499); before any
  other `(` it is an ordinary name.
- Anonymous actions cannot be variadic or successors, and their parameters
  take no defaults (a syntax error, #958).
- A range inside an array literal is spread: `[0, 1..=3, 9]` holds five
  numbers.
- Casts such as `int(x)`, `float(n)` and `byte(n)` are ordinary calls;
  `@int(…)` is the array cast.

```text
if_expr    = "if" expression block "else" ( if_expr | block ) | compact_if ;
match_expr = "match" expression "{" { match_arm } [ else_arm ] "}" ;
loop_expr  = "loop" block ;                       (* value from "last value;" *)
try_expr   = "try" block catch_clause { catch_clause }
           | ( "try?" | "try!" ) binary ;         (* no space before ? or ! *)
```

An `if` used as a value must have an `else`: "If expression requires else
branch."

**Functional blocks.** A member call of one of six operations may be followed
by bindings and a block:

```text
functional = "->" LOWER_NAME { "," LOWER_NAME } block ;
(* receiver.map() | .filter() | .any() | .all() | .find() take no arguments;
   receiver.reduce(initial) takes exactly one; named arguments are refused *)
```

```text
shorthand = expression "." ( "map" | "filter" ) "(" expression ")" ;
(* one positional expression using this operation's $; no following -> block *)
```

`$` is a primary expression bound only by a collection `map` or `filter` shorthand (§8.2).

Any other operation name before `->` is an error: `Unsupported functional
operation "each".`

**Unpack and spread.** Postfix `...` unpacks an array or a variadic
binding: `let all = values...;`, `f(first, rest...)`, `for values... -> v`,
and as an element of an array literal, `[first, rest..., last]` (§8.1, #1600),
where a payload-free enum also lists its cases, `[Color...]` (#1602).
(rejected by the checker: elsewhere, for example inside a map literal.)

**Spawn.** `spawn` needs a call operand. `spawn(` is an ordinary call of an
action named `spawn`.

**Test helpers.** Inside test code, two forms have their own syntax:

```text
test_throws = "test" "." "throws" "(" type ")" block ;        (* value: the caught error *)
test_case   = "test" "." "case" "(" expression ")" block ;    (* a named sub-case *)
```

## A.5 Types

```text
type        = "@" type                                          (* array *)
            | "%" type ":" type                                 (* map *)
            | [ "async" ] "(" [ type { "," type } ] ")" "is" ( "void" | type )   (* action type *)
            | named_type ;
named_type  = name { "." name } [ "<" type { "," type } ">" ] [ "::" name ] ;
result      = "void" | "^" type | type ;                        (* after "is" in a declaration *)
```

- `^T` exists only as a declaration result, never inside another type.
- `void` is only a result marker: "void is only allowed as an action result
  marker."
- Type arguments take no trailing comma.
- `ns.Name` names a type through an import namespace. `Owner::View` and
  `Box<int>::Tag` name view types.
- The built-in names are ordinary identifiers that the checker resolves:
  `int`, `float`, `rat`, `byte`, `bool`, `string`, `char`, `any`, and the
  generics `Future<T>`, `Maybe<T>` and `Presence<T>`.
- Bounds (`T: Comparing<T>`) belong to generic parameters (A.2).

| Example | Meaning |
|---|---|
| `@string`, `@@int` | array of strings, array of arrays |
| `%string:@int` | map from string to array of int |
| `(int, int) is int` | synchronous action type |
| `async (int) is string` | async action type (a bound async action) |
| `Box<Maybe<int>>` | nested arguments (`>>` is split) |
| `Customer::BusinessCard` | view type |

