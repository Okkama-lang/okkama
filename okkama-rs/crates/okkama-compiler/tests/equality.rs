//! Static equality boundary (#1349), independent of optimization.
use okkama_compiler::{SourceFile, analysis::{self, SourceModule}, syntax::{self, ParseOptions}};

fn messages(text: &str) -> Vec<String> {
    let source = SourceFile::new("equality.ok", format!("module app v1.0.0; {text}")).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    let program = syntax::prune::desugar_test_items(program);
    match analysis::analyze_mode(vec![SourceModule { path: "app".into(), program: &program, imports: vec![], source: Some(&source), replaces_std: false }], 1, true) {
        Ok(_) => vec![],
        Err(errors) => errors.into_iter().map(|error| error.message).collect(),
    }
}

fn accepts(text: &str) {
    assert_eq!(messages(text), Vec::<String>::new(), "{text}");
}

fn refuses(text: &str, part: &str) {
    let errors = messages(text);
    assert!(errors.iter().any(|error| error.contains(part)), "{text}: {errors:?}");
}

const BOX: &str = "object Box<T> { has value is T; Box(:value); }";
const PAYMENT: &str = "enum PaymentResult = (pending, accepted(payment is any), rejected(reason is string));";

#[test]
fn opaque_fields_are_refused_at_every_entry_point() {
    for expression in ["b == b", "b != b", "[b] == [b]", "[b].contains(b)", "[b].index_of(b)", "[b] - [b]"] {
        refuses(&format!("{BOX} main() is int {{ let opaque is any = 1; let b is Box<any> = Box(value: opaque); {expression}; 0; }}"), "Box.value → any");
    }
    refuses(&format!("{BOX} test \"opaque\" {{ let opaque is any = 1; let b is Box<any> = Box(value: opaque); test.is(b, b); test.isnt(b, b); }} main() is int {{ 0; }}"), "Box.value → any");
    refuses("main() is int { let a is any = 1; a == a; 0; }", "Cannot compare");
    refuses("main() is int { let a is @any = [1]; a == a; 0; }", "Cannot compare");
}

#[test]
fn adt_boundary_and_unchanged_role_policy() {
    for expression in ["p == PaymentResult.pending", "PaymentResult.pending != p", "p == PaymentResult.rejected(\"x\")"] {
        accepts(&format!("{PAYMENT} main() is int {{ let p = PaymentResult.pending; {expression}; 0; }}"));
    }
    refuses("enum Grow<T> = (end, more(tail is Grow<@T>)); main() is int { 0; }", "grows its type arguments without bound");
    accepts("enum Expr = (num(n is int), add(children is @Expr)); main() is int { let e = Expr.num(1); e == e; 0; }");
    // Since #1352 a role never compares structurally.
    refuses("role Pricing { price() is int; } object P does Pricing { P(); price() is int { 1; } } object Q { Q(); equal(a is Pricing, b is Pricing) is bool { a == b; } } main() is int { 0; }", "Pricing is a role");
}

const PRICING: &str = "role Pricing { price() is int; } object P does Pricing { P(); price() is int { 1; } } \
    enum Payment = (pending, accepted(payment is Pricing), rejected(reason is string)); \
    object Order { has pricing is Pricing; Order(:pricing); }";

/// The owner's #1348 table with a role payload, and every comparison entry point (#1352): a role is refused at any
/// depth, through containers, fields, variants and generic arguments; tag tests and explicit public comparisons stay.
#[test]
fn roles_are_refused_at_every_depth_and_entry_point() {
    let setup = "let r is Pricing = P(); let x = Payment.pending; let y = Payment.pending; let o = Order(pricing: r);";
    for allowed in ["x == Payment.pending", "x != Payment.pending", "Payment.pending == x", "x == Payment.rejected(\"e\")",
        "Payment.pending == Payment.accepted(r)", "r.price() == r.price()", "let m is Maybe<Pricing> = Maybe.some(r); m == Maybe.none",
        "let m is Maybe<Pricing> = Maybe.some(r); m != Maybe<Pricing>.none"] {
        accepts(&format!("{PRICING} main() is int {{ {setup} {allowed}; 0; }}"));
    }
    for (refused, part) in [
        ("x == Payment.accepted(r)", "Payment.accepted(payment) → Pricing is a role"),
        ("x == y", "Pricing is a role"),
        ("let m is Maybe<Pricing> = Maybe.some(r); let absent is Maybe<Pricing> = Maybe.none; m == absent", "Pricing is a role"),
        ("let m is Maybe<Pricing> = Maybe.some(r); m == Maybe.some(r)", "Pricing is a role"),
        ("r == r", "Pricing is a role"),
        ("[r] == [r]", "Pricing is a role"),
        ("let m is Maybe<Pricing> = Maybe.some(r); [m] == [m]", "Pricing is a role"),
        ("o == o", "Order.pricing → Pricing is a role"),
        ("[\"k\": r] == [\"k\": r]", "Pricing is a role"),
        ("[o].contains(o)", "Pricing is a role"),
        ("[o].index_of(o)", "Pricing is a role"),
        ("[r] - [r]", "Pricing is a role"),
    ] {
        refuses(&format!("{PRICING} main() is int {{ {setup} {refused}; 0; }}"), part);
    }
    refuses(&format!("{PRICING} test \"roles\" {{ let r is Pricing = P(); test.is(r, r); }} main() is int {{ 0; }}"), "Pricing is a role");
    refuses(&format!("{PRICING} {BOX} object Same<T> {{ has a is T; Same(:a); same(b is T) is bool {{ a == b; }} }} main() is int {{ let r is Pricing = P(); let s = Same(a: r); 0; }}"), "Pricing is a role");
    let cas = format!("{PRICING} main() is int {{ let r is Pricing = P(); let a = Atomic(r); a.compare_and_replace(r, r); 0; }}");
    assert!(linked_messages(&cas).iter().any(|e| e.contains("compare_and_replace") && e.contains("Pricing is a role")), "{:?}", linked_messages(&cas));
    // Destructuring a role payload without comparing it stays legal.
    accepts(&format!("{PRICING} main() is int {{ let r is Pricing = P(); match Payment.accepted(r) {{ case Payment.accepted(p): p.price(); case _: 0; }} }}"));
}

#[test]
fn caps_recursion_and_constant_limits() {
    let cap = "object Owner { Owner(); shows View { number is int { 1; } } }";
    refuses(&format!("{cap} {BOX} main() is int {{ let b = Box(value: Owner()::View); b == b; [b].contains(b); [b] - [b]; 0; }}"), "Box.value → Owner::View");
    refuses(&format!("{cap} main() is int {{ let c = Owner()::View; c == c; 0; }}"), "Cannot compare");
    // Module constants cannot hold even a payload-free case of a variant today.
    refuses("const NONE is Maybe<any> = Maybe<any>.none; main() is int { 0; }", "cannot be computed by the compiler");
    accepts("object Node<T> { has kids is @Node<T>; has tag is T; Node(:kids, :tag); } main() is int { let n is Node<int> = Node(kids: [], tag: 1); n == n; 0; }");
    refuses("object Node<T> { has kids is @Node<T>; has tag is T; Node(:kids, :tag); } main() is int { let opaque is any = 1; let n is Node<any> = Node(kids: [], tag: opaque); n == n; 0; }", "Node.tag → any");
    refuses("enum E = (end, more(tail is @E), opaque(value is any)); main() is int { let e = E.end; e == e; 0; }", "Cannot compare");
}

#[test]
fn constructor_table_both_sides_and_operators() {
    for op in ["==", "!="] {
        for constructor in ["PaymentResult.pending", "PaymentResult.rejected(\"x\")"] {
            for expr in [format!("p {op} {constructor}"), format!("{constructor} {op} p")] {
                accepts(&format!("{PAYMENT} main() is int {{ let p = PaymentResult.accepted(1); {expr}; 0; }}"));
            }
        }
        for expr in [format!("p {op} PaymentResult.accepted(1)"), format!("PaymentResult.accepted(1) {op} p"), format!("p {op} p")] {
            refuses(&format!("{PAYMENT} main() is int {{ let p = PaymentResult.pending; {expr}; 0; }}"), "PaymentResult.accepted(payment) → any");
        }
        for expr in [format!("m {op} Maybe.none"), format!("Maybe<any>.none {op} m")] {
            accepts(&format!("main() is int {{ let opaque is any = 1; let m is Maybe<any> = Maybe.some(opaque); {expr}; 0; }}"));
        }
        for expr in [format!("m {op} absent"), format!("absent {op} m"), format!("m {op} m"), format!("m {op} Maybe<any>.some(opaque)"), format!("Maybe<any>.some(opaque) {op} m")] {
            refuses(&format!("main() is int {{ let opaque is any = 1; let m is Maybe<any> = Maybe.some(opaque); let absent is Maybe<any> = Maybe.none; {expr}; 0; }}"), "Cannot compare");
        }
        accepts(&format!("main() is int {{ let a is Maybe<int> = Maybe.some(1); let b is Maybe<int> = Maybe.none; a {op} b; 0; }}"));
    }
    accepts("main() is int { let p is Presence<any> = Presence.missing; p == Presence.missing; 0; }");
}

#[test]
fn dec04_payload_free_constructor_on_either_side_selects_tags_only() {
    for op in ["==", "!="] {
        for (left, right) in [("PaymentResult.pending", "PaymentResult.accepted(1)"), ("PaymentResult.accepted(1)", "PaymentResult.pending")] {
            accepts(&format!("{PAYMENT} main() is int {{ {left} {op} {right}; 0; }}"));
        }
        // Tag-only equality must not introduce a generic payload obligation (#1350).
        for (left, right) in [("Maybe<T>.none", "Maybe.some(value)"), ("Maybe.some(value)", "Maybe<T>.none")] {
            accepts(&format!("object Tags<T> {{ Tags(); eq(value is T) is bool {{ {left} {op} {right}; }} }} main() is int {{ let instance is Tags<any> = Tags(); 0; }}"));
        }
    }
}

#[test]
fn dec04_both_payload_constructors_require_their_own_fields() {
    let decl = "enum E = (end, bad(value is any), other(value is any), good(value is string));";
    for op in ["==", "!="] {
        for (left, right) in [("E.bad(1)", "E.other(2)"), ("E.other(2)", "E.bad(1)"), ("E.bad(1)", "E.bad(2)"), ("E.bad(2)", "E.bad(1)"), ("E.bad(1)", "E.good(\"x\")"), ("E.good(\"x\")", "E.bad(1)")] {
            refuses(&format!("{decl} main() is int {{ {left} {op} {right}; 0; }}"), "→ any");
        }
        // Even unequal tags require the second constructor's generic payload.
        let decl = format!("object Values<T> {{ Values(); eq(value is T) is bool {{ Choice<T>.good(\"x\") {op} Choice.bad(value); }} }} enum Choice<T> = (good(value is string), bad(value is T));");
        refuses(&format!("{decl} main() is int {{ let instance is Values<any> = Values(); 0; }}"), "Choice.bad(value) → any");
        accepts(&format!("{decl} main() is int {{ let instance is Values<int> = Values(); 0; }}"));
    }
}

#[test]
fn dec04_explicit_type_arguments_and_grouping_select_cases() {
    let decl = "enum Reading<T> = (missing, value(item is T), opaque(item is any)); role Pricing { price() is int; } object P does Pricing { P(); price() is int { 1; } }";
    for op in ["==", "!="] {
        for (bound, constructor) in [("Maybe<Pricing>", "Maybe<Pricing>.none"), ("Reading<int>", "Reading<int>.missing"), ("Maybe<any>", "(Maybe<any>.none)"), ("PaymentResult", "(PaymentResult.rejected(\"x\"))")] {
            for expression in [format!("v {op} {constructor}"), format!("{constructor} {op} v")] {
                accepts(&format!("{PAYMENT} {decl} object Check {{ Check(); eq(v is {bound}) is bool {{ {expression}; }} }} main() is int {{ 0; }}"));
            }
        }
        accepts(&format!("main() is int {{ let m is Maybe<any> = Maybe.none; m {op} (Maybe.none); 0; }}"));
        for expression in [format!("(PaymentResult.accepted(1)) {op} PaymentResult.rejected(\"x\")"), format!("PaymentResult.rejected(\"x\") {op} (PaymentResult.accepted(1))")] {
            refuses(&format!("{PAYMENT} main() is int {{ {expression}; 0; }}"), "accepted(payment)");
        }
    }
}

#[test]
fn bindings_and_calls_do_not_select_a_case() {
    for expr in ["p == Maker().value()", "Maker().value() != p", "p == q", "q != p"] {
        refuses(&format!("{PAYMENT} object Maker {{ Maker(); value() is PaymentResult {{ PaymentResult.pending; }} }} main() is int {{ let p = PaymentResult.pending; let q = PaymentResult.pending; {expr}; 0; }}"), "accepted(payment)");
    }
    accepts(&format!("{PAYMENT} main() is int {{ let p = PaymentResult.pending; p == (PaymentResult.rejected(\"x\")); 0; }}"));
}

#[test]
fn qualified_constructors_resolve_without_treating_value_members_as_constructors() {
    let library_source = SourceFile::new("model.ok", format!("module model v1.0.0; {PAYMENT}")).unwrap();
    let library = syntax::parse(&library_source, &ParseOptions::default()).unwrap();
    for (expression, allowed) in [
        ("p == model.PaymentResult.pending", true),
        ("model.PaymentResult.rejected(\"x\") != p", true),
        ("p == model.PaymentResult.accepted(1)", false),
    ] {
        let source = SourceFile::new("qualified.ok", format!("module app v1.0.0; import \"model\"; main() is int {{ let p = model.PaymentResult.pending; {expression}; 0; }}")).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
        let result = analysis::analyze(vec![
            SourceModule { path: "model".into(), program: &library, imports: vec![], source: Some(&library_source), replaces_std: false },
            SourceModule { path: "app".into(), program: &program, imports: program.imports.iter().map(|i| (0, i)).collect(), source: Some(&source), replaces_std: false },
        ]);
        if allowed {
            assert!(result.is_ok(), "{expression}: {:?}", result.err());
        } else {
            assert!(result.err().unwrap().iter().any(|error| error.message.contains("accepted(payment)")));
        }
    }
    refuses(&format!("{PAYMENT} object Maker {{ Maker(); pending() is PaymentResult {{ PaymentResult.pending; }} }} main() is int {{ let p = PaymentResult.pending; let PaymentResult = Maker(); p == PaymentResult.pending(); 0; }}"), "accepted(payment)");
}

#[test]
fn selected_payload_checks_substitution_and_each_named_field() {
    let decls = "enum E<T> = (end, selected(first is int, second is T));";
    accepts(&format!("{decls} main() is int {{ let e is E<string> = E.end; e == E.selected(1, \"x\"); 0; }}"));
    refuses(&format!("{decls} main() is int {{ let opaque is any = 1; let e is E<any> = E.end; e == E.selected(1, opaque); 0; }}"), "E.selected(second) → any");
    refuses("native object Handle; object Box { has hidden is Handle; Box(:hidden); eq() is bool { self == self; } } main() is int { 0; }", "Box.hidden → Handle");
    let decls = "object Owner { Owner(); shows View { number is int { 1; } } } object Wrapped { has view is Owner::View; Wrapped(:view); } enum E = (end, bad(value is Wrapped));";
    accepts(&format!("{decls} main() is int {{ let e = E.end; e == E.end; 0; }}"));
    refuses(&format!("{decls} main() is int {{ let e = E.end; e == E.bad(Wrapped(view: Owner()::View)); 0; }}"), "E.bad(value) → Wrapped.view → Owner::View");
}

#[test]
fn collections_and_assertions_always_use_general_comparability() {
    for expr in ["[p] == [PaymentResult.pending]", "[p] != [p]", "[\"k\": p] == [\"k\": p]", "[p].contains(PaymentResult.pending)", "[p].index_of(PaymentResult.pending)", "[p] - [PaymentResult.pending]"] {
        refuses(&format!("{PAYMENT} main() is int {{ let p = PaymentResult.pending; {expr}; 0; }}"), "accepted(payment)");
    }
    for assertion in ["is", "isnt"] {
        refuses(&format!("{PAYMENT} test \"opaque\" {{ let p = PaymentResult.pending; test.{assertion}(p, PaymentResult.pending); }}"), "accepted(payment)");
        accepts(&format!("{BOX} test \"comparable\" {{ let b = Box(value: 1); test.{assertion}(b, b); test.{assertion}([], [1]); }}"));
    }
    // Map subtraction compares keys only, including when values contain any.
    accepts("main() is int { let m is %string:any = [\"k\": 1]; m - m; 0; }");
}

#[test]
fn nested_object_paths_and_caps_at_every_entry() {
    let decls = "object Leaf { has secret is any; Leaf(:secret); } object Order { has items is @%string:Leaf; Order(:items); }";
    for expr in ["o == o", "o != o", "[o].contains(o)", "[o].index_of(o)", "[o] - [o]"] {
        refuses(&format!("{decls} main() is int {{ let o = Order(items: [[\"k\": Leaf(secret: 1)]]); {expr}; 0; }}"), "Order.items → @%string:Leaf → %string:Leaf → Leaf.secret → any");
    }
    let decls = format!("object Owner {{ Owner(); shows View {{ number is int {{ 1; }} }} }} {BOX}");
    for expr in ["b == b", "b != b", "[b] == [b]", "[b].contains(b)", "[b].index_of(b)", "[b] - [b]"] {
        refuses(&format!("{decls} main() is int {{ let b = Box(value: Owner()::View); {expr}; 0; }}"), "Box.value → Owner::View");
    }
    for assertion in ["is", "isnt"] {
        refuses(&format!("{decls} test \"cap\" {{ let b = Box(value: Owner()::View); test.{assertion}(b, b); }}"), "Box.value → Owner::View");
    }
}

#[test]
fn value_patterns_use_general_comparability() {
    refuses(&format!("{BOX} main() is int {{ let opaque is any = 1; let b is Box<any> = Box(value: opaque); match b {{ case b {{ 1; }} else {{ 0; }} }}; 0; }}"), "Box.value → any");
    accepts(&format!("{BOX} main() is int {{ let b = Box(value: 1); match b {{ case b {{ 1; }} else {{ 0; }} }}; 0; }}"));
}

#[test]
fn recursive_summaries_substitute_only_reachable_parameters() {
    let nodes = "object Node<T> { has kids is @Branch<T>; Node(:kids); } object Branch<U> { has parents is %string:Node<U>; has tag is U; Branch(:parents, :tag); }";
    accepts(&format!("{nodes} main() is int {{ let n is Node<int> = Node(kids: []); n == n; 0; }}"));
    refuses(&format!("{nodes} main() is int {{ let n is Node<any> = Node(kids: []); n == n; 0; }}"), "Branch.tag → any");
    let enums = "enum A<T> = (end, more(items is @B<T>)); enum B<U> = (end, more(items is %string:A<U>), tag(value is U));";
    accepts(&format!("{enums} main() is int {{ let a is A<int> = A.end; a == a; 0; }}"));
    refuses(&format!("{enums} main() is int {{ let a is A<any> = A.end; a == a; 0; }}"), "B.tag(value) → any");
    // The unused parameter is not an obligation; action/future results are identity leaves.
    accepts("object Phantom<T> { has kids is @Phantom<T>; Phantom(:kids); } main() is int { let p is Phantom<any> = Phantom(kids: []); p == p; 0; }");
    accepts("object Identity { Identity(); eq(a is () is any, b is Future<any>) is bool { a == a && b == b; } } main() is int { 0; }");
    refuses("object Bad { has kids is @Bad; has secret is any; Bad(:kids, :secret); } main() is int { let b = Bad(kids: [], secret: 1); b == b; 0; }", "Bad.secret → any");
}

#[test]
fn recursive_selected_payload_uses_general_rule_for_recursive_fields() {
    let decls = "enum E = (end, text(value is string), more(items is @E), bad(value is any));";
    accepts(&format!("{decls} main() is int {{ let e = E.end; e == E.end; E.text(\"x\") != e; 0; }}"));
    refuses(&format!("{decls} main() is int {{ let e = E.end; e == E.more([]); 0; }}"), "E.more(items)");
    refuses(&format!("{decls} main() is int {{ let e = E.end; e == e; 0; }}"), "E.bad(value)");
    accepts("enum E<T> = (end, text(value is T), more(items is @Maybe<E<T>>)); main() is int { let e is E<int> = E.end; e == e; e == E.more([]); 0; }");
}

#[test]
fn permitted_objects_roles_and_containers_remain_comparable() {
    for expr in ["b == b", "b != b", "[b] == [b]", "[b].contains(b)", "[b].index_of(b)", "[b] - [b]", "[\"k\": b] == [\"k\": b]"] {
        accepts(&format!("{BOX} main() is int {{ let b = Box(value: 1); {expr}; 0; }}"));
    }
    // Since #1352 a role nested in objects, containers and ADTs is refused at each entry point.
    for expr in ["o == o", "[o].contains(o)", "[o].index_of(o)", "[o] - [o]", "m == m"] {
        refuses(&format!("role Pricing {{ price() is int; }} object P does Pricing {{ P(); price() is int {{ 1; }} }} object Order {{ has pricing is @%string:Pricing; Order(:pricing); }} main() is int {{ let r is Pricing = P(); let o = Order(pricing: [[\"k\": r]]); let m is Maybe<Pricing> = Maybe.some(r); {expr}; 0; }}"), "Pricing is a role");
    }
    accepts("main() is int { [] == []; [:] == [:]; [[]] == [[1]]; 1 == 1; byte(1) != byte(2); 1.0 == 1.0; (1 / 2) == (1 / 2); 0; }");
    refuses("main() is int { 1 == 1.0; 0; }", "Cannot compare int and float");
}

#[test]
fn constant_equality_agrees_with_runtime_categories() {
    accepts("enum E = (a, b); const SAME = [1, 2] == [1, 2]; const DIFF = E.a != E.b; main() is int { confirm SAME && DIFF; 0; }");
    refuses("const BAD = 1 == 1.0; main() is int { 0; }", "Cannot compare");
}

struct Stdlib;

impl okkama_compiler::lowering::ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<okkama_compiler::lowering::LoadedModule>, String> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(format!("{path}.ok"));
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let id = file.to_string_lossy().into_owned();
        let source = SourceFile::new(id.clone(), text).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|errors| format!("{errors:?}"))?;
        Ok(Some(okkama_compiler::lowering::LoadedModule { id, source, program: syntax::prune::strip_test_items(program) }))
    }
}

#[test]
fn constructor_values_and_effects_on_both_engines_with_and_without_passes() {
    use okkama_compiler::{codegen, ir, lowering};
    let text = r#"module app v1.0.0;
        import "async/atomic" take Atomic;
        enum PaymentResult = (pending, accepted(payment is any), rejected(reason is string), cancelled(reason is string));
        enum Reading<T> = (missing, value(item is T), opaque(item is any));
        enum Expr = (end, number(n is int), more(children is @Expr));
        enum Pair = (end, values(first is int, second is string));
        enum Recursive = (end, text(value is string), more(children is @Recursive), bad(value is any));
        enum Generic<T> = (end, full(item is T), bad(value is any));
        object Effects {
            has log is Atomic<string>;
            Effects(:log);
            left() is PaymentResult { log.replace(log.value() + "L"); PaymentResult.pending; }
            argument() is string { log.replace(log.value() + "R"); "error"; }
            text(label is string) is string { log.replace(log.value() + label); label; }
            opaque() is any { log.replace(log.value() + "O"); 1; }
        }
        main() is int {
            let p = PaymentResult.accepted(1);
            confirm p != PaymentResult.pending && PaymentResult.pending != p;
            confirm !(p == PaymentResult.pending) && !(PaymentResult.pending == p);
            let r = PaymentResult.rejected("error");
            confirm r == PaymentResult.rejected("error") && PaymentResult.rejected("error") == r;
            confirm !(r != PaymentResult.rejected("error")) && !(PaymentResult.rejected("error") != r);
            confirm r != PaymentResult.rejected("other") && PaymentResult.rejected("other") != r;
            confirm !(r == PaymentResult.rejected("other")) && !(PaymentResult.rejected("other") == r);
            confirm !(p == PaymentResult.rejected("error")) && PaymentResult.rejected("error") != p;
            confirm PaymentResult.accepted(1) != PaymentResult.pending;
            confirm PaymentResult.pending != PaymentResult.accepted(1);
            confirm !(PaymentResult.pending == PaymentResult.accepted(1));
            confirm !(PaymentResult.accepted(1) == PaymentResult.pending);
            confirm PaymentResult.rejected("x") == PaymentResult.rejected("x");
            confirm !(PaymentResult.rejected("x") != PaymentResult.rejected("x"));
            confirm PaymentResult.rejected("x") != PaymentResult.rejected("y");
            confirm PaymentResult.rejected("y") != PaymentResult.rejected("x");
            confirm !(PaymentResult.rejected("x") == PaymentResult.rejected("y"));
            confirm !(PaymentResult.rejected("y") == PaymentResult.rejected("x"));
            confirm PaymentResult.rejected("x") != PaymentResult.cancelled("x");
            confirm PaymentResult.cancelled("x") != PaymentResult.rejected("x");
            confirm !(PaymentResult.rejected("x") == PaymentResult.cancelled("x"));
            confirm !(PaymentResult.cancelled("x") == PaymentResult.rejected("x"));
            let reading is Reading<int> = Reading.opaque(1);
            confirm Reading<int>.missing != reading && reading != Reading<int>.missing;
            confirm !(Reading<int>.missing == reading) && !(reading == Reading<int>.missing);
            confirm (PaymentResult.rejected("x")) == PaymentResult.rejected("x");
            confirm PaymentResult.rejected("x") == (PaymentResult.rejected("x"));
            let opaque is any = 1;
            let m is Maybe<any> = Maybe.some(opaque);
            confirm m != Maybe.none && Maybe<any>.none != m;
            confirm !(m == Maybe.none) && !(Maybe<any>.none == m);
            confirm m != (Maybe.none) && (Maybe<any>.none) != m;
            confirm !(m == (Maybe.none)) && !((Maybe<any>.none) == m);
            confirm (Maybe<any>.none) != (Maybe<any>.some(opaque));
            confirm (Maybe<any>.some(opaque)) != (Maybe<any>.none);
            let absent is Maybe<any> = Maybe.none;
            confirm absent == Maybe.none && Maybe<any>.none == absent;
            let a is Maybe<int> = Maybe.some(1);
            let b is Maybe<int> = Maybe.some(1);
            confirm a == b;
            let e = Expr.more([Expr.number(1)]);
            confirm e == Expr.more([Expr.number(1)]);
            confirm Expr.more([Expr.number(1)]) == e;
            confirm e != Expr.more([Expr.number(2)]) && e != Expr.end;
            let f = Expr.more([Expr.number(1)]);
            confirm e == f;
            let pair = Pair.values(1, "x");
            confirm pair == Pair.values(1, "x");
            confirm pair != Pair.values(1, "y") && pair != Pair.values(2, "x");
            let recursive = Recursive.bad(1);
            confirm recursive != Recursive.end && Recursive.end != recursive;
            confirm recursive != Recursive.text("x");
            let recursive_text = Recursive.text("x");
            confirm recursive_text == Recursive.text("x");
            confirm Recursive.text("y") != recursive_text;
            let generic is Generic<string> = Generic.end;
            confirm generic != Generic.full("x");
            let generic_full is Generic<string> = Generic.full("x");
            confirm Generic<string>.full("x") == generic_full;
            let log = Atomic("");
            let effects = Effects(log: log);
            confirm effects.left() != PaymentResult.rejected(effects.argument());
            confirm log.value() == "LR";
            log.replace("");
            confirm PaymentResult.rejected(effects.argument()) != effects.left();
            confirm log.value() == "RL";
            log.replace("");
            confirm PaymentResult.pending != PaymentResult.accepted(effects.opaque());
            confirm PaymentResult.accepted(effects.opaque()) != PaymentResult.pending;
            confirm !(PaymentResult.pending == PaymentResult.accepted(effects.opaque()));
            confirm !(PaymentResult.accepted(effects.opaque()) == PaymentResult.pending);
            confirm log.value() == "OOOO";
            log.replace("");
            confirm PaymentResult.rejected(effects.text("L")) != PaymentResult.cancelled(effects.text("R"));
            confirm !(PaymentResult.cancelled(effects.text("L")) == PaymentResult.rejected(effects.text("R")));
            confirm log.value() == "LRLR";
            log.replace("");
            confirm PaymentResult.rejected(effects.argument()) == PaymentResult.rejected(effects.argument());
            confirm log.value() == "RR";
            0;
        }"#;
    let source = SourceFile::new("values.ok", text).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    for passes in ["none", "all"] {
        let module = lowering::with_passes(passes, || lowering::lower_linked(&program, source.name(), &mut Stdlib)).unwrap();
        ir::verify(&module).unwrap();
        let bytes = okkama_sparrow::encode(&codegen::sparrow::generate(&module).unwrap()).unwrap();
        for engine in [sparrow_core::Engine::Jit, sparrow_core::Engine::Interpreter] {
            let limits = sparrow_core::budget::Limits { steps: Some(100_000), ..Default::default() };
            let observed = sparrow_core::observe(engine, bytes.clone(), vec![], limits).unwrap();
            assert_eq!(observed.result, Ok(0), "{passes}, {engine:?}");
            assert!(observed.stdout.is_empty() && observed.stderr.is_empty(), "{observed:?}");
        }
    }
}


// #1350: the declaration owes equality even if its comparing action is unused.
const COMPARED: &str = "object Box<T> { has value is T; Box(:value); equal(other is T) is bool { value == other; } }";

#[test]
fn generic_direct_obligations_are_checked_at_written_and_inferred_instances() {
    for construction in ["let b is Box<any> = Box(value: opaque);", "let b = Box(value: opaque);"] {
        refuses(&format!("{COMPARED} main() is int {{ let opaque is any = 1; {construction} 0; }}"), "Generic parameter \"T\" for object \"Box\" is compared");
    }
    refuses(&format!("{COMPARED} object Holder {{ has hidden is any; Holder(:hidden); }} main() is int {{ let b = Box(value: Holder(hidden: 1)); 0; }}"), "Holder.hidden → any");
    refuses(&format!("{COMPARED} object Owner {{ Owner(); shows View {{ number is int {{ 1; }} }} }} main() is int {{ let b = Box(value: Owner()::View); 0; }}"), "Owner::View");
    accepts(&format!("{COMPARED} object Value {{ has n is int; Value(:n); }} main() is int {{ Box(value: 1); Box(value: Maybe.some(1)); Box(value: Value(n: 1)); 0; }}"));
    // A role argument of a compared parameter is refused since #1352.
    refuses(&format!("{COMPARED} role R {{ n() is int; }} object V does R {{ V(); n() is int {{ 1; }} }} main() is int {{ let r is R = V(); Box(value: r); 0; }}"), "R is a role");
}

/// One message per compared instance (#1463): `let instance is Compared<any> = Compared();` writes the instance in
/// its annotation and the constructor takes it from there; both are the one instance `Compared<any>`, reported
/// once, at its first use.
#[test]
fn a_compared_instance_is_reported_once() {
    let decl = "object Holder<T> { has item is T; Holder(:item); } \
        object Compared<T> { Compared(); equal(a is Holder<T>, b is Holder<T>) is bool { a == b; } }";
    let found = messages(&format!("{decl} main() is int {{ let bad is Compared<any> = Compared(); let again is Compared<any> = Compared(); 0; }}"));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("Generic parameter \"T\" for object \"Compared\" is compared"), "{found:?}");
    assert!(found[0].ends_with("Cannot compare any and any: Holder.item → any is opaque"), "{found:?}");
    // Another instance is another error.
    let two = messages(&format!("{decl} object Other {{ has hidden is any; Other(:hidden); }} \
        main() is int {{ let a is Compared<any> = Compared(); let b is Compared<Other> = Compared(); 0; }}"));
    assert_eq!(two.len(), 2, "{two:?}");
}

/// A recursive error enum is refused once, by the recursion check (#1463); its own type among its payloads is not
/// a second error. A payload that is not a shown type is still one.
#[test]
fn a_recursive_error_enum_is_one_error() {
    assert_eq!(
        messages("enum Fail is Error = (plain, nested(inner is Fail)); main() is int { 0; }"),
        ["Recursive variant \"Fail\" is an error enum; an error cannot contain itself"]
    );
    assert_eq!(
        messages("enum Fail is Error = (plain, nested(inner is Fail), listed(items is @int)); main() is int { 0; }"),
        [
            "Recursive variant \"Fail\" is an error enum; an error cannot contain itself",
            "Payload \"items\" of error enum \"Fail\" has type @int; error payloads are limited to string, int, byte, float, rat, bool and enums with such payloads",
        ]
    );
}

#[test]
fn generic_obligations_cover_comparison_consumers_and_selected_payloads() {
    for expression in ["a == b", "a != b", "[a].contains(b)", "[a].index_of(b) == Maybe.some(0)", "[a] - [b] == []", "match a { case b { true; } else { false; } }", "Maybe.some(a) == Maybe.some(b)"] {
        let decl = format!("object Compared<T> {{ Compared(); equal(a is T, b is T) is bool {{ {expression}; }} }}");
        refuses(&format!("{decl} main() is int {{ let instance is Compared<any> = Compared(); 0; }}"), "is compared");
        accepts(&format!("{decl} main() is int {{ let instance is Compared<int> = Compared(); 0; }}"));
    }
    accepts("object Tags<T> { Tags(); eq(a is Maybe<T>) is bool { a == Maybe.none; } } main() is int { let instance is Tags<any> = Tags(); 0; }");
    refuses("object Values<T> { Values(); eq(a is Maybe<T>, b is Maybe<T>) is bool { a == b; } } main() is int { let instance is Values<any> = Values(); 0; }", "is compared");
    refuses("object Values<T> { Values(); eq(a is Maybe<T>, b is T) is bool { a == Maybe.some(b); } } main() is int { let instance is Values<any> = Values(); 0; }", "is compared");
    refuses("object Values<T> { has a is T; Values(:a); } test \"generic assertion\" { let opaque is any = 1; let a = Values(a: opaque); test.is(a, a); }", "Values.a → any");
}

#[test]
fn generic_obligations_propagate_through_nested_arguments_calls_and_cycles() {
    let wrap = format!("{COMPARED} object Wrap<U> {{ has inner is Box<U>; Wrap(:inner); }}");
    refuses(&format!("{wrap} main() is int {{ let w is Wrap<any> = panic \"unused\"; 0; }}"), "object \"Wrap\" is compared");
    let nested = format!("{COMPARED} object Holder<V> {{ has value is V; Holder(:value); }} object Wrap<U> {{ has inner is Box<@Holder<U>>; Wrap(:inner); }}");
    refuses(&format!("{nested} main() is int {{ let w is Wrap<any> = panic \"unused\"; 0; }}"), "Holder.value → any");
    accepts("object Plain<T> { has value is T; Plain(:value); } object Wrap<U> { has inner is Plain<U>; Wrap(:inner); } main() is int { let opaque is any = 1; Wrap(inner: Plain(value: opaque)); 0; }");
    refuses(&format!("{COMPARED} object Wrap<U> {{ Wrap(); use(a is U) is void {{ Box(value: a); }} }} main() is int {{ let instance is Wrap<any> = Wrap(); 0; }}"), "object \"Wrap\" is compared");
    let recursive = "object Node<T> { has kids is @Node<T>; has tag is T; Node(:kids, :tag); eq(other is Node<T>) is bool { self == other; } }";
    accepts(&format!("{recursive} main() is int {{ Node(kids: [], tag: 1); 0; }}"));
    refuses(&format!("{recursive} main() is int {{ let opaque is any = 1; Node(kids: [], tag: opaque); 0; }}"), "Node.tag → any");
    let mutual = format!("{COMPARED} object A<U> {{ has b is @B<U>; A(:b); }} object B<V> {{ has a is @A<V>; has b is Box<V>; B(:a, :b); }}");
    refuses(&format!("{mutual} main() is int {{ let a is A<any> = A(b: []); 0; }}"), "object \"A\" is compared");
    accepts(&format!("{mutual} main() is int {{ let a is A<int> = A(b: []); 0; }}"));
    accepts(&format!("{COMPARED} object Identity<U> {{ has b is Box<() is U>; Identity(:b); }} main() is int {{ let i is Identity<any> = panic \"unused\"; 0; }}"));
}

fn linked_messages(text: &str) -> Vec<String> {
    let source = SourceFile::new("linked.ok", format!("module app v1.0.0; import \"async/atomic\" take Atomic; {text}")).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    match okkama_compiler::lowering::lower_linked(&program, source.name(), &mut Stdlib) {
        Ok(_) => vec![],
        Err(okkama_compiler::lowering::LinkError::Lowering { error: okkama_compiler::lowering::LoweringError::Invalid { message, .. }, .. }) => vec![message],
        Err(error) => panic!("expected semantic result, got {error:?}"),
    }
}

#[test]
fn generic_atomic_cas_is_a_call_obligation_and_propagates_to_wrappers() {
    let plain = "main() is int { let opaque is any = 1; let a is Atomic<any> = Atomic(opaque); a.value(); a.replace(opaque); 0; }";
    assert!(linked_messages(plain).is_empty(), "{:?}", linked_messages(plain));
    for call in ["a.compare_and_replace(opaque, opaque);", "let swap is (any, any) is bool = a.compare_and_replace; swap(opaque, opaque);"] {
        let text = format!("main() is int {{ let opaque is any = 1; let a is Atomic<any> = Atomic(opaque); {call} 0; }}");
        assert!(linked_messages(&text).iter().any(|e| e.contains("compare_and_replace") && e.contains("any")), "{:?}", linked_messages(&text));
    }
    let cache = "object Cache<T> { has a is Atomic<T>; Cache(:a); swap(expected is T, revised is T) is bool { a.compare_and_replace(expected, revised); } }";
    let bad = format!("{cache} main() is int {{ let opaque is any = 1; Cache(a: Atomic(opaque)); 0; }}");
    assert!(linked_messages(&bad).iter().any(|e| e.contains("object \"Cache\" is compared")), "{:?}", linked_messages(&bad));
    let good = format!("{cache} main() is int {{ let c = Cache(a: Atomic(1)); confirm c.swap(1, 2); 0; }}");
    assert!(linked_messages(&good).is_empty(), "{:?}", linked_messages(&good));
}


#[test]
fn generic_obligations_include_annotations_without_construction_and_enum_role_signatures() {
    for body in ["let unused is Box<any> = panic \"unused\"; 0;", "let action is (Box<any>) is int = (b is Box<any>) is int { 0; }; 0;"] {
        refuses(&format!("{COMPARED} main() is int {{ {body} }}"), "object \"Box\" is compared");
    }
    let decl = format!("{COMPARED} enum Choice<U> = (empty, full(b is Box<U>));");
    refuses(&format!("{decl} main() is int {{ let c is Choice<any> = Choice.empty; 0; }}"), "enum \"Choice\" is compared");
    refuses(&format!("{decl} object AnyBox {{ AnyBox(); get() is Box<any> {{ panic \"unused\"; }} }} main() is int {{ Choice.full(AnyBox().get()); 0; }}"), "is compared");
    accepts(&format!("{decl} main() is int {{ let c is Choice<int> = Choice.empty; 0; }}"));
    let decl = format!("{COMPARED} role Taking<U> {{ accept(b is Box<U>) is void; }}");
    refuses(&format!("{decl} main() is int {{ let r is Taking<any> = panic \"unused\"; 0; }}"), "role \"Taking\" is compared");
    accepts(&format!("{decl} main() is int {{ let r is Taking<int> = panic \"unused\"; 0; }}"));
}



#[test]
fn generic_diagnostics_name_first_use_path_and_actionable_span() {
    let text = "module app v1.0.0;\nobject Holder<T> { has item is T; Holder(:item); }\nobject Compared<T> { Compared(); equal(a is Holder<T>, b is Holder<T>) is bool { /* é🙂 */ a == b; } }\nmain() is int { let bad is Compared<any> = panic \"unused\"; 0; }".to_string();
    let source = SourceFile::new("diagnostic.ok", text.clone()).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let errors = analysis::analyze(vec![SourceModule { path: "app".into(), program: &program, imports: vec![], source: Some(&source), replaces_std: false }]).unwrap_err();
    let error = errors.iter().find(|error| error.message.contains("is compared")).unwrap();
    assert_eq!(&text[error.span.range()], "Compared<any>");
    assert!(!error.unsupported && !error.internal);
    for part in ["parameter \"T\"", "object \"Compared\"", "Compared.equal", "comparison of Holder<T>", "Holder.item → any", "at diagnostic.ok:3:91"] {
        assert!(error.message.contains(part), "{}", error.message);
    }
}

#[test]
fn generic_constructor_closure_and_expected_role_inference_carry_obligations() {
    let ctor = "object Checked<T> { has value is T; Checked(value is T) { self.value = value; confirm value == value; } }";
    refuses(&format!("{ctor} main() is int {{ let opaque is any = 1; Checked(opaque); 0; }}"), "is compared");
    accepts(&format!("{ctor} main() is int {{ Checked(1); 0; }}"));
    let closure = "object Checked<T> { Checked(); check(a is T) is () is bool { () is bool { a == a; }; } }";
    refuses(&format!("{closure} main() is int {{ let c is Checked<any> = Checked(); 0; }}"), "Checked.check");
    accepts(&format!("{closure} main() is int {{ let c is Checked<int> = Checked(); 0; }}"));
    let role = "role Holding<T> { get() is T; } object Checked<T> does Holding<T> { Checked(); get() is T { panic \"unused\"; } eq(a is T, b is T) is bool { a == b; } }";
    refuses(&format!("{role} main() is int {{ let r is Holding<any> = Checked(); 0; }}"), "object \"Checked\" is compared");
    accepts(&format!("{role} main() is int {{ let r is Holding<int> = Checked(); 0; }}"));
}

#[test]
fn generic_atomic_nested_refusals_bound_wrappers_and_identity_leaves() {
    let cap = "object Owner { Owner(); shows View { n is int { 1; } } }";
    for text in [
        format!("{cap} main() is int {{ let c = Owner()::View; Atomic(c).compare_and_replace(c, c); 0; }}"),
        "object Holder { has hidden is any; Holder(:hidden); } main() is int { let h = Holder(hidden: 1); Atomic(h).compare_and_replace(h, h); 0; }".to_string(),
    ] {
        let errors = linked_messages(&text);
        assert!(errors.iter().any(|e| e.contains("Atomic.compare_and_replace") && (e.contains("Holder.hidden → any") || e.contains("Owner::View"))), "{errors:?}");
    }
    let wrapper = "object Cache<T> { has a is Atomic<@T>; Cache(:a); swap() is (@T, @T) is bool { a.compare_and_replace; } }";
    let errors = linked_messages(&format!("{wrapper} main() is int {{ let c is Cache<any> = panic \"unused\"; 0; }}"));
    assert!(errors.iter().any(|e| e.contains("object \"Cache\" is compared")), "{errors:?}");
    let errors = linked_messages("object Leaves { Leaves(); actions(a is () is any) is bool { Atomic(a).compare_and_replace(a, a); } futures(a is Future<any>) is bool { Atomic(a).compare_and_replace(a, a); } } main() is int { 0; }");
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn generic_std_consumers_and_cas_run_on_both_engines() {
    let source = SourceFile::new("std-equality.ok", r#"module app v1.0.0;
        import "async/atomic" take Atomic;
        import "collections/set" take OrderedSet, LinearSet;
        import "collections/frequencies" take Frequencies;
        object Value { has n is int; Value(:n); }
        main() is int {
            let counts = Frequencies(values: [1, 2, 1]);
            confirm counts.total() == 3 && counts.size() == 2 && counts.amount(1) == 2;
            let values = OrderedSet(values: [Value(n: 1), Value(n: 1), Value(n: 2)]);
            confirm values.size() == 2 && values.membership(Value(n: 2));
            confirm LinearSet([[1], [1], [2]]).size() == 2;
            let value = Value(n: 1);
            let cell = Atomic(value);
            confirm cell.compare_and_replace(value, Value(n: 2));
            confirm !cell.compare_and_replace(value, Value(n: 3));
            let action is () is int = () is int { 1; };
            confirm Atomic(action).compare_and_replace(action, action);
            0;
        }
    "#).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let module = okkama_compiler::lowering::lower_linked(&program, source.name(), &mut Stdlib).unwrap();
    okkama_compiler::ir::verify(&module).unwrap();
    let bytes = okkama_sparrow::encode(&okkama_compiler::codegen::sparrow::generate(&module).unwrap()).unwrap();
    for engine in [sparrow_core::Engine::Jit, sparrow_core::Engine::Interpreter] {
        let limits = sparrow_core::budget::Limits { steps: Some(100_000), ..Default::default() };
        let observed = sparrow_core::observe(engine, bytes.clone(), vec![], limits).unwrap();
        assert_eq!(observed.result, Ok(0), "{engine:?}: {observed:?}");
        assert!(observed.stdout.is_empty() && observed.stderr.is_empty(), "{observed:?}");
    }
}


#[test]
fn generic_selected_payload_obligation_retains_the_variant_path() {
    refuses("object Values<T> { Values(); eq(a is Maybe<T>, b is T) is bool { a == Maybe.some(b); } } main() is int { let c is Values<any> = Values(); 0; }", "Maybe.some(value) → any");
}

/// A refused search reports one error: its `else` fallback does not cascade (#1439).
#[test]
fn a_refused_search_does_not_cascade_into_its_fallback() {
    assert_eq!(messages("main() is int { let xs is @any = [1]; let at = xs.index_of(1) else -1; 0; }"), ["Cannot compare any and any: any is opaque"]);
}

/// A bare generic constructor on the left takes its type from the right operand, as the right one does from the left
/// (#1457, DEC-04 symmetric): `Maybe.none == m` checks like `m == Maybe.none`.
#[test]
fn a_bare_constructor_on_the_left_takes_the_right_operands_type() {
    let setup = "let m is Maybe<int> = Maybe.some(1); let e is Maybe<@int> = Maybe.none;";
    for expression in ["Maybe.none == m", "Maybe.none != m", "(Maybe.none) == m", "Maybe.some(1) == m", "Maybe.some([]) == e",
        "m == Maybe.none", "Maybe<int>.none == m"] {
        accepts(&format!("main() is int {{ {setup} let x = {expression}; 0; }}"));
    }
    // Two bare constructors still give no type to infer from.
    refuses("main() is int { let x = Maybe.none == Maybe.none; 0; }", "Cannot infer type arguments for Maybe.none");
    // A right operand of another type is still a mismatch, not an inference failure.
    refuses("main() is int { let x = Maybe.none == 1; 0; }", "Cannot infer type arguments for Maybe.none");
}
