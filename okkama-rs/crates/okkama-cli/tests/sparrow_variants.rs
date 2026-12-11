//! Variant values (payloads, fallbacks, matches) compiled to SPB and run on Sparrow.
#[path = "sparrow_support/mod.rs"]
mod support;
use okkama_compiler::{SourceFile, ir, lowering, syntax};

fn lower(body: &str) -> Result<ir::Module, String> {
    let source = SourceFile::new("variants.ok", format!("module app v1.0.0; {body}")).unwrap();
    let ast =
        syntax::parse(&source, &syntax::ParseOptions::default()).map_err(|e| format!("{e:?}"))?;
    lowering::lower_program(&ast).map_err(|e| format!("{e:?}"))
}
fn check(source: &str, expected: &str) {
    let module = lower(source).unwrap();

    support::assert_value(&module, expected);
}
#[test]
fn payload_patterns_and_generic_inference() {
    check(
        "enum Reading<T> = (empty, value(item is T), pair(left is T, right is T)); main() is int { let r = Reading.pair(20, 22); match r { case Reading.empty { 0; } case Reading.value(n) { n; } case Reading.pair(a, b) { a + b; } } }",
        "42",
    );
}
#[test]
fn optional_fallback_is_lazy_and_preserves_zero() {
    check(
        "main() is int { let a = Maybe.some(0) else panic \"unexpected\"; let b = Maybe<int>.none else 42; a + b; }",
        "42",
    );
}
#[test]
fn presence_preserves_all_three_states() {
    check(
        "object Reader { Reader(); get() is Presence<int> { Presence.missing; } } main() is int { match Reader().get() { case Presence.some(v) { v; } case Presence.none { 1; } case Presence.missing { 42; } } }",
        "42",
    );
}
#[test]
fn variant_diagnostics() {
    for (source, diagnostic) in [
        ("main() is int { let a = Maybe.none; 0; }", "Cannot infer"),
        (
            "main() is int { Maybe.some(1) else \"bad\"; 0; }",
            "Fallback",
        ),
        (
            "main() is int { Presence<int>.missing else 1; }",
            "requires Maybe",
        ),
        (
            "main() is int { match Maybe.some(1) { case Maybe.some(n) { n; } } }",
            "Non-exhaustive",
        ),
    ] {
        let error = lower(source).unwrap_err();
        assert!(error.contains(diagnostic), "{error}");
    }
}

#[test]
fn equality_is_nominal_and_compares_only_the_active_payload() {
    check(
        "enum Pair<T> = (empty, two(a is T, b is T)); main() is int { let a = Pair.two(20, 22); if a == Pair.two(20, 22) && a != Pair.two(21, 22) && a != Pair<int>.empty { 42; } else { 0; } }",
        "42",
    );
    check(
        "main() is int { let a is Maybe<Maybe<int>> = Maybe.some(Maybe.none); if a != Maybe.none && a == Maybe.some(Maybe<int>.none) { 42; } else { 0; } }",
        "42",
    );
}

#[test]
fn explicit_conversions_and_empty_values() {
    check(
        "main() is int { let a = Presence<string>.missing.fold() else \"missing\"; let b = Presence.some(\"\").fold() else \"wrong\"; let c = Maybe.some(false).as_presence(); if a == \"missing\" && b == \"\" && c == Presence.some(false) { 42; } else { 0; } }",
        "42",
    );
}

#[test]
fn method_results_use_fallback_or_payload_patterns() {
    check(
        r#"object User { User(); name() is Maybe<string> { Maybe.some(""); } }
        main() is int {
            let obj = User();
            let a = obj.name() else "no name";
            let b = match obj.name() {
                case Maybe.none { "no name"; }
                case Maybe.some(value) { value; }
            };
            let c = Presence<string>.none.fold() else "no name";
            if a == "" && b == "" && c == "no name" { 42; } else { 0; }
        }"#,
        "42",
    );
    for source in [
        "main() is int { Maybe.some(42).some else 0; }",
        "main() is int { Presence<int>.missing.collapse() else 0; }",
    ] {
        assert!(lower(source).is_err(), "must reject: {source}");
    }
}

#[test]
fn values_survive_collections_and_generic_calls() {
    check(
        "object Box<T> { has item is T; Box(:item); get() is T { item; } } main() is int { let values is @Maybe<int> = [Maybe.none, Maybe.some(42)]; let b = Box(item: values[1]); b.get() else 0; }",
        "42",
    );
}

#[test]
fn fallback_can_throw_and_does_not_catch_errors_from_the_left() {
    check(
        "enum Absent is Error = (absent); main() is int { try { Maybe<int>.none else throw Absent.absent; } catch e is Absent { 42; } }",
        "42",
    );
    check(
        "enum Failed is Error = (failed); object Reader { Reader(); get() is Maybe<int> { throw Failed.failed; } } main() is int { try { Reader().get() else 0; } catch e is Failed { 42; } }",
        "42",
    );
}

#[test]
fn recursive_variants_match_and_compare() {
    check(
        "enum E = (num(v is int), add(l is E, r is E)); object W { W(); run(e is E) is int { match e { case E.num(v) { v; } case E.add(l, r) { self.run(l) + self.run(r); } } } } main() is int { let e = E.add(E.num(40), E.add(E.num(1), E.num(1))); if e == E.add(E.num(40), E.add(E.num(1), E.num(1))) && e != E.num(42) { W().run(e); } else { 0; } }",
        "42",
    );
    check(
        "enum A = (link(value is Maybe<A>)); main() is int { if A.link(Maybe.some(A.link(Maybe.none))) == A.link(Maybe.some(A.link(Maybe.none))) { 42; } else { 0; } }",
        "42",
    );
}

/// #1244: a pattern never rebinds a constant; a binding of another name beside one is as before.
#[test]
fn patterns_refuse_a_constant_name_and_bind_others() {
    check(
        "const zero = 0; enum Shape = (dot, circle(r is int)); enum Wrap = (w(inner is Maybe<Shape>)); \
         main() is int { let s = Wrap.w(Maybe.some(Shape.circle(42))); match s { \
         case Wrap.w(Maybe.some(Shape.circle(radius))) { radius + zero; } \
         case Wrap.w(Maybe.some(Shape.dot)) { 1; } case Wrap.w(Maybe.none) { 2; } } }",
        "42",
    );
    for source in [
        "const zero = 0; enum Shape = (dot, circle(r is int)); \
         main() is int { match Shape.circle(5) { case Shape.circle(zero) { zero; } case Shape.dot { 1; } } }",
        "const zero = 0; enum Shape = (dot, circle(r is int)); enum Wrap = (w(inner is Maybe<Shape>)); \
         main() is int { match Wrap.w(Maybe.none) { case Wrap.w(Maybe.some(Shape.circle(zero))) { 100 + zero; } \
         case Wrap.w(Maybe.some(_)) { 1; } case Wrap.w(Maybe.none) { 2; } } }",
        "const zero = 0; enum Bad is Error = (low, high(level is int)); \
         main() is int { try { throw Bad.high(3); } catch Bad.high(zero) { zero; } catch Bad.low { 0; } }",
    ] {
        let error = lower(source).unwrap_err();
        assert!(error.contains("cannot be rebound by a pattern; bind another name"), "{source}\n{error}");
        assert!(!error.contains("Undefined variable") && !error.contains("Non-exhaustive"), "{error}");
    }
}

#[test]
fn bad_patterns_and_recursive_variants_are_rejected() {
    for (source, diagnostic) in [
        // #287: a recursive variant needs a case that ends it, cannot be an error, and cannot grow its type
        // arguments; `enum A = (link(value is Maybe<A>))` ends with Maybe.none and is accepted.
        (
            "enum Recursive = (link(value is Recursive)); main() is int { 0; }",
            "has no case that ends the recursion",
        ),
        (
            "enum Loop = (one(other is Pair)); enum Pair = (two(back is Loop)); main() is int { 0; }",
            "has no case that ends the recursion",
        ),
        (
            "enum Bad is Error = (wrap(inner is Bad), leaf); main() is int { 0; }",
            "is an error enum; an error cannot contain itself",
        ),
        (
            "enum Nest<T> = (leaf(value is T), nest(inner is Nest<@T>)); main() is int { 0; }",
            "grows its type arguments without bound",
        ),
        // Review of #287: a substitution that doubles the type, growth through an action, a future or a role, and
        // an uncomparable payload of a recursive variant are refused at compile time, not by memory or at run time.
        (
            "enum Two<A, B> = (two(a is A, b is B)); enum Bomb<T> = (stop, more(x is Bomb<Two<T, T>>)); main() is int { 0; }",
            "grows its type arguments without bound",
        ),
        (
            "enum Rec<T> = (stop, same(r is Rec<T>), more(f is () is Rec<@T>)); main() is int { 0; }",
            "grows its type arguments without bound",
        ),
        (
            "enum Rec<T> = (stop, more(f is Future<Rec<@T>>)); main() is int { 0; }",
            "grows its type arguments without bound",
        ),
        (
            // Two bindings compare by the general rule: every payload must be comparable (#1349). Against an
            // explicit payload-free constructor the same comparison is a tag test and compiles.
            "enum P = (box(v is any), other, more(p is P)); main() is int { let a = P.other; let b = P.other; if a == b { 1; } else { 0; } }",
            "is opaque",
        ),
        (
            "main() is int { match Maybe.some(1) { case Maybe.some(a) { a; } case Maybe.some(b) { b; } case Maybe.none { 0; } } }",
            "Duplicate variant",
        ),
        (
            "main() is int { match Maybe.some(1) { case Maybe.some(a, b) { 0; } case Maybe.none { 0; } } }",
            "number of variant",
        ),
        // A variant keys a map when its payloads are keys (#289); an array payload is not one.
        ("main() is int { let a = [Maybe.some([1]): 1]; 0; }", "cannot be a key"),
        (
            "object Bad { Bad(); get() is string { Maybe.some(\"x\"); } } main() is int { 0; }",
            "string",
        ),
    ] {
        let error = lower(source).unwrap_err();
        assert!(
            error.to_lowercase().contains(&diagnostic.to_lowercase()),
            "{error}"
        );
    }
}

#[test]
fn variants_compare_inside_containers_without_unbound_fields() {
    check(
        "main() is int { let a is @Maybe<int> = [Maybe.none, Maybe.some(42)]; let b is @Maybe<int> = [Maybe.none, Maybe.some(42)]; if a == b { 42; } else { 0; } }",
        "42",
    );
}

#[test]
fn payload_and_fallback_cross_role_boundaries() {
    check(
        "role Reading { read() is int; } object Item does Reading { Item(); read() is int { 42; } } main() is int { let item is Maybe<Reading> = Maybe.some(Item()); let value = item else Item(); value.read(); }",
        "42",
    );
}

#[test]
fn formatter_preserves_variant_payloads_and_fallback() {
    let source = SourceFile::new("format.ok", "module app v1.0.0; enum Reading<T>=(empty,value(item is T)); main() is int { let a = Maybe<int>.none else 42; a; }".to_string()).unwrap();
    let formatted = syntax::format::format(&source).unwrap();
    check(formatted.split_once(';').unwrap().1, "42");
    let twice =
        syntax::format::format(&SourceFile::new("format.ok", formatted.clone()).unwrap()).unwrap();
    assert_eq!(formatted, twice);
}

// #893: one match, two case forms. The compact form `case pattern: value;` mixes with block cases; the removed
// `?? !!` selection is a syntax error.
#[test]
fn compact_match_cases_choose_lazily_and_keep_payloads() {
    check(
        r#"
        enum Color = (red, blue);
        main() is int {
            let a = match true { case true: 20; case false: panic "unused"; };
            let b = match false { case true: panic "unused"; case false: 22; };
            let name = match Presence.some("") { case Presence.some(v): v; case Presence.none: "null"; case Presence.missing: "missing"; };
            let n = match Maybe<int>.none { case Maybe.some(v): v; case _: 42; };
            let color = match Color.red { case Color.red: 42; case Color.blue: 0; };
            if name == "" && n == 42 && color == 42 { a + b; } else { 0; }
        }
    "#,
        "42",
    );
}

#[test]
fn compact_and_block_cases_mix_nest_and_go_anywhere_an_expression_goes() {
    check(
        r#"
        enum Shape = (dot, square(side is int), pair(left is int, right is int));
        object Box { has v is int; Box(:v); value() is int { v; } }
        main() is int {
            let one = match Shape.dot { case Shape.dot: 1; case _: 0; };
            let mixed = match Shape.square(5) {
                case Shape.dot: 0;
                case Shape.square(side) {
                    let doubled = side * 2;
                    doubled;
                }
                case Shape.pair(l, r): l + r;
            };
            let nested = match Shape.pair(2, 3) { case Shape.pair(l, r): match l > r { case true: l; case false: r; }; case _: 0; };
            let box = Box(v: match Maybe.some(7) { case Maybe.some(x): x; case Maybe.none: 0; });
            let listed = [match true { case true: 1; case false: 2; }, 3];
            let once = match [1, 2].size() { case 2: 10; case 1: 20; else { 30; } };
            if one == 1 && mixed == 10 && nested == 3 && box.value() == 7 && listed[0] == 1 && once == 10 { 42; } else { 0; }
        }
    "#,
        "42",
    );
}

#[test]
fn compact_cases_can_throw_and_keep_failures() {
    check(
        r#"
        enum Absent is Error = (absent);
        main() is int {
            try { match Presence<int>.missing { case Presence.some(v): v; case _: throw Absent.absent; }; }
            catch e is Absent { 42; }
        }
    "#,
        "42",
    );
}

#[test]
fn compact_cases_keep_match_rules() {
    for (source, message) in [
        ("enum Color = (red, blue); main() is int { let c = match Color.red { case Color.red: 1; }; c; }", "does not cover blue"),
        ("main() is int { match Maybe.some(1) { case Maybe.some(v): v; case Maybe.none: \"x\"; }; }", ""),
        ("main() is int { let x = match Maybe.some(1) { case Maybe.some(v): v; case Maybe.none: v; }; x; }", "Undefined variable"),
        ("enum Color = (red, blue); main() is int { match Color.red { case Color.red: 1; case Color.red: 2; case Color.blue: 3; }; }", "Duplicate variant pattern"),
        ("main() is int { match 1 { case 1: 1 case 2: 2; else { 0; } }; }", ""),
    ] {
        let error = lower(source).expect_err(source);
        assert!(error.contains(message), "{source}: {error}");
    }
}

#[test]
fn the_removed_choice_syntax_is_a_syntax_error() {
    for source in ["true ?? 1 !! 2", "Maybe.some(1) ?? .some(v): v !! .none: 0"] {
        let error = lower(&format!("main() is int {{ {source}; }}")).unwrap_err();
        assert!(error.contains("?? / !! selection was removed"), "{source}: {error}");
    }
}

#[test]
fn compact_match_formatter_roundtrip() {
    let code = "module app v1.0.0; main() is int { let a = match true { case true: 20; case false: 0; }; let b = match Maybe.some(22) { case Maybe.some(v): v; case _: 0; }; a+b; }";
    let source = SourceFile::new("compact.ok", code.to_owned()).unwrap();
    let formatted = syntax::format::format(&source).unwrap();
    assert!(formatted.contains("case true: 20;") && formatted.contains("case _: 0;"), "{formatted}");
    check(formatted.split_once(';').unwrap().1, "42");
    let twice =
        syntax::format::format(&SourceFile::new("compact.ok", formatted.clone()).unwrap()).unwrap();
    assert_eq!(formatted, twice);
}

#[test]
fn tail_expression_semicolons_are_optional_without_changing_values() {
    check("main() is int { if true { 42 } else { 0 }; }", "42");
    check(
        "main() is int { let a = if true { 20 } else { 0 }; let b = Maybe.some(22); match b { case Maybe.some(v) { a + v } case Maybe.none { 0 } } }",
        "42",
    );
    check(
        "object Answer { Answer(); value() is int { 42 } } main() is int { Answer().value() }",
        "42",
    );
    for source in [
        "main() is int { 1 42 }",
        "main() is int { let a = 42 }",
        "main() is int { return 42 }",
        "main() is int { defer 1 }",
    ] {
        assert!(lower(source).is_err(), "accepted: {source}");
    }
    let source = SourceFile::new(
        "tail.ok",
        "module app v1.0.0; main() is int { if true { 42 } else { 0 }; }".to_string(),
    )
    .unwrap();
    let formatted = syntax::format::format(&source).unwrap();
    assert!(!formatted.contains("42;"), "{formatted}");
    check(formatted.split_once(';').unwrap().1, "42");
    let twice =
        syntax::format::format(&SourceFile::new("tail.ok", formatted.clone()).unwrap()).unwrap();
    assert_eq!(formatted, twice);
}

#[test]
fn postfix_functionals_compose_with_optional_and_compact_matches() {
    check(
        r#"main() is int {
            let total = 1 + [20, 21].reduce(0) -> sum, value { sum + value };
            let fallback = Maybe<int>.none else [20, 22].reduce(0) -> sum, value { sum + value };
            let selected = if total == 42 { [20, 22].reduce(0) -> sum, value { sum + value }; } else { 0; };
            let values = [Maybe.some(42), Maybe<int>.none].map() -> item { item else 42 };
            for (values.map() -> value { match value == 42 { case true: value; case false: 0; } }) -> value {
                if value != 42 { return 0; }
            }
            if total == fallback && fallback == selected { total } else { 0 };
        }"#,
        "42",
    );
}

/// #288: nested patterns at any depth, over recursive and generic variants;
/// the first arm whose whole pattern matches runs, bindings read the payloads
/// it proved, and a value the earlier arms miss falls through to later ones.
#[test]
fn nested_patterns_pick_the_first_matching_arm() {
    check(
        "enum E = (num(v is int), add(l is E, r is E), neg(e is E)); object W { W(); run(e is E) is int { match e { \
         case E.add(E.num(a), E.neg(E.num(_))) { a * 100; } case E.add(l, r) { self.run(l) + self.run(r); } \
         case E.neg(E.neg(x)) { self.run(x); } case E.neg(x) { 0 - self.run(x); } case E.num(v) { v; } } } } \
         main() is int { let w = W(); w.run(E.add(E.num(1), E.neg(E.num(9)))) - 100 + w.run(E.add(E.num(40), E.neg(E.neg(E.num(2))))); }",
        "42",
    );
    check(
        "object W { W(); f(m is Maybe<Maybe<int>>) is int { match m { case Maybe.some(Maybe.some(v)) { v; } \
         case Maybe.some(Maybe.none) { 2; } case Maybe.none { 1; } } } } \
         main() is int { let w = W(); w.f(Maybe.some(Maybe.some(39))) + w.f(Maybe.some(Maybe.none)) + w.f(Maybe.none); }",
        "42",
    );
    check(
        "enum P = (two(a is Maybe<string>, b is Maybe<string>), zero); object W { W(); f(p is P) is int { match p { \
         case P.two(Maybe.some(x), Maybe.some(y)) { if x + y == \"ab\" { 40; } else { 0; } } \
         case P.two(Maybe.none, _) { 1; } else { 1000; } } } } \
         main() is int { let w = W(); w.f(P.two(Maybe.some(\"a\"), Maybe.some(\"b\"))) + w.f(P.two(Maybe.none, Maybe.some(\"c\"))) \
         + w.f(P.two(Maybe.none, Maybe.none)) + w.f(P.zero) - 1000; }",
        "42",
    );
}

/// #288: a nested match that leaves a value out, an arm earlier arms cover,
/// and the forms this release does not take are semantic errors.
#[test]
fn nested_pattern_mistakes_are_rejected() {
    for (source, diagnostic) in [
        (
            "enum P = (both(a is Maybe<int>, b is int), none); main() is int { match P.none { case P.both(Maybe.some(x), y) { x + y; } case P.none { 0; } } }",
            "Non-exhaustive match: missing P.both(Maybe.none, _)",
        ),
        (
            "main() is int { match Maybe.some(Maybe.some(1)) { case Maybe.some(m) { 0; } case Maybe.some(Maybe.none) { 1; } case Maybe.none { 2; } } }",
            "Unreachable case: earlier cases already cover Maybe.some(Maybe.none)",
        ),
        (
            "main() is int { match Maybe.some(Maybe.some(1.5)) { case Maybe.some(Maybe.some(1.5)) { 0; } else { 1; } } }",
            "Float patterns are not supported; compare in the case body",
        ),
    ] {
        let error = lower(source).unwrap_err();
        assert!(error.contains(diagnostic), "{source}: {error}");
    }
}

/// #1241: literal and payload-free enum subpatterns choose by the scalar
/// `==`, one comparison chain per tested payload, with a default.
#[test]
fn literal_and_enum_subpatterns_run() {
    check(
        "enum Op = (add, sub, mul); enum E = (num(v is int), bin(op is Op, l is E, r is E), word(w is string), mark(c is char, on is bool)); \
         object M { M(); \
         f(e is E) is int { match e { case E.bin(Op.add, E.num(0), r) { self.f(r); } case E.bin(Op.add, l, r) { self.f(l) + self.f(r); } \
         case E.bin(Op.sub, l, r) { self.f(l) - self.f(r); } case E.bin(_, _, _) { 50; } case E.num(-1) { 7; } case E.num(0x10) { 16; } \
         case E.num(0b11) { 3; } case E.num(n) { n; } case E.word(\"let\") { 1; } case E.word(_) { 2; } \
         case E.mark('x', true) { 4; } case E.mark('x', false) { 5; } case E.mark(_, _) { 6; } } } } \
         main() is int { let m = M(); \
         m.f(E.bin(Op.add, E.num(0), E.num(9))) * 0 + m.f(E.bin(Op.sub, E.num(16), E.num(3))) + m.f(E.num(-1)) + m.f(E.num(0x10)) \
         + m.f(E.num(3)) + m.f(E.num(4)) + m.f(E.word(\"let\")) + m.f(E.word(\"var\")) + m.f(E.mark('x', true)) \
         + m.f(E.mark('x', false)) + m.f(E.mark('y', true)) + m.f(E.bin(Op.mul, E.num(1), E.num(1))) + m.f(E.bin(Op.add, E.num(1), E.num(0))); }",
        // 13 + 7 + 16 + 3 + 4 + 1 + 2 + 4 + 5 + 6 + 50 + 1
        "112",
    );
}

/// #1242: a false guard goes on with the next rows, a guarded arm reached
/// by several alternatives runs once per value, a guard reads the payload
/// without moving it (the arm after a false guard still has it), a
/// throwing guard leaves the match like a throw in a body, and a scalar
/// match's guard covers every value of its case.
#[test]
fn guards_fall_through_borrow_and_throw() {
    check(
        "enum E = (a, b, text(s is string), pair(x is Maybe<int>, y is int)); enum Oops is Error = (bad(code is int)); \
         object M { M(); long(s is string) is bool { s.length() > 3; } boom(v is int) is bool { throw Oops.bad(v); } \
         f(e is E, gate is bool) is int { match e { case E.a, E.b if gate { 1; } case E.a { 2; } case E.b { 3; } \
         case E.text(s) if self.long(s) { 10; } case E.text(s) { s.length(); } \
         case E.pair(Maybe.some(x), y) if x == y { 20; } case E.pair(Maybe.some(x), y) if y < 0 && self.boom(y) { 0; } \
         case E.pair(Maybe.some(x), _) { x; } case E.pair(Maybe.none, y) { y; } } } \
         g(e is E) is int { try { self.f(e, false); } catch Oops.bad(code) { 100 - code; } } \
         s(n is int, gate is bool) is int { match n { case 1, 7 if gate { 40; } case 7 { 5; } else { 0; } } } } \
         main() is int { let m = M(); \
         m.f(E.a, true) + m.f(E.b, true) + m.f(E.a, false) + m.f(E.b, false) \
         + m.f(E.text(\"long text\"), false) + m.f(E.text(\"ab\"), false) \
         + m.f(E.pair(Maybe.some(4), 4), false) + m.f(E.pair(Maybe.some(4), 5), false) + m.f(E.pair(Maybe.none, 6), false) \
         + m.g(E.pair(Maybe.some(1), -30)) + m.s(7, false) + m.s(1, true) + m.s(1, false); }",
        // 1 + 1 + 2 + 3 + 10 + 2 + 20 + 4 + 6 + 130 + 5 + 40 + 0
        "224",
    );
}

/// #1242, owner 2026-12-12: `case _ if cond` tries its guard on any value
/// and goes on with the next cases when it is false, in a variant and a
/// scalar match.
#[test]
fn a_guarded_remainder_falls_through() {
    check(
        "enum S = (c(r is int), d); object M { M(); \
         f(s is S, wide is bool) is int { match s { case S.c(r) if r > 10 { 1; } case _ if wide { 2; } case S.c(_) { 3; } case _ { 4; } } } \
         g(n is int) is int { match n { case 0 { 10; } case _ if n < 0 { 20; } case _ if n > 100 { 30; } else { 40; } } } } \
         main() is int { let m = M(); \
         m.f(S.c(20), true) + m.f(S.c(2), true) + m.f(S.c(2), false) + m.f(S.d, false) \
         + m.g(0) + m.g(-1) + m.g(500) + m.g(5); }",
        // 1 + 2 + 3 + 4 + 10 + 20 + 30 + 40
        "110",
    );
}

/// #288 review: an arm with several alternatives (the one flat shape whose
/// bytecode changed) runs once its body for each alternative, and a subtree
/// several paths reach with the same cases left is lowered once and reads
/// again the payloads it tests.
#[test]
fn shared_arms_and_subtrees_run() {
    check(
        "enum E = (a, b, c(n is int), d); object M { M(); f(v is E) is int { match v { case E.a, E.d { 1; } \
         case E.b { 10; } case E.c(n) { n; } } } } main() is int { let m = M(); m.f(E.a) + m.f(E.d) + m.f(E.b) + m.f(E.c(30)); }",
        "42",
    );
    check(
        "enum P = (both(a is Maybe<Maybe<int>>, b is Maybe<int>), none); object M { M(); f(p is P) is int { match p { \
         case P.both(Maybe.some(Maybe.some(x)), _) { x; } case P.both(_, Maybe.none) { 10; } case P.both(_, _) { 20; } \
         case P.none { 30; } } } } main() is int { let m = M(); m.f(P.both(Maybe.some(Maybe.some(5)), Maybe.none)) \
         + m.f(P.both(Maybe.some(Maybe.none), Maybe.none)) * 100 + m.f(P.both(Maybe.none, Maybe.some(1))) * 10000 \
         + m.f(P.none) * 1000000; }",
        "30201005",
    );
    // The shared subtree tests `a`'s payload after `b` was tested: it reads `a` again.
    check(
        "enum P = (both(a is Maybe<Maybe<int>>, b is Maybe<Maybe<int>>), none); object M { M(); f(p is P) is int { \
         match p { case P.both(Maybe.some(_), Maybe.some(Maybe.some(_))) { 1; } case P.both(Maybe.some(Maybe.some(v)), _) { v; } \
         case P.both(_, _) { 20; } case P.none { 30; } } } } main() is int { let m = M(); \
         m.f(P.both(Maybe.some(Maybe.some(7)), Maybe.some(Maybe.none))) + m.f(P.both(Maybe.some(Maybe.some(8)), Maybe.none)) * 100 \
         + m.f(P.both(Maybe.some(Maybe.none), Maybe.some(Maybe.some(1)))) * 10000 + m.f(P.both(Maybe.none, Maybe.none)) * 1000000; }",
        "20010807",
    );
}
