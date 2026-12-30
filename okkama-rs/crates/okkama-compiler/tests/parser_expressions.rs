//! Expressions: precedence, associativity, postfix chains and every
//! expression form. Many cases are ported from okkama-pl/t/parser
//! (06, 12, 17, 18, 19, 20, 21-bitwise, 41).

mod common;

use common::{assert_rejects, body_sexpr, expr_sexpr, parse_in};
use okkama_compiler::syntax::ParseMode;

#[test]
fn arithmetic_precedence_and_left_associativity() {
    assert_eq!(expr_sexpr("1 + 2 * 3"), "(+ 1 (* 2 3))");
    assert_eq!(expr_sexpr("1 * 2 + 3"), "(+ (* 1 2) 3)");
    assert_eq!(expr_sexpr("10 - 4 - 3"), "(- (- 10 4) 3)");
    assert_eq!(expr_sexpr("8 / 4 / 2"), "(/ (/ 8 4) 2)");
    assert_eq!(expr_sexpr("7 % 3 * 2"), "(* (% 7 3) 2)");
    assert_eq!(expr_sexpr("(1 + 2) * 3"), "(* (group (+ 1 2)) 3)");
}

#[test]
fn unary_operators_bind_tighter_than_binary() {
    assert_eq!(expr_sexpr("-1 + 2"), "(+ (- 1) 2)");
    assert_eq!(expr_sexpr("!a && b"), "(&& (! a) b)");
    assert_eq!(expr_sexpr("- - x"), "(- (- x))");
    assert_eq!(expr_sexpr("~1 & 3"), "(& (~ 1) 3)");
    assert_eq!(expr_sexpr("-x.y()"), "(- (call (. x y)))");
}

/// The approved bitwise grouping table from t/parser/21-bitwise.t.
#[test]
fn bitwise_and_shift_precedence() {
    for (source, expected) in [
        ("1 << 2 + 1", "(<< 1 (+ 2 1))"),
        ("4 | 1 == 5", "(== (| 4 1) 5)"),
        ("7 & 3 ^ 1 | 8", "(| (^ (& 7 3) 1) 8)"),
        ("8 >> 1 >> 1", "(>> (>> 8 1) 1)"),
        ("7 ^ 3 ^ 1", "(^ (^ 7 3) 1)"),
        ("1 & 2 << 3", "(& 1 (<< 2 3))"),
        (
            "true || false && 1 ^ 2 == 3",
            "(|| true (&& false (== (^ 1 2) 3)))",
        ),
        ("(12) & (10)", "(& (group 12) (group 10))"),
        ("1 >>> 2", "(>>> 1 2)"),
        ("a < b | c", "(< a (| b c))"),
    ] {
        assert_eq!(expr_sexpr(source), expected, "{source}");
    }
}

#[test]
fn comparison_equality_and_logic_levels() {
    assert_eq!(expr_sexpr("a < b == c > d"), "(== (< a b) (> c d))");
    assert_eq!(expr_sexpr("a == b != c"), "(!= (== a b) c)");
    assert_eq!(expr_sexpr("a || b || c"), "(|| (|| a b) c)");
    assert_eq!(expr_sexpr("a && b || c && d"), "(|| (&& a b) (&& c d))");
    // #1536: a chain is a comparison on the left of a comparison; the checker gives it its meaning.
    assert_eq!(expr_sexpr("a < b <= c < d"), "(< (<= (< a b) c) d)");
    assert_eq!(expr_sexpr("a >= b > c"), "(> (>= a b) c)");
    assert_eq!(expr_sexpr("a < b == c > d >= e"), "(== (< a b) (>= (> c d) e))");
    for mixed in ["a < b > c", "a >= b <= c", "a < b < c >= d"] {
        assert_rejects(&format!("module app v1.0.0;
main() is int {{ {mixed}; }}
"), "A chain of comparisons goes one way: < and <= together, or > and >=.");
    }
}

#[test]
fn constants_compare_with_less_than() {
    // A name in capitals is a constant: `<` after it compares (#487).
    assert_eq!(expr_sexpr("PI < 3.2"), "(< PI 3.2)");
    assert_eq!(expr_sexpr("E < x"), "(< E x)");
    assert_eq!(expr_sexpr("LIMIT <= size"), "(<= LIMIT size)");
    assert_eq!(expr_sexpr("math.PI < x"), "(< (. math PI) x)");
}

/// #1004: a binding of any case compares with `<`. `Name<` opens type
/// arguments only when they parse as types closed by `>`; otherwise the
/// `<` is a comparison.
#[test]
fn a_capitalised_binding_compares_with_less_than() {
    for (source, expected) in [
        ("Count < 3", "(< Count 3)"),
        ("Count < other", "(< Count other)"),
        ("Count < x.size()", "(< Count (call (. x size)))"),
        ("Count < Limit", "(< Count Limit)"),
        ("Count < (other + 1)", "(< Count (group (+ other 1)))"),
        ("Count < 3 && Limit > Count", "(&& (< Count 3) (> Limit Count))"),
        ("Count <= Limit", "(<= Count Limit)"),
        ("box.Count < 3", "(< (. box Count) 3)"),
    ] {
        assert_eq!(expr_sexpr(source), expected, "{source}");
    }
    // Arguments that parse as types stay a type application.
    for source in [
        "Maybe<int>.none",
        "Maybe<Maybe<@int>>.none",
        "Maybe<%string:@int>.none",
        "Maybe<(int) is int>.none",
        "Maybe<async (int) is int>.none",
        "Slot<string>.full(\"s\")",
        "Pair<string, int>.of(\"a\", 1)",
        "Maybe<sqlite.Statement>.none",
        "shop.Box<int>.empty()",
    ] {
        let tree = expr_sexpr(source);
        let applied = &source[..source.find('<').unwrap() + 1];
        let applied = applied.rsplit('.').next().unwrap();
        assert!(tree.contains(applied) && !tree.starts_with("(<"), "{source}: {tree}");
    }
}

/// #1032: a `>` that is the first half of a shift does not close type
/// arguments: `>>` binds tighter than `<`, and the type would leave the other
/// `>` to compare it.
#[test]
fn a_shift_after_a_capitalised_binding_is_not_a_closing_angle() {
    for (source, expected) in [
        ("Count < a >> 2", "(< Count (>> a 2))"),
        ("Count < a >>> 2", "(< Count (>>> a 2))"),
        ("Count < Limit >> 1", "(< Count (>> Limit 1))"),
        ("Count < a.b >> 1", "(< Count (>> (. a b) 1))"),
        ("box.Count < a >> 2", "(< (. box Count) (>> a 2))"),
        ("Count < a >> 2 && Count < b >> 1", "(&& (< Count (>> a 2)) (< Count (>> b 1)))"),
    ] {
        assert_eq!(expr_sexpr(source), expected, "{source}");
    }
    // A `>>` both halves of which close type arguments is still a type.
    let tree = expr_sexpr("Maybe<Maybe<int>>.none");
    assert!(!tree.starts_with("(<"), "{tree}");
}

#[test]
fn ranges_sit_between_equality_and_comparison() {
    assert_eq!(expr_sexpr("1..10"), "(.. 1 10)");
    assert_eq!(expr_sexpr("1..=10"), "(..= 1 10)");
    assert_eq!(
        expr_sexpr("[0, 1 + 1..=limit - 1, 99]"),
        "(array 0 (..= (+ 1 1) (- limit 1)) 99)"
    );
    assert_eq!(expr_sexpr("a..b == c"), "(== (.. a b) c)");
    assert_eq!(expr_sexpr("a < b..c"), "(.. (< a b) c)");
    assert_rejects(
        "module app v1.0.0; main() is int { 1..2..3; }",
        "Range expressions cannot be chained.",
    );
}

#[test]
fn stream_write_chains_left_and_binds_below_equality() {
    assert_eq!(
        expr_sexpr("sink <- first <- second <- third"),
        "(<- (<- (<- sink first) second) third)"
    );
    assert_eq!(
        expr_sexpr("out <- \"value: \" + value.string() <- object.method().string()"),
        "(<- (<- out (+ \"value: \" (call (. value string)))) (call (. (call (. object method)) string)))"
    );
    assert_eq!(
        expr_sexpr("out <- (left + right) <- if condition { first; } else { second; }"),
        "(<- (<- out (group (+ left right))) (if condition {first} {second}))"
    );
    assert_eq!(expr_sexpr("sink <- -1"), "(<- sink (- 1))");
    assert_eq!(expr_sexpr("a <- b == c"), "(<- a (== b c))");
    assert_eq!(expr_sexpr("a <- b && c"), "(&& (<- a b) c)");
    assert_eq!(
        expr_sexpr("sink <- (value << 2).string()"),
        "(<- sink (call (. (group (<< value 2)) string)))"
    );
    // `a < -b` is a comparison with a negative operand.
    assert_eq!(expr_sexpr("a < -b"), "(< a (- b))");
}

#[test]
fn stream_write_with_endl_and_unpacked_array_cast() {
    assert_eq!(
        expr_sexpr("out <- @string(1, 2, 3)... <- endl"),
        "(<- (<- out (... (@string 1 2 3))) endl)"
    );
}

#[test]
fn malformed_operator_extensions_are_rejected() {
    const COMPOUND_ASSIGNMENT: &str =
        "Okkama has no compound assignment: a name is bound once; bind a new name, or use `reduce` or a successor.";
    for (source, expected) in [
        ("&thing", "Constructor projections have been removed; use Type(args).method()."),
        ("1 xor 2", "Expect \";\" after expression."),
        ("sink <<< value", "Expect expression."),
        ("1 <<=", COMPOUND_ASSIGNMENT),
        ("sink <-= value", "Expect expression."),
        ("sink ~ value", "Expect \";\" after expression."),
        ("a &= 1", COMPOUND_ASSIGNMENT),
        ("a |= 1", COMPOUND_ASSIGNMENT),
        ("a ^= 1", COMPOUND_ASSIGNMENT),
        ("a >>= 1", COMPOUND_ASSIGNMENT),
        ("a >>>= 1", COMPOUND_ASSIGNMENT),
        ("a ^", "Expect expression."),
        ("^a", "Expect \"=\" after successor field name."),
        ("out <-", "Expect expression."),
        ("<- \"hello\"", "Expect expression."),
        ("2 ** 3", "Exponent operator is not part of Okkama v1.0 syntax."),
    ] {
        let text = format!("module app v1.0.0; main() is int {{ {source}; }}");
        assert_eq!(common::parse_err(&text), expected, "{source}");
    }
}

#[test]
fn calls_arguments_and_trailing_commas() {
    assert_eq!(expr_sexpr("foo(1, 2,)"), "(call foo 1 2)");
    assert_eq!(expr_sexpr("foo()"), "(call foo)");
    assert_eq!(
        expr_sexpr("Cash(digit: 10, cents: 25)"),
        "(call Cash digit:10 cents:25)"
    );
    assert_eq!(expr_sexpr("f(a)(b)"), "(call (call f a) b)");
    assert_eq!(expr_sexpr("byte(112)"), "(call byte 112)");
    assert_rejects(
        "module app v1.0.0; main() is int { foo(1,,); }",
        "Expect expression.",
    );
}

#[test]
fn postfix_chains_left_to_right() {
    assert_eq!(
        expr_sexpr("a.b(1)[2].c::d..."),
        "(... (:: (. (index (call (. a b) 1) 2) c) d))"
    );
    assert_eq!(
        expr_sexpr("users[0] else fallback"),
        "(index users 0 else fallback)"
    );
    assert_eq!(
        expr_sexpr("m[k] else d + 1"),
        "(index m k else (+ d 1))",
        "the fallback is a full expression"
    );
    assert_eq!(expr_sexpr("test.ok(true)"), "(call (. test ok) true)");
    assert_eq!(expr_sexpr("value.last()"), "(call (. value last))");
    assert_eq!(expr_sexpr("Role.fake()"), "(call (. Role fake))");
    assert_eq!(expr_sexpr("x.endl"), "(. x endl)");
}

/// #1267: the fallback after an index or a key takes what every fallback takes on its right: a value,
/// `panic "…"` or `throw error`.
#[test]
fn an_index_fallback_may_throw_or_panic() {
    let thrown = "(ThrowExpression value=(call (. E missing) k))";
    assert_eq!(expr_sexpr("m[k] else throw E.missing(k)"), format!("(index m k else {thrown})"));
    assert_eq!(
        expr_sexpr("maybe else throw E.missing(k)"),
        format!("(OptionalFallback value=maybe fallback={thrown})"),
        "the same right side as the general fallback's"
    );
    assert_eq!(
        expr_sexpr("xs[5] else throw E.missing(\"x\")"),
        "(index xs 5 else (ThrowExpression value=(call (. E missing) \"x\")))"
    );
    assert_eq!(expr_sexpr("xs[0] else panic \"gone\""), "(index xs 0 else (panic \"gone\"))");
    assert_eq!(expr_sexpr("(m[k] else throw E.missing(k)) + 1"), format!("(+ (group (index m k else {thrown})) 1)"));
    assert_eq!(
        expr_sexpr("f(m[k] else throw E.missing(k), 2)"),
        format!("(call f (index m k else {thrown}) 2)"),
        "the thrown value ends at the argument's comma"
    );
    assert_eq!(
        expr_sexpr("m[n[i] else throw E.missing(k)] else throw E.missing(k)"),
        format!("(index m (index n i else {thrown}) else {thrown})")
    );
    assert_eq!(
        expr_sexpr("m[a] else m[k] else throw E.missing(k)"),
        format!("(index m a else (index m k else {thrown}))")
    );
    assert_eq!(
        body_sexpr("let c = m[k] else throw E.missing(k);"),
        format!("(LetStatement name=c type=_ value=(index m k else {thrown}))")
    );
    // #1605: the whole read of a let may end with an exit; anywhere else control flow is not a fallback.
    assert_eq!(
        body_sexpr("let c = m[k] else return 1;"),
        "(LetStatement name=c type=_ value=(index m k) exit=(ReturnStatement value=1))"
    );
    let refused = "\"return\" is a statement. An exit ends only a whole let: `let x = source else return…;`; elsewhere use \"match\" or \"if\".";
    assert_rejects("module app v1.0.0; main() is int { let c = m[n[k] else return 1]; 0; }", refused);
    assert_rejects("module app v1.0.0; main() is int { f(m[k] else return 1); 0; }", refused);
}

#[test]
fn unpack_applies_to_any_postfix_operand() {
    assert_eq!(
        body_sexpr("let copy = [1, 2]...;"),
        "(LetStatement name=copy type=_ value=(... (array 1 2)))"
    );
    assert_eq!(expr_sexpr("source()..."), "(... (call source))");
    assert_eq!(expr_sexpr("1..."), "(... 1)");
    assert_eq!(expr_sexpr("values... + 1"), "(+ (... values) 1)");
}

#[test]
fn collection_literals() {
    assert_eq!(expr_sexpr("[]"), "(array)");
    assert_eq!(expr_sexpr("[:]"), "(map)");
    assert_eq!(expr_sexpr("[ : ]"), "(map)");
    assert_eq!(expr_sexpr("[1, 2,]"), "(array 1 2)");
    assert_eq!(expr_sexpr("[a: 1, b: 2,]"), "(map a:1 b:2)");
    assert_eq!(expr_sexpr("[[1], [:]]"), "(array (array 1) (map))");
    assert_eq!(
        expr_sexpr("[byte(0), byte(255)]"),
        "(array (call byte 0) (call byte 255))"
    );
    assert_rejects(
        "module app v1.0.0; main() is int { [ \"a\": ]; }",
        "Expect expression.",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { [: 1]; }",
        "Expect \"]\" after empty map literal.",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { [a: 1, b]; }",
        "Expect \":\" after map key.",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { { \"a\": 1 }; }",
        "Expect \";\" after expression.",
    );
}

#[test]
fn literal_forms() {
    assert_eq!(expr_sexpr("0x2A"), "0x2A");
    assert_eq!(expr_sexpr("0b1010"), "0b1010");
    assert_eq!(expr_sexpr("3.14"), "3.14");
    assert_eq!(expr_sexpr("'x'"), "'x'");
    assert_eq!(expr_sexpr("\"a\\tb\""), "\"a\\tb\"");
    assert_eq!(
        expr_sexpr("```raw \"text\" \\n```"),
        "```raw \"text\" \\n```"
    );
    assert_eq!(expr_sexpr("endl"), "endl");
    assert_eq!(expr_sexpr("true"), "true");
    assert_eq!(expr_sexpr("self"), "self");
}

#[test]
fn array_casts_have_a_closed_target_set() {
    assert_eq!(expr_sexpr("@byte(1, 2,)"), "(@byte 1 2)");
    assert_eq!(expr_sexpr("@byte()"), "(@byte)");
    assert_eq!(expr_sexpr("@int(a..., b...)"), "(@int (... a) (... b))");
    for source in ["@bool(1)", "@rat(1, 2)", "@Widget()"] {
        assert_rejects(
            &format!("module app v1.0.0; main() is int {{ {source}; }}"),
            "Array casts support int, float, byte and string only.",
        );
    }
    assert_rejects(
        "module app v1.0.0; main() is int { @@byte(1); }",
        "Expect primitive cast type after \"@\".",
    );
}

#[test]
fn functional_suffixes() {
    assert_eq!(
        expr_sexpr("values.map() -> value { value * 2; }"),
        "(map values -> [value] {(* value 2)})"
    );
    assert_eq!(
        expr_sexpr("values.reduce(0) -> sum, value { sum + value; }"),
        "(reduce values 0 -> [sum value] {(+ sum value)})"
    );
    assert_eq!(
        expr_sexpr("(1..=5).map() -> number { number * number; }"),
        "(map (group (..= 1 5)) -> [number] {(* number number)})"
    );
    assert_eq!(
        expr_sexpr("mapping.filter() -> key, value { value.greater(0); }"),
        "(filter mapping -> [key value] {(call (. value greater) 0)})"
    );
    // Chains nest through the receiver.
    assert_eq!(
        expr_sexpr("v.filter() -> x { x; }.map() -> x { x; }.reduce(0) -> s, x { s; }"),
        "(reduce (map (filter v -> [x] {x}) -> [x] {x}) 0 -> [s x] {s})"
    );
    // Without an arrow, `map()` is an ordinary call.
    assert_eq!(expr_sexpr("mapper.map()"), "(call (. mapper map))");
    // The suffix is postfix: it binds tighter than every operator.
    assert_eq!(
        expr_sexpr("total + xs.reduce(0) -> s, x { s + x; }"),
        "(+ total (reduce xs 0 -> [s x] {(+ s x)}))"
    );
    assert_eq!(
        expr_sexpr("ready && xs.filter() -> x { x; }.size() > 0"),
        "(&& ready (> (call (. (filter xs -> [x] {x}) size)) 0))"
    );
    assert_eq!(
        expr_sexpr("!xs.map() -> x { x; }.empty()"),
        "(! (call (. (map xs -> [x] {x}) empty)))"
    );
    assert_eq!(
        expr_sexpr("f(xs.map() -> x { x; }, 1)"),
        "(call f (map xs -> [x] {x}) 1)"
    );
    assert_eq!(
        expr_sexpr("xs.reduce(0) -> s, x { s + ys.reduce(0) -> t, y { t + y; }; }"),
        "(reduce xs 0 -> [s x] {(+ s (reduce ys 0 -> [t y] {(+ t y)}))})"
    );
}

#[test]
fn functional_suffix_errors() {
    let wrap = |body: &str| format!("module app v1.0.0; main() is int {{ {body} }}");
    for (body, expected) in [
        (
            "values.map(1) -> value { value; };",
            "Functional operation \"map\" accepts no arguments.",
        ),
        // #996: one layer, one wording for every operation.
        (
            "values.any(1) -> value { value > 0; };",
            "Functional operation \"any\" accepts no arguments.",
        ),
        (
            "values.all(1) -> value { value > 0; };",
            "Functional operation \"all\" accepts no arguments.",
        ),
        (
            "values.find(2) -> value { value > 0; };",
            "Functional operation \"find\" accepts no arguments.",
        ),
        (
            "values.filter(limit: 1) -> value { true; };",
            "Functional operation \"filter\" does not accept named arguments.",
        ),
        (
            "values.reduce() -> sum, value { sum; };",
            "Functional operation \"reduce\" requires exactly one initial value.",
        ),
        (
            "values.reduce(0, 1) -> sum, value { sum; };",
            "Functional operation \"reduce\" requires exactly one initial value.",
        ),
        (
            "values.map() -> { 1; };",
            "Expect functional binding name after \"->\".",
        ),
        (
            "values.map() -> value, value { value; };",
            "Functional binding \"value\" is declared more than once.",
        ),
        ("values.map() -> value;", "Expect \"{\" before block."),
        (
            "values.fold(0) -> sum, value { sum; };",
            "Unsupported functional operation \"fold\".",
        ),
        (
            "1 + values.fold(0) -> sum, value { sum; };",
            "Unsupported functional operation \"fold\".",
        ),
        (
            "runner.apply -> value { value; };",
            "Expect \";\" after expression.",
        ),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

#[test]
fn anonymous_actions() {
    assert_eq!(expr_sexpr("() is void {}"), "(fn [] void {})");
    assert_eq!(
        expr_sexpr("(left is int, right is int) is int { left + right; }"),
        "(fn [left int right int] int {(+ left right)})"
    );
    assert_eq!(
        expr_sexpr("consume(10, (value is int) is int { value * 2; })"),
        "(call consume 10 (fn [value int] int {(* value 2)}))"
    );
    assert_eq!(
        expr_sexpr("((value is int) is int { value; })(5)"),
        "(call (group (fn [value int] int {value})) 5)"
    );
    assert_eq!(
        expr_sexpr("(first is int) is (int) is int { first; }"),
        "(fn [first int] (int) is int {first})"
    );
}

#[test]
fn anonymous_action_errors() {
    let wrap = |body: &str| format!("module app v1.0.0; main() is int {{ {body} }}");
    for (body, expected) in [
        ("(, value is int) is void {};", "Expect expression."),
        (
            "(value is int, ) is void {};",
            "Expect anonymous action parameter after \",\".",
        ),
        (
            "(value is int, value is int) is int { value; };",
            "Anonymous action parameter \"value\" is declared more than once.",
        ),
        (
            "(value) is int { value; };",
            "Expect \";\" after expression.",
        ),
        (
            "(values is ...int) is int { values; };",
            "Variadic anonymous action parameters are not supported.",
        ),
        ("(value is int) is int;", "Expect \"{\" before block."),
        (
            "(value is int) is ^int { value; };",
            "Anonymous actions cannot declare successor results.",
        ),
        ("() {};", "Anonymous action requires an explicit result"),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

/// `async` before an anonymous action makes it an async one wherever an
/// expression can stand (#1499).
#[test]
fn async_anonymous_actions_parse_as_expressions() {
    let wrap = |body: &str| format!("module app v1.0.0; async main() is int {{ {body} 0; }}");
    for body in [
        "let a = async () is int { 1; };",
        "let c = async () is void { };",
        "let d = (async () is int { 1; });",
        "let e = [async () is int { 1; }];",
        "let g = runner.run(async () is int { 1; });",
        "let h = runner.run(job: async () is int { 1; });",
        "return async () is int { 1; };",
        "let i = () is async () is int { async () is int { 1; }; };",
        "let j = spawn (async () is int { 1; })();",
    ] {
        if let Err((message, found, _)) = parse_in(&wrap(body), ParseMode::Full) {
            panic!("{body}: {message} at {found}");
        }
    }
    assert_eq!(expr_sexpr("async () is int { 1; }"), "(async-fn [] int {1})");
    assert_eq!(
        expr_sexpr("async (value is int) is int { await value; }"),
        "(async-fn [value int] int {(await value)})"
    );
    assert_eq!(
        expr_sexpr("run(async (left, right is int) is int { left; }, 2)"),
        "(call run (async-fn [left int right int] int {left}) 2)"
    );
    // The same restrictions as without `async`.
    for (body, expected) in [
        ("async (value is int) {};", "Anonymous action requires an explicit result"),
        (
            "async (value is int) is ^int { value; };",
            "Anonymous actions cannot declare successor results.",
        ),
    ] {
        assert_rejects(&wrap(body), expected);
    }
    // `async` as a contextual name is still a name.
    assert_eq!(expr_sexpr("async()"), "(call async)");
    assert_eq!(expr_sexpr("async(1) + 2"), "(+ (call async 1) 2)");
    assert_eq!(expr_sexpr("receiver.async()"), "(call (. receiver async))");
    assert_eq!(expr_sexpr("(value is int) is int { value; }"), "(fn [value int] int {value})");
}

#[test]
fn async_await_and_spawn() {
    assert_eq!(expr_sexpr("await pending"), "(await pending)");
    assert_eq!(
        expr_sexpr("(await pending).string()"),
        "(call (. (group (await pending)) string))"
    );
    assert_eq!(
        expr_sexpr("await service.load() + 1"),
        "(+ (await (call (. service load))) 1)"
    );
    assert_eq!(expr_sexpr("await await nested"), "(await (await nested))");
    assert_eq!(
        expr_sexpr("spawn worker.build(input)"),
        "(spawn (call (. worker build) input))"
    );
    assert_eq!(expr_sexpr("spawn run(1) + 2"), "(+ (spawn (call run 1)) 2)");
    // `spawn(` is an ordinary call of an action labelled `spawn`.
    assert_eq!(expr_sexpr("spawn(1, 2)"), "(call spawn 1 2)");
    // With a space, `spawn` is the operator and its call may be grouped (#987).
    assert_eq!(
        expr_sexpr("spawn (worker.build(input))"),
        "(spawn (group (call (. worker build) input)))"
    );
    assert_rejects(
        "module app v1.0.0; main() is int { spawn (value); }",
        "spawn requires an action call",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { spawn value; }",
        "spawn requires an action call",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { await; }",
        "Expect expression.",
    );
}

#[test]
fn panic_takes_a_whole_expression() {
    assert_eq!(expr_sexpr("panic \"stop\""), "(panic \"stop\")");
    assert_eq!(expr_sexpr("panic a || b"), "(panic (|| a b))");
    assert_eq!(expr_sexpr("x + panic b"), "(+ x (panic b))");
    assert_rejects(
        "module app v1.0.0; main() is int { panic; }",
        "\"panic;\" is not supported; use \"throw;\" to rethrow.",
    );
}

#[test]
fn a_shorthand_argument_is_the_named_argument_of_its_name() {
    // #1567: `:id` reads as `id: id`, alone or mixed with long named arguments.
    assert_eq!(expr_sexpr("Customer(:id, :name)"), "(call Customer id:id name:name)");
    assert_eq!(
        expr_sexpr("Customer(:id, address: billing, :name,)"),
        "(call Customer id:id address:billing name:name)"
    );
    assert_eq!(expr_sexpr("mailer.send(:to)"), "(call (. mailer send) to:to)");
    for (source, expected) in [
        ("Customer(:name.trim())", "A shorthand argument is one name; write the named argument \"name: expression\""),
        ("Customer(:customer.name)", "A shorthand argument is one name"),
        ("Customer(:a + 1)", "A shorthand argument is one name"),
        ("Customer(:42)", "Expect a name after \":\": a shorthand argument is one name"),
        ("Customer(:)", "Expect a name after \":\""),
        ("Customer(: id)", "with no space after the colon"),
    ] {
        assert_rejects(&format!("module app v1.0.0; main() is int {{ {source}; 0; }}"), expected);
    }
}

#[test]
fn named_constructor_projections_are_removed() {
    for source in [
        "value ParsedInt(answer)",
        "value strings.ParsedInt(answer).less(100)",
        "of Outer(item: of Inner(source))",
    ] {
        assert_rejects(
            &format!("module app v1.0.0; main() is int {{ {source}; }}"),
            "Constructor projections have been removed",
        );
    }
    // `of(Max(1))` is an ordinary call; `of Max(1)` is a projection.
    assert_eq!(expr_sexpr("of(Max(1))"), "(call of (call Max 1))");
    // A lowercase juxtaposition is not a projection.
    assert_rejects(
        "module app v1.0.0; main() is int { of value; }",
        "Expect \";\" after expression.",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { of factory.build(); }",
        "Expect \";\" after expression.",
    );
    // Binary AND, not the removed `&` projection.
    assert_eq!(
        expr_sexpr("ParsedInt&(answer)"),
        "(& ParsedInt (group answer))"
    );
}

#[test]
fn removed_projection_spellings_have_migration_errors() {
    assert_rejects(
        "module app v1.0.0; main() is int { &parser(answer); }",
        "Constructor projections have been removed; use Type(args).method().",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { ParsedInt:(answer); }",
        "Constructor projections have been removed; use Type(args).method().",
    );
    assert_rejects(
        "module app v1.0.0; main() is int { f(Parsed:(x)); }",
        "Constructor projections have been removed; use Type(args).method().",
    );
}

#[test]
fn if_match_loop_and_try_expressions() {
    assert_eq!(
        body_sexpr("let v = if c { 1; } else { 2; };"),
        "(LetStatement name=v type=_ value=(if c {1} {2}))"
    );
    assert_rejects(
        "module app v1.0.0; main() is int { let x = if c { 1; }; }",
        "If expression requires else branch.",
    );
    // An `else if` link is an else block holding the nested `if` (#257).
    assert_eq!(
        body_sexpr("let x = if a { 1; } else if b { 2; } else { 3; };"),
        "(LetStatement name=x type=_ value=(if a {1} {(if b {2} {3})}))"
    );
    assert_rejects(
        "module app v1.0.0; main() is int { let x = if a { 1; } else if b { 2; }; }",
        "If expression requires else branch.",
    );
    assert_eq!(
        body_sexpr("let v = match x { case 1, 2 { a; } else { b; } };"),
        "(LetStatement name=v type=_ value=(MatchExpression subject=x cases=[(MatchCase patterns=[1 2] body={a})] else={b}))"
    );
    assert_eq!(
        body_sexpr("let value = loop { last 2; };"),
        "(LetStatement name=value type=_ value=(loop {(LastStatement value=2 condition=_)}))"
    );
    assert_eq!(
        body_sexpr("let value = try { 1; } catch error is int { 2; };"),
        "(LetStatement name=value type=_ value=(TryExpression body={1} catches=[(CatchClause name=error type=int body={2})]))"
    );
}

#[test]
fn generic_closers_split_compound_tokens() {
    for body in [
        "let value is Box<Box<int>> = Box();",
        "let value is Box<Box<int>>=Box();",
        "let value is Box<Box<Box<int>>>=Box();",
        "let value is Box<int>= Box();",
        "let value is Box<Box<int> > = Box(); value > other;",
        "let value is %string:Box<@int> = [:];",
    ] {
        common::parse_ok(&format!("module app v1.0.0; main() is int {{ {body} }}"));
    }
    // Expressions keep `>>` as a shift.
    assert_eq!(expr_sexpr("a >> b"), "(>> a b)");
}

/// Each pair of adjacent binary levels, loosest first, with one operator of
/// each: the tighter one groups first on either side, and an operator of
/// the same level groups left (#46).
#[test]
fn adjacent_precedence_levels_group_the_tighter_operator() {
    let levels = ["||", "&&", "<-", "==", "..", "<", "|", "^", "&", "<<", "+", "*"];
    for pair in levels.windows(2) {
        let (loose, tight) = (pair[0], pair[1]);
        assert_eq!(expr_sexpr(&format!("a {loose} b {tight} c")), format!("({loose} a ({tight} b c))"), "{loose} {tight}");
        assert_eq!(expr_sexpr(&format!("a {tight} b {loose} c")), format!("({loose} ({tight} a b) c)"), "{tight} {loose}");
    }
    for operator in levels.iter().filter(|&&operator| operator != "..") {
        assert_eq!(expr_sexpr(&format!("a {operator} b {operator} c")), format!("({operator} ({operator} a b) c)"));
    }
    assert_rejects("module app v1.0.0; main() is int { a .. b ..= c; }", "Range expressions cannot be chained.");
}

/// `test.throws(Type) { … }` (#216) is the `try` it means: the block, a
/// panic when nothing was thrown, and one catch of `Type` yielding the error.
#[test]
fn test_throws_is_a_try_with_one_catch() {
    let tree = body_sexpr("let refused = test.throws(Refused) { gate.check(0); };");
    assert!(tree.contains("TryExpr"), "{tree}");
    assert!(tree.contains("test.throws: the block did not throw Refused"), "{tree}");
    assert!(tree.contains("test.throws#error"), "{tree}");
    assert_rejects("module app v1.0.0; main() is int { test.throws(Refused); 0; }", "Expect a block after test.throws(Type)");
    // Elsewhere `throws` is an ordinary member.
    assert!(!body_sexpr("checker.throws(Refused);").contains("TryExpr"));
}

/// `test.case(name) { … }` (#809) is the `if` it means: `test.case` decides,
/// and the block runs in a `try` whose catch of `Error` fails the sub-case;
/// both close it with `test.case#end`.
#[test]
fn test_case_is_an_if_around_a_try_that_closes_the_sub_case() {
    let tree = body_sexpr("test.case(row.name()) { test.is(row.got(), 1); };");
    assert!(tree.contains("(if (call (. test case) (call (. row name)))"), "{tree}");
    assert!(tree.contains("test.case#error"), "{tree}");
    assert_eq!(tree.matches("(call (. test case#end))").count(), 2, "{tree}");
    assert!(tree.contains("catches=[(CatchClause name=test.case#error type=Error body={(call (. test fail) (call (. test.case#error text)))"), "{tree}");
    assert_rejects("module app v1.0.0; main() is int { test.case(\"x\"); 0; }", "Expect a block after test.case(name)");
    // `case` after anything but `test` is not this form.
    assert_eq!(
        common::parse_err("module app v1.0.0; main() is int { other.case(\"x\") { }; 0; }"),
        "Expect \";\" after expression."
    );
}

#[test]
fn map_values_may_start_with_a_parenthesis() {
    // #263: `key: (` is a map entry, not the removed `Type:(args)` projection.
    for (source, tree) in [
        ("[\"x\": (1 + 2)]", "(map \"x\":(group (+ 1 2)))"),
        ("[1: (2) + 1]", "(map 1:(+ (group 2) 1))"),
        ("[\"x\": (-1)]", "(map \"x\":(group (- 1)))"),
        ("[\"a\": 1, \"b\": (2 + 3) * 2]", "(map \"a\":1 \"b\":(* (group (+ 2 3)) 2))"),
        ("[x: (2)]", "(map x:(group 2))"),
        ("[LIMIT:(4)]", "(map LIMIT:(group 4))"),
        ("[\"o\": [\"i\": (7)]]", "(map \"o\":(map \"i\":(group 7)))"),
        ("[\"n\": (count(3)) * 2]", "(map \"n\":(* (group (call count 3)) 2))"),
    ] {
        assert_eq!(expr_sexpr(source), tree, "{source}");
    }
    // A named argument was never affected.
    assert_eq!(expr_sexpr("Box(a: (1) + 2)"), "(call Box a:(+ (group 1) 2))");
    // The removed spelling still gets its migration error, also as a map value,
    // and a broken entry a syntax error.
    for source in ["[\"a\": ParsedInt:(x)]", "[Point:(1)]"] {
        assert_rejects(
            &format!("module app v1.0.0; main() is int {{ let m = {source}; 0; }}"),
            "Constructor projections have been removed; use Type(args).method().",
        );
    }
    assert_rejects("module app v1.0.0; main() is int { let m = [\"a\": (]; 0; }", "Expect expression.");
    assert_rejects("module app v1.0.0; main() is int { let m = [\"a\": (1]; 0; }", "Expect \")\" after expression.");
}

/// #921: the compact `if` builds the very `if` the block form builds (spans aside).
#[track_caller]
fn same_as(compact: &str, block: &str) {
    assert_eq!(body_sexpr(compact), body_sexpr(block), "{compact}");
}

#[test]
fn compact_if_is_the_block_if() {
    // initializer, result, arguments, arithmetic and collections
    same_as("let x = if ready: 1 else: 0;", "let x = if ready { 1; } else { 0; };");
    // as the result of a body: an expression statement, as the block-form expression in that place
    assert_eq!(body_sexpr("if ready: 1 else: 0;"), body_sexpr("(if ready { 1; } else { 0; });").replace("(group ", "").replacen("))", ")", 1));
    same_as("let r = calculate(if enabled: 100 else: 50);", "let r = calculate(if enabled { 100; } else { 50; });");
    same_as("let x = 10 + (if flag: 5 else: 0);", "let x = 10 + (if flag { 5; } else { 0; });");
    same_as("let v = [1, if c: 2 else: 3, 4];", "let v = [1, if c { 2; } else { 3; }, 4];");
    same_as("let m = [\"k\": if c: 2 else: 3];", "let m = [\"k\": if c { 2; } else { 3; }];");
    same_as("let r = if value > 0: value else: 0;", "let r = if value > 0 { value; } else { 0; };");
    // the else branch is a whole expression, the lowest-precedence form
    same_as("let x = if c: 1 else: 2 + 3;", "let x = if c { 1; } else { 2 + 3; };");
    // line breaks do not matter
    same_as("let r = if condition:\n    calculate()\nelse:\n    fallback();", "let r = if condition { calculate(); } else { fallback(); };");
}

#[test]
fn compact_if_nests_and_else_goes_to_the_nearest_if() {
    // the inner `if` is the then branch; the first `else:` is its own
    assert_eq!(body_sexpr("let x = if a: if b: 1 else: 2 else: 3;"), "(LetStatement name=x type=_ value=(if a {(if b {1} {2})} {3}))");
    same_as("let x = if a: (if b: 1 else: 2) else: 3;", "let x = if a { (if b { 1; } else { 2; }); } else { 3; };");
    assert_eq!(body_sexpr("let x = if a: 1 else: if b: 2 else: 3;"), "(LetStatement name=x type=_ value=(if a {1} {(if b {2} {3})}))");
}

#[test]
fn compact_if_leaves_the_fallback_operator_alone() {
    // `else:` separates branches; a branch's fallback takes parentheses
    same_as("let x = if ready: value else: fallback;", "let x = if ready { value; } else { fallback; };");
    same_as("let x = if ready: (optional else 10) else: 0;", "let x = if ready { (optional else 10); } else { 0; };");
    same_as("let x = if ready: 10 else: (optional else 0);", "let x = if ready { 10; } else { (optional else 0); };");
    same_as("let x = if ready: items[0] else: 1;", "let x = if ready { items[0]; } else { 1; };");
    // the operator itself is unchanged
    assert_eq!(body_sexpr("let x = optional else 1;"), body_sexpr("let x = (optional) else 1;").replace("(group optional)", "optional"));
}

#[test]
fn compact_if_rejects_what_its_grammar_does_not_have() {
    let program = |body: &str| format!("module app v1.0.0; main() is int {{ {body} 0; }}");
    assert_rejects(&program("let x = if ready: 1;"), "A compact if needs an else branch");
    assert_rejects(&program("let x = if ready 1 else: 0;"), "Expect \"{\" or \":\" after the if condition");
    assert_rejects(&program("let x = if ready: 1 else 0;"), "writes \"else:\" before its other branch");
    assert_rejects(&program("let x = if ready: 1 else { 0; };"), "the forms do not mix");
    assert_rejects(&program("let x = if ready { 1; } else: 0;"), "A block if takes a block after \"else\"");
    assert_rejects(&program("if ready { 1; } else: 0;"), "A block if takes a block after \"else\"");
    assert_rejects(&program("let x = if ready: { 1; } else: { 0; };"), "not a block");
    assert_rejects(&program("let x = if ready: 1 else: { 0; };"), "not a block");
}

#[test]
fn block_if_is_unchanged() {
    assert_eq!(body_sexpr("let v = if c { 1; } else { 2; };"), "(LetStatement name=v type=_ value=(if c {1} {2}))");
    assert_eq!(body_sexpr("let x = if a { 1; } else if b { 2; } else { 3; };"),
        "(LetStatement name=x type=_ value=(if a {1} {(if b {2} {3})}))");
}

/// #958: an action value is called with every argument, so a default on an
/// anonymous action's parameter is rejected where it is written, at the value.
#[test]
fn anonymous_action_parameters_cannot_declare_defaults() {
    let wrap = |body: &str| format!("module app v1.0.0;\nmain() is int {{\n{body}\n0; }}");
    for (body, found) in [
        ("let f = (n is int = 1) is int { n; };", "1"),
        ("let f = (a is int, b is string = \"x\") is int { a; };", "\"x\""),
        ("let f = (a, b is int = 2 + 3) is int { a + b; };", "2 + 3"),
    ] {
        let (message, lexeme, line) = parse_in(&wrap(body), ParseMode::Full).expect_err(body);
        assert_eq!(message, "Anonymous action parameters cannot declare default values.", "{body}");
        assert_eq!((lexeme.as_str(), line), (found, 3), "{body}");
    }
}

/// #958: without defaults anonymous actions parse as before, and object
/// actions and constructors keep their defaults.
#[test]
fn anonymous_actions_without_defaults_and_object_defaults_still_parse() {
    common::parse_ok("module app v1.0.0; main() is int { let f = (n is int, s is string) is int { n; }; f(1, \"a\"); }");
    common::parse_ok("module app v1.0.0; object P { has n is int; P(n is int = 1) { self.n = n; } add(by is int = 1) is int { n + by; } } main() is int { 0; }");
}

/// #1458 F4: a fallback is a value, throw or panic; statement exits belong in if/match, or end a whole let (#1605).
#[test]
fn maybe_fallback_names_the_rejected_statement() {
    for statement in ["next", "last", "return 1"] {
        let name = statement.split_whitespace().next().unwrap();
        let refused = format!("After \"else\", a fallback must be a value expression, \"throw\" or \"panic\"; \"{name}\" is a statement. An exit ends only a whole let: `let x = source else {name}…;`; elsewhere use \"match\" or \"if\".");
        for body in [
            format!("let a = 10 + (m else {statement});"),
            format!("out.writeln(m else {statement});"),
            format!("a = m else {statement};"),
            format!("let a = [m else {statement}];"),
        ] {
            assert_rejects(&format!("module app; main() is int {{ let m is Maybe<int> = Maybe.none; {body} 0; }}"), &refused);
        }
        common::parse_ok(&format!("module app; main() is int {{ let m is Maybe<int> = Maybe.none; let a = m else {statement}; 0; }}"));
    }
    for fallback in ["1", "throw Problem()", "panic \"absent\"", "if true { 1; } else { 2; }", "loop { last 1; }", "next()", "last()", "return()"] {
        common::parse_ok(&format!("module app; main() is int {{ let m is Maybe<int> = Maybe.none; let a = m else {fallback}; 0; }}"));
    }
}

/// #1488: a compact match case is a value, throw or panic; an exit needs a block case.
#[test]
fn compact_case_names_the_rejected_statement() {
    for statement in ["next", "last", "return 1"] {
        let name = statement.split_whitespace().next().unwrap();
        assert_rejects(
            &format!("module app; main() is int {{ loop {{ let a = match 1 {{ case 1: {statement}; case _: 2; }}; last; }} 0; }}"),
            &format!("A compact match case holds a value expression, \"throw\" or \"panic\"; \"{name}\" is a statement. Use a block case for control flow: \"case … {{ … }}\"."),
        );
    }
    for value in ["1", "throw Problem()", "panic \"absent\"", "next()", "last()", "return()"] {
        common::parse_ok(&format!("module app; main() is int {{ let a = match 1 {{ case 1: {value}; case _: 2; }}; 0; }}"));
    }
}

/// #1569: an element or an entry of a collection literal takes a guard after it; a conditional value
/// before a guard is parenthesized.
#[test]
fn a_literal_element_or_entry_takes_a_guard() {
    assert_eq!(
        expr_sexpr("[\"build\", \"--release\" if release, 1..=3 if wide, [4 if deep] if nested]"),
        "(array \"build\" (\"--release\" if release) ((..= 1 3) if wide) ((array (4 if deep)) if nested))"
    );
    assert_eq!(
        expr_sexpr("[\"Accept\": json, \"Authorization\": token if signed && token != \"\"]"),
        "(map \"Accept\":json \"Authorization\":token if (&& signed (!= token \"\")))"
    );
    assert_eq!(expr_sexpr("[(if a: 1 else: 2) if c]"), "(array ((group (if a {1} {2})) if c))");
    assert_rejects(
        "module app; main() is int { let v = [if a: 1 else: 2 if c]; 0; }",
        "Put a conditional value in parentheses before its guard: \"(if … else …) if condition\".",
    );
    for broken in ["[1 if]", "[1 if c if d]", "[\"k\": 1 if]", "[1 if c: 2]"] {
        assert!(
            common::parse_in(&format!("module app; main() is int {{ let v = {broken}; 0; }}"), okkama_compiler::syntax::ParseMode::Full).is_err(),
            "{broken}"
        );
    }
}

/// Every collection metaoperator (#1571).
const METAOPERATORS: [&str; 12] = ["+", "-", "*", "/", "%", "&", "|", "^", "<", "<=", ">", ">="];

fn in_main(body: &str) -> String {
    format!("module app v1.0.0; main() is int {{ {body} 0; }}")
}

/// The one syntax error of `body` in `main`, and the program its quick fix makes.
fn refused(body: &str) -> (okkama_compiler::Diagnostic, Option<String>, String) {
    let text = in_main(body);
    let errors = okkama_compiler::syntax::parse(&common::source(&text), &Default::default()).expect_err(body);
    assert_eq!(errors.len(), 1, "{body}: {errors:?}");
    let error = errors.into_iter().next().unwrap();
    let fixed = error.fix.as_ref().map(|fix| {
        let mut fixed = text.clone();
        fixed.replace_range(fix.span.range(), &fix.text);
        fixed
    });
    let marked = text[error.span.range()].to_string();
    (error, fixed, marked)
}

// #1661: an operator alone in brackets, where a prefix expression may begin.
#[test]
fn bracketed_metaoperators() {
    for op in METAOPERATORS {
        assert_eq!(expr_sexpr(&format!("[{op}] xs")), format!("(reduce xs {op})"));
        assert_eq!(expr_sexpr(&format!("[{op}] [1, 2]")), format!("(reduce (array 1 2) {op})"));
        assert_eq!(expr_sexpr(&format!("[{op}](xs)")), format!("(reduce (group xs) {op})"));
        assert_eq!(expr_sexpr(&format!("[{op}]\n    // the operand\n    xs")), format!("(reduce xs {op})"));
        assert_eq!(expr_sexpr(&format!("[[{op}] xs]")), format!("(array (reduce xs {op}))"));
    }
    for (text, tree) in [
        // Postfix forms bind tighter, binary operators looser, and `else` belongs to the reduction.
        ("[+] matrix[0] else 0", "(OptionalFallback value=(reduce (index matrix 0) +) fallback=0)"),
        ("2 * ([+] xs else 0)", "(* 2 (group (OptionalFallback value=(reduce xs +) fallback=0)))"),
        ("[+] xs.map($ * 2)", "(reduce (call (. xs map) (* $ 2)) +)"),
        ("[+] xs == [+] ys", "(== (reduce xs +) (reduce ys +))"),
        ("a - [-] xs", "(- a (reduce xs -))"),
        ("![<] xs && [>] ys", "(&& (! (reduce xs <)) (reduce ys >))"),
        ("-[+] xs", "(- (reduce xs +))"),
        ("[+] -xs", "(reduce (- xs) +)"),
        ("[+] [+] xs", "(reduce (reduce xs +) +)"),
        ("xs[[+] ys]", "(index xs (reduce ys +))"),
        ("[a, [+] xs, [-1]]", "(array a (reduce xs +) (array (- 1)))"),
        // Everything else in brackets is what it was.
        ("[-1]", "(array (- 1))"),
        ("[-value]", "(array (- value))"),
        ("[-1, -2, -3]", "(array (- 1) (- 2) (- 3))"),
        ("[!a]", "(array (! a))"),
        ("[~a]", "(array (~ a))"),
        ("[]", "(array)"),
        ("[[1], [2]]", "(array (array 1) (array 2))"),
        ("[in]", "(array in)"),
        ("xs[-1]", "(index xs (- 1))"),
        ("xs[i + 1]", "(index xs (+ i 1))"),
        ("a < b", "(< a b)"),
    ] {
        assert_eq!(expr_sexpr(text), tree, "{text}");
    }
    for body in ["let xs = [:];", "let xs = [\"a\": -1];", "let ys = xs[1..3];", "let ys = xs[..3];", "let ys = xs[0, #];",
        "match xs { case []: 1; case [first, rest...]: 2; case [-1, _]: 3; case _: 4; }", "let r = qr/[+]/;", "let b = t =~ m/[-*]/;",
        "let ws = qw/[+] [<]/;", "let xs = [$];", "let x = @int(1, 2);", "let xs is @@int = [[1]];",
        // A statement that ends in a block does not take the brackets after it for an index.
        "if a { 1; } [+] xs;", "match a { case 1: 2; case _: 3; } [+] xs;", "loop { last; } [+] xs;", "for xs -> x { x; } [+] xs;",
        "if [<] xs { 1; }", "if [<=] [1, 2] { 1; }", "return [+] xs else 0;", "confirm [<] xs else throw E();"] {
        assert!(common::parse_in(&in_main(body), ParseMode::Full).is_ok(), "{body}");
    }
}

// #1661: both earlier spellings are refused, and the quick fix parses to the reduction it meant.
#[test]
fn obsolete_metaoperators_are_refused_with_a_fix() {
    for op in METAOPERATORS {
        let wanted = |text: &str| in_main(&format!("let x = {text};"));
        let notation = "Collection metaoperators use bracketed prefix notation. Write";
        for (old, new, marked) in [
            (format!("@{op} numbers"), format!("[{op}] numbers"), format!("@{op}")),
            (format!("@{op}(numbers)"), format!("[{op}] (numbers)"), format!("@{op}")),
            (format!("@{op} orders.map($.amount())"), format!("[{op}] orders.map($.amount())"), format!("@{op}")),
            (format!("numbers[{op}]"), format!("[{op}] numbers"), format!("numbers[{op}]")),
            (format!("orders.map($.amount())[{op}]"), format!("[{op}] orders.map($.amount())"), format!("orders.map($.amount())[{op}]")),
        ] {
            let (error, fixed, at) = refused(&format!("let x = {old};"));
            let shown = if old.starts_with(&format!("@{op}(")) { format!("@{op} (numbers)") } else { old.clone() };
            assert_eq!(error.message, format!("{notation} `{new}` instead of `{shown}`."));
            assert_eq!(at, marked);
            assert_eq!(fixed.as_deref(), Some(wanted(&new).as_str()), "{old}");
            assert!(common::parse_in(&fixed.unwrap(), ParseMode::Full).is_ok(), "{old}");
        }
        // `@ +` was an error already; it is the same mistake.
        let (error, fixed, _) = refused(&format!("let x = @ {op} numbers;"));
        assert_eq!(error.message, format!("{notation} `[{op}] numbers` instead of `@{op} numbers`."));
        assert_eq!(fixed, Some(wanted(&format!("[{op}] numbers"))));
    }
}

// #1661: a rewrite keeps comments, grouping and the order of evaluation, or is not offered.
#[test]
fn metaoperator_fixes_are_safe() {
    for (old, new) in [
        ("let x = -xs[+] else 0;", "let x = -[+] xs else 0;"),
        ("let x = a + xs[+];", "let x = a + [+] xs;"),
        ("let x = xs[+].or(0);", "let x = ([+] xs).or(0);"),
        ("let x = xs /* why */ [+] else 0;", "let x = [+] xs /* why */  else 0;"),
        ("let x = xs // why\n [+];", "let x = [+] xs // why\n ;"),
        ("let x = @+ /* why */ xs;", "let x = [+] /* why */ xs;"),
        ("let x = @+ xs\n    .map($)\n    .filter($);", "let x = [+] xs\n    .map($)\n    .filter($);"),
        ("let x = xs[ + ];", "let x = [+] xs;"),
    ] {
        let (error, fixed, _) = refused(old);
        assert_eq!(fixed, Some(in_main(new)), "{old}: {}", error.message);
        assert!(common::parse_in(&in_main(new), ParseMode::Full).is_ok(), "{new}");
    }
    // A long operand is not repeated in the message.
    let (error, ..) = refused("let x = @+ xs\n    .map($);");
    assert_eq!(error.message, "Collection metaoperators use bracketed prefix notation. Write `[+] …` instead of `@+ …`.");
    // A comment inside the operator would be lost.
    for old in ["let x = xs[/* why */ +];", "let x = @ /* why */ + xs;", "let x = [/* why */ +] xs;"] {
        assert_eq!(refused(old).1, None, "{old}");
    }
    // The operator has an operand of its own: something is missing before it, and moving it would be a guess.
    for (body, op) in [("let x = a [+] b;", "+"), ("let x = a\n    [<] [1, 2];", "<"), ("let x = a [*] (1..3);", "*")] {
        let (error, fixed, marked) = refused(body);
        assert_eq!(error.message, format!("A collection metaoperator begins an expression: put an operator or \";\" before `[{op}]`."));
        assert_eq!((fixed, marked), (None, format!("[{op}]")));
    }
}

#[test]
fn malformed_metaoperators() {
    for op in METAOPERATORS {
        for loose in [format!("[ {op} ]"), format!("[{op} ]"), format!("[ {op}]"), format!("[\n{op}]")] {
            let (error, fixed, marked) = refused(&format!("let x = {loose} xs;"));
            assert_eq!(error.message, format!("A collection metaoperator is one unit, with nothing inside the brackets but the operator. Write `[{op}]`."));
            assert_eq!(fixed, Some(in_main(&format!("let x = [{op}] xs;"))));
            assert_eq!(marked, loose);
        }
        for end in [";", " else 0;", ", 1;", ") ;", "] ;"] {
            let (error, _, marked) = refused(&format!("let x = [{op}]{end}"));
            assert_eq!(error.message, format!("Expected a collection expression after `[{op}]`."), "{end}");
            assert_eq!(marked, format!("[{op}]"));
        }
    }
    assert_eq!(refused("if [<] { 1; }").0.message, "Expected a collection expression after `[<]`.");
    let (error, fixed, _) = refused("let x = [ < = ] xs;");
    assert_eq!(error.message, "A collection metaoperator is one unit, with nothing inside the brackets but the operator. Write `[<=]`.");
    assert_eq!(fixed, Some(in_main("let x = [<=] xs;")));
    // An operator token that is not one of the twelve is refused, never a crash (#1619).
    for op in ["==", "!=", "&&", "||", "<<", ">>", ">>>", "<-", "!", "~", "**"] {
        let (error, fixed, marked) = refused(&format!("let x = [{op}] xs;"));
        assert_eq!(error.message, format!("Unsupported collection metaoperator `[{op}]`."));
        assert_eq!((fixed, marked), (None, format!("[{op}]")));
        assert_eq!(refused(&format!("let x = xs[{op}];")).0.message,
            format!("Unsupported collection metaoperator `[{op}]`. Collection metaoperators stand before the collection: `[+] numbers`."));
        assert_eq!(refused(&format!("let x = @{op} xs;")).0.message, format!("Unsupported collection metaoperator `@{op}`."));
    }
    // Spellings that were never accepted stay so.
    for text in ["(+) xs", "@(+) xs", "@[+] xs", "@{+} xs", "[+ xs]", "[++] xs", "[..] xs", "xs.reduce(0, +)", "xs.reduce([+])"] {
        assert!(common::parse_in(&in_main(&format!("let x = {text};")), ParseMode::Full).is_err(), "{text}");
    }
}

// #1570: syntax alone does not decide whether a call is a collection operation.
#[test]
fn element_shorthand_syntax() {
    assert_eq!(expr_sexpr("xs.map($ * $)"), "(call (. xs map) (* $ $))");
    assert_eq!(expr_sexpr("$"), "$");
    assert_rejects("module app v1.0.0; main() is int { [1].map($) -> x { x; }; 0; }",
        "Collection shorthand cannot be combined with an explicit functional block");
    assert_rejects("module app v1.0.0; action(_ is int) is int { 0; } main() is int { 0; }",
        "Standalone `_` cannot be a binding name; give the binding a name.");
    for body in ["let _ = 1;", "for [1] -> _ { 0; }", "[1].map() -> _ { 0; }", "let f = (_ is int) is int { 0; };"] {
        assert_rejects(&format!("module app v1.0.0; main() is int {{ {body} 0; }}"),
            "Standalone `_` cannot be a binding name; give the binding a name.");
    }

}

#[test]
fn element_shorthand_runtime_fixture_parses() {
    let text = include_str!("../../../../t/op/element-shorthand.ok");
    let source = okkama_compiler::SourceFile::new("element-shorthand.ok", text).unwrap();
    okkama_compiler::syntax::parse(&source, &Default::default()).unwrap();
}

// #1570: reduce's initial value belongs to the surrounding expression.
#[test]
fn element_shorthand_explicit_reduce_initial_value() {
    expr_sexpr("[1].map([2].reduce($) -> sum, x { sum + x; })");
    expr_sexpr("[true, false].filter($&&true)");
}

#[test]
fn array_selection_parser() {
    // #1599: commas in nested calls and ranges in nested literals remain local.
    for expr in ["xs[..]", "xs[..3]", "xs[..=2]", "xs[2..]", "xs[2..3]", "xs[2..=2]", "xs[# - 2..]", "xs[0, #]", "xs[f(1, 2), g(3, 4)..h(5, 6)]", "xs[indices[#]]", "m[#][#]", "xs[([0..3])[0], 2]", "xs[2..8, 10, 12..20, 23..=31, 34]"] {
        let text = format!("module app v1.0.0; main() is int {{ let a = {expr}; 0; }}");
        parse_in(&text, ParseMode::Full).unwrap_or_else(|e| panic!("{expr}: {e:?}"));
    }
    for expr in ["xs[]", "xs[1,]", "xs[,1]", "xs[1..=]", "xs[..=]", "xs[1..2..3]"] {
        let source = okkama_compiler::SourceFile::new("test.ok", format!("module app v1.0.0; main() is int {{ {expr}; 0; }}")).unwrap();
        assert!(okkama_compiler::syntax::parse(&source, &Default::default()).is_err(), "{expr}");
    }
    for expr in ["#", "xs[0] else #", "xs[..] else #"] {
        assert_rejects(&format!("module app v1.0.0; main() is int {{ {expr}; 0; }}"), "`#` is available only inside an array subscript.");
    }
}

#[test]
fn array_selection_error_spans() {
    // #1599: point at the offending selector token, including an unbound last index.
    for (expr, offending) in [("#", "#"), ("xs[..=]", "]"), ("xs[0,]", "]"), ("xs[1..2..3]", "..") ] {
        let text = format!("module app v1.0.0; main() is int {{ let a = {expr}; 0; }}");
        let source = okkama_compiler::SourceFile::new("test.ok", &text).unwrap();
        let errors = okkama_compiler::syntax::parse(&source, &Default::default()).unwrap_err();
        let span = errors[0].span;
        assert_eq!(&text[span.start as usize..span.end as usize], offending, "{expr}");
    }
}

#[test]
fn array_selection_keeps_other_syntax() {
    // #1599: `#` keeps regex syntax and removed directives keep their diagnostic.
    for expr in ["qr/a#b/", "text =~ m/a#b/", "xs[1 ^ 2]", "xs[~1]", "xs[last]", "[1..3, 5..=6]"] {
        common::parse_ok(&format!("module app v1.0.0; main() is int {{ let x = {expr}; 0; }}"));
    }
    common::parse_ok("module app v1.0.0; main() is int { confirm xs[0, 1] == [1, 2] else panic \"bad\"; 0; }");
    assert_rejects("module app v1.0.0; object A { #old }", "Action directives have been removed; use an explicit result type and an ordinary method call.");
}


/// #1568: membership shares equality precedence, and grouping makes chains explicit.
#[test]
fn membership_precedence_and_chains() {
    for (source, expected) in [
        ("a in 1..5 && b", "(&& (Membership value=a collection=(.. 1 5)) b)"),
        ("x + 1 in xs", "(Membership value=(+ x 1) collection=xs)"),
        ("!(a in b)", "(! (group (Membership value=a collection=b)))"),
        ("(a in b) == c", "(== (group (Membership value=a collection=b)) c)"),
    ] {
        assert_eq!(expr_sexpr(source), expected, "{source}");
    }
    for (source, message) in [
        ("a in b in c", "`in` does not chain: write (a in b) in c, or test each membership on its own."),
        ("a == b in c", "`in` does not chain with == or !=: put the comparison in parentheses, (a == b) in c."),
        ("a in b == c", "`in` does not chain with == or !=: put the membership in parentheses, (a in b) == c."),
        ("a != b in c", "`in` does not chain with == or !=: put the comparison in parentheses, (a == b) in c."),
        ("a in b != c", "`in` does not chain with == or !=: put the membership in parentheses, (a in b) == c."),
    ] {
        assert_eq!(common::parse_err(&format!("module app; main() is int {{ {source}; }}")), message);
    }
}

/// #1568: `in` was an identifier on develop and remains contextual.
#[test]
fn membership_preserves_in_identifiers() {
    common::parse_ok("module app; object Box { has in is int; Box(:in); value(in is int) is int { self.in + in; } } main() is int { let in = 3; let b = Box(in: in); b.value(in: in + 1); }");
    assert_eq!(expr_sexpr("in + 1"), "(+ in 1)");
    assert_eq!(expr_sexpr("x.in"), "(. x in)");
}

/// #1568: negation uses the ordinary boolean operator, with no negative membership syntax.
#[test]
fn membership_has_no_dedicated_negation() {
    for source in ["a not in b", "a !in b"] {
        assert_eq!(common::parse_err(&format!("module app; main() is int {{ {source}; }}")), "Expect \";\" after expression.");
    }
}

#[test]
fn interpolation_preserves_specs_and_parses_nested_expressions() {
    assert_eq!(
        expr_sexpr("`{{{year + 1:06}}}`"),
        r#"(InterpolatedString parts=[(Text value="{") (+ year 1) (FormatSpec value="06") (Text value="}")])"#
    );
    for expr in [
        "``",
        "`{customer::Public::name:<20}`",
        r#"`{render(map: ["}": 42], title: "{"):>12}`"#,
        r#"`{if ready { "yes"; } else { "no"; }:^5}`"#,
        "`{if ready: 2 else: 3:>10.2f}`",
        "`{`nested {n}`}{n:06}`",
        r#"`{```} \n {```}`"#,
        "`{amount /* } */ + 1:.2%}`",
    ] {
        let printed = expr_sexpr(expr);
        assert!(printed.starts_with("(InterpolatedString "), "{expr}: {printed}");
        assert!(!printed.contains("$interpolate"));
    }
}

#[test]
fn interpolation_rejects_missing_expressions_and_delimiters() {
    for (literal, reason) in [
        ("`{}`", "Expect an expression"),
        ("`{:06}`", "Expect an expression"),
        ("`{id:}`", "Expect a format specifier"),
        ("`{a b}`", "Expect '}'"),
        ("`{a:{w}}`", "format specifier"),
        ("`}`", "Unmatched"),
    ] {
        assert_rejects(&format!("module app; main() is int {{ let s = {literal}; 0; }}"), reason);
    }
}
