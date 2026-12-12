#!/usr/bin/env python3
"""Check the diagnostics The Okkama Book quotes in its prose against a toolchain.

Each case is a small program and the text the Book quotes for it; the case passes when compiling or running
the program fails and its output contains that text. The section is where the Book quotes it (EN and RU quote
the same English diagnostics). A text in PENDING is the intended diagnostic of a rule whose fix has not landed
(the owner's rule of 2026-12-12: the Book states the intended behaviour); it is skipped and its issue named. Usage: book_diagnostics.py [--okkama PATH] [--std DIR]
"""

import argparse
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))

M = "module t;\n"
CASES = [
    ("3.1", M + "object A { A(); }\nhelper() is int { 1; }\nmain() is int { 0; }",
     "Only main() may be declared at module scope."),
    ("6", M + "main() is int { let s = \"n = \" + 1; 0; }", "Operator + cannot be applied to string and int"),
    ("8.2", M + "main() is int { let m = [\"a\": 1, \"a\": 2]; 0; }", "Duplicate key"),
    ("8.2", M + "main() is int { let k = \"a\"; let m = [k: 1, \"a\": 2]; 0; }",
     "RuntimeError: Duplicate key in map literal"),
    ("8.2", M + "main() is int { let m is %byte:int = [:]; 0; }", "Map key type byte is not a scalar key type"),
    ("8.2", M + "object Tagged { has tags is @string; Tagged(:tags); }\n"
     "main() is int { let m is %Tagged:int = [:]; 0; }",
     "Map key type Tagged cannot be a key: field \"tags\" is @string"),
    ("8.2", M + "object Index<T> { has entries is %T:int; Index() { let empty is %T:int = [:]; entries = empty; } }\n"
     "main() is int { let lists is Index<@int> = Index(); 0; }",
     "Generic parameter \"T\" for object \"Index\" is a map key: Map key type @int is not a scalar key type"),
    ("8.5", M + "main() is int { let b = [1] == [1.0]; 0; }", "Cannot compare @int and @float"),
    ("8.5", M + "role Pricing { price() is int; }\nobject Fixed does Pricing { Fixed(); price() is int { 1; } }\n"
     "object Order { has pricing is Pricing; Order(:pricing); }\n"
     "main() is int { let a = Order(pricing: Fixed()); let b = a == Order(pricing: Fixed()); 0; }",
     "Cannot compare Order and Order: Order.pricing → Pricing is a role"),
    ("8.5", M + "role Pricing { price() is int; }\nobject Fixed does Pricing { Fixed(); price() is int { 1; } }\n"
     "main() is int { let xs is @Pricing = [Fixed()]; let f is Pricing = Fixed(); let b = xs.contains(f); 0; }",
     "Pricing is a role"),
    ("9 / 31.1", M + "main() is int { let a = [1, \"two\"]; 0; }",
     "Array elements have incompatible types int and string; declare an explicit @any boundary to allow "
     "heterogeneous values"),
    ("12.1a", M + "main() is int { name = 1; 0; }", "Undefined variable \"name\""),
    ("12.1a / 28.2", M + "main() is int { let n = 1; n = 2; 0; }",
     "Cannot rebind variable \"n\": type \"int\" has no successor actions"),
    ("12.4", M + "enum S = (a, b);\nmain() is int { let s = S.a; match s { case S.a { 1; } case S.a { 2; } } 0; }",
     "Duplicate variant pattern"),
    ("12.4", M + "main() is int { let n = 1; match n { case 1 { 1; } case 1 { 2; } else { 3; } } 0; }",
     "Duplicate case pattern"),
    ("12.4", M + "main() is int { let b = true; match b { case true { 1; } case false { 2; } else { 3; } } 0; }",
     "Unreachable else: the cases already cover every value"),
    ("12.4 / 28.2", M + "enum E is Error = (open, closed);\n"
     "main() is int { let e = E.open; let v = match e { case E.open: 1; }; 0; }",
     "Non-exhaustive match: missing closed"),
    ("12.5", M + "object A { A(); value(xs is @int) is int { for xs -> n { n * 10; } } }\nmain() is int { 0; }",
     "warning: For loop value is undefined when its source is empty: the body may not run"),
    ("12.6", M + "main() is int { let value = loop { last; }; 0; }", ""),
    ("14.2", M + "object X does Error { X(); text() is string { \"x\"; } }\nmain() is int { 0; }",
     "Object \"X\" cannot do Error: errors are enums"),
    ("14.2", M + "enum DbError is Error = (query(sql is string, code is int));\n"
     "main() is int { throw DbError.query(\"select 1\", 42); }",
     "DbError: DbError.query(\"select 1\", 42)"),
    ("14.5 / 28.2", M + "object A { A(); go() is void { } }\nmain() is int { let m = try? A().go(); 0; }",
     "try? needs a value; a void call is handled with try/catch"),
    ("14.5", M + "enum E is Error = (bad);\nobject A { A(); go() is int { throw E.bad; } }\n"
     "main() is int { let v = try! A().go(); 0; }", "Unexpected error: E.bad"),
    ("16.2", M + "object Cash { has digit is int; Cash(:digit); }\nmain() is int { let d = Cash(digit: 1).digit; 0; }",
     "Field \"digit\" of object \"Cash\" is private; call an action instead"),
    ("17.2 / 28.2", M + "object Cash { has digit is int; has cents is int;\n"
     "Cash(digit is int, flag is bool) { self.digit = digit; if flag { self.cents = 1; } } }\n"
     "main() is int { let c = Cash(1, false); 0; }", "Object \"Cash\" field \"cents\" was not initialized"),
    ("18.1", M + "object A { A(); f() is int { defer if true { return 2; } else { 0; }; 2; } }\nmain() is int { 0; }",
     "`return` cannot leave the action from a `defer`"),
    ("18.2 / 28.2", M + "object Cash { Cash(); hidden secret() is int { 1; } }\n"
     "main() is int { let s = Cash().secret(); 0; }", "Action \"secret\" on object \"Cash\" is hidden"),
    ("18.2", M + "object Cash { Cash(); hidden secret() is int { 1; } }\n"
     "main() is int { let f = Cash().secret; 0; }", "Hidden action \"secret\" cannot be used as a value"),
    ("18.2", M + "role Describing { describe() is string; }\n"
     "object Peek { Peek(); look(d is Describing) is string { d.describe(); } }\n"
     "object Tree does Describing { has label is string;\n"
     "Tree(peek is Peek) { label = peek.look(self); } describe() is string { \"tree\"; } }\n"
     "main() is int { let t = Tree(Peek()); 0; }",
     "Action \"describe\" on object \"Tree\" was called before its construction completed"),
    ("18.4", M + "object Formatted { has p is string; Formatted(pattern is string, values is ...string) { p = pattern; } }\n"
     "object A { A(); delegate(pattern is string, values is ...any) is string { Formatted(pattern, values...).p(); } }\n"
     "main() is int { 0; }",
     "Constructor \"Formatted\" takes ...string; a spread of @any is not converted, so its elements must already "
     "be string"),
    ("18.5", M + "main() is int { let counter = 1; let f = () is int { counter = 2; 1; }; 0; }",
     "Cannot rebind captured variable \"counter\" inside an anonymous action"),
    ("18.6", M + "object A { A(); f(n is int) is int { once let k = n; k; } }\nmain() is int { 0; }",
     "once let cannot depend on \"n\""),
    ("19 / 28.2", M + "object Bottle { has o is bool = false; Bottle(); open() is ^Bottle { ^o = true; } }\n"
     "main() is int { let b = Bottle(); b.open(); 0; }", "Successor action result must be used"),
    ("19", M + "role Package { open() is ^Package; }\n"
     "object Bottle does Package { has o is bool = false; Bottle(); open() is ^Package { ^o = true; } }\n"
     "main() is int { 0; }", "must return ^Bottle; declare ^Package in a role signature"),
    ("19.1", M + "import \"cell\" take Cell;\nobject A { A(); async f() is int { let c = Cell(0); c.value(); } }\n"
     "main() is int { 0; }", "A Cell cannot be used in an async action"),
    ("20.1.1", M + "object Connection { Connection(); async destroy { } }\n"
     "main() is int { let c = Connection(); 0; }", "Connection has an async destroy; own it in an async action"),
    ("21 / 28.2", M + "object Reader { Reader(); read() is int { leaked; } }\n"
     "main() is int { let leaked = 42; Reader().read(); }", "Undefined variable \"leaked\""),
    ("22.1", M + "role Presentation { label() is string; }\n"
     "object Customer does Presentation { Customer(); label() is string { \"c\"; } id() is int { 1; } }\n"
     "main() is int { let shown is Presentation = Customer(); let i = shown.id(); 0; }",
     "Role \"Presentation\" has no action \"id\""),
    ("22.1", M + "role Presentation { label() is string; }\n"
     "object Customer does Presentation { Customer(); label() is string { \"c\"; } }\n"
     "main() is int { let shown is Presentation = Customer(); let c is Customer = shown; 0; }",
     "Cannot initialize variable \"c\" of type Customer with Presentation"),
    ("22.1", M + "role Shape { area() is int; }\nobject Square does Shape { Square(); area() is int { 4; } }\n"
     "main() is int { let a is Shape = Square(); let b is Shape = Square(); let same = a == b; 0; }",
     "Cannot compare Shape and Shape: Shape is a role"),
    ("22.3", M + "object Plain { Plain(); plus(o is Plain) is Plain { o; } }\n"
     "main() is int { let p = Plain() + Plain(); 0; }",
     "Operator + cannot be applied to Plain and Plain: Plain does not do Adding"),
    ("24.1", M + "enum Pair = (both(left is Maybe<int>, right is Maybe<int>));\n"
     "main() is int { let p = Pair.both(Maybe.some(1), Maybe<int>.none);\n"
     "let v = match p { case Pair.both(Maybe.some(a), _): a; }; 0; }",
     "Non-exhaustive match: missing Pair.both(Maybe.none, _)"),
    ("24.1", M + "enum R = (value(x is float));\n"
     "main() is int { let r = R.value(1.0); let v = match r { case R.value(1.0): 1; case _: 2; }; 0; }",
     "Float patterns are not supported; compare in the case body"),
    ("24.2", M + "main() is int { let p is Presence<string> = Presence.missing; let s = p else \"x\"; 0; }", ""),
    ("26.3.2", M + "hidden object T { T(); }\nhidden enum K = (a);\nconst N = K.a;\nmain() is int { 0; }",
     "Public constant \"N\" exposes hidden type \"K\""),
    ("31.9", M + "main() is int { let n = 1; match n { case \"x\" { 1; } else { 2; } } 0; }",
     "Cannot compare int and string"),
    ("31.9", M + "object A { A(); value(c is bool) is int { if c { 1; } } }\nmain() is int { 0; }",
     "Action \"value\" must produce a return value of type int."),
    ("2.1 / 28.2", M + "main() is int { 256; }", "RuntimeError: main() must return an int in 0..255, got 256"),
    ("28.2", M + "main() is int { let a = 1; let b = 0; let c = a / b; 0; }", "RuntimeError: Division by zero"),
    ("10", M + "enum S = (a);\nmain() is int { let x = S.a.size(); 0; }", ""),
    ("2.1", "module lib;\nobject A { A(); }", "Program requires main() declaration"),
    ("31.5", M + "object Worker { Worker(); async run() is int { 1; } }\nasync main() is int { Worker().run(); 0; }",
     "Future result must be used: an async call runs only when its Future is awaited or spawned, so this one would "
     "never run"),
    ("18.7", M + "object A { A(); f() is int { ... } }\nmain() is int { A().f(); }", "unimplemented at \"main.ok\" line 2"),
    ("22.3", M + "import \"operators\" take Adding;\nrole Valued { value() is int; }\n"
     "object Coin does Valued { Coin(); value() is int { 1; } }\n"
     "object Purse does Adding<Valued, int> { Purse(); plus(other is Valued) is int { other.value(); } }\n"
     "main() is int { Purse() + Coin(); }",
     "Operator + on Purse takes a right operand of exactly Valued, got Coin: an operand is not converted implicitly"),
    ("14.4", M + "main() is int { let xs = [1]; let i = 5; let y = xs[i]; 0; }",
     "RuntimeError: Array index out of bounds: index 5, length 1"),
    ("14.4", M + "enum E is Error = (bad(s is string));\nmain() is int { throw E.bad(\"x\".repeat(200000)); }",
     "E: E.bad(\"" + "x" * 4089 + "… (195913 more characters)\n"),
]

# Intended diagnostic -> the issue whose fix makes the toolchain print it.
PENDING: dict[str, str] = {}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--okkama", default=os.environ.get("OKKAMA", "okkama"))
    parser.add_argument("--std", default=os.path.join(ROOT, "std"))
    args = parser.parse_args()
    env = {**os.environ, "OKKAMA_STDLIB_DIR": args.std, "OKKAMA_TRACE": "off", "NO_COLOR": "1"}
    failures = 0
    for section, source, expected in CASES:
        if expected in PENDING:
            print(f"skip {section:12} pending {PENDING[expected]}: {expected[:160]}")
            continue
        with tempfile.TemporaryDirectory() as tmp:
            open(os.path.join(tmp, "main.ok"), "w", encoding="utf-8").write(source + "\n")
            p = subprocess.run([args.okkama, "run", "main.ok"], cwd=tmp, capture_output=True, text=True,
                               timeout=60, env=env, stdin=subprocess.DEVNULL)
            shown = p.stderr + p.stdout
            # A quoted warning leaves the run successful; everything else fails it.
            ok = (p.returncode == 0 if expected.startswith("warning:") else p.returncode != 0) and expected in shown
            failures += not ok
            first = shown.strip().splitlines()[0] if shown.strip() else ""
            print(f"{'ok  ' if ok else 'FAIL'} {section:12} exit {p.returncode}: {first[:200]}")
    print(f"{len(CASES)} diagnostics, {failures} failures")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
