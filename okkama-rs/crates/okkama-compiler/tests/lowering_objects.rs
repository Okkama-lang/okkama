//! Lowering объектов: конструкторы, actions, successors, must-use (OIR-1 §8).

use okkama_compiler::SourceFile;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoweringError, lower_program};
use okkama_compiler::syntax::{self, ParseOptions};

const COUNTER: &str = "
object C {
    has n is int = 0;
    has m is int = 0;
    C() {}
    C(n is int) { n = n; confirm self.n >= 0; }
    inc() is ^C { ^n = n + 1; ^m = n; ^n = n + 10; }
    value() is int { n * 100 + m; }
    bump(by is int) is ^C { if by > 5 { ^n = n + by; } }
    add(value is int) is int { n + value; }
    add(value is string) is int { n; }
    twice() is int { self.helper() * 2; }
    hidden helper() is int { n; }
}
";

/// The passes without inlining and scalar replacement (#1112): these tests look at the calls lowering makes
/// (inlining has its own tests in scalar_replacement.rs).
const NO_INLINE: &str = "statics,regions,tail-calls,fold,hoist,dce,undef,jumps";
fn lower(text: &str) -> Result<ir::Module, LoweringError> {
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    okkama_compiler::lowering::with_passes(NO_INLINE, || lower_program(&program))
}

fn module(main: &str) -> ir::Module {
    let text = format!("module app v1.0.0;{COUNTER} main() is int {{ {main} }}");
    let module = lower(&text).unwrap_or_else(|error| panic!("{main}: {error}"));
    ir::verify(&module).expect("lowering output verifies");
    module
}

/// Листинг одной функции из модуля.
fn function(module: &ir::Module, symbol: &str) -> String {
    let text = module.to_string();
    let start = text
        .find(&format!("func @{symbol}("))
        .unwrap_or_else(|| panic!("@{symbol} in\n{text}"));
    let end = text[start..].find("\n}\n").expect("function end") + start + 3;
    text[start..end].to_string()
}

fn error(main: &str) -> LoweringError {
    lower(&format!(
        "module app v1.0.0;{COUNTER} main() is int {{ {main} }}"
    ))
    .expect_err(main)
}

#[test]
fn objects_and_defaults_are_declared_in_source_order() {
    let module = module("0;");
    let text = module.to_string();
    assert!(
        text.contains(concat!(
            "object C {\n",
            "    field n: int = @C.default.n\n",
            "    field m: int = @C.default.m\n",
            "}\n",
        )),
        "{text}"
    );
    // Defaults вычисляются всегда и до тела конструктора (R09).
    assert_eq!(
        function(&module, "C.new#1"),
        concat!(
            "func @C.new#1(%0: int) -> C [ctor C] {\n",
            "^b0:\n",
            "    %1: int = call @C.default.n()\n",
            "    %2: int = call @C.default.m()\n",
            "    %3: int = const 0\n",
            "    %4: bool = int.ge %0, %3\n",
            "    cond %4, ^b1, ^b2\n",
            "^b1:\n",
            "    %5: C = obj.new C { n: %0, m: %2 }\n",
            "    ret %5\n",
            "^b2:\n",
            "    trap confirm \"confirm failed\"\n",
            "}\n",
        )
    );
}

#[test]
fn successors_read_original_fields_and_stage_the_last_value() {
    let module = module("0;");
    assert_eq!(
        function(&module, "C.inc"),
        concat!(
            "func @C.inc(%0: C) -> ^C [successor C] {\n",
            "^b0:\n",
            "    %1: int = obj.get %0, n\n",
            "    %2: int = const 1\n",
            "    %3: int = int.add %1, %2\n",
            "    %4: int = obj.get %0, n\n",
            "    %5: int = obj.get %0, n\n",
            "    %6: int = const 10\n",
            "    %7: int = int.add %5, %6\n",
            "    %8: C = obj.next %0 { n: %7, m: %4 }\n",
            "    ret %8\n",
            "}\n",
        )
    );
    // Ветвь без `^n` передаёт исходное поле в слияние.
    let bump = function(&module, "C.bump");
    assert!(
        bump.contains("^b3(%7: int):\n    %8: C = obj.next %0 { n: %7 }\n"),
        "{bump}"
    );
    assert!(
        bump.contains("^b2:\n    %6: int = obj.get %0, n\n    br ^b3(%6)\n"),
        "{bump}"
    );
}

#[test]
fn rebinding_in_loops_and_branches_threads_values_through_parameters() {
    let module = module(
        "let c = C(); for 1..=3 -> i { c = c.inc(); } \
         if c.value() > 0 { c = c.bump(by: 7); } else { c = c.bump(1); } c.value();",
    );
    let main = function(&module, "main");
    assert!(main.contains("^b2(%4: int, %5: C):\n"), "{main}");
    assert!(
        main.contains("%7: ^C = call @C.inc(%5)\n    %8: C = succ.take %7\n"),
        "{main}"
    );
    assert!(main.contains("br ^b2(%10, %8)"), "{main}");
    // Обе ветви `if` перепривязывают `c`: значение приходит параметром.
    assert!(main.matches("succ.take").count() >= 3, "{main}");
    assert!(main.contains("(%"), "{main}");
}

#[test]
fn overloads_and_named_arguments_resolve_statically() {
    let module = module("let c = C(n: 4); c.add(1) + c.add(\"x\") + c.add(value: 2);");
    let main = function(&module, "main");
    assert!(main.contains("call @C.add#0(%"), "{main}");
    assert!(main.contains("call @C.add#1(%"), "{main}");
    assert!(main.contains("call @C.new#1(%"), "{main}");
}

/// Named arguments run as written, then left-out defaults in declaration
/// order (#1434, owner 2026-12-12); positional ones as written too.
#[test]
fn named_arguments_run_as_written_then_defaults() {
    let text = "module app v1.0.0;
object T { T(); a() is int { 1; } b() is int { 2; } c() is int { 3; } da() is int { 4; } db() is int { 5; } }
object K {
    K();
    f(a is int, b is int) is int { a - b; }
    d(a is int = T().da(), b is int = T().db(), c is int = 0) is int { a + b + c; }
}
object P { has x is int; has y is int; P(:x, :y); }
main() is int {
    let t = T();
    let k = K();
    let one = k.f(b: t.b(), a: t.a());
    let two = k.d(c: t.c(), a: t.a());
    let three = k.d(b: t.b());
    let four = k.f(t.a(), t.b());
    let p = P(y: t.b(), x: t.a());
    one + two + three + four;
}";
    let module = lower(text).unwrap_or_else(|error| panic!("{error}"));
    ir::verify(&module).expect("lowering output verifies");
    let main = function(&module, "main");
    let calls: Vec<&str> = main
        .lines()
        .filter_map(|line| line.split("call @T.").nth(1))
        .map(|rest| rest.split(['(', '#']).next().unwrap_or(rest))
        .filter(|name| *name != "new")
        .collect();
    assert_eq!(
        calls,
        ["b", "a", "c", "a", "db", "b", "da", "a", "b", "b", "a"],
        "{main}"
    );
}

#[test]
fn positional_prefix_runs_once_before_names_then_defaults() {
    let text = "module app;
object T { T(); a() is int { 1; } b() is int { 2; } c() is int { 3; } da() is int { 4; } db() is int { 5; } }
object K {
    K(x is int, y is int = T().da(), z is int = T().db(), u is int = 0, v is int = 0) {}
    f(x is int, y is int = T().da(), z is int = T().db(), u is int = 0, v is int = 0) is int { x + y + z + u + v; }
}
main() is int {
    let t = T();
    let k = K(t.a(), v: t.c(), u: t.b());
    k.f(t.a(), v: t.c(), u: t.b());
}";
    let module = lower(text).unwrap_or_else(|error| panic!("{error}"));
    ir::verify(&module).unwrap();
    let main = function(&module, "main");
    let calls: Vec<_> = main.lines()
        .filter_map(|line| line.split("call @T.").nth(1))
        .map(|rest| rest.split(['(', '#']).next().unwrap_or(rest))
        .filter(|name| *name != "new")
        .collect();
    assert_eq!(calls, ["a", "c", "b", "da", "db", "a", "c", "b", "da", "db"], "{main}");
}

#[test]
fn shorthand_constructors_are_specialized_by_given_fields() {
    let text = "module app v1.0.0;
object P { has a is int; has b is int = 2; P(:a, :b); sum() is int { a + b; } }
main() is int { P(a: 1).sum() + P(b: 3, a: 4).sum(); }";
    let module = lower(text).unwrap();
    ir::verify(&module).unwrap();
    assert_eq!(
        function(&module, "P.new#0"),
        concat!(
            "func @P.new#0(%0: int, %1: int) -> P [ctor P] {\n",
            "^b0:\n",
            "    %2: int = call @P.default.b()\n",
            "    %3: P = obj.new P { a: %0, b: %1 }\n",
            "    ret %3\n",
            "}\n",
        )
    );
    assert_eq!(
        function(&module, "P.new#0.a"),
        concat!(
            "func @P.new#0.a(%0: int) -> P [ctor P] {\n",
            "^b0:\n",
            "    %1: int = call @P.default.b()\n",
            "    %2: P = obj.new P { a: %0, b: %1 }\n",
            "    ret %2\n",
            "}\n",
        )
    );
}

#[test]
fn successor_results_follow_the_perl_must_use_rules() {
    for (body, expected) in [
        (
            "let c = C(); c.inc(); 0;",
            "Successor action result must be used",
        ),
        (
            "let c = C(); let d = c.inc(); let e = d; 0;",
            "Successor action result must be used; binding \"e\" can leave scope without consumption",
        ),
        (
            "let c = C(); { let d = c.inc(); } 0;",
            "Successor action result must be used; binding \"d\" can leave scope without consumption",
        ),
        (
            "let c = C(); let d = c.inc(); let f = 1 > 0; if f { d.value(); } 0;",
            "binding \"d\" can leave scope without consumption",
        ),
        // Тело цикла может не выполниться: обязательство переживает цикл.
        (
            "let c = C(); let d = c.inc(); for 1..=2 -> i { d = d.inc(); } 0;",
            "binding \"d\" can leave scope without consumption",
        ),
        (
            "let c = C(); let d = c.inc(); return 0;",
            "binding \"d\" can leave scope without consumption",
        ),
        (
            "let c = C(); for 1..=2 -> i { let d = c.inc(); next; } 0;",
            "binding \"d\" can leave scope without consumption",
        ),
    ] {
        let error = error(body);
        assert!(matches!(error, LoweringError::Invalid { .. }), "{body}");
        assert!(
            error.message().contains(expected),
            "{body}: {}",
            error.message()
        );
    }
    // Потребление: receiver, аргумент, привязка поля, возврат, хвост, rebind.
    for body in [
        "let c = C(); let d = c.inc(); d.value();",
        "let c = C(); let d = c.inc(); let e = d; e.value();",
        "let c = C(); c.inc().inc().value();",
        "let c = C(); let d = c.inc(); if true { d.value(); } else { d.value(); }",
        "let c = C(); c = c.inc(); c.value();",
        // Литеральное условие известно, как в анализаторе Perl.
        "let c = C(); let d = c.inc(); if true { d.value(); } 0;",
        // Rebind гасит и прежнее, и новое значение.
        "let c = C(); let d = c.inc(); d = d.inc(); 0;",
        "let c = C(); let d = c.inc(); for 1..=2 -> i { d = d.inc(); } d.value();",
        "let c = C(); let d = c.inc(); loop { d = d.inc(); last; } d.value();",
        "let c = C(); let d = c.inc(); if 1 > 0 { d = d.inc(); } d.value();",
        "let c = C(); for 1..=2 -> i { let d = c.inc(); d = d.inc(); } 0;",
    ] {
        module(body);
    }
}

#[test]
fn construction_and_access_errors_use_okkama_messages() {
    for (body, expected) in [
        (
            "C(1, 2).value();",
            "No constructor of \"C\" accepts (int, int)\nAvailable: C(); C(n is int)",
        ),
        ("C().missing();", "Object \"C\" has no action \"missing\""),
        (
            "C().add(true);",
            "No action \"add\" on object \"C\" accepts (bool)\nAvailable: add(value is int); add(value is string)",
        ),
        (
            "C().helper();",
            "Action \"helper\" on object \"C\" is hidden",
        ),
        (
            "let c = C(); c.n;",
            "Field \"n\" of object \"C\" is private; call an action instead",
        ),
        (
            "let x = 1; x = 2; x;",
            "Cannot rebind variable \"x\": type \"int\" has no successor actions",
        ),
        ("Missing();", "Undefined action \"Missing\""),
    ] {
        let error = error(body);
        assert!(
            matches!(error, LoweringError::Invalid { .. }),
            "{body}: {error:?}"
        );
        assert_eq!(error.message(), expected, "{body}");
    }
}

#[test]
fn constructor_bodies_follow_the_perl_scope_rules() {
    for (object, expected) in [
        (
            "object Q { has v is int; Q(v is int) { v = v; self.twice(); } twice() is int { v; } }",
            "Cannot call actions on self before construction completes",
        ),
        (
            "object Q { has v is int; has w is int; Q(v is int) { v = v; } }",
            "Object \"Q\" field \"w\" was not initialized",
        ),
        (
            "object Q { has v is int; Q(x is int) { confirm self.v > 0; v = x; } }",
            "Object \"Q\" field \"v\" is read before it is bound",
        ),
        (
            "object Q { has v is int; has w is int = 1; Q(x is int) { v = w; } }",
            "Undefined variable \"w\"",
        ),
        (
            "object Q { has v is int; Q(x is int) { v = x; return; } }",
            "`return` is not allowed in a constructor",
        ),
        (
            "object Q { has v is int = 0; Q(); next() is ^Q { return self; } }",
            "A successor action cannot return a replacement value",
        ),
        (
            "object Q { has v is int = 0; Q(); bumped() is ^Q { ^v = v + 1; self; } }",
            "A successor action cannot return a replacement value; its final expression would be discarded",
        ),
        (
            "role R { level() is int; } object Q does R { has v is int = 0; Q(); level() is int { v; } opened() is ^R { ^v = 1; } }",
            "Successor action \"opened\" on object \"Q\" must return ^Q; declare ^R in a role signature",
        ),
        (
            "object Q { has v is int = 0; Q(); touch() is int { ^v = 1; 0; } }",
            "`^field = value` is allowed only in successor actions",
        ),
    ] {
        let text = format!("module app v1.0.0; {object} main() is int {{ 0; }}");
        let error = lower(&text).expect_err(object);
        assert!(
            error.message().contains(expected),
            "{object}: {}",
            error.message()
        );
    }
}

#[test]
fn a_field_bound_on_some_paths_is_checked_after_the_body() {
    // Как в Perl: полноту проверяет конец конструктора, а не слияние ветвей.
    let module = lower(
        "module app v1.0.0; object Q { has v is int; Q(x is int) { if x > 0 { v = 1; } } } \
         main() is int { 0; }",
    )
    .expect("lowering succeeds");
    ir::verify(&module).expect("valid IR");
    let text = module.to_string();
    assert!(text.contains("= undef\n"), "{text}");
    assert!(
        text.contains("trap unbound \"Object \\\"Q\\\" field \\\"v\\\" was not initialized\""),
        "{text}"
    );
}

const ESCAPE: &str = "
module app v1.0.0;
object Leaf {
    has up is Tree;
    Leaf(:up);
    describe() is string { up.name(); }
}
object Tree {
    has name is string;
    has leaf is Maybe<Leaf>;
    Tree(name is string) { self.name = name; leaf = Maybe.some(Leaf(up: self)); }
    name() is string { name; }
    label() is string { self.name(); }
}
main() is int { let tree = Tree(\"oak\"); tree.label(); C().value(); }
";

#[test]
fn an_escaping_self_is_pending_until_its_constructor_returns() {
    let text = format!("{ESCAPE}{COUNTER}");
    let module = lower(&text).unwrap_or_else(|error| panic!("{error}"));
    ir::verify(&module).expect("lowering output verifies");
    // Only `Tree` hands out `self`: it alone gets the hidden field.
    let fields = |name: &str| -> Vec<String> {
        let object = module.objects.iter().find(|object| object.name == name).expect("object exists");
        object.fields.iter().map(|field| field.name.clone()).collect()
    };
    assert_eq!(fields("Tree"), ["name", "leaf", "$pending"]);
    assert_eq!(fields("Leaf"), ["up"]);
    assert_eq!(fields("C"), ["n", "m"]);
    // Built unbound by the early `self`, bound to false when the constructor returns.
    let ctor = function(&module, "Tree.new#0");
    assert!(ctor.contains("obj.new Tree { name: %0, leaf: %"), "{ctor}");
    assert!(ctor.contains("obj.init %"), "{ctor}");
    assert!(ctor.contains(", $pending, %"), "{ctor}");
    // Checked on entry to Tree's actions; a call on `self` inside them is not checked again.
    let label = function(&module, "Tree.label");
    assert_eq!(label.matches("obj.pending").count(), 1, "{label}");
    assert!(label.contains("trap pending"), "{label}");
    // A collaborator checks the receiver before the call.
    assert!(function(&module, "Leaf.describe").contains("obj.pending"));
    // Objects that never hand out `self` pay nothing.
    for symbol in ["C.value", "Leaf.new#0", "main"] {
        let listing = function(&module, symbol);
        if symbol == "main" {
            assert_eq!(listing.matches("obj.pending").count(), 1, "{listing}");
        } else {
            assert!(!listing.contains("obj.pending"), "{listing}");
        }
    }
}

/// #1475 (Bible 12.10): through a role or a bound action, an unfinished receiver is refused before the
/// arguments, as at a direct call: the role call asks `okkama.object.ready` (its action's name), the call of an
/// action value `okkama.closure.ready`, whose helpers are the functions of the bound actions it checks.
#[test]
fn a_call_through_a_role_or_an_action_value_checks_the_receiver_before_its_arguments() {
    let text = "
module app v1.0.0;
role R { read(value is int) is int; }
object Echo { Echo(); value() is int { 1; } }
object Node does R {
    has child is Child;
    Node() { child = Child(self); }
    read(value is int) is int { value; }
}
object Child {
    Child(n is Node) {
        let r is R = n;
        r.read(Echo().value());
        let action is (int) is int = n.read;
        action(Echo().value());
    }
}
main() is int { Node(); 0; }
";
    let module = lower(text).unwrap_or_else(|error| panic!("{error}"));
    ir::verify(&module).expect("lowering output verifies");
    let child = function(&module, "Child.new#0");
    let at = |needle: &str, from: usize| from + child[from..].find(needle).unwrap_or_else(|| panic!("{needle} in {child}"));
    let role_ready = at("okkama.object.ready", 0);
    let first_argument = at("@Echo.value", 0);
    let role_call = at("call.role", 0);
    assert!(role_ready < first_argument && first_argument < role_call, "{child}");
    let closure_ready = at("okkama.closure.ready", role_call);
    let second_argument = at("@Echo.value", role_call);
    let value_call = at("call.fn", role_call);
    assert!(closure_ready < second_argument && second_argument < value_call, "{child}");
    assert!(child.contains("\"read\""), "{child}");
    // The closure check knows `Node.read` as a bound action.
    let ready = module.functions.iter().find(|function| {
        function.attrs.iter().any(|attr| matches!(attr, ir::Attr::Intrinsic { name, .. } if name == "okkama.closure.ready"))
    }).expect("okkama.closure.ready");
    let helpers: Vec<&str> = ready.intrinsic_helpers().iter().map(|func| module.functions[func.0].symbol.as_str()).collect();
    assert_eq!(helpers, ["Node.read"]);
    // Where no unfinished object can be reached, nothing is checked: without a constructor that hands out
    // `self`, and with one whose object does not do the role and has no bound action taken.
    for (escaping, made) in [("", ""), ("object Up { has down is Down; Up() { down = Down(up: self); } } object Down { has up is Up; Down(:up); }", "Up();")] {
        let plain = lower(&format!("
module app v1.0.0;
role R {{ read(value is int) is int; }}
object Node does R {{ Node(); read(value is int) is int {{ value; }} }}
{escaping}
main() is int {{ {made} let r is R = Node(); let action is (int) is int = Node().read; r.read(1) + action(2); }}
")).unwrap_or_else(|error| panic!("{error}"));
        ir::verify(&plain).expect("lowering output verifies");
        let listing = function(&plain, "main");
        assert!(!listing.contains(".ready"), "{listing}");
    }
}

/// #970: a spread is not converted, so it fits a `...string` tail only as an
/// `@string`. A sole constructor of the right shape used to take a `...any` or
/// `...int` spread anyway and lowering built invalid IR; now the checker
/// reports it at the spread.
const JOINED: &str = "
object Joined {
    has parts is @string;
    Joined(values is ...string) { self.parts = values...; }
    count() is int { parts.size(); }
}
";

#[test]
fn a_spread_of_another_element_type_is_rejected_at_the_spread() {
    for (tail, element) in [("...any", "@any"), ("...int", "@int")] {
        let text = format!(
            "module app v1.0.0; {JOINED} object F {{ F(); make(values is {tail}) is int {{ Joined(values...).count(); }} }} \
             main() is int {{ 0; }}"
        );
        let error = lower(&text).unwrap_err();
        assert!(matches!(error, LoweringError::Invalid { .. }), "{tail}: {error:?}");
        assert_eq!(
            error.message(),
            format!("Constructor \"Joined\" takes ...string; a spread of {element} is not converted, so its elements must already be string"),
            "{tail}"
        );
        let at = text.rfind("Joined(values...)").unwrap() + "Joined(".len();
        assert_eq!((error.span().start as usize, error.span().end as usize), (at, at + "values...".len()), "{tail}");
    }
}

#[test]
fn a_string_spread_still_forwards_into_a_string_tail() {
    for make in [
        "make(values is ...string) is int { Joined(values...).count(); }",
        "make(values is ...string) is int { Joined(\"first\", values...).count(); }",
        "make(values is ...string) is int { let xs is @string = [\"a\", \"b\"]; Joined(xs...).count() + Joined(values...).count(); }",
        "make(values is ...string) is int { Joined([]...).count(); }",
    ] {
        let text = format!(
            "module app v1.0.0; {JOINED} object F {{ F(); {make} }} \
             main() is int {{ F().make(\"x\", \"y\"); }}"
        );
        let module = lower(&text).unwrap_or_else(|error| panic!("{make}: {error}"));
        ir::verify(&module).unwrap_or_else(|error| panic!("{make}: {error}"));
    }
}

/// #967: inferred fields reach the IR as typed fields; lowering repeats no
/// inference, and the program verifies like the written form.
#[test]
fn inferred_fields_lower_like_written_ones() {
    let program = |fields: &str| format!(
        "module app v1.0.0; object Counter {{ {fields} Counter(); \
         get() is int {{ value + label.length(); }} incremented() is ^Counter {{ ^value = value + 1; }} }} \
         main() is int {{ let c = Counter().incremented(); c.get(); }}"
    );
    let inferred = lower(&program("has value = 1; has label = \"ab\";")).unwrap_or_else(|error| panic!("{error}"));
    ir::verify(&inferred).expect("verifies");
    let written = lower(&program("has value is int = 1; has label is string = \"ab\";")).expect("written form");
    assert_eq!(inferred.to_string(), written.to_string());
}

/// The value `main` returns, compiled and run on Sparrow.
fn run(main: &str) -> i64 {
    let module = module(main);
    let program = okkama_compiler::codegen::sparrow::generate(&module).expect("codegen");
    sparrow_core::run(okkama_sparrow::encode(&program).expect("encode")).unwrap_or_else(|error| panic!("{main}: {error}"))
}

/// A rebind inside a block that stands in an operand, an argument, a match subject or a `try` body
/// is carried out of the loop or into the `catch` like one that stands directly in a statement
/// (#1001; it was lost: the variable kept its value from before the loop).
#[test]
fn rebinds_nested_in_expressions_are_carried() {
    let direct = run("let c = C(); for 1..=3 -> i { if i > 1 { c = c.inc(); } } c.value();");
    assert_eq!(direct, 2010);
    for nested in [
        "let c = C(); for 1..=3 -> i { let y = 1 + (if i > 1 { c = c.inc(); 1; } else { 0; }); } c.value();",
        "let c = C(); for 1..=3 -> i { let y = [i][0] + match i { case 1 { 0; } else { c = c.inc(); 1; } }; } c.value();",
        "let c = C(); for 1..=3 -> i { let y = c.add(if i > 1 { c = c.inc(); 1; } else { 0; }); } c.value();",
        "let c = C(); for 1..=9 -> k { last if k > 3; let y = (if k > 1 { c = c.inc(); 1; } else { 0; }) * 2; } c.value();",
    ] {
        assert_eq!(run(nested), direct, "{nested}");
    }
}

/// The `catch` of a `try` sees a rebind nested in an expression of the try body (#1001).
#[test]
fn a_catch_sees_rebinds_nested_in_the_try_body() {
    let text = format!(
        "module app v1.0.0;{COUNTER} enum Fault is Error = (bad); \
         main() is int {{ let c = C(); \
         let r = try {{ let y = 1 + (if true {{ c = c.inc(); 1; }} else {{ 0; }}); throw Fault.bad; 0; }} \
         catch error is Fault {{ c.value(); }}; r; }}"
    );
    let module = lower(&text).unwrap_or_else(|error| panic!("{error}"));
    ir::verify(&module).expect("lowering output verifies");
    let program = okkama_compiler::codegen::sparrow::generate(&module).expect("codegen");
    assert_eq!(sparrow_core::run(okkama_sparrow::encode(&program).expect("encode")).expect("run"), 1000);
}

// #1586: compare entire OIR modules, both before and after optimization.
#[test]
fn by_delegation_has_identical_oir() {
    let prefix = "module app; object Target { Target(); f(a is int, b is int) is int { a * 10 + b; } ping() is void {} async read() is int { 42; } } object W { has origin is Target; W(:origin); ";
    let suffix = " } async main() is int { let w = W(origin: Target()); w.ping(); w.f(2) + await w.read(); }";
    let delegated = format!("{prefix} f(a is int, b is int = 3) is int by origin; ping() is void by origin; async read() is int by origin; {suffix}");
    let handwritten = format!("{prefix} f(a is int, b is int = 3) is int {{ origin.f(a, b); }} ping() is void {{ origin.ping(); }} async read() is int {{ await origin.read(); }} {suffix}");
    for passes in ["none", "all"] {
        let compile = |text: &str| {
            let source = SourceFile::new("test.ok", text).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
            let module = okkama_compiler::lowering::with_passes(passes, || lower_program(&program)).unwrap();
            ir::verify(&module).unwrap();
            module.to_string()
        };
        assert_eq!(compile(&delegated), compile(&handwritten), "passes={passes}");
    }
}

// #1586: role dispatch and generic specialization also have no delegation overhead.
#[test]
fn by_delegation_generic_role_oir() {
    let delegated = "module app; role Reading<T> { read(value is T) is T; } \
        object Target<T> does Reading<T> { Target(); read(value is T) is T { value; } } \
        object W<T> does Reading<T> { has origin is Reading<T>; W(:origin); read(value is T) is T by origin; } \
        object Generic<T> { has origin is Target<T>; Generic(:origin); read(value is T) is T by origin; } \
        main() is int { let target is Target<int> = Target(); let w is W<int> = W(origin: target); \
        let g is Generic<int> = Generic(origin: target); w.read(1) + g.read(2); }";
    let handwritten = delegated.replace("by origin;", "{ origin.read(value); }");
    for passes in ["none", "all"] {
        let compile = |text: &str| {
            let source = SourceFile::new("test.ok", text).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
            let module = okkama_compiler::lowering::with_passes(passes, || lower_program(&program)).unwrap();
            ir::verify(&module).unwrap();
            module.to_string()
        };
        assert_eq!(compile(delegated), compile(&handwritten), "passes={passes}");
    }
}

#[test]
fn automatic_constructor_has_the_same_oir_as_an_all_fields_shorthand() {
    let text = "module app;
        object Point { has x is int; has y is int = 2; sum() is int { x + y; } }
        main() is int { Point(x: 1).sum() + Point(y: 3, x: 4).sum(); }";
    let automatic = lower(text).unwrap();
    let explicit = lower(&text.replace("sum() is", "Point(:x, :y); sum() is")).unwrap();
    ir::verify(&automatic).unwrap();
    for name in ["Point.new#0", "Point.new#0.x", "main"] {
        assert_eq!(function(&automatic, name), function(&explicit, name));
    }
}

#[test]
fn compound_successor_reads_receiver() {
    let program = "module app; object C { has n is int = 4; C(); change(n is int) is ^C {
        ^n = 80; ^n += n * 2; } value() is int { n; } }
        main() is int { let c = C(); let d = c.change(3); c.value() * 10 + d.value(); }";
    let expanded = program.replace("^n += n * 2", "^n = self.n + n * 2");
    assert_eq!(lower(program).unwrap().to_string(), lower(&expanded).unwrap().to_string());
}
