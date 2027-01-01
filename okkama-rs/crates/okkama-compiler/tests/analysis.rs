//! Семантический анализ: проверка до исполнения, независимо от backend.

use okkama_compiler::SourceFile;
use okkama_compiler::analysis::thir::{Coercion, ExprKind, StmtKind};
use okkama_compiler::analysis::{self, SemanticError, SourceModule};
use okkama_compiler::syntax::{self, ParseOptions, prune};

/// Ошибки анализа одного модуля (пусто — программа корректна).
fn errors(text: &str) -> Vec<SemanticError> {
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = prune::strip_test_items(
        syntax::parse(&source, &ParseOptions::default()).expect("valid syntax"),
    );
    let module = SourceModule {
        path: "app".to_string(),
        program: &program,
        imports: Vec::new(),
        source: Some(&source),
        replaces_std: false,
    };
    match analysis::analyze(vec![module]) {
        Ok(_) => Vec::new(),
        Err(errors) => errors,
    }
}

fn messages(text: &str) -> Vec<String> {
    errors(&format!("module app v1.0.0; {text}"))
        .into_iter()
        .map(|error| error.message)
        .collect()
}

#[test]
fn every_independent_error_is_reported() {
    assert_eq!(
        messages("main() is int { let a = 1 + true; let b = \"x\" - 2; let c = missing; 0; }"),
        [
            "Operator + cannot be applied to int and bool",
            "Operator - cannot be applied to string and int",
            "Undefined variable \"missing\"",
        ]
    );
}

#[test]
fn errors_do_not_cascade_from_poisoned_values() {
    // `a` уже ошибочна: её использование не порождает новых сообщений.
    assert_eq!(
        messages("main() is int { let a = 1 + true; let b = a * 2; a; }"),
        ["Operator + cannot be applied to int and bool"]
    );
}

#[test]
fn generic_bodies_are_checked_without_a_specialization() {
    assert_eq!(
        messages(
            "object Box<T> { has v is T; Box(:v); bad() is int { \"oops\" + 1; } } \
             main() is int { 0; }"
        ),
        ["Operator + cannot be applied to string and int"]
    );
    // Параметр типа непрозрачен: действия — только через ограничение-роль.
    assert_eq!(
        messages(
            "object Box<T> { has v is T; Box(:v); show() is string { v.string(); } } \
             main() is int { 0; }"
        ),
        ["Type parameter \"T\" has no action \"string\"; declare a role bound"]
    );
    assert!(
        messages(
            "role Ranked { rank() is int; } \
             object Best<T: Ranked> { has v is T; Best(:v); score() is int { v.rank(); } } \
             main() is int { 0; }"
        )
        .is_empty()
    );
}

#[test]
fn constructs_without_a_backend_are_still_checked() {
    // `rat` и async lowering ещё не умеет, но их правила проверяются.
    assert_eq!(
        messages("main() is int { let r = rat(1, 2); let x = r + 1; 0; }"),
        ["Operator + cannot be applied to rat and int"]
    );
    assert!(messages("main() is int { let r = rat(1, 2) + 1.rat(); 0; }").is_empty());
    assert_eq!(
        messages(
            "object W { W(); async value() is int { 7; } } \
             main() is int { let v = await W().value(); v; }"
        ),
        ["await is available only inside an async action"]
    );
    assert!(
        messages(
            "object W { W(); async value() is int { 7; } } \
             async main() is int { let v = await W().value(); v; }"
        )
        .is_empty()
    );
}

#[test]
fn objects_cross_role_parameters_and_overloads_pick_the_most_specific() {
    let shapes = "role Shape { area() is int; } \
        object Sq does Shape { has s is int; Sq(:s); area() is int { s * s; } }";
    assert!(
        messages(&format!(
            "{shapes} object Calc {{ Calc(); twice(shape is Shape) is int {{ shape.area() * 2; }} }} \
             main() is int {{ Calc().twice(Sq(s: 3)); }}"
        ))
        .is_empty()
    );
    // Точный тип специфичнее роли (§11.8).
    assert!(
        messages(&format!(
            "{shapes} object Calc {{ Calc(); f(shape is Shape) is int {{ 1; }} f(square is Sq) is int {{ 2; }} }} \
             main() is int {{ Calc().f(Sq(s: 3)); }}"
        ))
        .is_empty()
    );
}

#[test]
fn branch_values_cross_the_expected_type_one_by_one() {
    let shapes = "role Shape { area() is int; } \
        object Sq does Shape { has s is int; Sq(:s); area() is int { s * s; } } \
        object Dot does Shape { Dot(); area() is int { 0; } }";
    assert!(
        messages(&format!(
            "{shapes} object Pick {{ Pick(); one(big is bool) is Shape {{ if big {{ Sq(s: 2); }} else {{ Dot(); }} }} }} \
             main() is int {{ Pick().one(true).area(); }}"
        ))
        .is_empty()
    );
    assert_eq!(
        messages(&format!(
            "{shapes} main() is int {{ let x = if true {{ Sq(s: 2); }} else {{ Dot(); }}; 0; }}"
        )),
        Vec::<String>::new(),
        "a literal condition does not join the dead branch"
    );
    assert_eq!(
        messages(&format!(
            "{shapes} main() is int {{ let c = 1 > 0; let x = if c {{ Sq(s: 2); }} else {{ Dot(); }}; 0; }}"
        )),
        ["Branches produce different types: Sq and Dot"]
    );
}

#[test]
fn heterogeneous_literals_need_an_explicit_any_boundary() {
    // #315: `any` never comes from inference; only a declared `@any`/`%K:any` boxes.
    let array = "Array elements have incompatible types int and string; declare an explicit @any boundary to allow heterogeneous values";
    let map = "Map values have incompatible types int and string; declare an explicit %string:any boundary to allow heterogeneous values";
    assert_eq!(messages("main() is int { let xs = [1, \"a\"]; 0; }"), [array]);
    assert_eq!(
        messages("main() is int { let xs = [1, 2.0]; 0; }"),
        ["Array elements have incompatible types int and float; declare an explicit @any boundary to allow heterogeneous values"]
    );
    assert_eq!(messages("main() is int { let m = [\"a\": 1, \"b\": \"two\"]; 0; }"), [map]);
    // An untyped local does not box: the binding is not a boundary.
    assert_eq!(messages("main() is int { let xs = [1, \"a\"]; let ys is @any = xs; 0; }"), [array]);
    // The error is at the literal, and nothing cascades from it.
    let source = "module app v1.0.0; main() is int { let xs = [1, \"a\"]; let n = xs.size(); 0; }";
    let found = errors(source);
    assert_eq!(found.len(), 1);
    let at = source.find("[1,").unwrap() as u32;
    assert_eq!((found[0].span.start, found[0].span.end), (at, at + "[1, \"a\"]".len() as u32));
    // Declared boundaries: bindings, parameters, results, constants, nested positions.
    for accepted in [
        "main() is int { let xs is @any = [1, \"a\"]; let m is %string:any = [\"a\": 1, \"b\": \"two\"]; 0; }",
        "main() is int { let xs is @any = [1, 2.0]; let nested is @@any = [[1, \"a\"], [2.0]]; 0; }",
        "main() is int { let m is %string:@any = [\"a\": [1, \"b\"]]; 0; }",
        "object Box { Box(); size(xs is @any) is int { xs.size(); } } main() is int { Box().size([1, \"a\"]); }",
        "object Box { Box(); row() is %string:any { [\"id\": 7, \"name\": \"Ada\"]; } } main() is int { Box().row().size(); }",
        // Homogeneous literals and #297: an untagged `[]` is no conflict.
        "main() is int { let xs is @int = [1, 2..=3]; let ys is @@int = [[1], []]; let zs = [[1], []]; let n is @@int = zs; 0; }",
    ] {
        assert!(messages(accepted).is_empty(), "{accepted}: {:?}", messages(accepted));
    }
    // A typed constant is a boundary too; an `any` value is never a compile-time
    // constant (#153), and that is the only error.
    assert_eq!(
        messages("const MIXED is @any = [1, \"a\"]; main() is int { MIXED.size(); }"),
        ["Constant \"MIXED\" cannot be computed by the compiler: its value has to cross a role or `any` boundary"]
    );
    // `any` is an element, not a collection boundary: the inner literal has none.
    assert_eq!(messages("main() is int { let xs is @any = [[1, \"a\"]]; 0; }"), [array]);
}

#[test]
fn byte_values_are_not_map_keys() {
    assert_eq!(
        messages("main() is int { let m = [byte(1): 1]; 0; }"),
        ["Map key type byte is not a scalar key type"]
    );
}

/// Предупреждения анализа корректной программы.
fn warnings(text: &str) -> Vec<String> {
    let source =
        SourceFile::new("test.ok", format!("module app v1.0.0; {text}")).expect("small source");
    let program = prune::strip_test_items(
        syntax::parse(&source, &ParseOptions::default()).expect("valid syntax"),
    );
    let module = SourceModule {
        path: "app".to_string(),
        program: &program,
        imports: Vec::new(),
        source: None,
        replaces_std: false,
    };
    analysis::analyze(vec![module])
        .expect("valid program")
        .warnings
        .into_iter()
        .map(|warning| warning.message)
        .collect()
}

#[test]
fn a_for_loop_value_needs_a_body_that_runs() {
    // Ноль итераций известен статически — ошибка.
    for body in [
        "for 3..3 -> index { index; }",
        "for 5..=4 -> index { index; }",
        "let empty is @int = []; for [] -> index { index; }",
    ] {
        assert_eq!(
            messages(&format!("main() is int {{ {body} }}")),
            ["For loop has no value: its source is empty, so the body never runs"],
            "{body}"
        );
    }
    // Непустой источник известен — ни ошибки, ни предупреждения.
    for body in [
        "for 0..3 -> index { index; }",
        "for [4, 5] -> item { item; }",
    ] {
        assert!(
            messages(&format!("main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
        assert!(
            warnings(&format!("main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
    }
    // Число итераций неизвестно — предупреждение.
    assert_eq!(
        warnings(
            "main() is int { let xs = [1, 2]; let n = xs.size(); for 0..n -> index { index; } }"
        ),
        ["For loop value is undefined when its source is empty: the body may not run"]
    );
    // `for` как оператор значения не даёт: предупреждать не о чем.
    assert!(warnings("main() is int { let n = 2; for 0..n -> index { index; } 0; }").is_empty());
}

#[test]
fn map_keys_have_exactly_one_type() {
    // D-047: ключ `any` невозможен, поэтому разнородные ключи — ошибка.
    assert_eq!(
        messages("main() is int { let m = [1: \"int\", \"1\": \"string\"]; 0; }"),
        ["Map keys have different types: int and string"]
    );
    // Разнородные значения — только под объявленным `%K:any` (#315).
    assert!(
        messages("main() is int { let n is %string:any = [\"a\": 1, \"b\": \"two\"]; 0; }")
            .is_empty()
    );
}

#[test]
fn a_for_loop_produces_the_value_of_its_last_iteration() {
    assert!(
        messages("main() is int { for 0..3 -> index { last index if index == 2; -1; } }")
            .is_empty()
    );
    assert_eq!(
        messages("main() is int { for 0..3 -> index { \"x\"; } }"),
        ["Action result must be int, got string"]
    );
}

#[test]
fn boundaries_are_explicit_coercions_in_thir() {
    let source = SourceFile::new(
        "test.ok",
        "module app v1.0.0; role Shape { area() is int; } \
         object Sq does Shape { has s is int; Sq(:s); area() is int { s * s; } } \
         main() is int { let shape is Shape = Sq(s: 2); let xs is @int = []; shape.area(); }",
    )
    .expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    let analysis = analysis::analyze(vec![SourceModule {
        path: "app".to_string(),
        program: &program,
        imports: Vec::new(),
        source: None,
        replaces_std: false,
    }])
    .expect("valid program");
    let main = analysis
        .bodies
        .iter()
        .find(|body| body.owner == analysis::thir::BodyOwner::Entry)
        .expect("entry body");
    let coercions: Vec<Coercion> = main
        .block
        .stmts
        .iter()
        .filter_map(|stmt| match &stmt.kind {
            StmtKind::Let { value, .. } => match &value.kind {
                ExprKind::Coerce { coercion, .. } => Some(coercion.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect();
    // `[]` с целевым типом сразу типизирован: `@int`, без отдельного тега.
    assert_eq!(coercions, [Coercion::RoleWrap]);
    let empty = main
        .block
        .stmts
        .iter()
        .find_map(|stmt| match &stmt.kind {
            StmtKind::Let { value, .. } if matches!(value.kind, ExprKind::Array(_)) => {
                value.ty.clone()
            }
            _ => None,
        })
        .expect("the empty array literal");
    assert_eq!(
        empty,
        okkama_compiler::analysis::ty::Ty::array(okkama_compiler::analysis::ty::Ty::Int)
    );
}

const COUNTER: &str =
    "object C { has n is int = 0; C(); inc() is ^C { ^n = n + 1; } value() is int { n; } }";

#[test]
fn successor_obligations_are_checked_before_lowering() {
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
            "Successor action result must be used; binding \"d\" can leave scope without consumption",
        ),
        // Тело цикла может не выполниться: обязательство переживает цикл.
        (
            "let c = C(); let d = c.inc(); for 1..=2 -> i { d = d.inc(); } 0;",
            "Successor action result must be used; binding \"d\" can leave scope without consumption",
        ),
        (
            "let c = C(); let d = c.inc(); return 0;",
            "Successor action result must be used; binding \"d\" can leave scope without consumption",
        ),
        (
            "let c = C(); for 1..=2 -> i { let d = c.inc(); next; } 0;",
            "Successor action result must be used; binding \"d\" can leave scope without consumption",
        ),
        (
            "let c = C(); defer c.inc(); 0;",
            "Successor action result must be used",
        ),
    ] {
        assert_eq!(
            messages(&format!("{COUNTER} main() is int {{ {body} }}")),
            [expected],
            "{body}"
        );
    }
    // Использованные результаты: receiver, аргумент, возврат, rebind, агрегат.
    for body in [
        "let c = C(); let d = c.inc(); d.value();",
        "let c = C(); let d = c.inc(); let xs = [d]; 0;",
        "let c = C(); let d = c.inc(); let k = d.inc(); k.value();",
        "let c = C(); c = c.inc(); 0;",
        "let c = C(); for 1..=2 -> i { c = c.inc(); } c.value();",
        "let c = C(); let d = if 1 > 0 { c.inc(); } else { c.inc(); }; d.value();",
    ] {
        assert!(
            messages(&format!("{COUNTER} main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
    }
}

/// #1246 (owner's ruling): deferred code runs as its block ends and cannot leave the action, so `return` inside a
/// `defer` is a semantic error, with or without a value and at any depth inside the deferred expression. A separate
/// anonymous action inside the defer returns from itself as usual, and a loop inside the defer keeps its own
/// `next`/`last`.
#[test]
fn a_return_cannot_leave_the_action_from_a_defer() {
    let refused = "`return` cannot leave the action from a `defer`; the deferred code runs as its block ends";
    for body in [
        "defer if 1 > 0 { return 1; } else { }; 0;",
        "defer if 1 > 0 { if 2 > 1 { return; } else { } } else { }; 0;",
        "for 1..=3 -> i { defer if i == 2 { return 9; } else { }; } 0;",
        // The postfix form, and a value position that reports nothing more than the refusal.
        "defer if 1 > 0 { return 4 if 2 > 1; } else { }; 0;",
        "defer if 1 > 0 { let v = if 2 > 1 { return 1; } else { 2; }; v; } else { 0; }; 0;",
    ] {
        assert_eq!(messages(&format!("main() is int {{ {body} }}")), [refused], "{body}");
    }
    // A successor's bare `return` is refused in its defer too.
    assert_eq!(
        messages("object T { has n is int; T(:n); bump() is ^T { defer if n > 0 { return; } else { }; ^n = n + 1; } } main() is int { 0; }"),
        [refused]
    );
    for body in [
        "defer (() is int { return 7; })(); 0;",
        "defer if 1 > 0 { for 0..5 -> i { next if i == 1; last if i == 3; } } else { }; 0;",
        "defer if 1 > 0 { (() is void { return; })(); } else { }; return 3;",
    ] {
        let found = messages(&format!("main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// Proposed with #1246, for the owner: `next`/`last` inside a `defer` cannot leave it for a loop outside it; a loop
/// inside the defer keeps its own.
#[test]
fn next_and_last_cannot_leave_a_defer_for_an_outer_loop() {
    for (body, keyword) in [
        ("for 1..=3 -> i { defer if i == 2 { next; } else { }; } 0;", "next"),
        ("for 1..=3 -> i { defer if i == 2 { last; } else { }; } 0;", "last"),
    ] {
        assert_eq!(
            messages(&format!("main() is int {{ {body} }}")),
            [format!("`{keyword}` cannot leave a `defer` for a loop outside it")],
            "{body}"
        );
    }
    for (body, expected) in [
        ("for 1..=3 -> i { defer if i == 2 { next if i > 1; } else { }; } 0;", "`next` cannot leave a `defer` for a loop outside it"),
        ("let v = loop { defer if 1 > 0 { last 3; } else { }; last 1; }; v;", "`last` cannot leave a `defer` for a loop outside it"),
        // A functional block inside the defer, and a defer inside a functional block: refused as a functional jump,
        // never bound to the outer loop.
        ("for 1..=3 -> i { defer [1, 2].map() -> x { next; x; }; } 0;", "`next` cannot be used directly in a functional block"),
        ("for 1..=3 -> i { let ys = [1, 2].map() -> x { defer if x > 1 { next; } else { }; x; }; } 0;", "`next` cannot be used directly in a functional block"),
        // A loop begun inside a defer, left from a defer nested in it.
        ("defer if 1 > 0 { for 0..2 -> j { defer if j > 0 { next; } else { }; } } else { }; 0;", "`next` cannot leave a `defer` for a loop outside it"),
        // A statement `loop`, and `last` with a value that is a call (no second error).
        ("loop { defer if 1 > 0 { last; } else { }; last; } 0;", "`last` cannot leave a `defer` for a loop outside it"),
        ("for 1..=3 -> i { defer if i > 1 { last i.string(); } else { }; } 0;", "`last` cannot leave a `defer` for a loop outside it"),
    ] {
        assert_eq!(messages(&format!("main() is int {{ {body} }}")), [expected], "{body}");
    }
    let found = messages("main() is int { for 1..=3 -> i { defer if i == 2 { for 0..3 -> j { next if j == 1; last; } } else { }; } 0; }");
    assert!(found.is_empty(), "{found:?}");
}

/// A `defer` counts on every exit of its scope, as it runs on every exit:
/// `return`, `next` and `last` run the defers of the scopes they leave,
/// innermost first, before the scopes are checked (#997).
#[test]
fn defers_count_on_every_exit_that_runs_them() {
    let decls = format!("{COUNTER} enum Stop is Error = (stop);");
    for body in [
        "let d = C().inc(); defer d.value(); return 1 if 1 > 0; 0;",
        "let d = C().inc(); defer d.value(); { let e = C().inc(); defer e.value(); return 1 if 1 > 0; } 0;",
        "for 1..=3 -> i { let d = C().inc(); defer d.value(); next if i == 1; last if i == 2; } 0;",
        "let v = loop { let d = C().inc(); defer d.value(); last 5; }; v;",
        "let d = C().inc(); defer d.value(); throw Stop.stop if 1 > 0; 0;",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    let leaked = "Successor action result must be used; binding \"d\" can leave scope without consumption";
    for (body, expected) in [
        // A defer registered after the exit does not run on it.
        ("let d = C().inc(); return 1 if 1 > 0; defer d.value(); 0;", vec![leaked]),
        ("for 1..=3 -> i { let d = C().inc(); next if i == 1; defer d.value(); } 0;", vec![leaked]),
        // A defer that drops a successor itself is reported once, however many exits run it.
        (
            "let c = C(); defer c.inc(); return 1 if 1 > 0; return 2 if 2 > 1; 0;",
            vec!["Successor action result must be used"],
        ),
    ] {
        assert_eq!(messages(&format!("{decls} main() is int {{ {body} }}")), expected, "{body}");
    }
}

const ASYNC_COUNTER: &str =
    "object C { has n is int = 0; C(); async inc() is ^C { ^n = n + 1; } value() is int { n; } }";

/// The obligation of an async successor moves into its `Future<^C>`, which
/// must be awaited or handed on (Book, consumption; Bible §13.14; #754).
#[test]
fn successor_futures_carry_the_obligation_until_awaited() {
    let leaked = |name: &str| {
        format!("Successor action result must be used; binding \"{name}\" can leave scope without consumption")
    };
    let dropped = || "Successor action result must be used".to_string();
    for (body, expected) in [
        // Bound and dropped.
        ("let pending = C().inc(); 0;", leaked("pending")),
        // Bound and only read for `done()`/`cancelled()`.
        ("let pending = C().inc(); if pending.done() { 1; } else { 0; }", leaked("pending")),
        ("let pending = C().inc(); let gone = pending.cancelled(); 0;", leaked("pending")),
        // An alias shares the obligation; the latest binding is named.
        ("let pending = C().inc(); let alias = pending; 0;", leaked("alias")),
        // Awaited on one branch only.
        (
            "let pending = C().inc(); if 1 > 0 { let c = await pending; c.value(); } else { 0; }",
            leaked("pending"),
        ),
        // A spawned task carries the Future's obligation.
        ("let task = spawn C().inc(); 0;", leaked("task")),
        // A dropped call, and `done()` on a temporary, lose it at once.
        ("C().inc(); 0;", dropped()),
        ("if C().inc().done() { 1; } else { 0; }", dropped()),
    ] {
        assert_eq!(
            messages(&format!("{ASYNC_COUNTER} async main() is int {{ {body} }}")),
            [expected],
            "{body}"
        );
    }
    for body in [
        // Awaited later, also after reading `done()`.
        "let pending = C().inc(); let ready = pending.done(); let c = await pending; c.value();",
        // Awaited through an alias.
        "let pending = C().inc(); let alias = pending; let c = await alias; c.value();",
        // Returned from its scope as the value of an `if`.
        "let f = if 1 > 0 { let inner = C().inc(); inner; } else { C().inc(); }; let c = await f; c.value();",
        // Passed on into an aggregate, and stored there.
        "let pending = C().inc(); let all = [pending]; 0;",
        "let pending = C().inc(); let all = [pending]; let c = await all[0]; c.value();",
        // Awaited on one branch and passed on on the other.
        "let pending = C().inc(); if 1 > 0 { let c = await pending; c.value(); } else { let all = [pending]; 0; }",
        // Spawned and awaited.
        "let task = spawn C().inc(); let c = await task; c.value();",
        // An explicit cancel decides the transition.
        "let pending = C().inc(); pending.cancel(); 0;",
    ] {
        assert!(
            messages(&format!("{ASYNC_COUNTER} async main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
    }
}

/// #1215: a `try`'s handler starts without the entry obligations that an `await` discharged before every point of
/// the body that can fail — an `await` discharges its Future also when the successor fails. Any other discharge in
/// the body does not count for the handler: a `Take` discharges its value before the call that takes it, and a
/// later operand can fail first.
#[test]
fn a_future_awaited_in_a_try_is_discharged_in_its_handlers() {
    let tail = "enum Stop is Error = (stop); enum Other is Error = (other); \
                object R { R(); risky() is int { throw Stop.stop if 1 > 0; 1; } keep(c is C, n is int) is int { c.value() + n; } }";
    let leaked = |name: &str| {
        format!("Successor action result must be used; binding \"{name}\" can leave scope without consumption")
    };
    for body in [
        "let pending = C().inc(); let n = try { (await pending).value(); } catch e is Stop { 0; }; n;",
        "let pending = C().inc(); let n = try { let c = await pending; c.value() + R().risky(); } catch e is Stop { 0; }; n;",
        // Through a nested `try`, whose handler does not take every failure.
        "let pending = C().inc(); let n = try { try { (await pending).value(); } catch e is Stop { 1; } } catch e is Error { 0; }; n;",
        // `try?` is a `try` too.
        "let pending = C().inc(); let n = try? (await pending).value() else 0; n;",
    ] {
        let found = messages(&format!("{ASYNC_COUNTER} {tail} async main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    for (body, name) in [
        // The body can fail before the await.
        ("let pending = C().inc(); let n = try { R().risky(); (await pending).value(); } catch e is Stop { 0; }; n;", "pending"),
        // ... or on the branch that does not await.
        (
            "let pending = C().inc(); let n = try { if 1 > 0 { (await pending).value(); } else { R().risky(); let all = [pending]; 0; } } \
             catch e is Stop { 0; }; n;",
            "pending",
        ),
        // A nested `try` whose handler does not take the failure: the outer handler sees it too.
        (
            "let pending = C().inc(); let n = try { try { R().risky(); (await pending).value(); } catch e is Other { (await pending).value(); } } \
             catch e is Stop { 0; }; n;",
            "pending",
        ),
        // Statements that throw on a condition the compiler cannot decide.
        ("let flag = R().risky() > 0; let pending = C().inc(); let n = try { throw Stop.stop if flag; (await pending).value(); } catch e is Stop { 0; }; n;", "pending"),
        ("let flag = R().risky() > 0; let pending = C().inc(); let n = try { confirm flag else throw Stop.stop; (await pending).value(); } catch e is Stop { 0; }; n;", "pending"),
        // Another await first: it can fail before this one.
        (
            "let slow = C().inc(); let pending = C().inc(); let n = try { let k = (await slow).value(); (await pending).value() + k; } \
             catch e is Stop { 0; }; n;",
            "pending",
        ),
        // Handed on into an aggregate, which the failure then drops.
        ("let pending = C().inc(); let n = try { let all = [pending]; R().risky(); } catch e is Stop { 0; }; n;", "pending"),
        // `try?`: a failure before the await.
        ("let pending = C().inc(); let n = try? (R().risky() + (await pending).value()) else 0; n;", "pending"),
    ] {
        let found = messages(&format!("{ASYNC_COUNTER} {tail} async main() is int {{ {body} }}"));
        assert_eq!(found, [leaked(name)], "{body}");
    }
    // A successor taken by a call whose later argument fails first was never taken (the receiver is a local, so the
    // `Take` of `c` is the first thing in the body).
    let body = "let r = R(); let c = C().inc(); let n = try { r.keep(c, r.risky()); } catch e is Stop { 0; }; n;";
    assert_eq!(messages(&format!("{COUNTER} {tail} main() is int {{ {body} }}")), [leaked("c")], "{body}");
}

/// #1216: the value of a branching expression carries an obligation only when every arm that ends with it pending
/// carries it: consuming a value chosen between two bound Futures consumes neither binding.
#[test]
fn a_value_chosen_between_bindings_consumes_neither() {
    let tail = "enum Stop is Error = (stop);";
    let leaked = |name: &str| {
        format!("Successor action result must be used; binding \"{name}\" can leave scope without consumption")
    };
    for (body, names) in [
        ("let a = C().inc(); let b = C().inc(); let x = await if 1 > 0 { a; } else { b; }; x.value();", ["b", "a"]),
        (
            "let a = C().inc(); let b = C().inc(); let x = await try { a; } catch e is Stop { b; }; x.value();",
            ["b", "a"],
        ),
        (
            "let a = C().inc(); let b = C().inc(); let x = await match 1 { case 1 { a; } else { b; } }; x.value();",
            ["b", "a"],
        ),
    ] {
        let found = messages(&format!("{ASYNC_COUNTER} {tail} async main() is int {{ {body} }}"));
        assert_eq!(found, names.map(leaked), "{body}");
    }
    for body in [
        // Each arm creates the Future its value carries.
        "let f = if 1 > 0 { C().inc(); } else { C().inc(); }; let c = await f; c.value();",
        // The same binding on every arm.
        "let a = C().inc(); let x = await if 1 > 0 { a; } else { a; }; x.value();",
        // The other binding consumed on its own arm.
        "let a = C().inc(); let b = C().inc(); let x = await if 1 > 0 { b.cancel(); a; } else { a.cancel(); b; }; x.value();",
    ] {
        let found = messages(&format!("{ASYNC_COUNTER} {tail} async main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// #1194 (owner's decision of 2026-11-30): an async call is lazy, so an expression statement that drops the Future
/// of a call is an error, its body would never run. Only that explicit drop: an unused binding, a Future awaited
/// (in a `try` too), spawned, returned, passed, stored or cancelled is accepted, and a successor's Future keeps its
/// one obligation error.
#[test]
fn a_future_dropped_by_a_statement_is_an_error() {
    let objects = format!(
        "{ASYNC_COUNTER} enum Stop is Error = (stop); \
         object W {{ W(); async run() is int {{ 1; }} async quiet() is void {{ }} \
           give() is Future<int> {{ return W().run(); }} tail() is Future<int> {{ W().run(); }} \
           use(f is Future<int>) is int {{ 0; }} }} \
         object Keeper {{ has f is Future<int>; Keeper(:f); async value() is int {{ await f; }} }}"
    );
    let dropped = "Future result must be used: an async call runs only when its Future is awaited or spawned, so this one would never run; await it, spawn it, return it, pass it on or store it";
    for body in [
        "W().run(); 0;",
        "W().quiet(); 0;",
        "W().give(); 0;",
        "let a is async () is int = W().run; a(); 0;",
        "if 1 > 0 { W().run(); } 0;",
        "W().run() if 1 > 0; 0;",
        "try { W().run(); } catch e is Stop { } 0;",
    ] {
        let found = messages(&format!("{objects} async main() is int {{ {body} }}"));
        assert_eq!(found, [dropped], "{body}");
    }
    // The last statement of an action without a value drops it too, and so does a synchronous body.
    let found = messages(&format!("{objects} object L {{ L(); async go() is void {{ W().run(); }} }} main() is int {{ 0; }}"));
    assert_eq!(found, [dropped]);
    let found = messages(&format!("{objects} main() is int {{ W().run(); 0; }}"));
    assert_eq!(found, [dropped]);
    for body in [
        "await W().run();",
        "await W().run(); 0;",
        "await W().quiet(); 0;",
        "let a is async () is int = W().run; await a();",
        "spawn W().run(); 0;",
        "let a is async () is int = W().run; spawn a(); 0;",
        "await W().give();",
        "await W().tail();",
        "W().use(f: W().run());",
        "let k = Keeper(f: W().run()); await k.value();",
        "let f = W().run(); 0;",
        "let f = W().run(); f.cancel(); 0;",
        "let f = W().run(); f.done(); 0;",
        "let all = [W().run(), W().run()]; 0;",
        "try { await W().run(); } catch e is Stop { 0; };",
        "try { await W().run(); } catch e is Stop { } 0;",
        "await (if 1 > 0 { W().run(); } else { W().give(); });",
    ] {
        let found = messages(&format!("{objects} async main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    // A successor's Future: its obligation error only, not a second one.
    let found = messages(&format!("{objects} async main() is int {{ C().inc(); 0; }}"));
    assert_eq!(found, ["Successor action result must be used"]);
}

/// #1288: `spawn` takes a fresh receiver's action or a typed bound action value. Refusing an existing object's
/// action, the diagnostic shows the bound form, and that form is accepted for the same object.
#[test]
fn spawn_of_an_existing_objects_action_shows_the_bound_form() {
    let objects = "object Batch { Batch(); async run() is void { } } object Sink { Sink(); count() is int { 1; } }";
    let refused = "spawn requires a direct object action or a typed bound action value; to spawn an action of an \
                   existing object, bind it first: `let run is async () is void = batch.run; spawn run();`";
    for body in [
        "let batch = Batch(); let task = spawn batch.run(); await task; 0;",
        "let sink = Sink(); let task = spawn sink.count(); await task;",
    ] {
        let found = messages(&format!("{objects} async main() is int {{ {body} }}"));
        assert_eq!(found, [refused], "{body}");
    }
    for body in [
        "let batch = Batch(); let run is async () is void = batch.run; let task = spawn run(); await task; 0;",
        "let sink = Sink(); let count is () is int = sink.count; let task = spawn count(); await task;",
    ] {
        let found = messages(&format!("{objects} async main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// #790 (owner's decision of 2026-11-21): a successor Future is handed on where its plain `Future<C>` is
/// expected (argument, field, declared result, generic holder), and that handoff consumes the obligation. A typed
/// local is not a handoff, the conversion goes one way only, and a wrong handoff reports one error.
#[test]
fn successor_futures_hand_off_as_plain_futures() {
    let objects = format!(
        "{ASYNC_COUNTER} object D {{ D(); }} \
         object Waiter {{ Waiter(); async take(f is Future<C>) is int {{ let c = await f; c.value(); }} \
           async other(f is Future<D>) is int {{ 0; }} async number(f is Future<int>) is int {{ await f; }} }} \
         object Holder {{ has f is Future<C>; Holder(:f); }} \
         object Keep<T> {{ has f is Future<T>; Keep(:f); future() is Future<T> {{ f; }} }} \
         object Pair<T> {{ has f is Future<T>; has x is T; Pair(:f, :x); }} \
         object Maker {{ Maker(); make() is Future<C> {{ C().inc(); }} named() is Future<C> {{ let f = C().inc(); return f; }} }}"
    );
    let leaked = |name: &str| {
        format!("Successor action result must be used; binding \"{name}\" can leave scope without consumption")
    };
    for body in [
        // An argument, a field, a declared result and a generic holder (T = C).
        "let pending = C().inc(); await Waiter().take(pending);",
        "let pending = C().inc(); let held = Holder(f: pending); 0;",
        "let f = Maker().make(); let c = await f; c.value();",
        "let f = Maker().named(); let c = await f; c.value();",
        "let pending = C().inc(); let kept = Keep(f: pending); let c = await kept.future(); c.value();",
        // A typed local keeps the obligation until it is awaited.
        "let pending is Future<C> = C().inc(); let c = await pending; c.value();",
        "let pending is Future<C> = C().inc(); await Waiter().take(pending);",
        // An alias, a block value and a temporary hand it on too.
        "let pending = C().inc(); let alias = pending; await Waiter().take(alias);",
        "await Waiter().take(if 1 > 0 { C().inc(); } else { C().inc(); });",
        "await Waiter().take(C().inc());",
    ] {
        assert!(messages(&format!("{objects} async main() is int {{ {body} }}")).is_empty(), "{body}");
    }
    for (body, expected) in [
        // A typed local alone does not discharge.
        ("let pending is Future<C> = C().inc(); 0;", vec![leaked("pending")]),
        // Awaited, then the successor result is dropped.
        ("let pending = C().inc(); await pending; 0;", vec!["Successor action result must be used".to_string()]),
        // Handed on only on one branch.
        ("let pending = C().inc(); if 1 > 0 { await Waiter().take(pending); } else { 0; }", vec![leaked("pending")]),
    ] {
        assert_eq!(messages(&format!("{objects} async main() is int {{ {body} }}")), expected, "{body}");
    }
    for (body, wanted) in [
        // A wrong result type, an unrelated Future, `any`, and a generic that would need another conversion:
        // each reports its own error once, with no must-use cascade.
        ("let pending = C().inc(); await Waiter().other(pending);", "No action \"other\""),
        ("let pending = C().inc(); await Waiter().number(pending);", "No action \"number\""),
        ("let pending = C().inc(); let boxed is any = pending; 0;", "Cannot initialize variable \"boxed\""),
        ("let pending = C().inc(); let pair = Pair(f: pending, x: 5); 0;", "Pair"),
    ] {
        let found = messages(&format!("{objects} async main() is int {{ {body} }}"));
        assert_eq!(found.len(), 1, "{body}: {found:?}");
        assert!(found[0].contains(wanted), "{body}: {found:?}");
    }
}

/// Замыкание несёт обязательства захваченных successor (#322).
#[test]
fn closures_carry_successor_obligations() {
    let objects = format!(
        "{COUNTER} object Run {{ Run(); call(f is () is int) is int {{ f(); }} }} \
         object Keep {{ has f is () is int; Keep(:f); }} \
         object Make {{ Make(); \
           made() is () is int {{ let c = C(); let d = c.inc(); () is int {{ d.value(); }}; }} \
           returned() is () is int {{ let c = C(); let d = c.inc(); let show = () is int {{ d.value(); }}; return show; }} }}"
    );
    let unused = |name: &str| {
        format!(
            "Successor action result must be used; \"d\" is carried by action value \"{name}\", which can leave scope without being called, returned, passed or stored"
        )
    };
    let start = "let c = C(); let d = c.inc(); let show = () is int { d.value(); };";
    let leaked =
        "Successor action result must be used; binding \"d\" can leave scope without consumption"
            .to_string();
    for (body, expected) in [
        // Создание и локальная привязка не гасят.
        (format!("{start} 0;"), unused("show")),
        (format!("{start} let again = show; 0;"), unused("again")),
        (format!("{start} let inner = show; let outer = () is int {{ inner(); }}; 0;"), unused("outer")),
        // Вызов только на одной ветви, в теле цикла, которое может не выполниться.
        (format!("{start} let f = 1 > 0; if f {{ show(); }} 0;"), unused("show")),
        (format!("{start} for 1..=2 -> i {{ show(); }} 0;"), unused("show")),
        (format!("{start} return 0;"), unused("show")),
        // Сравнение — не использование.
        (format!("{start} let same = show == show; 0;"), unused("show")),
        // Отброшенное временное замыкание обязательство не гасит.
        (
            "let c = C(); let d = c.inc(); (() is int { d.value(); }); 0;".to_string(),
            leaked.clone(),
        ),
        // Тело использует захват не на всех нормальных путях: замыкание его
        // не несёт, и вызов не гасит (§11.1).
        (
            "let c = C(); let d = c.inc(); let f = 1 > 0; \
             let show = () is int { if f { d.value(); } else { 0; } }; show();"
                .to_string(),
            leaked.clone(),
        ),
        (
            "let c = C(); let d = c.inc(); let f = 1 > 0; \
             let show = () is int { if f { return 0; } d.value(); }; show();"
                .to_string(),
            leaked.clone(),
        ),
        (
            "let c = C(); let d = c.inc(); let show = () is int { let e = d; 0; }; show();"
                .to_string(),
            leaked.clone(),
        ),
        (
            "let c = C(); let d = c.inc(); let show = () is int { for 1..=2 -> i { d.value(); } 0; }; show();"
                .to_string(),
            leaked.clone(),
        ),
    ] {
        assert_eq!(
            messages(&format!("{objects} main() is int {{ {body} }}")),
            [expected],
            "{body}"
        );
    }
    for body in [
        // Вызов, через алиас, сразу на месте, вложенно, на всех ветвях, в defer.
        format!("{start} show();"),
        format!("{start} let again = show; again();"),
        "let c = C(); let d = c.inc(); (() is int { d.value(); })();".to_string(),
        format!("{start} let outer = () is int {{ show(); }}; outer();"),
        format!("{start} let f = 1 > 0; if f {{ show(); }} else {{ show() + 1; }}"),
        format!("{start} defer show(); 0;"),
        // Передача, хранение, возврат.
        format!("{start} Run().call(show);"),
        format!("{start} let all = [show]; 0;"),
        format!("{start} let named = [\"show\": show]; 0;"),
        format!("{start} let kept = Keep(f: show); 0;"),
        format!("{start} let maybe = Maybe.some(show); 0;"),
        "let made = Make().made(); made();".to_string(),
        // Одно обязательство на два замыкания и прямое использование.
        format!("{start} let other = () is int {{ d.value() + 1; }}; other();"),
        format!("{start} d.value();"),
        "let c = C(); let d = c.inc(); d.value(); let show = () is int { d.value(); }; 0;"
            .to_string(),
        // `panic` и `throw` — не нормальный выход; использование на всех
        // остальных путях, в том числе через возврат и аргумент.
        "let c = C(); let d = c.inc(); let f = 1 > 0; \
         let show = () is int { if f { panic \"no\"; } d.value(); }; show();"
            .to_string(),
        "let c = C(); let d = c.inc(); let f = 1 > 0; \
         let show = () is int { if f { return d.value(); } d.value() + 1; }; show();"
            .to_string(),
        "let c = C(); let d = c.inc(); \
         let show = () is () is int { () is int { d.value(); }; }; let inner = show(); inner();"
            .to_string(),
        // Замыкание без successor не меняется.
        "let n = 1; let plain = () is int { n; }; 0;".to_string(),
    ] {
        assert!(
            messages(&format!("{objects} main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
    }
}

/// Bound action (`d.value` без вызова) несёт обязательство получателя, как
/// замыкание — свои захваты (#324); прямой вызов гасит сразу.
#[test]
fn bound_actions_carry_successor_obligations() {
    let objects = format!(
        "{COUNTER} role Valued {{ value() is int; }} object V does Valued {{ V(); value() is int {{ 7; }} }} \
         object Run {{ Run(); call(f is () is int) is int {{ f(); }} }} \
         object Keep {{ has f is () is int; Keep(:f); }} \
         object Make {{ Make(); made() is () is int {{ let c = C(); let d = c.inc(); let r is () is int = d.value; r; }} }}"
    );
    let carried = |name: &str| {
        format!(
            "Successor action result must be used; \"d\" is carried by action value \"{name}\", which can leave scope without being called, returned, passed or stored"
        )
    };
    let start = "let c = C(); let d = c.inc(); let read is () is int = d.value;";
    for (body, expected) in [
        ("let c = C(); let d = c.inc(); let read = d.value; 0;".to_string(), carried("read")),
        (format!("{start} 0;"), carried("read")),
        (format!("{start} let again = read; 0;"), carried("again")),
        (format!("{start} let f = 1 > 0; if f {{ read(); }} 0;"), carried("read")),
        (format!("{start} for 1..=2 -> i {{ read(); }} 0;"), carried("read")),
        (format!("{start} return 0;"), carried("read")),
        // Временный successor: назвать нечего, кроме значения-действия.
        (
            "let c = C(); let read is () is int = c.inc().value; 0;".to_string(),
            "Successor action result must be used; action value \"read\" carries it and can leave scope without being called, returned, passed or stored"
                .to_string(),
        ),
    ] {
        assert_eq!(
            messages(&format!("{objects} main() is int {{ {body} }}")),
            [expected],
            "{body}"
        );
    }
    for body in [
        format!("{start} read();"),
        format!("{start} let again = read; again();"),
        format!("{start} let other is () is int = d.value; other();"),
        format!("{start} d.value();"),
        "let c = C(); let d = c.inc(); d.value(); let read is () is int = d.value; 0;".to_string(),
        format!("{start} Run().call(read);"),
        format!("{start} let all = [read]; 0;"),
        format!("{start} let kept = Keep(f: read); 0;"),
        "let made = Make().made(); made();".to_string(),
        format!("{start} defer read(); 0;"),
        format!("{start} let show = () is int {{ read(); }}; show();"),
        format!("{start} let f = 1 > 0; if f {{ read(); }} else {{ read() + 1; }}"),
        // Bound action роли без successor не меняется.
        "let v is Valued = V(); let read is () is int = v.value; read();".to_string(),
        // Прямые вызовы и цепочки successor гасят получателя сразу.
        "let c = C(); c.inc().value();".to_string(),
        "let c = C(); c.inc().inc().value();".to_string(),
        "let c = C(); let e = c.inc().inc(); e.value();".to_string(),
    ] {
        assert!(
            messages(&format!("{objects} main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
    }
}

/// Захват — снимок: перепривязать захваченное имя нельзя (#321).
#[test]
fn captured_bindings_cannot_be_rebound() {
    let captured = |name: &str| {
        format!(
            "Cannot rebind captured variable \"{name}\" inside an anonymous action: captured bindings are snapshots; return the successor instead"
        )
    };
    for (body, expected) in [
        ("let c = C(); let bump = () is int { c = c.inc(); c.value(); }; bump();", captured("c")),
        (
            "let c = C(); let outer = () is int { let inner = () is int { c = c.inc(); c.value(); }; inner(); }; outer();",
            captured("c"),
        ),
        // Своя локальная внешнего замыкания — захват для внутреннего.
        (
            "let outer = () is int { let d = C(); let inner = () is int { d = d.inc(); d.value(); }; d = d.inc(); inner() + d.value(); }; outer();",
            captured("d"),
        ),
        // Сообщение о захвате важнее, чем о типе без successor.
        ("let n = 1; let f = () is int { n = 2; n; }; f();", captured("n")),
    ] {
        assert_eq!(
            messages(&format!("{COUNTER} main() is int {{ {body} }}")),
            [expected],
            "{body}"
        );
    }
    for body in [
        "let c = C(); let read = () is int { c.value(); }; read();",
        "let c = C(); let bump = () is int { let later = c.inc(); later.value(); }; bump();",
        "let bump = () is int { let c = C(); c = c.inc(); c.value(); }; bump();",
        // Затенение локальной и параметром: привязка самого действия.
        "let c = C(); let f = () is int { let c = C(); c = c.inc(); c.value(); }; f() + c.value();",
        "let c = C(); let f = (c is C) is int { c = c.inc(); c.value(); }; f(c);",
        // Внешнее имя перепривязывается снаружи, снимок не меняется.
        "let c = C(); let read = () is int { c.value(); }; c = c.inc(); read() + c.value();",
    ] {
        assert!(
            messages(&format!("{COUNTER} main() is int {{ {body} }}")).is_empty(),
            "{body}"
        );
    }
}

/// A rebind takes only a successor of the bound object itself (#592; owner's
/// ruling on #984): a fresh object or another binding's value is refused even
/// when the type has successor actions.
#[test]
fn a_rebind_takes_a_successor_of_the_same_object() {
    let objects = "object C { has n is int = 0; C(); inc() is ^C { ^n = n + 1; } copy() is C { C(); } value() is int { n; } }";
    let refused = "Cannot rebind variable \"c\" to a new value: a rebind takes a successor of the same object (c = c.inc(…))";
    for body in [
        "let c = C(); c = C(); c.value();",
        "let c = C(); let d = C(); c = d; c.value();",
        "let c = C(); let d = C(); c = d.inc(); c.value();",
        "let c = C(); let d = C(); c = d.inc().inc(); c.value();",
        "let c = C(); { let d = C(); c = d.inc(); } c.value();",
        // A plain action returning the type is not a successor.
        "let c = C(); c = c.copy(); c.value();",
        // Neither is a choice between successors: rebind in each branch instead.
        "let c = C(); c = if c.value() > 0 { c.inc(); } else { c.inc(); }; c.value();",
    ] {
        assert_eq!(
            messages(&format!("{objects} main() is int {{ {body} }}")),
            [refused],
            "{body}"
        );
    }
    for body in [
        "let c = C(); c = c.inc(); c.value();",
        "let c = C(); c = (c.inc()); c.value();",
        "let c = C(); c = c.inc().inc(); c.value();",
        // A local holding a successor is read through `Take`.
        "let c = C(); let d = c.inc(); d = d.inc(); d.value();",
        // A rebind in a nested block or a loop updates the original binding.
        "let c = C(); { c = c.inc(); } c.value();",
        "let c = C(); for 1..=2 -> i { c = c.inc(); } c.value();",
        "let c = C(); if c.value() > 0 { c = c.inc(); } else { c = c.inc().inc(); } c.value();",
    ] {
        let found = messages(&format!("{objects} main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    // An async successor is awaited into the rebind.
    let found = messages(&format!("{ASYNC_COUNTER} async main() is int {{ let c = C(); c = await c.inc(); c.value(); }}"));
    assert!(found.is_empty(), "{found:?}");
    assert_eq!(
        messages(&format!("{ASYNC_COUNTER} async main() is int {{ let c = C(); let d = C(); c = await d.inc(); c.value(); }}")),
        [refused]
    );
}

/// #1471: a local bound under any name a binding takes is rebound by the same
/// rule as a lowercase one; the checker sees the name as written.
#[test]
fn a_rebind_takes_every_name_a_binding_takes() {
    let objects = "object C { has n is int = 0; C(); inc() is ^C { ^n = n + 1; } value() is int { n; } }";
    for body in [
        "let Value = C(); Value = Value.inc(); Value.value();",
        "let COUNT is C = C(); for 1..=2 -> i { COUNT = COUNT.inc(); } COUNT.value();",
        "let _c = C(); _c = _c.inc(); _c.value();",
    ] {
        let found = messages(&format!("{objects} main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    assert_eq!(
        messages(&format!("{objects} main() is int {{ let Value = C(); Value = C(); Value.value(); }}")),
        ["Cannot rebind variable \"Value\" to a new value: a rebind takes a successor of the same object (Value = Value.inc(…))"]
    );
}

/// #1472: a field named `none` is bound through `self.none =` and replaced
/// through `^none =`, as any other field.
#[test]
fn a_field_named_none_is_bound_and_replaced() {
    let found = messages(
        "object T { has none is int; T(start is int) { self.none = start; } \
         missed() is ^T { ^none = self.none + 1; } count() is int { self.none; } } \
         main() is int { let t = T(start: 1); t = t.missed(); t.count(); }",
    );
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn constructor_fields_are_checked_before_lowering() {
    for (object, expected) in [
        (
            "object Q { has v is int; has w is int; Q(v is int) { v = v; } }",
            "Object \"Q\" field \"w\" was not initialized",
        ),
        (
            "object Q { has v is int; Q(x is int) { confirm self.v > 0; v = x; } }",
            "Object \"Q\" field \"v\" is read before it is bound",
        ),
        (
            "object Q { has v is int; Q(x is int) { for 1..=2 -> i { v = x; } } }",
            "Field \"v\" must be bound before a loop that rebinds it",
        ),
    ] {
        assert_eq!(
            messages(&format!("{object} main() is int {{ 0; }}")),
            [expected],
            "{object}"
        );
    }
    // Связанное не на всех путях — проверка во время исполнения, не ошибка.
    assert!(
        messages(
            "object Q { has v is int; Q(x is int) { if x > 0 { v = x; } } } main() is int { 0; }"
        )
        .is_empty()
    );
}

#[test]
fn values_holding_any_are_never_compared() {
    // `any` не распаковывается в программе: сравнение `any` и коллекций из
    // него отвергается до запуска (Perl падает всегда, во время исполнения).
    assert_eq!(
        messages(
            "main() is int { let a is any = 1; let xs is @any = [1, \"x\"]; \
             let m is %string:any = [\"k\": 1]; \
             if a == a || xs == xs || m == m { 1; } else { 0; } }"
        ),
        [
            "Cannot compare any and any: any is opaque",
            "Cannot compare @any and @any: @any → any is opaque",
            "Cannot compare %string:any and %string:any: %string:any → any is opaque",
        ]
    );
}

#[test]
fn bound_actions_are_called_only_after_an_action_type_boundary() {
    let object = "object C { C(); bump(n is int) is int { n; } }";
    assert_eq!(
        messages(&format!(
            "{object} main() is int {{ let c = C(); let b = c.bump; b(1); }}"
        )),
        ["Bound action requires an exact action-type boundary before it can be called"]
    );
    assert!(
        messages(&format!(
            "{object} main() is int {{ let c = C(); let b is (int) is int = c.bump; b(1); }}"
        ))
        .is_empty()
    );
}

/// #1473: the boundary obligation is the value's, not the first binding's: an
/// untyped alias, a collection, a branch or a generic result of a bound action
/// without a written action type cannot be called either; a written type at a
/// `let`, parameter, collection, field or result is the boundary.
#[test]
fn an_unbounded_bound_action_stays_unbounded_through_aliases_and_collections() {
    const REFUSED: &str = "Bound action requires an exact action-type boundary before it can be called";
    let decls = "object O { O(); x(n is int) is int { n; } } \
                 object Box<T> { has v is T; Box(:v); value() is T { v; } } \
                 object Use { Use(); run(a is (int) is int) is int { a(1); } \
                 made() is (int) is int { let f = O().x; f; } }";
    for body in [
        "let f = O().x; let g = f; g(0);",
        "let f = O().x; let g = f; let h = g; h(0);",
        "let xs = [O().x]; xs[0](0);",
        "let f = O().x; let xs = [f]; xs[0](0);",
        "let f = O().x; let m = [\"k\": f]; (m[\"k\"] else f)(0);",
        "let f = O().x; let g = if true { f } else { f }; g(0);",
        "let f = O().x; let g is (int) is int = O().x; let xs = [g, f]; xs[0](0);",
        "let f = O().x; for [f] -> g { g(0); } 0;",
        "let f = O().x; Box(v: f).value()(0);",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} }}"));
        assert!(found.iter().any(|m| m == REFUSED), "{body}: {found:?}");
    }
    for body in [
        "let f = O().x; let g is (int) is int = f; g(0);",
        "let f = O().x; Use().run(f);",
        "let f = O().x; let xs is @(int) is int = [f]; xs[0](0);",
        "Use().made()(0);",
        "let f = O().x; let g is (int) is int = f; Box(v: g).value()(0);",
        "let k = (n is int) is int { n; }; let j = k; let xs = [j]; xs[0](0);",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// #1477 (#215: "an exactly matching right operand type and no implicit
/// conversion"): a right operand is not wrapped into a role, narrowed or boxed
/// into `any` to reach the operand type the role declares.
#[test]
fn an_operator_takes_its_right_operand_of_exactly_the_declared_type() {
    let decls = "import \"operators\" take Adding; \
                 role R { value() is int; } role S { value() is int; extra() is int; } \
                 object V does R, S { V(); value() is int { 1; } extra() is int { 2; } } \
                 object A does Adding<R, int> { A(); plus(other is R) is int { other.value(); } } \
                 object B does Adding<any, int> { B(); plus(other is any) is int { 2; } }";
    let refused = [
        ("A() + V();", "Operator + on A takes a right operand of exactly R, got V: an operand is not converted implicitly"),
        ("B() + 7;", "Operator + on B takes a right operand of exactly any, got int: an operand is not converted implicitly"),
        ("let s is S = V(); A() + s;", "Operator + on A takes a right operand of exactly R, got S: an operand is not converted implicitly"),
    ];
    for (body, message) in refused {
        assert_eq!(std_messages(&format!("{decls} main() is int {{ {body} }}")), [message], "{body}");
    }
    for body in [
        "let r is R = V(); A() + r;",
        "let a is any = 7; B() + a;",
        "A().plus(V());",
    ] {
        let found = std_messages(&format!("{decls} main() is int {{ {body} }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// Modules of the source tree's `std/` by import path.
struct Std;

impl okkama_compiler::lowering::ModuleLoader for Std {
    fn load(&mut self, path: &str, _: &str) -> Result<Option<okkama_compiler::lowering::LoadedModule>, String> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(format!("{path}.ok"));
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let source = SourceFile::new(file.to_string_lossy().into_owned(), text).unwrap();
        let program = prune::strip_test_items(syntax::parse(&source, &ParseOptions::default()).map_err(|e| format!("{path}: {e:?}"))?);
        Ok(Some(okkama_compiler::lowering::LoadedModule { id: source.name().into(), source, program }))
    }

    fn resolve(&mut self, path: &str, _: &str) -> Result<Option<String>, String> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(format!("{path}.ok"));
        Ok(Some(file.to_string_lossy().into_owned()))
    }
}

/// The analysis errors of a root module that imports std modules.
fn std_messages(code: &str) -> Vec<String> {
    use okkama_compiler::lowering::{self, RootFile};
    let source = SourceFile::new("main.ok", format!("module app v1.0.0; {code}")).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).expect("test syntax");
    match lowering::check_linked_files(&[RootFile { program: &program, source: &source }], &mut Std) {
        Ok(_) => Vec::new(),
        Err(Ok(errors)) => errors.iter().map(|error| error.error.message.clone()).collect(),
        Err(Err(error)) => panic!("{error}"),
    }
}

#[test]
fn for_await_checks_async_next_and_maybe_payload() {
    let valid = "object Stream { Stream(); async next() is Maybe<int> { Maybe.none; } } ";
    assert!(messages(&format!("{valid} async main() is int {{ for await Stream() -> item {{ let n = item + 1; next; }} 0; }}")).is_empty());
    assert!(messages(&format!("{valid} main() is int {{ for await Stream() -> item {{}} 0; }}")).iter().any(|m| m.contains("only inside an async")));
    assert!(!messages("object Stream { Stream(); next() is Maybe<int> { Maybe.none; } } async main() is int { for await Stream() -> item {} 0; }").is_empty());
    assert!(!messages("object Stream { Stream(); async next() is int { 1; } } async main() is int { for await Stream() -> item {} 0; }").is_empty());
    assert!(!messages("object Stream { Stream(); async next() is Presence<int> { Presence.none; } } async main() is int { for await Stream() -> item {} 0; }").is_empty());
    assert!(messages(&format!("{valid} async main() is int {{ for await Stream() -> a, b {{}} 0; }}")).iter().any(|m| m.contains("exactly one binding")));
    assert!(messages(&format!("{valid} async main() is int {{ for await Stream() -> item {{}} item; }}")).iter().any(|m| m.contains("Undefined variable")));
}

#[test]
fn calls_through_a_cap_name_the_cap() {
    // Issue #8: a cap value has computed fields read with `::`, no actions.
    assert_eq!(
        messages(
            "object Customer { has given, family is string; Customer(:given, :family); \
             greet() is void {} \
             shows Public { full_name is string { given + \" \" + family; } } } \
             main() is int { let owner = Customer(given: \"J\", family: \"D\"); let c = owner::Public; \
             c.greet(); c.full_name(); c.other(); 0; }"
        ),
        [
            "Action \"greet\" of \"Customer\" is not available through view \"Customer::Public\": \
             a view has no actions; read its computed fields with \"::\" (full_name)",
            "\"full_name\" is a computed field of view \"Customer::Public\", not an action: \
             read it with \"::full_name\"",
            "View \"Customer::Public\" has no actions; read its computed fields with \"::\" (full_name)",
        ]
    );
}

/// A chain of `let`s that deepens a generic type stops at the type depth
/// limit with one error (#49): lowering would keep a full copy of every
/// value's type, memory growing with the square of the depth.
#[test]
fn types_deeper_than_the_limit_are_refused_once() {
    let lets: String = (0..100).map(|i| format!("    let b{} = b{i}.deeper();\n", i + 1)).collect();
    let text = format!(
        "object Box<T> {{\n    has value is T;\n    Box(:value);\n    deeper() is Box<@T> {{ Box(value: [value]); }}\n}}\nmain() is int {{\n    let b0 = Box(value: 1);\n{lets}    0;\n}}\n"
    );
    let found = messages(&text);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("is nested deeper than 64 levels"), "{found:?}");
}

/// Diagnostics that say what the rule is (#226, #229, #233).
#[test]
fn diagnostics_name_the_rule_and_the_fix() {
    let assign = messages("object Bottle {\n has opened is bool;\n Bottle(:opened);\n close() is void { opened = false; }\n}\nmain() is int { 0; }");
    assert!(assign.iter().any(|m| m.contains("Field \"opened\" cannot be assigned after construction") && m.contains("^opened")), "{assign:?}");
    let matched = messages("enum Color = (red, green, blue);\nmain() is int {\n let c = Color.red;\n let name = match c { case Color.red { \"r\"; } case Color.green { \"g\"; } };\n 0;\n}");
    assert!(matched.iter().any(|m| m.contains("does not cover blue")), "{matched:?}");
    let ordering = messages("main() is int {\n let sorted = [9, 0, 2, 1].ordering();\n 0;\n}");
    assert!(ordering.iter().any(|m| m.contains("import \"compare\" take Comparing")), "{ordering:?}");
}

/// The source a diagnostic points at and its message.
fn located(text: &str) -> Vec<(String, String)> {
    let source = format!("module app v1.0.0; {text}");
    errors(&source)
        .into_iter()
        .map(|error| (source[error.span.start as usize..error.span.end as usize].to_string(), error.message))
        .collect()
}

/// A `match` over an enum that leaves cases out names them wherever its
/// value is needed: an action's last value, a nested value, a compact
/// choice (#229, #291), once, at the match.
#[test]
fn a_match_that_leaves_enum_cases_out_names_them_at_the_match() {
    const PRIORITY: &str = "enum Priority = (low, normal, urgent);\n";
    let action = |body: &str| format!("{PRIORITY}object Queue {{\n Queue();\n weight(p is Priority) is int {{\n{body}\n }}\n}}\nmain() is int {{ 0; }}");
    let missing = |cases: &str, fallback: &str| {
        format!("match over enum `Priority` does not cover {cases}, so it has no value here; add the cases or {fallback}")
    };
    let tail = "match p { case Priority.low { 1; } case Priority.normal { 2; } }";
    assert_eq!(located(&action(tail)), [(tail.to_string(), missing("urgent", "an `else` branch"))]);
    // Several cases, in declaration order, after other statements.
    let tail = "match p { case Priority.urgent { 3; } }";
    assert_eq!(
        located(&action(&format!("let base = 1;\n{tail}"))),
        [(tail.to_string(), missing("low, normal", "an `else` branch"))]
    );
    // Arms that all diverge still leave the other cases without a value.
    let tail = "match p { case Priority.low { panic \"low\"; } }";
    assert_eq!(located(&action(tail)), [(tail.to_string(), missing("normal, urgent", "an `else` branch"))]);
    // A nested value and a `let` initializer (#229).
    let inner = "match p { case Priority.low { 1; } }";
    assert_eq!(
        located(&action(&format!("let n = 1 + {inner};\nn;"))),
        [(inner.to_string(), missing("normal, urgent", "an `else` branch"))]
    );
    assert_eq!(
        located(&action(&format!("let n = {inner};\nn;"))),
        [(inner.to_string(), missing("normal, urgent", "an `else` branch"))]
    );
    // Compact cases (#893): the same match, the same one error.
    let compact = "match p { case Priority.urgent: 1; case Priority.low: 2; }";
    assert_eq!(
        located(&action(&format!("let f = {compact};\nf;"))),
        [(compact.to_string(), missing("normal", "an `else` branch"))]
    );
    // Complete matches, an `else`, a `_:` and a statement are fine.
    for body in [
        "match p { case Priority.low { 1; } case Priority.normal { 2; } case Priority.urgent { 3; } }",
        "match p { case Priority.low { 1; } else { 2; } }",
        "match p { case Priority.urgent: 1; case Priority.low: 2; case Priority.normal: 3; }",
        "match p { case Priority.urgent: 1; case _: 2; }",
        "match p { case Priority.low { 1; } }\n0;",
    ] {
        assert_eq!(located(&action(body)), [], "{body}");
    }
    // Other missing values keep their messages.
    assert_eq!(
        messages(&action("let n = 1;\nif n > 0 { }")),
        ["Action \"weight\" must produce a return value of type int."]
    );
    assert_eq!(messages(&action("match missing { case Priority.low { 1; } }")), ["Undefined variable \"missing\""]);
    assert_eq!(messages(&action("\"x\";")), ["Action result must be int, got string"]);
    // Variants with payloads keep their own message, once.
    let shapes = |body: &str| {
        format!("enum Shape = (dot, circle(r is int), square(side is int));\nobject Q {{\n Q();\n f(s is Shape) is int {{\n{body}\n }}\n}}\nmain() is int {{ 0; }}")
    };
    for body in ["match s { case Shape.dot { 1; } case Shape.circle(r) { r; } }", "match s { case Shape.dot: 1; case Shape.circle(r): r; }"] {
        assert_eq!(messages(&shapes(body)), ["Non-exhaustive match: missing square"], "{body}");
    }
}

/// A successor that can leave its scope unconsumed is reported at its
/// binding, not at the start of the action (#272), also when the path that
/// loses it is a `catch`.
#[test]
fn an_unconsumed_successor_is_reported_at_its_binding() {
    let tab = "enum Denied is Error = (denied);\nobject Tab {\n has open is bool = true;\n Tab();\n closed() is ^Tab { ^open = false; }\n checked() is int { 1; }\n}\n";
    let message = "Successor action result must be used; binding \"done\" can leave scope without consumption";
    for body in [
        "let tab = Tab();\n let done = tab.closed();\n 0;",
        "let tab = Tab();\n let done = tab.closed();\n try { let again = done.closed(); again.checked(); } catch e is Denied { 0; }",
    ] {
        assert_eq!(
            located(&format!("{tab}main() is int {{\n {body}\n}}")),
            [("done".to_string(), message.to_string())],
            "{body}"
        );
    }
}

/// Errors of a module in test mode: fakes become `Role$fake` objects.
fn test_mode_located(text: &str) -> Vec<(String, String)> {
    let text = format!("module app v1.0.0; {text}");
    let source = SourceFile::new("test.ok", &text).expect("small source");
    let program = prune::desugar_test_items(
        syntax::parse(&source, &ParseOptions::default()).expect("valid syntax"),
    );
    let module = SourceModule {
        path: "app".to_string(),
        program: &program,
        imports: Vec::new(),
        source: None,
        replaces_std: false,
    };
    analysis::analyze(vec![module])
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(|error| (text[error.span.start as usize..error.span.end as usize].to_string(), error.message))
        .collect()
}

/// A mistake in a role's fake names the role, not the generated object, and
/// points at the fake's own code (#276).
#[test]
fn fake_errors_name_the_role_and_point_at_the_fake() {
    let first_line = |found: Vec<(String, String)>| -> Vec<(String, String)> {
        found.into_iter().map(|(at, message)| (at.lines().next().unwrap_or("").to_string(), message)).collect()
    };
    let role = |extra: &str, fake: &str| format!("role Counter {{\n count(step is int) is int;\n{extra} fake {{\n{fake}\n }}\n}}\n");
    assert_eq!(
        first_line(test_mode_located(&role("", " has value is int;\n count(step is int) is int { value; }"))),
        [("value".to_string(), "Fake field \"value\" of role \"Counter\" needs a default: a fake takes no constructor arguments".to_string())]
    );
    assert_eq!(
        first_line(test_mode_located(&role("", " count(step is int) is string { \"0\"; }"))),
        [(
            "count(step is int) is string { \"0\"; }".to_string(),
            "Action \"count\" of the fake of role \"Counter\" must return int, got string".to_string()
        )]
    );
    assert_eq!(
        first_line(test_mode_located(&role("", " count(step is string) is int { 0; }"))),
        [(
            "count(step is string) is int { 0; }".to_string(),
            "Action \"count\" parameter 1 of the fake of role \"Counter\" must be int, got string".to_string()
        )]
    );
    assert_eq!(
        first_line(test_mode_located(&role(" reset() is void;\n", " count(step is int) is int { 0; }"))),
        [("fake {".to_string(), "The fake of role \"Counter\" does not implement action \"reset\"".to_string())]
    );
    // An object the programmer wrote keeps its name and place.
    assert_eq!(
        messages("role Counter {\n count() is int;\n}\nobject Real does Counter {\n Real();\n count() is string { \"0\"; }\n}\nmain() is int { 0; }"),
        ["Action \"count\" on object \"Real\" must return int for role \"Counter\", got string"]
    );
}

/// A refused constructor is reported once (#1463): a construction that no constructor fits, because the one it
/// may mean was refused at its declaration, is that error's echo, not a second error with an empty list of
/// constructors. A fake whose field needs a default and a shorthand that leaves a required field each
/// give one message, their uses in a test or a body none.
#[test]
fn a_refused_constructor_is_reported_once() {
    let fake = "role Reader {\n read() is int;\n fake {\n has value is int;\n read() is int { value; }\n }\n}\n\
        test \"fake reads\" { test.ok(Reader.fake().read() == 0); }\nmain() is int { 0; }";
    let source = SourceFile::new("test.ok", format!("module app v1.0.0; {fake}")).expect("small source");
    let program = prune::desugar_test_items(syntax::parse(&source, &ParseOptions::default()).expect("valid syntax"));
    let module = SourceModule { path: "app".to_string(), program: &program, imports: Vec::new(), source: Some(&source), replaces_std: false };
    let found: Vec<String> =
        analysis::analyze_mode(vec![module], 1, true).err().unwrap_or_default().into_iter().map(|error| error.message).collect();
    assert_eq!(found, ["Fake field \"value\" of role \"Reader\" needs a default: a fake takes no constructor arguments"]);
    assert_eq!(
        messages("object Point { has x is int; has y is int; Point(:x); } main() is int { let p = Point(x: 1); 0; }"),
        ["Constructor shorthand for \"Point\" cannot initialize required field \"y\""]
    );
    // A constructor that exists and does not fit is still an error, with the list of those that do exist.
    assert_eq!(
        messages("object Point { has x is int; Point(:x); } main() is int { let p = Point(x: \"one\", y: 2); 0; }"),
        ["No constructor of \"Point\" accepts (x: string, y: int)\nAvailable: Point(x is int)"]
    );
}

/// #987: a constructor written in a fake gets advice that can be followed:
/// the fake's constructor is generated, so it is removed, not renamed.
#[test]
fn a_constructor_in_a_fake_is_removed_not_renamed() {
    let role = |ctor: &str| format!("role Counter {{\n count() is int;\n fake {{\n has value is int = 0;\n {ctor}\n count() is int {{ value; }}\n }}\n}}\n");
    for ctor in ["Fake();", "Counter();", "Counter(:value);"] {
        let name = ctor.split('(').next().unwrap();
        assert_eq!(
            test_mode_located(&role(ctor)),
            [(
                name.to_string(),
                format!("The fake of role \"Counter\" cannot declare a constructor: it is made from its field defaults; remove \"{name}\"")
            )],
            "{ctor}"
        );
    }
}

/// #987: a role whose action already has a failed type reports that type
/// once, where it is written, and no conformance cascade with `<error>`.
#[test]
fn conformance_is_silent_about_types_that_already_failed() {
    for (body, expected) in [
        ("role Shape { grow() is ^Shape; } object Sq does Shape { Sq(); grow() is ^Missing { } }", "Type \"Missing\" is not declared"),
        ("role Shape { area(k is int) is int; } object Sq does Shape { Sq(); area(k is Missing) is int { 0; } }", "Type \"Missing\" is not declared"),
        ("role Shape { area() is int; } object Sq does Shape { Sq(); area() is Missing { 0; } }", "Type \"Missing\" is not declared"),
    ] {
        assert_eq!(messages(&format!("{body} main() is int {{ 0; }}")), [expected], "{body}");
    }
    // A real mismatch is still reported.
    assert_eq!(
        messages("role Shape { area() is int; } object Sq does Shape { Sq(); area() is string { \"0\"; } } main() is int { 0; }"),
        ["Action \"area\" on object \"Sq\" must return int for role \"Shape\", got string"]
    );
}

/// #987: `Error`, `Maybe` and `Presence` are system types: a role or enum
/// of that name is told so, not that it is declared twice.
#[test]
fn system_type_names_are_reserved() {
    for (decl, expected) in [
        ("role Error { go() is int; }", "\"Error\" is the name of the system role"),
        ("role Maybe { go() is int; }", "\"Maybe\" is the name of a system enum"),
        ("role Presence { go() is int; }", "\"Presence\" is the name of a system enum"),
        ("enum Error = (a);", "\"Error\" is the name of the system role"),
        ("enum Maybe = (a, b);", "\"Maybe\" is the name of a system enum"),
        ("enum Presence = (a, b);", "\"Presence\" is the name of a system enum"),
        ("object Error { Error(); }", "\"Error\" is the name of the system role"),
    ] {
        assert_eq!(messages(&format!("{decl} main() is int {{ 0; }}")), [expected], "{decl}");
    }
    // A real second declaration keeps its message.
    assert_eq!(
        messages("role Shape { go() is int; } enum Shape = (a); main() is int { 0; }"),
        ["Enum \"Shape\" is already declared"]
    );
}

/// #1005: every system type name is reserved for every nominal declaration
/// and for type parameters; the message names what the system type is.
#[test]
fn all_six_system_type_names_are_reserved_everywhere() {
    let what = |name: &str| match name {
        "Error" => "\"Error\" is the name of the system role".to_string(),
        "Maybe" | "Presence" => format!("\"{name}\" is the name of a system enum"),
        "Future" => "\"Future\" is the name of the system type of an async result".to_string(),
        _ => format!("\"{name}\" is the name of a system object"),
    };
    for name in ["Error", "Maybe", "Presence", "Future", "NativeFailure", "Cancelled"] {
        for decl in [
            format!("object {name} {{ {name}(); }}"),
            format!("role {name} {{ go() is int; }}"),
            format!("enum {name} = (a, b);"),
            format!("native object {name};"),
        ] {
            assert_eq!(messages(&format!("{decl} main() is int {{ 0; }}")), [what(name)], "{decl}");
        }
        for decl in [
            format!("object Box<{name}> {{ Box(); }}"),
            format!("role Holder<{name}> {{ go() is int; }}"),
            format!("enum Choice<{name}> = (a, b);"),
        ] {
            assert_eq!(
                messages(&format!("{decl} main() is int {{ 0; }}")),
                [format!("{}; it cannot name a type parameter", what(name))],
                "{decl}"
            );
        }
    }
    // The value namespace is untouched: a binding may still be called so.
    assert!(messages("main() is int { let Maybe = 1; let Cancelled = 2; Maybe + Cancelled; }").is_empty());
    // The system types themselves resolve as before.
    assert!(messages(
        "role Waits { async go() is Future<int>; } \
         main() is int { let m is Maybe<int> = Maybe<int>.none; let p is Presence<int> = Presence<int>.missing; 0; }"
    ).is_empty());
}

/// #1005: an overload is its name, arity, parameter types and variadic shape.
/// Parameter names, result types, `async`, `hidden` and the successor marker
/// do not distinguish one; the later declaration is the error, the first is
/// pointed at.
#[test]
fn overloads_differing_only_in_names_results_or_markers_conflict() {
    let conflict = |owner: &str, sig: &str| {
        format!("Action \"f\" {owner} has conflicting overloads with signature {sig}; parameter names and return types do not distinguish overloads")
    };
    for (members, sig) in [
        ("f(a is int) is int { a; } f(b is int) is int { b; }", "f(int)"),
        ("f(a is int) is int { a; } f(a is int) is string { \"\"; }", "f(int)"),
        ("f(a is int) is int { a; } async f(b is int) is int { b; }", "f(int)"),
        ("f(a is int) is int { a; } hidden f(b is int) is int { b; }", "f(int)"),
        ("f(a is int, b is string) is int { a; } f(x is int, y is string) is void { }", "f(int, string)"),
        ("f(a is ...int) is int { 0; } f(b is ...int) is int { 1; }", "f(...int)"),
        ("f(a is int = 1) is int { a; } f(b is int) is int { b; }", "f(int)"),
    ] {
        assert_eq!(
            messages(&format!("object O {{ O(); {members} }} main() is int {{ 0; }}")),
            [conflict("on object \"O\"", sig), "\"f\" is first declared here".to_string()],
            "{members}"
        );
    }
    // Role signatures follow the same rule.
    assert_eq!(
        messages("role R { f(a is int) is int; f(b is int) is string; } main() is int { 0; }"),
        [conflict("of role \"R\"", "f(int)"), "\"f\" is first declared here".to_string()]
    );
    // So do the actions of a fake.
    let fake = test_mode_located(
        "role R { f(a is int) is int; fake { f(a is int) is int { 1; } f(b is int) is int { 2; } } }\nmain() is int { 0; }",
    );
    assert_eq!(fake.first().map(|(_, message)| message.clone()), Some(conflict("of the fake of role \"R\"", "f(int)")));
}

/// #1005: constructors share the identity of actions. A shorthand
/// constructor's types are those of the fields it names, in order, including
/// a field whose type is inferred from its initializer (#967).
#[test]
fn constructors_differing_only_in_names_or_form_conflict() {
    let conflict = |sig: &str| {
        format!("Constructor of object \"P\" has conflicting overloads with signature {sig}; parameter names and the shorthand form do not distinguish constructors")
    };
    for (ctors, sig) in [
        ("P(a is int, b is int) { x = a; y = b; } P(c is int, d is int) { x = c; y = d; }", "P(int, int)"),
        ("P(:x, :y); P(a is int, b is int) { x = a; y = b; }", "P(int, int)"),
        ("P(:x, :y); P(:y, :x);", "P(int, int)"),
        ("P(a is ...int) { x = 0; y = 0; } P(b is ...int) { x = 1; y = 1; }", "P(...int)"),
        ("P(:z); P(a is int) { x = 0; y = 0; }", "P(int)"),
    ] {
        assert_eq!(
            messages(&format!("object P {{ has x is int = 0; has y is int = 0; has z = 7; {ctors} }} main() is int {{ 0; }}")),
            [conflict(sig), "The constructor is first declared here".to_string()],
            "{ctors}"
        );
    }
}

/// #1005: three twins are two errors and one note at the first declaration.
#[test]
fn the_first_declaration_is_noted_once_however_many_twins_follow() {
    let found = messages(
        "object O { O(); f(a is int) is int { a; } f(b is int) is int { b; } f(c is int) is int { c; } } main() is int { 0; }",
    );
    assert_eq!(found.iter().filter(|message| message.contains("conflicting overloads")).count(), 2);
    assert_eq!(found.iter().filter(|message| *message == "\"f\" is first declared here").count(), 1);
    let found = messages("object P { has x is int = 0; P(:x); P(a is int) { x = a; } P(b is int) { x = b; } } main() is int { 0; }");
    assert_eq!(found.iter().filter(|message| message.contains("conflicting overloads")).count(), 2);
    assert_eq!(found.iter().filter(|message| *message == "The constructor is first declared here").count(), 1);
}

/// #1005: what does distinguish overloads — types, arity, variadic shape,
/// generic arguments — keeps working, with defaults (#993) and named calls.
#[test]
fn overloads_distinct_by_types_arity_or_shape_are_accepted() {
    for members in [
        "f(a is int) is int { a; } f(a is string) is int { 0; }",
        "f(a is int) is int { a; } f(a is int, b is int) is int { b; }",
        "f(a is int) is int { a; } f(a is ...int) is int { 0; }",
        "f(a is int, b is int = 2) is int { b; } f(a is string) is int { 0; }",
        "f(a is Maybe<int>) is int { 0; } f(a is Maybe<string>) is int { 1; }",
        "f(a is int, b is string) is int { 0; } f(a is string, b is int) is int { 1; }",
    ] {
        assert!(messages(&format!("object O {{ O(); {members} }} main() is int {{ 0; }}")).is_empty(), "{members}");
    }
    assert!(messages(
        "object P { has x is int = 0; has s is string = \"\"; P(:x); P(:s); P(a is int, b is string) { x = a; s = b; } } main() is int { 0; }"
    ).is_empty());
}

/// #1005: a parameter type that does not resolve is reported once; it does
/// not also make an overload conflict.
#[test]
fn an_unknown_parameter_type_does_not_cascade_into_an_overload_conflict() {
    assert_eq!(
        messages("object O { O(); f(a is Nope) is int { 0; } f(b is Nope) is int { 1; } } main() is int { 0; }"),
        ["Type \"Nope\" is not declared", "Type \"Nope\" is not declared"]
    );
}

/// #1005: two roles whose same-typed actions differ only in results used to
/// be implementable through name-only overloads and crashed the role
/// conformance check; the second action is now a declaration error.
#[test]
fn clashing_role_results_through_name_only_overloads_are_a_declaration_error() {
    let found = messages(
        "role A { f(x is int) is int; } role B { f(y is int) is string; } \
         object O does A, B { O(); f(x is int) is int { x; } f(y is int) is string { \"\"; } } \
         main() is int { 0; }",
    );
    assert_eq!(
        found.first().map(String::as_str),
        Some("Action \"f\" on object \"O\" has conflicting overloads with signature f(int); parameter names and return types do not distinguish overloads")
    );
}

/// #987: `return` in a constant initializer is refused the same way with or
/// without a value: the initializer is an expression, not an action.
#[test]
fn return_is_refused_in_a_constant_initializer() {
    for value in ["return 5;", "return;"] {
        assert_eq!(
            messages(&format!("const X is int = if true {{ {value} }} else {{ 1; }}; main() is int {{ X; }}")),
            ["`return` is not allowed in a constant initializer"],
            "{value}"
        );
    }
}

/// #987: a native takes no action values, also inside an enum, a cap or a
/// Future type argument.
#[test]
fn natives_take_no_action_values_at_any_depth() {
    for param in ["() is int", "@() is int", "Maybe<() is int>", "Maybe<@() is int>"] {
        assert_eq!(
            messages(&format!("native f(x is {param}) is int; main() is int {{ 0; }}")),
            ["Native declaration \"f\" cannot accept action values"],
            "{param}"
        );
    }
    assert!(messages("native f(x is Maybe<int>) is int; main() is int { 0; }").is_empty());
}

/// An extension native's types are those of the extension ABI 1, which has no `any` (#1463): the declaration is
/// refused when it is checked, naming the parameter or the result, at any depth. A native of the runtime's own
/// table keeps its `any` (std's `runtime/debug`).
#[test]
fn extension_natives_take_and_return_no_any() {
    let text = |source: &str| errors(source).into_iter().map(|error| error.message).collect::<Vec<_>>();
    assert_eq!(
        text("module imaging v1.0.0; native one() is int; native opaque(value is any) is int; \
            native nested(values is %string:@any) is Maybe<any>;"),
        [
            "Extension native \"opaque\": parameter \"value\" is any, and extension ABI 1 has no any",
            "Extension native \"nested\": parameter \"values\" is %string:@any, and extension ABI 1 has no any",
            "Extension native \"nested\": the result is Maybe<any>, and extension ABI 1 has no any",
        ]
    );
    assert_eq!(text("module runtime/debug v1.0.0; native data_dump(value is any) is string;"), Vec::<String>::new());
}

/// Exponent literals are floats (#57); one that cannot be a finite float, or
/// that is not zero but would round to 0.0, is an error.
#[test]
fn exponent_literals_are_floats_in_range() {
    assert!(messages("main() is int { let a is float = 1e5; let b is float = 1.5E-3; let c is float = -2e+10; let d is float = 4.9e-324; let e is float = 0e9; let f is float = 0.0e-999; 0; }").is_empty());
    assert_eq!(
        messages("main() is int { let a is int = 1e5; let b = 1e400; let c = 1e-400; let d = -1e-400; let e = 0.000_1e-330; 0; }"),
        [
            "Cannot initialize variable \"a\" of type int with float",
            "Float value must contain a finite number",
            "Float literal is too small: it would round to 0.0",
            "Float literal is too small: it would round to 0.0",
            "Float literal is too small: it would round to 0.0",
        ]
    );
    assert_eq!(messages("main() is int { let a = 1e99999999999999999999999; 0; }"), ["Float value must contain a finite number"]);
}

/// Value objects are map keys (#212): every field a scalar (also `byte` and
/// `rat`), an enum or such an object; a resource, a collection field or a
/// generic argument that is not a key is named in the error.
#[test]
fn value_objects_are_map_keys() {
    let declarations = "enum Suit = (hearts, spades); \
        object Card { has rank is int; has suit is Suit; has weight is rat; has mark is byte; Card(rank is int, suit is Suit, weight is rat, mark is byte) { self.rank = rank; self.suit = suit; self.weight = weight; self.mark = mark; } } \
        object Hand { has best is Card; Hand(best is Card) { self.best = best; } } \
        object Box<T> { has value is T; Box(value is T) { self.value = value; } } \
        object Tagged { has tags is @string; Tagged(tags is @string) { self.tags = tags; } } \
        object Outer { has inner is Tagged; Outer(inner is Tagged) { self.inner = inner; } } \
        object File { has path is string; File(path is string) { self.path = path; } destroy { path; } } \
        object Early { has index is %Tagged:int; Early(index is %Tagged:int) { self.index = index; } }";
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let a is %Card:int = [:]; let b is %Hand:int = [:]; let c is %Box<string>:int = [Box(\"x\"): 1]; let d is %File:int = [:]; let e is %Box<@int>:int = [:]; let f is %Outer:int = [:]; 0; }}")),
        [
            "Map key type Tagged cannot be a key: field \"tags\" is @string",
            "Map key type Tagged cannot be a key: field \"tags\" is @string",
            "Map key type File cannot be a key: File has a destroy block",
            "Map key type Box<@int> cannot be a key: field \"value\" is @int",
            "Map key type Outer cannot be a key: field \"inner\" (Tagged): field \"tags\" is @string",
        ]
    );
    assert_eq!(messages("main() is int { let a is %@int:int = [:]; 0; }"), ["Map key type @int is not a scalar key type"]);
}

/// A variant is a map key when every payload of every case is a key type (#289): scalars, payload-free enums,
/// value objects and key variants, recursively, a variant holding itself included. An object may hold a key
/// variant. The first payload that is not a key is named with its case and field.
#[test]
fn variants_are_map_keys_when_their_payloads_are() {
    let declarations = "enum Suit = (hearts, spades); \
        object Card { has rank is int; Card(:rank); } \
        enum Reading = (empty, value(item is int), pair(a is string, b is char), suit(s is Suit), card(c is Card)); \
        enum Expr = (num(n is int), add(l is Expr, r is Expr)); \
        object Keyed { has reading is Reading; Keyed(:reading); } \
        enum Holder = (none, some(v is @int)); \
        enum Deep = (end, wrap(h is Holder)); \
        enum Acting = (act(f is () is int)); \
        object Held { has holder is Holder; Held(:holder); }";
    assert!(messages(&format!("{declarations} main() is int {{ let a = [Reading.value(1): 1, Reading.empty: 2]; \
        let b = [Expr.add(Expr.num(1), Expr.num(2)): 3]; let c is %Maybe<int>:int = [Maybe.some(1): 1]; \
        let d is %Keyed:int = [:]; let e is %Maybe<Reading>:int = [:]; a.size() + b.size() + c.size() + d.size() + e.size(); }}")).is_empty());
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let a = [Holder.none: 1]; let b is %Deep:int = [:]; \
            let c is %Acting:int = [:]; let d is %Held:int = [:]; let e is %Maybe<@int>:int = [:]; 0; }}")),
        [
            "Map key type Holder cannot be a key: case \"some\" field \"v\" (@int): @int is not a key type",
            "Map key type Deep cannot be a key: case \"wrap\" field \"h\" (Holder): case \"some\" field \"v\" (@int): @int is not a key type",
            "Map key type Acting cannot be a key: case \"act\" field \"f\" (() is int): () is int is not a key type",
            "Map key type Held cannot be a key: field \"holder\" (Holder): case \"some\" field \"v\" (@int): @int is not a key type",
            "Map key type Maybe<@int> cannot be a key: case \"some\" field \"value\" (@int): @int is not a key type",
        ]
    );
}

/// A key type may cycle through objects and variants (#1461): `Holder` holds a `Link`, whose case `via` holds a
/// `Holder`. Its values are finite trees ended by `Link.end`, so the pair is a key, as a variant that holds itself
/// is (#289). The walk carries its path across every hop: a field that is not a key is still found on the way
/// round, an object that holds itself through objects alone is refused, and a cycle that grows its type
/// arguments is left to the recursion check. None of these overflows the compiler's stack.
#[test]
fn key_types_may_cycle_through_objects_and_variants() {
    let declarations = "object Holder { has inner is Link; Holder(:inner); } \
        enum Link = (end, via(holder is Holder)); \
        object Node { has after is Maybe<Node>; has n is int; Node(:after, :n); } \
        object Tree { has kids is Kids; has tags is @int; Tree(:kids, :tags); } \
        enum Kids = (none, one(tree is Tree));";
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let a is %Link:int = [:]; \
            let b is %Holder:int = [Holder(inner: Link.end): 1]; let c = [Link.via(Holder(inner: Link.end)): 2]; \
            let d is %Node:int = [:]; let e is %Maybe<Node>:int = [:]; a.size() + b.size() + c.size() + d.size() + e.size(); }}")),
        Vec::<String>::new()
    );
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let a is %Tree:int = [:]; let b is %Kids:int = [:]; 0; }}")),
        [
            "Map key type Tree cannot be a key: field \"tags\" is @int",
            "Map key type Kids cannot be a key: case \"one\" field \"tree\" (Tree): field \"tags\" is @int",
        ]
    );
    assert_eq!(
        messages("object Loop { has me is Loop; Loop(:me); } main() is int { let a is %Loop:int = [:]; 0; }"),
        ["Map key type Loop cannot be a key: field \"me\" (Loop): Loop contains itself"]
    );
    assert_eq!(
        messages("object G<T> { has l is GL<T>; G(:l); } enum GL<T> = (end, more(g is G<@T>)); \
            main() is int { let a is %G<int>:int = [:]; let b is %GL<int>:int = [:]; 0; }"),
        ["Recursive variant \"GL\" grows its type arguments without bound"]
    );
}

/// A parameter standing in a key variant's type arguments is a key parameter (#289, #242): `%Maybe<T>:V`
/// bounds `T` like `%T:V`.
#[test]
fn parameters_under_a_key_variant_are_key_parameters() {
    let declarations = "object Index<T> { has entries is %Maybe<T>:int; Index() { let empty is %Maybe<T>:int = [:]; entries = empty; } } \
        object Literal<T> { has item is T; Literal(item is T) { self.item = item; } count() is int { [Maybe.some(item): 1].size(); } }";
    assert!(messages(&format!("{declarations} main() is int {{ let a is Index<string> = Index(); let b = Literal(item: 1); b.count(); }}")).is_empty());
    let refused = messages(&format!("{declarations} main() is int {{ let a is Index<@int> = Index(); let b = Literal(item: [1]); 0; }}"));
    assert_eq!(refused.len(), 2, "{refused:?}");
    assert!(refused[0].starts_with("Generic parameter \"T\" for object \"Index\" is a map key"), "{refused:?}");
    assert!(refused[1].starts_with("Generic parameter \"T\" for object \"Literal\" is a map key"), "{refused:?}");
}

/// A generic parameter used as a map key takes only key types (#242): the
/// specialization is rejected at compile time, also through a parameter
/// passed on to another generic object and through a key used only in a body.
#[test]
fn generic_map_keys_take_key_types() {
    let declarations = "object Card { has rank is int; Card(rank is int) { self.rank = rank; } } \
        object File { has path is string; File(path is string) { self.path = path; } destroy { path; } } \
        object Index<T> { has entries is %T:int; Index() { let empty is %T:int = [:]; entries = empty; } size() is int { entries.size(); } } \
        object Wrap<U> { has inner is Index<U>; Wrap() { inner = Index(); } } \
        object Late<T> { has items is @T; Late(items is @T) { self.items = items; } distinct() is int { let seen is %T:bool = [:]; seen.size(); } } \
        object Plain<T> { has items is @T; Plain(items is @T) { self.items = items; } } \
        object Literal<T> { has item is T; Literal(item is T) { self.item = item; } count() is int { [item: 1].size(); } }";
    assert!(messages(&format!("{declarations} main() is int {{ let a is Index<string> = Index(); let b is Index<Card> = Index(); let c is Wrap<int> = Wrap(); let d = Plain(items: [[1]]); let e = Late(items: [1]); let f = Literal(item: \"x\"); a.size() + b.size(); }}")).is_empty());
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let a is Index<@int> = Index(); let b is Index<File> = Index(); let c is Wrap<@string> = Wrap(); let d = Late(items: [[1]]); let e = Literal(item: [1]); 0; }}")),
        [
            "Generic parameter \"T\" for object \"Index\" is a map key: Map key type @int is not a scalar key type",
            "Generic parameter \"T\" for object \"Index\" is a map key: Map key type File cannot be a key: File has a destroy block",
            "Generic parameter \"U\" for object \"Wrap\" is a map key: Map key type @string is not a scalar key type",
            "Generic parameter \"T\" for object \"Late\" is a map key: Map key type @int is not a scalar key type",
            "Generic parameter \"T\" for object \"Literal\" is a map key: Map key type @int is not a scalar key type",
        ]
    );
}

/// An object with an async destroy, or one holding it in a field, is owned
/// only where the end of its scope can be awaited (#154): async bodies, and
/// constructors of objects that have such a destroy themselves.
#[test]
fn async_destroys_need_an_async_owner() {
    let declarations = "object Conn { has n is int; Conn(:n); async destroy { confirm n > 0; } } \
        object Holder { has conn is Conn; Holder(n is int) { conn = Conn(n: n); } } \
        object Pool { has conns is @Conn; Pool(:conns); }";
    assert!(messages(&format!("{declarations} async main() is int {{ let c = Conn(n: 1); let h = Holder(1); let p = Pool(conns: [Conn(n: 2)]); 0; }}")).is_empty());
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let c = Conn(n: 1); let h = Holder(1); let p = Pool(conns: []); 0; }}")),
        [
            "Conn has an async destroy; own it in an async action",
            "Holder has an async destroy; own it in an async action",
            "Pool has an async destroy; own it in an async action",
        ]
    );
    assert!(messages("object Conn { has n is int; Conn(:n); async destroy { await Conn(n: 1).wait(); } async wait() is void { confirm n > 0; } } async main() is int { 0; }").is_empty());
    assert!(!messages("object Conn { has n is int; Conn(:n); destroy { await Conn(n: 1).wait(); } async wait() is void { confirm n > 0; } } main() is int { 0; }").is_empty());
}

/// An anonymous action's declared result fixes its type and supplies generic
/// arguments (#214): `Keyed(origin:, key: (job is Job) is int { … })` infers
/// `Keyed<Job, int>` without an annotation at the binding.
#[test]
fn anonymous_action_results_supply_generic_arguments() {
    let declarations = "object Job { has weight is int; Job(weight is int) { self.weight = weight; } weight() is int { weight; } } \
        object Keyed<T, K> { has origin is @T; has key is (T) is K; Keyed(origin is @T, key is (T) is K) { self.origin = origin; self.key = key; } first() is K { key(origin[0]); } }";
    assert!(messages(&format!("{declarations} main() is int {{ let keyed = Keyed(origin: [Job(3)], key: (job is Job) is int {{ job.weight(); }}); let k is int = keyed.first(); k; }}")).is_empty());
    assert_eq!(
        messages(&format!("{declarations} main() is int {{ let keyed = Keyed(origin: [Job(3)], key: (job is Job) is int {{ job.weight(); }}); let k is string = keyed.first(); 0; }}")),
        ["Cannot initialize variable \"k\" of type string with int"]
    );
}

/// An async anonymous action (#1499): its type is `async (…) is T`, its body awaits, and a call gives a future. It
/// does not stand for a synchronous action or the other way round.
#[test]
fn anonymous_actions_may_be_async() {
    let declarations = "object Source { Source(); async value() is int { 1; } } \
        object Runner<T> { Runner(); async run(work is async () is T) is T { await work(); } \
        now(work is () is T) is T { work(); } } \
        object Held<T> { has work is async () is T; Held(:work); async run() is T { await work(); } }";
    let check = |body: &str| messages(&format!("{declarations} async main() is int {{ let source = Source(); {body} 0; }}"));
    for body in [
        "let read is async () is int = async () is int { await source.value(); }; let n is int = await read();",
        "let read = async (more is int) is int { await source.value() + more; }; let pending is Future<int> = read(1); let n = await pending;",
        "let quiet = async () is void { await source.value(); }; await quiet();",
        "let made = () is async () is int { async () is int { await source.value(); }; }; let n is int = await made()();",
        "let text is string = await Held(work: async () is string { (await source.value()).string(); }).run();",
        "let read = async () is int { 1; }; let task = spawn read(); let n is int = await task;",
    ] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    for (body, expected) in [
        ("let read = () is int { await source.value(); };", "await is available only inside an async action"),
        ("let read = async () is int { let inner = () is int { await source.value(); }; inner(); };", "await is available only inside an async action"),
        ("let runner is Runner<int> = Runner(); let n = runner.now(async () is int { 1; });", "async () is int"),
        ("let runner is Runner<int> = Runner(); let n = await runner.run(() is int { 1; });", "async () is int"),
        ("let read = async () is int { \"one\"; };", "string"),
        ("let n = 1; let read = async () is void { n = 2; };", "Cannot rebind captured variable \"n\""),
    ] {
        let found = check(body);
        assert!(found.len() == 1 && found[0].contains(expected), "{body}: {found:?}");
    }
}

/// Default values of trailing parameters (#149): a call may leave them out,
/// positionally or by name; the value is checked in the declaring scope,
/// without the caller's locals, and reported once at the declaration.
#[test]
fn trailing_parameters_take_default_values() {
    let greeter = "object Greeter { has greeting is string; Greeter(greeting is string = \"hello\") { self.greeting = greeting; } \
        greet(name is string, mark is string = \"!\", times is int = 1) is string { greeting + name + mark + times.string(); } }";
    assert!(messages(&format!("{greeter} main() is int {{ let a = Greeter().greet(\"x\"); let b = Greeter(\"hi\").greet(\"y\", \"?\"); let c = Greeter().greet(name: \"z\", times: 2); 0; }}")).is_empty());
    assert_eq!(
        messages("object Bad { Bad(); first(a is int = 1, b is int) is int { a + b; } typed(a is int = \"one\") is int { a; } hidden(a is int = secret) is int { a; } } main() is int { let secret = 1; Bad().typed(); Bad().typed(); 0; }"),
        [
            "Parameter \"b\" follows a parameter with a default value, so it needs one too",
            "Default value must be int, got string",
            "Undefined variable \"secret\"",
        ]
    );
    assert_eq!(messages("role Named { name(prefix is string = \"x\") is string; } main() is int { 0; }"), ["Role actions cannot declare default values"]);
}

/// A default value may name the type parameters of the generic object declaring it (#1294). Checked at a call, they
/// stand for that call's type arguments, so the caller's THIR has neither an error type nor a parameter of the
/// declaring object: actions and constructors, a user enum's case, a generic object built in the default, a closure,
/// two specializations and a call from generic code (`Show<Maybe<U>>`).
#[test]
fn defaults_name_the_declaring_objects_type_parameters() {
    let declarations = "enum Bound<T> = (unbounded, included(key is T)); \
        object Box<T> { has v is T; Box(:v); get() is T { v; } } \
        object Show<T> { has b is Bound<T>; Show(b is Bound<T> = Bound<T>.unbounded) { self.b = b; } \
        pick(c is Maybe<T> = Maybe<T>.none) is bool { c == Maybe<T>.none; } \
        boxed(c is Maybe<T> = Box(v: Maybe<T>.none).get()) is bool { c == Maybe<T>.none; } \
        tested(f is (Maybe<T>) is bool = (m is Maybe<T>) is bool { let absent is Maybe<T> = Maybe<T>.none; m == absent; }) \
        is bool { f(Maybe<T>.none); } } \
        object Outer<U> { has inner is Show<Maybe<U>>; Outer() { inner = Show(); } nested() is bool { inner.pick(); } }";
    let entry = "main() is int { let s is Show<string> = Show(); let n is Show<int> = Show(b: Bound.included(1)); \
        let o is Outer<int> = Outer(); \
        let all = s.pick() && n.pick(c: Maybe.some(2)) && s.boxed() && n.boxed() && s.tested() && n.tested() && o.nested(); 0; }";
    let text = format!("module app v1.0.0; {declarations} {entry}");
    let source = SourceFile::new("test.ok", &text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    let analysis = analysis::analyze(vec![SourceModule {
        path: "app".to_string(),
        program: &program,
        imports: Vec::new(),
        source: None,
        replaces_std: false,
    }])
    .expect("valid program");
    let unresolved = |ty: &okkama_compiler::analysis::ty::Ty| ty.is_error() || format!("{ty:?}").contains("Param(");
    for body in &analysis.bodies {
        let errors = analysis::thir::first_expr(&body.block, &|expr| expr.ty.as_ref().is_some_and(|ty| ty.is_error()));
        assert_eq!(errors, None, "an expression of error type in {:?}", body.owner);
    }
    let main = analysis
        .bodies
        .iter()
        .find(|body| body.owner == analysis::thir::BodyOwner::Entry)
        .expect("entry body");
    // An anonymous action's body is its own; the closure default's is checked with the caller's.
    fn open_in(block: &analysis::thir::Block, unresolved: &dyn Fn(&okkama_compiler::analysis::ty::Ty) -> bool) -> Option<okkama_compiler::source::Span> {
        analysis::thir::first_expr(block, &|expr| {
            expr.ty.as_ref().is_some_and(unresolved)
                || matches!(&expr.kind, ExprKind::Closure { body, .. } if open_in(&body.block, unresolved).is_some())
        })
    }
    assert_eq!(open_in(&main.block, &unresolved), None, "a default at a call of main keeps a type parameter");
    assert!(messages(&format!("{declarations} {entry}")).is_empty());
}

/// A default that does not fit its parameter for every type argument is reported once, at its declaration (#1294),
/// even where one specialization would fit (`Maybe<int>` for `Show<int>`), never at the call nor as an internal error.
#[test]
fn an_ill_typed_generic_default_is_reported_at_its_declaration() {
    assert_eq!(
        messages(
            "object Show<T> { Show(); pick(c is Maybe<T> = Maybe<int>.none) is bool { true; } \
             other(c is Maybe<T> = Maybe<U>.none) is bool { true; } } \
             main() is int { let s is Show<int> = Show(); let a = s.pick(); let b = s.other(); \
             let w is Show<string> = Show(); let c = w.pick(); 0; }"
        ),
        ["Default value must be Maybe<T>, got Maybe<int>", "Type \"U\" is not declared"]
    );
}

/// A default that checks where it is declared but fails at a call is that call's error, said once at the call
/// (#1294), not an error type for lowering: `Res(n: 1)` may stand in a default of an object with an async destroy,
/// but a synchronous action of it cannot own one. An explicit argument reports its own error; a call whose type is
/// already wrong (`Keyed<@int>`) adds nothing.
#[test]
fn a_default_that_fails_only_at_a_call_is_reported_there() {
    let declarations = "object Res { has n is int; Res(n is int) { self.n = n; } async destroy { } } \
        object Show { has n is int = 0; Show() { } pick(r is Res = Res(n: 1)) is int { 1; } async destroy { } \
        helper() is int { self.pick(); } }";
    let in_async = declarations.replace("helper() is int", "async helper() is int");
    let errors = errors(&format!("module app v1.0.0; {declarations} async main() is int {{ let s = Show(); s.helper(); 0; }}"));
    let found: Vec<(usize, &str)> = errors.iter().map(|error| (error.span.start as usize, error.message.as_str())).collect();
    let call = format!("module app v1.0.0; {declarations}").find("self.pick()").expect("the call");
    assert_eq!(
        found,
        [(call, "The default value of parameter \"r\" cannot be used in this call: Res has an async destroy; own it in an async action")]
    );
    assert!(messages(&format!("{in_async} async main() is int {{ let s = Show(); await s.helper(); s.pick(); 0; }}")).is_empty());
    assert_eq!(
        messages("object Keyed<K> { Keyed() {} count(index is %K:int = [:]) is int { index.size(); } } \
            main() is int { let rows is Keyed<@int> = Keyed(); rows.count(); }"),
        ["Generic parameter \"K\" for object \"Keyed\" is a map key: Map key type @int is not a scalar key type"]
    );
}

#[test]
fn break_and_continue_point_to_last_and_next() {
    let found = messages("main() is int { loop { break; } 0; }");
    assert!(found.iter().any(|m| m.ends_with("Okkama leaves a loop with `last`")), "{found:?}");
    let found = messages("main() is int { for [1] -> n { continue; } 0; }");
    assert!(found.iter().any(|m| m.contains("next iteration with `next`")), "{found:?}");
}

/// Module constants (#153): the compiler computes them, so what it cannot
/// compute — a call, a cycle, a failing operation — is an error.
#[test]
fn constants_are_computed_by_the_compiler() {
    assert!(messages("const A = B * 2; const B = 21; main() is int { A; }").is_empty());
    // #1234: ranges at the edges of `int`, and one of exactly the most elements, are computed.
    for text in [
        "const W = [9223372036854775806 ..= 9223372036854775807]; main() is int { W.size(); }",
        "const W = [-9223372036854775807 - 1 .. -9223372036854775807 - 1]; main() is int { W.size(); }",
        "const W = [0 ..= 1048575]; main() is int { W.size(); }",
    ] {
        assert!(messages(text).is_empty(), "{text}: {:?}", messages(text));
    }
    for (text, expected) in [
        ("const A = B + 1; const B = A + 1; main() is int { 0; }", "Constant \"A\" depends on itself"),
        ("const X = \"a\".length(); main() is int { 0; }", "it calls an action or a constructor"),
        // #1813: the substitution is the reason, not a call the program does not show.
        ("const N = 1; const X = `n {N}`; main() is int { 0; }", "a substitution `{…}` makes its text when the program runs"),
        ("const N = 1; const X = \"a\" + `{N:03}`; main() is int { 0; }", "a substitution `{…}` makes its text when the program runs"),
        ("const N = 1 % 0; const X = `{N}`; main() is int { 0; }", "cannot be computed by the compiler: Modulo by zero"),
        ("const Z = 1 % 0; main() is int { 0; }", "cannot be computed by the compiler: Modulo by zero"),
        // #1234: endpoints at the edges of `int` do not wrap past the bound (before: a compiler panic).
        ("const W = [-9223372036854775807 - 1 ..= 9223372036854775807]; main() is int { 0; }",
            "a range of more than 1048576 elements"),
        ("const W = [-9223372036854775807 - 1 .. 9223372036854775807]; main() is int { 0; }",
            "a range of more than 1048576 elements"),
        ("const W = [0 ..= 1048576]; main() is int { 0; }", "a range of more than 1048576 elements"),
        ("const X is int = \"a\"; main() is int { 0; }", "Constant must be int, got string"),
        ("const X = 1; const X = 2; main() is int { 0; }", "Constant \"X\" is already declared"),
    ] {
        let found = messages(text);
        assert!(found.iter().any(|m| m.contains(expected)), "{text}: {found:?}");
    }
}

/// A public constant is a public position (#1435, Bible 19.5): its type,
/// inferred or declared, alone or inside a collection, may not reach a
/// hidden type; `hidden const` may.
#[test]
fn public_constants_do_not_expose_hidden_types() {
    let decls = "hidden enum Secret = (a, b); enum Open = (x, y);";
    for constant in [
        "const DEFAULT = Secret.a;",
        "const DEFAULT is Secret = Secret.a;",
        "const DEFAULT = [Secret.a, Secret.b];",
        "const DEFAULT is @Secret = [];",
        "const DEFAULT = [Secret.a: \"leaked\"];",
        "const DEFAULT = [\"kept\": [Secret.b]];",
    ] {
        let found = messages(&format!("{decls} {constant} main() is int {{ 0; }}"));
        assert_eq!(
            found,
            ["Public constant \"DEFAULT\" exposes hidden type \"Secret\""],
            "{constant}"
        );
    }
    for constant in [
        "hidden const DEFAULT = Secret.a;",
        "hidden const DEFAULT is @Secret = [Secret.a];",
        "const DEFAULT = Open.x;",
        "const DEFAULT = [Open.x: 1];",
    ] {
        let found = messages(&format!("{decls} {constant} main() is int {{ 0; }}"));
        assert!(found.is_empty(), "{constant}: {found:?}");
    }
}

#[test]
fn positional_calls_of_shorthand_constructors_name_the_named_form() {
    // #311: reported before generic inference and before the arguments.
    let decls = "object Point { has x is int; has y is int; Point(:x, :y); } \
                 object Box<T> { has v is T; Box(:v); } \
                 object Pair { has a is int; has b is int; Pair(:a, :b); Pair(a is int) { self.a = a; self.b = 0; } } \
                 object Bag { has xs is @int; Bag(:xs); Bag(items is ...int) { self.xs = items...; } }";
    let check = |body: &str| messages(&format!("{decls} main() is int {{ {body} 0; }}"));
    assert_eq!(
        check("let p = Point(1, 2);"),
        ["Constructor of \"Point\" takes named arguments only: write Point(x: …, y: …)"]
    );
    for body in ["let b = Box(5);", "let b is Box<int> = Box(5);", "let b = Box(nope);"] {
        assert_eq!(check(body), ["Constructor of \"Box\" takes named arguments only: write Box(v: …)"], "{body}");
    }
    assert_eq!(
        check("let p = Pair(1, 2);"),
        ["No constructor of \"Pair\" takes 2 positional argument(s); the shorthand takes named ones: write Pair(a: …, b: …)"]
    );
    // Positional overloads, named calls and real inference failures are unchanged.
    for body in ["let p = Pair(1);", "let g = Bag(1, 2, 3);", "let p = Point(x: 1, y: 2);", "let b = Box(v: 5);"] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    assert_eq!(check("let b = Box(v: []);"), ["Cannot infer generic parameter \"T\" for object \"Box\""]);
}

#[test]
fn a_left_out_default_takes_part_in_the_inference_of_a_generic_object() {
    // #1681: the arguments given are evidence for `T`; a parameter with a default value may be left out.
    let decls = "object Box<T> { has v is T; has n is int; Box(v is T, n is int = 1) { self.v = v; self.n = n; } get() is T { v; } } \
                 object Pair<A, B> { has a is A; has b is Maybe<B>; \
                     Pair(a is A, b is Maybe<B> = Maybe<B>.none) { self.a = a; self.b = b; } } \
                 object Bag<T> { has v is T; has n is int; Bag(v is T) { self.v = v; self.n = 0; } \
                     Bag(v is T, n is int = 1) { self.v = v; self.n = n; } \
                     Bag(first is T, rest is ...T) { let others is @T = rest...; self.v = first; self.n = others.size(); } get() is T { v; } }";
    let check = |body: &str| messages(&format!("{decls} main() is int {{ {body} 0; }}"));
    for body in [
        "let b = Box(3); let n is int = b.get();",
        "let b = Box(v: \"x\"); let s is string = b.get();",
        "let b = Box(n: 2, v: 3); let n is int = b.get();",
        "let b is Box<float> = Box(v: 1.5);",
        "let p is Pair<int, string> = Pair(1);",
        "let p = Pair(1, Maybe.some(\"b\"));",
        "let g = Bag(1); let n is int = g.get();",
        "let g = Bag(v: \"a\"); let s is string = g.get();",
        "let g = Bag(1, 2, 3); let n is int = g.get();",
    ] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    // Nothing given says what `B` is, and a parameter without a default is still required.
    assert_eq!(check("let p = Pair(1);"), ["Cannot infer generic parameter \"B\" for object \"Pair\""]);
    assert_eq!(check("let b = Box(n: 2);").len(), 1);
}

#[test]
fn arrays_of_payload_enums_have_searches_and_errors_name_the_full_type() {
    // #300: contains/index_of take the equality of `==`, variants included.
    let decls = "enum Reading = (empty, value(item is int)); enum Slot<T> = (vacant, full(item is T));";
    for body in [
        "let xs is @Reading = [Reading.empty]; let a = xs.contains(Reading.value(1)); let b = xs.index_of(Reading.empty);",
        "let xs is @Maybe<int> = [Maybe.some(1)]; let a = xs.contains(Maybe<int>.none);",
        "let xs is @Presence<int> = [Presence<int>.missing]; let a = xs.index_of(Presence.some(2));",
        "let xs is @Slot<int> = [Slot.full(3)]; let a = xs.contains(Slot<int>.vacant);",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    assert_eq!(
        messages("main() is int { let a is any = 1; let xs is @any = [a]; let b = xs.contains(a); 0; }"),
        ["Cannot compare any and any: any is opaque"]
    );
}

#[test]
fn try_optional_keeps_its_type_when_operand_paths_throw() {
    // #307: a throw ends its own path, not the try? that recovers from it.
    let decls = "enum E is Error = (a, b);";
    let check = |body: &str| messages(&format!("{decls} main() is int {{ let c = 1 > 0; {body} 0; }}"));
    for body in [
        "let m = try? (if true { throw E.a; } else { 2; }) else 7;",
        "let m is Maybe<int> = try? (if true { throw E.a; } else { 2; });",
        "let m is Maybe<int> = try? (if c { throw E.a; } else { throw E.b; });",
        "let m = try? (if c { throw E.a; } else { throw E.b; }) else 8; let n is int = m;",
        "let m = try? loop { throw E.a; } else 9;",
        "let m = try? (match true { case true: throw E.a; case false: 2; }) else 5;",
        "let m = try! (if true { throw E.a; } else { 2; }); let n is int = m;",
    ] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    // No successful path and no context: an inference error, not a silent poison.
    for body in ["let m = try? (if c { throw E.a; } else { throw E.b; });", "let m = try? loop { throw E.a; };"] {
        assert_eq!(
            check(body),
            ["Cannot infer the type of try?: its operand never produces a value; declare Maybe<T> or add a fallback"],
            "{body}"
        );
    }
    // The selected throwing branch keeps the other branch's type for try?.
    assert_eq!(
        check("let m = try? (if true { throw E.a; } else { 2; }); let n is Maybe<string> = m;"),
        ["Cannot initialize variable \"n\" of type Maybe<string> with Maybe<int>"]
    );
}

#[test]
fn untagged_empty_collections_take_their_siblings_type_at_any_depth() {
    // #297: order, nesting, maps, branches, comparisons, constants and results.
    for body in [
        "let a is @@int = [[1], []];",
        "let a is @@int = [[], [1]];",
        "let m is %string:@int = [\"a\": [1], \"b\": []];",
        "let y is @@@int = [[[]], [[1]]];",
        "let z is @%string:int = [[:], [\"k\": 1]];",
        "let v is @@int = [[]]; let ok = v == [[]];",
        "let ok = [[1]] == [[]];",
        "let c = true; let x is @@int = if c { [[]]; } else { [[2, 3]]; };",
        "let x is @@int = match 1 { case 1 { [[]]; } else { [[1]]; } };",
    ] {
        let found = messages(&format!("main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    let found = messages("const K is @@int = [[]]; object P { P(); r() is @@int { [[]]; } } main() is int { 0; }");
    assert!(found.is_empty(), "{found:?}");
    // Concrete differences are not taken for empty ones.
    assert_eq!(
        messages("main() is int { let c = true; let x = if c { [[1]]; } else { [[\"s\"]]; }; 0; }"),
        ["Branches produce different types: @@int and @@string"]
    );
    assert_eq!(
        messages("main() is int { let ok = [[1]] == [[\"s\"]]; 0; }"),
        ["Cannot compare @@int and @@string"]
    );
}

#[test]
fn branches_after_an_untagged_literal_are_checked_against_each_other() {
    // #982: `[[]]` fits both `[[1]]` and `[["x"]]`, but those two do not meet;
    // every multi-branch join reports them instead of typing the value @@never.
    let conflict = "Branches produce different types: @@int and @@string";
    let decls = "enum Pick = (one, two, three); enum Shape = (dot, circle(r is int), square(side is int));";
    for body in [
        "let p = Pick.three; let v = match p { case Pick.one { [[]]; } case Pick.two { [[1]]; } case Pick.three { [[\"x\"]]; } };",
        "let v = match 1 { case 1 { [[]]; } case 2 { [[1]]; } else { [[\"x\"]]; } };",
        "let s = Shape.dot; let v = match s { case Shape.dot { [[]]; } case Shape.circle(r) { [[r]]; } case Shape.square(side) { [[\"x\"]]; } };",
        // `if` has two branches; an `else if` link joins its own pair first.
        "let a = true; let b = false; let v = if a { [[]]; } else if b { [[1]]; } else { [[\"x\"]]; };",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert_eq!(found, [conflict], "{body}");
    }
    // Array literals already met element by element (#315).
    assert_eq!(
        messages("main() is int { let v = [[[]], [[1]], [[\"x\"]]]; 0; }"),
        ["Array elements have incompatible types @@int and @@string; declare an explicit @any boundary to allow heterogeneous values"]
    );
    // Untagged literals still take their siblings' type.
    for body in [
        "let v is @@int = [[], [1, 2]];",
        "let w = [[], [1, 2]]; let n is @@int = w;",
        "let p = Pick.one; let v = match p { case Pick.one { [[]]; } case Pick.two { [[1]]; } case Pick.three { [[]]; } }; let n is @@int = v;",
        "let v = match 1 { case 1 { [[]]; } else { [[1]]; } }; let n is @@int = v;",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

#[test]
fn loop_exits_meet_like_branch_values() {
    // #994: the `last` values of a `loop` take the untagged retagging of #297,
    // and conflict the way branches do (#982).
    for body in [
        "let a = true; let v = loop { if a { last [[]]; } last [[1]]; }; let n is @@int = v;",
        "let a = true; let v = loop { if a { last [[1]]; } last [[]]; }; let n is @@int = v;",
        "let a = true; let v = loop { if a { last [:]; } last [\"k\": [1]]; }; let n is %string:@int = v;",
        "let a = true; let b = false; let v = loop { if a { last [[[]]]; } if b { last [[[3]]]; } last [[]]; }; let n is @@@int = v;",
        "let v = loop { last 7; }; let n is int = v;",
    ] {
        let found = messages(&format!("main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    for (body, expected) in [
        (
            "let a = true; let b = false; let v = loop { if a { last [[]]; } if b { last [[1]]; } last [[\"x\"]]; };",
            "Branches produce different types: @@int and @@string",
        ),
        (
            "let a = true; let v = loop { if a { last [[]]; } last 1; };",
            "Branches produce different types: @[] and int",
        ),
        (
            "let a = true; let v = loop { if a { last 1; } last \"s\"; };",
            "Branches produce different types: int and string",
        ),
    ] {
        assert_eq!(messages(&format!("main() is int {{ {body} 0; }}")), [expected], "{body}");
    }
}
#[test]
fn generic_cases_do_not_impose_an_uninferred_parameter_on_their_payloads() {
    // #304: loop/last, else and reduce need an expected type; an uninferred T is none.
    let decls = "enum Slot<T> = (vacant, full(item is T)); enum Two<T> = (empty, both(a is T, b is T));";
    for body in [
        "let a = Maybe.some(loop { last 42; });",
        "let a = Maybe.some(Maybe.some(42) else 0);",
        "let a = Maybe.some((0..1).reduce(0) -> acc, i { 42; });",
        "let a = Slot.full(loop { last 42; });",
        "let a = Two.both(loop { last 1; }, 2);",
        "let a = Slot.full(Slot.full(loop { last 5; }));",
        "let a = Slot<int>.full(loop { last 3; });",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    // Real conflicts and missing evidence are still reported.
    assert_eq!(
        messages(&format!("{decls} main() is int {{ let a = Two.both(loop {{ last 1; }}, \"s\"); 0; }}")),
        ["Generic parameter \"T\" for object \"Two\" cannot be both int and string"]
    );
    assert_eq!(
        messages(&format!("{decls} main() is int {{ let a = Slot.full([]); 0; }}")),
        ["Cannot infer type arguments for Slot.full; provide an expected type or explicit type arguments"]
    );
}

#[test]
fn builtin_role_parameters_wrap_implementers_and_nothing_else_does() {
    // #299: role.wrap where the role is the declared type, as for action parameters. Since #1352 a role does not
    // compare, so the searches over roles are refused and the wrapping is shown by `replaced`.
    let decls = "role Shape { area() is int; } \
                 object Square does Shape { has side is int; Square(:side); area() is int { side * side; } } \
                 object Rect does Shape { has w is int; Rect(:w); area() is int { w; } }";
    let check = |body: &str| messages(&format!("{decls} main() is int {{ let c = 1 > 0; let shapes is @Shape = [Square(side: 1)]; {body} 0; }}"));
    for body in [
        "let a = shapes.replaced(0, Square(side: 1));",
        "let a = shapes.replaced(0, Rect(w: 2));",
        "let s is Shape = Rect(w: 1); let a = shapes.replaced(0, s);",
    ] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    for (body, expected) in [
        ("let a = shapes.replaced(0, 5);", "Cannot pass int to builtin action \"replaced\" parameter of type Shape"),
        ("let a = shapes.contains(Square(side: 1));", "Cannot compare Shape and Shape: Shape is a role"),
        ("let a = shapes.index_of(Rect(w: 2)) else -1;", "Cannot compare Shape and Shape: Shape is a role"),
        ("let s is Shape = Rect(w: 1); let a = s == Rect(w: 1);", "Cannot compare Shape and Rect"),
        ("let a = if c { Rect(w: 1); } else { Square(side: 1); };", "Branches produce different types: Rect and Square"),
    ] {
        assert_eq!(check(body), [expected], "{body}");
    }
}

#[test]
fn an_untyped_empty_reduce_accumulator_says_what_to_write() {
    // #295: the block gives the type the initial value lacks.
    assert_eq!(
        messages("main() is int { let built = (0..3).reduce([]) -> acc, i { acc + [i * i]; }; 0; }"),
        ["Reduce starts from [], which has no element type, and its block gives @int: start from @int() or declare the result type (let name is @int = …)"]
    );
    assert_eq!(
        messages("main() is int { let index = (0..3).reduce([:]) -> found, i { found + [i: i]; }; 0; }"),
        ["Reduce starts from [:], which has no key or value type, and its block gives %int:int: declare the result type (let name is %int:int = …)"]
    );
    for accepted in [
        "main() is int { let built = (0..3).reduce(@int()) -> acc, i { acc + [i * i]; }; built.size(); }",
        "main() is int { let built is @int = (0..3).reduce([]) -> acc, i { acc + [i * i]; }; built.size(); }",
        "main() is int { let index is %int:int = (0..3).reduce([:]) -> found, i { found + [i: i]; }; index.size(); }",
        // A block that keeps the untyped accumulator is still valid.
        "main() is int { let same = (0..3).reduce([]) -> acc, i { acc; }; 0; }",
    ] {
        assert!(messages(accepted).is_empty(), "{accepted}: {:?}", messages(accepted));
    }
}

// #1805: the prefix binds the leading parameters before names are considered.
#[test]
fn positional_prefix_selects_a_signature_before_applying_defaults() {
    let script = r#"
        role Sum { sum(a is int, b is int) is int; }
        object Box<T> does Sum {
            has item is T;
            Box(seed is int, value is T, optional is string = "") { item = value; }
            sum(a is int, b is int) is int { a + b; }
            choose(a is int, b is string = "", c is int = 0) is int { c; }
            choose(c is int, a is int) is string { ""; }
        }
        main() is int {
            let c = 3;
            let box = Box(1, value: c);
            let sum is Sum = box;
            let first is int = box.choose(2, :c);
            let second is string = box.choose(2, a: c);
            sum.sum(1, b: first);
        }
    "#;
    assert_eq!(messages(script), Vec::<String>::new());
}

#[test]
fn positional_prefix_ranks_the_same_arguments_across_reordered_parameters() {
    // In declaration order both signatures have a different best slot.
    // The first wins on the actual argument for b and ties on a and c.
    let script = r#"
        role R { n() is int; }
        object Item does R { Item(); n() is int { 1; } }
        object V {
            V();
            f(a is int, b is R, c is int) is int { a; }
            f(a is int, c is int, b is any) is string { ""; }
        }
        main() is int { V().f(1, c: 2, b: Item()); }
    "#;
    assert_eq!(messages(script), Vec::<String>::new());
}

#[test]
fn positional_prefix_errors_point_to_the_offender() {
    let prefix = "module app; object C { C(); f(a, b, c is int) is int { a; } }";
    for (args, token, expected) in [
        ("a: 1, 2, c: 3", "2", "Positional argument"),
        (":a, 2, c: 3", "2", "Positional argument"),
        ("1, b: 2, 3", "3", "Positional argument"),
        ("1, :a, c: 3", "a", "Duplicate argument"),
        ("1, b: 2, :c, c: 4", "c", "Duplicate argument"),
        ("1, z: 3, :c", "z", "Unknown argument"),
        ("1, b: 2, c: false", "false", "accepts"),
    ] {
        let source = format!("{prefix} main() is int {{ let a = 1; let c = 3; C().f({args}); }}");
        let found = errors(&source);
        let e = found.iter().find(|e| e.message.contains(expected)).unwrap_or_else(|| panic!("{args}: {found:?}"));
        assert_eq!(&source[e.span.start as usize..e.span.end as usize], token, "{args}: {found:?}");
    }
    assert!(errors(&format!("{prefix} main() is int {{ C().f(1, c: 3); }}"))
        .iter().any(|e| e.message.contains("Missing argument \"b\"")));
}

#[test]
fn positional_prefix_respects_call_boundaries_and_ties() {
    let point = "object Point { has x, y is int; Point(:x, :y); }";
    let many = "object V { V(); f(n is int, rest is ...int) is int { n; } }";
    for (decl, expr) in [
        (point, "let p = Point(1, y: 2);"),
        ("object Point { has x, y is int; }", "let p = Point(1, y: 2);"),
        (many, "V().f(1, rest: [2]);"),
        (many, "V().f(n: 1, [2]...);"),
        ("", "let f = (x, y is int) is int { x + y; }; f(1, y: 2);"),
    ] {
        assert!(!messages(&format!("{decl} main() is int {{ {expr} 0; }}")).is_empty(), "{expr}");
    }
    for (left, right) in [("int", "any"), ("any", "int")] {
        let found = messages(&format!("object V {{ V(); f(a is {left}, b is {right}) is int {{ 1; }}
            f(a is {right}, b is {left}) is int {{ 2; }} }} main() is int {{ V().f(1, b: 2); }}"));
        assert!(found.iter().any(|e| e.contains("Ambiguous call")), "{found:?}");
    }
}

#[test]
fn an_ambiguous_call_names_the_argument_types_and_the_tied_candidates() {
    // #273: as the no-match case names the argument types.
    let pairing = "object Pairing { Pairing(); \
        joined(left is int, right is any) is string { \"left\"; } \
        joined(left is any, right is int) is string { \"right\"; } \
        joined(left is string, right is string) is string { \"strings\"; } }";
    assert_eq!(
        messages(&format!("{pairing} main() is int {{ Pairing().joined(1, 2); 0; }}")),
        ["Ambiguous call of action \"joined\" on object \"Pairing\" with (int, int): joined(int, any) and joined(any, int) fit equally well"]
    );
    let boxes = "object Box { has text is string; Box(left is int, right is any) { text = \"l\"; } \
        Box(left is any, right is int) { text = \"r\"; } }";
    assert_eq!(
        messages(&format!("{boxes} main() is int {{ let b = Box(1, 2); 0; }}")),
        ["Ambiguous construction of \"Box\" with (int, int): Box(int, any) and Box(any, int) fit equally well"]
    );
}

/// #286: a repeated enum case or literal value, and an `else` after cases that cover every value, can never run.
#[test]
fn unreachable_match_cases_are_errors() {
    let status = "enum Status = (ready, failed, done); enum Reading = (value(n is int), empty);";
    for (body, expected) in [
        ("let s = Status.ready; match s { case Status.ready, Status.done { 1; } case Status.failed { 2; } case Status.ready { 3; } }", "Duplicate variant pattern"),
        ("let s = Status.ready; match s { case Status.ready, Status.ready { 1; } else { 2; } }", "Duplicate variant pattern"),
        ("let n = 3; match n { case 1 { 1; } case 1 { 2; } else { 0; } }", "Duplicate case pattern"),
        ("let t = \"a\"; match t { case \"a\" { 1; } case \"b\", \"a\" { 2; } else { 0; } }", "Duplicate case pattern"),
        ("let b = true; match b { case true { 1; } case false { 2; } else { 3; } }", "Unreachable else: the cases already cover every value"),
        ("let s = Status.ready; match s { case Status.ready, Status.failed, Status.done { 1; } else { 2; } }", "Unreachable else: the cases already cover every value"),
        ("let r = Reading.empty; match r { case Reading.value(n) { n; } case Reading.empty { 0; } else { 1; } }", "Unreachable else: the cases already cover every value"),
    ] {
        assert_eq!(messages(&format!("{status} main() is int {{ {body} }}")), [expected.to_string()], "{body}");
    }
    for body in [
        "let s = Status.ready; match s { case Status.ready { 1; } case Status.failed { 2; } else { 3; } }",
        "let s = Status.ready; match s { case Status.ready { 1; } case Status.failed { 2; } case Status.done { 3; } }",
        "let n = 3; match n { case 1 { 1; } case 2 { 2; } else { 0; } }",
        "let x = 0.5; match x { case 0.5 { 1; } else { 0; } }",
    ] {
        assert!(messages(&format!("{status} main() is int {{ {body} }}")).is_empty(), "{body}");
    }
}


/// #475: every repeated enum case is reported once per repetition, in source
/// order, at the repetition; the first declaration keeps the case, so the
/// enum stays usable and a wide unique enum has no errors.
#[test]
fn repeated_enum_cases_are_reported_in_order_at_the_repetition() {
    let text = "module app v1.0.0; enum E = (a, b, a, c, b, a); main() is int { let e = E.c; 0; }";
    let found = errors(text);
    let reported: Vec<&str> = found.iter().map(|error| error.message.as_str()).collect();
    assert_eq!(reported, [
        "Enum \"E\" already has case \"a\"",
        "Enum \"E\" already has case \"b\"",
        "Enum \"E\" already has case \"a\"",
    ]);
    let starts: Vec<usize> = found.iter().map(|error| error.span.start as usize).collect();
    let at = |nth: usize, name: &str| text.match_indices(name).filter(|(i, _)| {
        text[..*i].ends_with(", ") || text[..*i].ends_with('(')
    }).nth(nth).map(|(i, _)| i).unwrap();
    assert_eq!(starts, [at(1, "a"), at(1, "b"), at(2, "a")]);
    let wide: Vec<String> = (0..3000).map(|i| format!("c{i}")).collect();
    assert!(messages(&format!("enum W = ({}); main() is int {{ let w = W.c2999; 0; }}", wide.join(", "))).is_empty());
}

/// #1521: the cases after a repeated one keep their own payloads, so the repetition is the only error: comparing the
/// enum (a panic before), making such a case and reading its payload.
#[test]
fn a_repeated_enum_case_does_not_shift_the_payloads_after_it() {
    for (cases, body) in [
        ("red, red, other(code is int)", "let same = E.red == E.red; 0;"),
        ("red, red, other(code is int)", "match E.other(7) { case E.red { 0; } case E.other(code) { code; } }"),
        ("red(x is int), red(y is string), other(code is int)", "match E.other(7) { case E.red(x) { x; } case E.other(code) { code; } }"),
    ] {
        assert_eq!(messages(&format!("enum E = ({cases}); main() is int {{ {body} }}")), ["Enum \"E\" already has case \"red\""], "{cases}: {body}");
    }
    // A type error in the repetition's payload is still reported.
    let found = messages("enum E = (red, red(x is Missing)); main() is int { 0; }");
    assert_eq!(found.len(), 2, "{found:?}");
}

/// #1530: an enum declared again keeps the cases and payloads of its first declaration, so the repetition is the only
/// error: comparing the enum and matching it (both panics before), in either order and with type parameters.
#[test]
fn a_repeated_enum_keeps_its_first_declaration() {
    for (first, second, body) in [
        ("enum E = (a);", "enum E = (a, b(x is any));", "let same = E.a == E.a; 0;"),
        ("enum E = (b, c(x is int));", "enum E = (a);", "match E.c(1) { case E.b { 0; } case E.c(x) { x; } }"),
        ("enum E = (b, c(x is int));", "enum E<T> = (a(x is T));", "match E.c(1) { case E.b { 0; } case E.c(x) { x; } }"),
        ("enum E<T> = (b, c(x is T));", "enum E = (a(x is string));", "match E.c(1) { case E.b { 0; } case E.c(x) { x; } }"),
    ] {
        assert_eq!(messages(&format!("{first} {second} main() is int {{ {body} }}")), ["Enum \"E\" is already declared"], "{first} {second} {body}");
    }
}

/// #955: a `match` over a subject that is not an enum cannot cover every
/// value with cases, so used as a value without `else` it says so at the
/// match and names the remainder branch; over bool it names the missing value.
#[test]
fn a_match_over_other_values_without_else_names_the_missing_else() {
    let wrap = |subject: &str, ty: &str, body: &str| {
        format!("object Q {{\n Q();\n f(x is {ty}) is int {{\n{body}\n }}\n}}\nmain() is int {{ let v = {subject}; 0; }}")
    };
    let other = |ty: &str| {
        format!("match over {ty} cannot cover every value, so it has no value here; add an `else` branch (or `case _`)")
    };
    // A `let` initializer, the issue's form.
    let inner = "match x { case 1: 10; }";
    assert_eq!(located(&wrap("0", "int", &format!("let s = {inner};\ns;"))), [(inner.to_string(), other("int"))]);
    // The action's last value, and a string subject with block cases.
    let tail = "match x { case 1 { 10; } case 2 { 20; } }";
    assert_eq!(located(&wrap("0", "int", tail)), [(tail.to_string(), other("int"))]);
    let tail = "match x { case \"a\" { 1; } }";
    assert_eq!(located(&wrap("\"\"", "string", tail)), [(tail.to_string(), other("string"))]);
    // Over bool the missing value is named.
    let tail = "match x { case true: 1; }";
    assert_eq!(
        located(&wrap("true", "bool", tail)),
        [(tail.to_string(), "match over bool does not cover false, so it has no value here; add the case or an `else` branch".to_string())]
    );
    // An `else`, a `case _`, a covering bool match and a statement are fine.
    for (subject, ty, body) in [
        ("0", "int", "match x { case 1 { 10; } else { 0; } }"),
        ("0", "int", "match x { case 1 { 10; } case _ { 0; } }"),
        ("\"\"", "string", "let s = match x { case \"a\": 1; case _: 2; };\ns;"),
        ("true", "bool", "match x { case true: 1; case false: 0; }"),
        ("0", "int", "match x { case 1 { 10; } }\n0;"),
    ] {
        assert_eq!(located(&wrap(subject, ty, body)), [], "{body}");
    }
}

/// #959: the argument list of a no-match or ambiguity message shows the
/// spread, last, as `@T...`; it is often the argument that did not fit.
#[test]
fn call_messages_list_the_spread_argument() {
    let decls = "object K { K() { } join(values is ...string) is string { \"x\"; } \
                 pick(values is ...int) is int { 0; } pick(first is int, values is ...int) is int { first; } } \
                 object B { B(values is ...string) { } B(n is int, values is ...string) { } }";
    let first = |body: &str| {
        messages(&format!("{decls} main() is int {{ let nums = [1, 2]; {body} 0; }}"))
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    for (body, expected) in [
        ("K().join(\"a\", nums...);", "No action \"join\" on object \"K\" accepts (string, @int...)"),
        ("K().join(nums...);", "No action \"join\" on object \"K\" accepts (@int...)"),
        ("let b = B(true, nums...);", "No constructor of \"B\" accepts (bool, @int...)"),
        ("K().pick(1, nums...);", "Ambiguous call of action \"pick\" on object \"K\" with (int, @int...)"),
    ] {
        let message = first(body);
        assert!(message.starts_with(expected), "{body}: {message}");
    }
    // Without a spread the list is the plain arguments; a fitting spread is fine.
    assert!(first("K().join(\"a\", K());").starts_with("No action \"join\" on object \"K\" accepts (string, K)"));
    assert_eq!(first("let words is @string = [\"a\"]; K().join(\"b\", words...);"), "");
}

/// #1196: a call of a builtin action that does not exist names the receiver's actions close to it (by spelling,
/// by another language's name for it, `toUpper` read as `to_upper`), else all of them.
#[test]
fn a_missing_builtin_action_names_the_close_ones_or_all() {
    for (body, expected) in [
        ("let n = \"ab\".lenght();", "Type \"string\" has no builtin action \"lenght\"; did you mean \"length\"?"),
        ("let n = \"ab\".size();", "Type \"string\" has no builtin action \"size\"; did you mean \"length\"?"),
        ("let n = [1].length();", "Type \"@int\" has no builtin action \"length\"; did you mean \"size\"?"),
        ("let n = [1].sort();", "Type \"@int\" has no builtin action \"sort\"; did you mean \"ordering\"?"),
        ("let n = \"ab\".toUpper();", "Type \"string\" has no builtin action \"toUpper\"; did you mean \"upper\"?"),
        ("let n = \"ab\".substring(0, 1);", "Type \"string\" has no builtin action \"substring\"; did you mean \"slice\"?"),
        ("let n = 1.5.round2();", "Type \"float\" has no builtin action \"round2\"; did you mean \"round\"?"),
        ("let n = 'a'.letter();", "Type \"char\" has no builtin action \"letter\"; its builtin actions: code, string; import \"compare\" take Order for order"),
        ("let n = 'a'.less('b');", "Type \"char\" has no builtin action \"less\"; its builtin actions: code, string; import \"compare\" take Order for order"),
        ("let n = [1: 2].first();", "Type \"%int:int\" has no builtin action \"first\"; its builtin actions: has, keys, size, values; with a block: map, filter, reduce, any, all"),
        ("let n = [1].find(1);", "Type \"@int\" has no builtin action \"find\"; \"find\" takes a block: find() -> item { … }"),
    ] {
        assert_eq!(messages(&format!("main() is int {{ {body} 0; }}")), [expected], "{body}");
    }
}

/// #1196: `okkama man string` and the others read the checker's table, with the editor's parameter names.
#[test]
fn a_builtin_type_page_lists_the_checked_actions() {
    use okkama_compiler::analysis::check::{BuiltinPage, builtin_type_page};
    let lines = |page: &BuiltinPage| -> Vec<String> {
        page.actions.iter().map(|action| format!("{}({}) is {}", action.name, action.parameters.join(", "), action.result)).collect()
    };
    let page = builtin_type_page("string").expect("string");
    assert_eq!(page.shown, "string");
    let shown = lines(&page);
    for line in ["length() is int", "split(separator is string) is @string", "find(part is string) is Maybe<int>", "order(other is string) is Order", "slice(from is int, to is int) is string"] {
        assert!(shown.contains(&line.to_string()), "{line}: {shown:?}");
    }
    assert!(!shown.iter().any(|line| line.starts_with("greater")), "{shown:?}");
    let order = page.actions.iter().find(|action| action.name == "order").expect("order");
    assert_eq!(order.import, Some(("compare", "Order")));
    assert!(page.blocks.is_empty());
    let page = builtin_type_page("@Reading").expect("an array");
    assert_eq!(page.shown, "@T");
    let shown = lines(&page);
    for line in ["item(index is int) is T", "contains(value is T) is bool", "cursor() is Cursor<T>", "replaced(index is int, value is T) is @T"] {
        assert!(shown.contains(&line.to_string()), "{line}: {shown:?}");
    }
    assert_eq!(page.actions.iter().find(|action| action.name == "join").expect("join").requires, Some("an array of string"));
    let blocks: Vec<&str> = page.blocks.iter().map(|block| block.name.as_str()).collect();
    assert_eq!(blocks, ["map", "filter", "reduce", "any", "all", "find"]);
    let page = builtin_type_page("map").expect("map");
    assert_eq!(page.shown, "%K:V");
    assert_eq!(lines(&page), ["has(key is K) is bool", "keys() is @K", "size() is int", "values() is @V"]);
    assert_eq!(lines(&builtin_type_page("char").unwrap()), ["code() is int", "order(other is char) is Order", "string() is string"]);
    assert_eq!(lines(&builtin_type_page("bool").unwrap()), ["string() is string"]);
    assert_eq!(lines(&builtin_type_page("Future").unwrap()), ["cancel() is void", "cancelled() is bool", "done() is bool"]);
    let range = builtin_type_page("range").unwrap();
    assert!(range.actions.is_empty() && range.blocks.len() == 6);
    assert!(lines(&builtin_type_page("int").unwrap()).contains(&"char() is char".to_string()));
    assert!(!lines(&builtin_type_page("float").unwrap()).iter().any(|line| line.starts_with("char(")));
    assert!(builtin_type_page("Order").is_none() && builtin_type_page("strings").is_none());
}

/// #1196: what a page says a receiver needs beyond its category, the checker refuses without it.
#[test]
fn a_builtin_page_requirement_is_checked() {
    assert_eq!(messages("main() is int { let s = [1, 2].join(\",\"); 0; }"), ["Builtin action \"join\" requires an array of string, got @int"]);
    let found = messages("object P { P() { } } main() is int { let s = [P()].ordering(); 0; }");
    assert!(found.len() == 1 && found[0].contains("Builtin action \"ordering\"") && found[0].contains("Comparing"), "{found:?}");
}


/// #952: `order(other)` and an array's `cursor()` return std types, so without
/// those types loaded the message names the import instead of saying the
/// action does not exist.
#[test]
fn order_and_cursor_name_the_import_they_need() {
    for (body, expected) in [
        ("let x = \"a\".order(\"b\");", "Builtin action \"order\" returns Order from the module compare, which this program does not load: add `import \"compare\" take Order;`"),
        ("let x = 1.order(2);", "Builtin action \"order\" returns Order from the module compare, which this program does not load: add `import \"compare\" take Order;`"),
        ("let x = 'a'.order('b');", "Builtin action \"order\" returns Order from the module compare, which this program does not load: add `import \"compare\" take Order;`"),
        ("let c = [1, 2].cursor();", "Builtin action \"cursor\" returns Cursor from the module collections/iteration, which this program does not load: add `import \"collections/iteration\" take Cursor;`"),
    ] {
        assert_eq!(messages(&format!("main() is int {{ {body} 0; }}")), [expected], "{body}");
    }
    // A missing action stays a missing action.
    assert_eq!(messages("main() is int { let x = true.order(false); 0; }"), ["Type \"bool\" has no builtin action \"order\"; its builtin actions: string"]);
}

/// #954: a map literal names each key once. Keys the compiler can compute
/// (literals, operators over them, `rat(…)`) and that are one map key are an
/// error at the repeat, with a note at the first; computed keys are left to
/// the run.
#[test]
fn a_repeated_constant_key_in_a_map_literal_is_rejected() {
    for (body, key) in [
        ("let m = [\"a\": 1, \"b\": 2, \"a\": 3];", "\"a\""),
        ("let m = [10: \"x\", 10: \"y\"];", "10"),
        ("let m = [true: 1, true: 2];", "true"),
        ("let m = ['x': 1, 'x': 2];", "'x'"),
        ("let m is %rat:int = [rat(1, 2): 1, 2 / 4: 2];", "1/2"),
        ("let m = [1 + 1: 1, 2: 2];", "2"),
    ] {
        assert_eq!(
            messages(&format!("main() is int {{ {body} 0; }}")),
            [format!("Duplicate key in map literal: {key}"), format!("Map key {key} first appears here")],
            "{body}"
        );
    }
    // Three equal keys: each repeat points at the first.
    assert_eq!(
        messages("main() is int { let m = [1: 1, 1: 2, 1: 3]; 0; }"),
        ["Duplicate key in map literal: 1", "Map key 1 first appears here", "Duplicate key in map literal: 1", "Map key 1 first appears here"]
    );
    // Distinct keys, computed keys and merges are not errors here.
    for body in [
        "let m = [\"a\": 1, \"b\": 2];",
        "let k = \"a\"; let m = [k: 1, \"a\": 2];",
        "let m = [rat(1, 2): 1, rat(1, 3): 2];",
        "let m = [\"a\": 1] + [\"a\": 2];",
        "let m is %string:int = [:];",
    ] {
        assert!(messages(&format!("main() is int {{ {body} 0; }}")).is_empty(), "{body}");
    }
}

/// The type of `object.field` after analysis, as diagnostics name it.
fn field_type(text: &str, object: &str, field: &str) -> String {
    let source = SourceFile::new("test.ok", format!("module app v1.0.0; {text}")).expect("small source");
    let program = prune::strip_test_items(syntax::parse(&source, &ParseOptions::default()).expect("valid syntax"));
    let module = SourceModule { path: "app".to_string(), program: &program, imports: Vec::new(), source: None, replaces_std: false };
    let analysis = analysis::analyze(vec![module]).unwrap_or_else(|errors| panic!("{text}: {errors:?}"));
    let registry = &analysis.registry;
    let info = registry.objects.iter().find(|info| info.name == object).expect("object");
    let found = info.fields.iter().find(|info| info.name == field).expect("field");
    registry.type_name_in(info.module, &found.ty)
}

/// #967: a field with an initializer and no type takes the initializer's
/// static type, exactly as if it were written: scalars, objects, enums,
/// collections, constants, generic and role-typed values keep their type.
#[test]
fn a_field_initializer_gives_the_field_its_static_type() {
    let decls = "enum Color = (red, green); role Named { name() is string; } \
                 object Item does Named { Item(); name() is string { \"item\"; } } \
                 object Maker { Maker(); make() is Named { Item(); } } \
                 object Pair<A> { has a is A; Pair(:a); } const LIMIT = 3;";
    for (init, expected) in [
        ("1", "int"),
        ("\"text\"", "string"),
        ("true", "bool"),
        ("1.5", "float"),
        ("rat(1, 2)", "rat"),
        ("Item()", "Item"),
        ("Color.red", "Color"),
        ("[1, 2]", "@int"),
        ("[\"a\": 1]", "%string:int"),
        ("[[1], []]", "@@int"),
        ("LIMIT + 1", "int"),
        ("Maker().make()", "Named"),
        ("Pair(a: \"x\")", "Pair<string>"),
    ] {
        let text = format!("{decls} object Q {{ has value = {init}; Q(); }} main() is int {{ 0; }}");
        assert_eq!(field_type(&text, "Q", "value"), expected, "{init}");
    }
    // Inside a generic object the inferred type is the same in every specialization.
    let text = format!("{decls} object Box<T> {{ has count = 0; has item is T; Box(:item); }} main() is int {{ let b = Box(item: \"x\"); 0; }}");
    assert_eq!(field_type(&text, "Box", "count"), "int");
    // Declaration order does not matter: a later object's constructor is known.
    let text = "object A { has b = B(); A(); } object B { has n = 1; B(); } main() is int { 0; }";
    assert_eq!(field_type(text, "A", "b"), "B");
    assert_eq!(field_type(text, "B", "n"), "int");
}

/// #967: an inferred field is an ordinary typed field: shorthand and full
/// constructors, successors and the default itself are checked against it.
#[test]
fn an_inferred_field_is_checked_like_a_written_one() {
    let counter = "object Counter { has value = 1; Counter(:value); Counter(text is string) { value = text.length(); } \
                   get() is int { value; } incremented() is ^Counter { ^value = value + 1; } }";
    let check = |body: &str| messages(&format!("{counter} main() is int {{ {body} 0; }}"));
    for body in ["let c = Counter(value: 5).incremented(); c.get();", "let c = Counter(); c.get();", "let c = Counter(\"abc\"); c.get();"] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    assert_eq!(
        check("let c = Counter(value: \"five\");"),
        ["Constructor \"Counter\" argument \"value\" must be int, got string"]
    );
    let wrong = |member: &str| messages(&format!("object Counter {{ has value = 1; Counter(); {member} }} main() is int {{ 0; }}"));
    assert_eq!(wrong("again() is ^Counter { ^value = \"x\"; }").len(), 1, "a successor keeps the type");
    assert_eq!(wrong("Counter(text is string) { value = text; }").len(), 1, "a constructor keeps the type");
}

/// #967: no type is inferred when the initializer does not determine one or
/// when there is no initializer; the field is named, at its name, and the
/// initializer's own errors are reported once, without `any`.
#[test]
fn a_field_without_a_determined_type_is_reported_at_its_name() {
    let located_one = |member: &str| located(&format!("object Q {{ {member} Q(); }} main() is int {{ 0; }}"));
    let empty = |name: &str| format!("Field \"{name}\" of object \"Q\" needs a type: an empty [] or [:] in its initializer has no element type; write \"has {name} is T = ...;\"");
    assert_eq!(located_one("has items = [];"), [("items".to_string(), empty("items"))]);
    assert_eq!(located_one("has entries = [:];"), [("entries".to_string(), empty("entries"))]);
    assert_eq!(located_one("has nested = [[]];"), [("nested".to_string(), empty("nested"))]);
    assert_eq!(
        located_one("has span = 1..3;"),
        [("span".to_string(), "Field \"span\" of object \"Q\" needs a type: its initializer has type range, which a field type cannot name; write \"has span is T = ...;\"".to_string())]
    );
    assert_eq!(
        located_one("has value;")[0],
        ("value".to_string(), "Field \"value\" of object \"Q\" needs a type: write \"has value is T;\", or give it an initializer to infer the type from".to_string())
    );
    // The initializer's own error, once; no second message about the field.
    assert_eq!(located_one("has value = missing;"), [("missing".to_string(), "Undefined variable \"missing\"".to_string())]);
    // A constructor's assignment never gives a type.
    assert_eq!(
        messages("object Q { has value; Q(v is int) { value = v; } } main() is int { 0; }")[0],
        "Field \"value\" of object \"Q\" needs a type: write \"has value is T;\", or give it an initializer to infer the type from"
    );
}

/// A case of a plain enum in a catch pattern is "not an error enum", whether it is written
/// with its own name or through a namespace; a case of an error enum is still caught (#983).
#[test]
fn a_plain_enum_case_in_catch_is_not_an_error_enum() {
    assert_eq!(
        messages(
            "enum Color = (red, green); \
             main() is int { let v = try { 1; } catch Color.red { 2; }; v; }"
        ),
        ["Catch pattern belongs to \"Color\", which is not an error enum"]
    );
    assert_eq!(
        messages(
            "enum Color = (red, green); \
             main() is int { let v = try { 1; } catch Color.green(x) { 2; }; v; }"
        ),
        ["Catch pattern belongs to \"Color\", which is not an error enum"]
    );
    assert!(
        messages(
            "enum Bad is Error = (late); \
             main() is int { let v = try { throw Bad.late; } catch Bad.late { 2; }; v; }"
        )
        .is_empty()
    );
}

/// A module constant holding an enum case covers that case in a value `match` (#992): the
/// exhaustiveness check reads the patterns as checked, as the missing-cases message does.
#[test]
fn constant_enum_patterns_count_toward_exhaustiveness() {
    let decls = "enum Color = (red, green, blue); const RED = Color.red;";
    assert!(
        messages(&format!(
            "{decls} main() is int {{ let c = Color.green; \
             let a = match c {{ case RED {{ 1; }} case Color.green {{ 2; }} case Color.blue {{ 3; }} }}; a; }}"
        ))
        .is_empty()
    );
    assert_eq!(
        messages(&format!(
            "{decls} main() is int {{ let c = Color.green; let a = match c {{ case RED {{ 1; }} case Color.green {{ 2; }} }}; a; }}"
        )),
        ["match over enum `Color` does not cover blue, so it has no value here; add the cases or an `else` branch"]
    );
}

/// An overload or constructor that takes the call without filling defaults wins over one that
/// needs its trailing defaults (#993, decided 2026-11-22, as in C# and Kotlin).
#[test]
fn an_overload_without_defaults_beats_one_that_needs_them() {
    assert!(
        messages(
            "object P { P(); f(a is int) is int { a; } f(a is int, b is int = 1) is int { a + b; } } \
             main() is int { P().f(1) + P().f(1, 2); }"
        )
        .is_empty()
    );
    assert!(
        messages(
            "object Q { has a is int; has b is int = 0; Q(:a); Q(a is int, c is int = 7) { a = a; b = c; } } \
             main() is int { let q = Q(a: 5); 0; }"
        )
        .is_empty()
    );
    // Two candidates that both need defaults still tie.
    let found = messages(
        "object P { P(); f(a is int, b is int = 1) is int { a; } f(a is int, c is string = \"x\") is int { a; } } \
         main() is int { P().f(1); }",
    );
    assert!(found.len() == 1 && found[0].starts_with("Ambiguous call"), "{found:?}");
}


#[test]
fn find_takes_the_expected_element_as_a_boundary() {
    // #995: the found item keeps the source's element type and is coerced to
    // an expected `Maybe<U>`'s element, as map's result is; a mismatch is an
    // error at the call, never an untyped value.
    assert_eq!(
        messages("main() is int { let xs = [1, 2, 3]; let d is Maybe<string> = xs.find() -> x { x > 1; }; 0; }"),
        ["Find result must be string, got int"]
    );
    assert_eq!(
        messages("main() is int { let d is Maybe<@string> = [[1]].find() -> x { x.size() > 0; }; 0; }"),
        ["Find result must be @string, got @int"]
    );
    let decls = "role Shape { area() is int; } object Sq does Shape { has s is int; Sq(:s); area() is int { s * s; } }";
    for body in [
        "let d = [1, 2].find() -> x { x > 1; }; let n is Maybe<int> = d;",
        "let d is Maybe<int> = [1, 2].find() -> x { x > 1; };",
        "let d is Maybe<Shape> = [Sq(s: 1)].find() -> x { x.area() > 0; };",
        "let d is Maybe<@int> = [[]].find() -> x { x.size() == 0; };",
    ] {
        let found = messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// #288: a nested variant pattern names what is missing by a witness, an arm
/// that earlier arms cover together is unreachable, and what a variant
/// pattern does not take is a semantic error. Flat matches keep their
/// wording.
#[test]
fn nested_variant_patterns_report_gaps_dead_cases_and_unsupported_forms() {
    let program = |body: &str| {
        format!(
            "enum Pair = (both(first is Maybe<int>, second is int), none); enum Op = (plus, minus); \
             enum E = (bin(op is Op, l is int), opt(m is Maybe<int>)); \
             object Q {{ Q(); f(p is Pair, e is E) is int {{ {body} }} }} main() is int {{ 0; }}"
        )
    };
    for (body, expected) in [
        (
            "match p { case Pair.both(Maybe.some(x), y) { x + y; } case Pair.none { 0; } }",
            "Non-exhaustive match: missing Pair.both(Maybe.none, _)",
        ),
        (
            "match p { case Pair.both(Maybe.some(_), 1.5) { 0; } else { 1; } }",
            "Float patterns are not supported; compare in the case body",
        ),
        (
            "match e { case E.opt(Presence.some(x)) { 0; } else { 1; } }",
            "Pattern Presence.some(x) cannot match payload \"m\" of type Maybe<int>",
        ),
        (
            "match e { case E.bin(_, Maybe.none) { 0; } else { 1; } }",
            "Pattern Maybe.none cannot match payload \"l\" of type int",
        ),
        (
            "match e { case E.opt(Maybe.some(a, b)) { 0; } else { 1; } }",
            "Wrong number of variant pattern bindings",
        ),
        (
            "match e { case E.opt(Maybe.other) { 0; } else { 1; } }",
            "Unknown enum variant",
        ),
        (
            "match e { case E.opt(Maybe<string>.none) { 0; } else { 1; } }",
            "Pattern has different enum type arguments",
        ),
        // Two earlier arms cover the third together; it names its bindings.
        (
            "match p { case Pair.both(Maybe.some(_), _) { 0; } case Pair.both(Maybe.none, _) { 1; } \
             case Pair.both(m, n) { 2; } case Pair.none { 3; } }",
            "Unreachable case: earlier cases already cover Pair.both(m, n)",
        ),
        (
            "match p { case Pair.both(m, _) { 0; } case Pair.both(Maybe.none, _) { 1; } case Pair.none { 2; } }",
            "Unreachable case: earlier cases already cover Pair.both(Maybe.none, _)",
        ),
        (
            "match p { case Pair.both(Maybe.some(_), _) { 0; } case Pair.both(Maybe.none, _) { 1; } \
             case Pair.none { 2; } else { 3; } }",
            "Unreachable else: the cases already cover every value",
        ),
        // Flat matches keep their texts.
        ("match p { case Pair.both(m, _) { 0; } case Pair.both(_, n) { 1; } case Pair.none { 2; } }", "Duplicate variant pattern"),
        ("match p { case Pair.both(m, _) { 0; } }", "Non-exhaustive match: missing none"),
    ] {
        assert_eq!(messages(&program(body)), [expected], "{body}");
    }
    // A reported pattern leaves no gap and hides nothing: one message each.
    assert_eq!(
        messages(&program("match e { case E.opt(Maybe.some(\"0\")) { 0; } case E.opt(Maybe.some(n)) { n; } else { 1; } }")),
        ["Pattern \"0\" cannot match payload \"value\" of type int"]
    );
    assert_eq!(
        messages(&program("match p { case Pair.both(m, 'x') { 0; } case Pair.none { 1; } else { 2; } }")),
        ["Pattern 'x' cannot match payload \"second\" of type int"]
    );
    // Valid nested matches, generic and recursive, check cleanly.
    let valid = "enum Expr = (num(v is int), add(l is Expr, r is Expr), neg(e is Expr)); \
                 object W { W(); f(x is Expr, m is Maybe<Maybe<int>>) is int { \
                 let a = match x { case Expr.add(Expr.num(a), Expr.neg(Expr.num(_))) { a; } case Expr.add(_, _) { 1; } \
                 case Expr.neg(Expr.neg(e)) { self.f(e, m); } case Expr.neg(_) { 2; } case Expr.num(v) { v; } }; \
                 let b = match m { case Maybe.some(Maybe.some(v)) { v; } case Maybe.some(Maybe.none) { 0; } case Maybe.none { -1; } }; \
                 a + b; } } main() is int { 0; }";
    assert_eq!(messages(valid), Vec::<String>::new());
}

/// #1241: int (decimal, hex, binary, negative), string, char and bool
/// literals and payload-free enum cases are subpatterns of a variant
/// pattern. An int, string or char column is covered by a wildcard only and
/// its witness is `_`; bool by `true` and `false`; an enum by its cases.
/// Floats and constants are refused.
#[test]
fn literal_and_enum_subpatterns_check_like_cases() {
    let program = |body: &str| {
        format!(
            "enum Op = (plus, minus); \
             enum T = (num(v is int), op(o is Op, l is int), word(w is string), mark(c is char, on is bool), real(x is float), raw(b is byte)); \
             const LIMIT = 3; object Q {{ Q(); f(t is T) is int {{ {body} }} }} main() is int {{ 0; }}"
        )
    };
    let rest = "case T.real(_): 10; case T.raw(_): 11;";
    let valid = format!(
        "match t {{ case T.num(0): 0; case T.num(-1): 1; case T.num(0x10): 2; case T.num(0b11): 3; case T.num(n): n; \
         case T.op(Op.plus, 0): 4; case T.op(Op.minus, l): l; case T.op(_, _): 5; case T.word(\"let\"): 6; case T.word(_): 7; \
         case T.mark('x', true): 8; case T.mark(_, false): 9; case T.mark(_, true): 12; {rest} }}"
    );
    assert_eq!(messages(&program(&valid)), Vec::<String>::new());
    let float = "Float patterns are not supported; compare in the case body";
    for (body, expected) in [
        ("match t { case T.real(1.5): 0; else { 1; } }".to_string(), float.to_string()),
        ("match t { case T.real(-0.0): 0; else { 1; } }".to_string(), float.to_string()),
        ("match t { case T.real(1): 0; else { 1; } }".to_string(), float.to_string()),
        ("match t { case T.num(2.0): 0; else { 1; } }".to_string(), float.to_string()),
        (
            "match t { case T.num(LIMIT): 0; else { 1; } }".to_string(),
            "Constant \"LIMIT\" cannot be rebound by a pattern; bind another name".to_string(),
        ),
        ("match t { case T.num(\"x\"): 0; else { 1; } }".to_string(), "Pattern \"x\" cannot match payload \"v\" of type int".to_string()),
        ("match t { case T.mark(1, _): 0; else { 1; } }".to_string(), "Pattern 1 cannot match payload \"c\" of type char".to_string()),
        ("match t { case T.op(Op.plus(1), _): 0; else { 1; } }".to_string(), "Wrong number of variant pattern bindings".to_string()),
        ("match t { case T.op(Op.times, _): 0; else { 1; } }".to_string(), "Unknown enum variant".to_string()),
        ("match t { case T.op(_, Op.plus): 0; else { 1; } }".to_string(), "Pattern Op.plus cannot match payload \"l\" of type int".to_string()),
        ("match t { case T.num(-x): 0; else { 1; } }".to_string(), "Expected a binding or _ in variant pattern".to_string()),
        ("match t { case T.mark(_, !true): 0; else { 1; } }".to_string(), "Expected a binding or _ in variant pattern".to_string()),
        // Witnesses: `_` for an infinite column, the missing value of a bool or an enum.
        (
            format!("match t {{ case T.num(0): 0; case T.op(_, _): 1; case T.word(_): 2; case T.mark(_, _): 3; {rest} }}"),
            "Non-exhaustive match: missing T.num(_)".to_string(),
        ),
        (
            format!("match t {{ case T.num(_): 0; case T.op(Op.plus, _): 1; case T.word(_): 2; case T.mark(_, true): 3; {rest} }}"),
            "Non-exhaustive match: missing T.op(Op.minus, _), T.mark(_, false)".to_string(),
        ),
        (
            format!("match t {{ case T.num(_): 0; case T.op(_, _): 1; case T.word(\"a\"): 2; case T.mark('a', _): 3; {rest} }}"),
            "Non-exhaustive match: missing T.word(_), T.mark(_, _)".to_string(),
        ),
        // Redundancy: a repeated literal (in any spelling), and rows that cover a column together.
        (
            "match t { case T.num(1): 0; case T.num(0x1): 1; else { 2; } }".to_string(),
            "Unreachable case: earlier cases already cover T.num(1)".to_string(),
        ),
        (
            "match t { case T.op(Op.plus, _): 0; case T.op(Op.minus, _): 1; case T.op(o, _): 2; else { 3; } }".to_string(),
            "Unreachable case: earlier cases already cover T.op(o, _)".to_string(),
        ),
        (
            "match t { case T.mark(_, true): 0; case T.mark(_, false): 1; case T.mark(c, b): 2; else { 3; } }".to_string(),
            "Unreachable case: earlier cases already cover T.mark(c, b)".to_string(),
        ),
        (
            "match t { case T.word(\"a\"): 0; case T.word(_): 1; case T.word(\"b\"): 2; else { 3; } }".to_string(),
            "Unreachable case: earlier cases already cover T.word(\"b\")".to_string(),
        ),
        (
            format!("match t {{ case T.num(_): 0; case T.op(Op.plus, _): 1; case T.op(Op.minus, _): 2; case T.word(_): 3; case T.mark(_, true): 4; case T.mark(_, false): 5; {rest} else {{ 6; }} }}"),
            "Unreachable else: the cases already cover every value".to_string(),
        ),
    ] {
        assert_eq!(messages(&program(&body)), [expected.as_str()], "{body}");
    }
}

/// #1241: a scalar `match` is checked by the variant checker. What it
/// accepts is unchanged; a repeated value keeps its message, and a value the
/// checker cannot see into (a local, a call, a float) is never reported.
#[test]
fn a_scalar_match_shares_the_variant_checker() {
    let program = |body: &str| {
        format!(
            "enum Op = (plus, minus); object Q {{ Q(); f(n is int, s is string, c is char, b is bool, o is Op, x is float) is int {{ {body} }} }} main() is int {{ 0; }}"
        )
    };
    for (body, expected) in [
        ("match n { case 1: 0; case 0x1: 1; else { 2; } }", vec!["Duplicate case pattern"]),
        ("match n { case -1, 2, -1: 0; else { 2; } }", vec!["Duplicate case pattern"]),
        ("match s { case \"a\", \"a\": 0; else { 1; } }", vec!["Duplicate case pattern"]),
        ("match c { case 'a': 0; case 'a': 1; else { 1; } }", vec!["Duplicate case pattern"]),
        ("match b { case true: 0; case true: 1; else { 2; } }", vec!["Duplicate case pattern"]),
        ("match o { case Op.plus: 0; case Op.plus: 1; else { 2; } }", vec!["Duplicate variant pattern"]),
        ("match b { case true: 0; case false: 1; else { 2; } }", vec!["Unreachable else: the cases already cover every value"]),
        ("match o { case Op.plus, Op.minus: 0; else { 2; } }", vec!["Unreachable else: the cases already cover every value"]),
        ("let k = match b { case true: 0; case false: 1; }; k;", vec![]),
        ("let k = match o { case Op.plus: 0; case Op.minus: 1; }; k;", vec![]),
        ("let k = match b { case true: 0; }; k;", vec!["match over bool does not cover false, so it has no value here; add the case or an `else` branch"]),
        ("let m = 3; let k = match n { case m: 0; case m: 1; else { 2; } }; k;", vec![]),
        ("let k = match b { case true: 0; case false: 1; case b: 2; }; k;", vec![]),
        ("match x { case 1.5: 0; case 1.5: 1; else { 2; } }", vec![]),
    ] {
        assert_eq!(messages(&program(body)), expected, "{body}");
    }
}

/// #1242: `case P if cond`: `cond` is a bool over the case's bindings; a
/// guarded row covers nothing but can be unreachable; a guard may not await.
#[test]
fn case_guards_check_bool_conditions_over_the_bindings() {
    let program = |body: &str| {
        format!(
            "enum Pair = (both(first is Maybe<int>, second is int), none); \
             object Q {{ Q(); g(v is int) is bool {{ v > 0; }} async later(v is int) is bool {{ v > 0; }} \
             async f(p is Pair, m is Maybe<int>, n is int, b is bool) is int {{ {body} }} }} main() is int {{ 0; }}"
        )
    };
    for (body, expected) in [
        // Valid: a guard over the bindings, alternatives under one guard, a scalar guard.
        ("match m { case Maybe.some(x) if x > 0 && self.g(x): x; case Maybe.some(y): -y; case Maybe.none: 0; }", vec![]),
        ("match p { case Pair.both(Maybe.some(x), y) if x == y { x; } case Pair.both(_, y): y; case Pair.none: 0; }", vec![]),
        ("match n { case 1, 2 if self.g(n): 0; case 1: 1; else { 2; } }", vec![]),
        ("match m { case Maybe.some(_): 1; case Maybe.none if self.g(n): 0; else { 2; } }", vec![]),
        ("match m { case Maybe.some(x) if x > 0: x; case Maybe.some(_): 1; case Maybe.none: 0; else { 2; } }", vec!["Unreachable else: the cases already cover every value"]),
        // A guarded row covers nothing.
        ("match m { case Maybe.some(x) if x > 0: x; case Maybe.none: 0; }", vec!["Non-exhaustive match: missing some"]),
        (
            "match p { case Pair.both(Maybe.some(x), _) if x > 0: x; case Pair.both(Maybe.none, _): 0; case Pair.none: 1; }",
            vec!["Non-exhaustive match: missing Pair.both(Maybe.some(_), _)"],
        ),
        ("let k = match b { case true if self.g(n): 0; case false: 1; }; k;", vec!["match over bool does not cover true, so it has no value here; add the case or an `else` branch"]),
        // ... but can be unreachable.
        ("match m { case Maybe.some(_): 0; case Maybe.some(x) if x > 0: x; case Maybe.none: 1; }", vec!["Duplicate variant pattern"]),
        (
            "match p { case Pair.both(_, _): 0; case Pair.both(Maybe.some(x), _) if x > 0: x; case Pair.none: 1; }",
            vec!["Unreachable case: earlier cases already cover Pair.both(Maybe.some(x), _)"],
        ),
        ("match n { case 1: 0; case 1 if self.g(n): 1; else { 2; } }", vec!["Duplicate case pattern"]),
        // The condition.
        ("match m { case Maybe.some(x) if x: x; else { 0; } }", vec!["Guard must be bool, got int"]),
        ("match m { case Maybe.some(x) if y > 0: x; else { 0; } }", vec!["Undefined variable \"y\""]),
        ("match m { case Maybe.some(x) if await self.later(x): x; else { 0; } }", vec!["Guards cannot await; await before the match"]),
        ("match n { case 1 if await self.later(n): 0; else { 1; } }", vec!["Guards cannot await; await before the match"]),
    ] {
        assert_eq!(messages(&program(body)), expected, "{body}");
    }
}

/// #1242, owner 2026-12-12: `case _ if cond` is a guarded remainder in
/// variant and scalar matches. It never covers; it is unreachable only when
/// earlier unguarded cases cover every value. A scalar guard reads the subject.
#[test]
fn a_guarded_remainder_covers_nothing() {
    let program = |body: &str| {
        format!(
            "enum Op = (plus, minus); object Q {{ Q(); g(v is int) is bool {{ v > 0; }} \
             f(m is Maybe<int>, n is int, b is bool, o is Op) is int {{ {body} }} }} main() is int {{ 0; }}"
        )
    };
    for (body, expected) in [
        ("match m { case Maybe.some(x) if x > 0: x; case _ if self.g(n): 1; case Maybe.some(_): 2; case Maybe.none: 3; }", vec![]),
        ("match n { case 0: 0; case _ if n < 0: -1; else { 1; } }", vec![]),
        ("let k = match b { case true: 1; case _ if b: 2; case false: 3; }; k;", vec![]),
        ("match m { case _ if self.g(n): 1; case Maybe.none: 0; }", vec!["Non-exhaustive match: missing some"]),
        ("let k = match n { case 1: 1; case _ if n > 0: 2; }; k;", vec!["match over int cannot cover every value, so it has no value here; add an `else` branch (or `case _`)"]),
        ("let k = match o { case _ if self.g(n): 1; case Op.plus: 2; }; k;", vec!["match over enum `Op` does not cover minus, so it has no value here; add the cases or an `else` branch"]),
        ("match m { case Maybe.some(_): 1; case Maybe.none: 0; case _ if b: 2; }", vec!["Unreachable case: earlier cases already cover _"]),
        ("match b { case true: 1; case false: 2; case _ if b: 3; }", vec!["Unreachable case: earlier cases already cover _"]),
        ("match o { case Op.plus, Op.minus: 1; case _ if b: 2; }", vec!["Unreachable case: earlier cases already cover _"]),
    ] {
        assert_eq!(messages(&program(body)), expected, "{body}");
    }
}

/// #1823: a case of an enum on a value of another type is reported at the pattern with both types; its names are not
/// called undefined. A subscript of a map, where a `Maybe` is expected most often, says what to write.
#[test]
fn a_variant_pattern_on_a_value_of_another_type_names_the_type() {
    let program = |body: &str| {
        format!(
            "enum Found = (some(value is int), none); enum Mark = (low, high); \
             object Q {{ has kept is %string:int; Q(:kept); f(m is Maybe<int>, n is int, l is Mark, known is %int:int) is int {{ {body} }} }} \
             main() is int {{ 0; }}"
        )
    };
    let other = |pattern: &str, ty: &str| format!("Pattern {pattern} cannot match a value of type {ty}");
    let hint = |map: &str| format!("; a subscript gives the value itself: ask `{map}.has(key)`, or name another value with `{map}[key] else …`");
    for (body, expected) in [
        ("match n { case Maybe.some(x) { x; } else { 0; } }", vec![other("Maybe.some(x)", "int")]),
        ("match n { case Maybe.some(_) { 1; } case Maybe.none { 0; } }", vec![other("Maybe.some(_)", "int"), other("Maybe.none", "int")]),
        ("let k = match n { case Found.some(x) if x > 0 { x; } }; k;", vec![other("Found.some(x)", "int")]),
        ("match l { case Found.none { 1; } else { 0; } }", vec![other("Found.none", "Mark")]),
        ("match m { case Found.some(x) { x; } else { 0; } }", vec![other("Found.some(x)", "Maybe<int>")]),
        ("match known[1] { case Maybe.some(x) { x; } else { 0; } }", vec![other("Maybe.some(x)", "int") + &hint("known")]),
        ("match self.kept[\"a\"] { case Maybe.some(x) { x; } else { 0; } }", vec![other("Maybe.some(x)", "int") + &hint("self.kept")]),
        ("match known[1] { case Found.some(x) { x; } else { 0; } }", vec![other("Found.some(x)", "int")]),
        ("match known[1] else 2 { case Maybe.some(x) { x; } else { 0; } }", vec![other("Maybe.some(x)", "int")]),
        // The subject is reported already: nothing more about the pattern.
        ("match missing { case Maybe.some(x) { x; } else { 0; } }", vec!["Undefined variable \"missing\"".to_string()]),
    ] {
        assert_eq!(messages(&program(body)), expected, "{body}");
    }
    let text = format!("module app v1.0.0; {}", program("match n { case Maybe.some(x) { x; } else { 0; } }"));
    assert_eq!(errors(&text)[0].span.start as usize, text.find("Maybe.some(x)").unwrap());
}

/// #1438: a value of a role type is never taken apart by a variant pattern,
/// at the top of a `match` (scalar path) or in a payload; the error names the
/// pattern, the role and the enum, at the pattern, with no undefined names
/// and no second error about the match's value.
#[test]
fn a_variant_pattern_on_a_role_names_the_role() {
    let program = |body: &str| {
        format!(
            "role Shape {{ area() is int; }} enum Sq = (sq(s is int), dot); enum Coded is Error = (coded(code is int), plain); \
             enum Wrap = (w(inner is Error), s(shape is Shape)); \
             object Q {{ Q(); f(e is Error, sh is Shape, wr is Wrap) is int {{ {body} }} }} main() is int {{ 0; }}"
        )
    };
    let error = |pattern: &str, role: &str, enumeration: &str| {
        format!(
            "Variant pattern {pattern} cannot take apart a value of role type {role}; match on a value of the enum type {enumeration}"
        )
    };
    for (body, expected) in [
        ("match e { case Coded.coded(code) { code; } else { 0; } }", vec![error("Coded.coded(code)", "Error", "Coded")]),
        ("let n = match e { case Coded.coded(code) { code; } }; n;", vec![error("Coded.coded(code)", "Error", "Coded")]),
        ("match e { case Coded.plain { 1; } else { 0; } }", vec![error("Coded.plain", "Error", "Coded")]),
        ("match sh { case Sq.sq(n) if n > 0 { n; } else { 0; } }", vec![error("Sq.sq(n)", "Shape", "Sq")]),
        (
            "match e { case Coded.coded(code), Coded.plain { 1; } else { 0; } }",
            vec![error("Coded.coded(code)", "Error", "Coded"), error("Coded.plain", "Error", "Coded")],
        ),
        // Nested: a payload of a role type.
        (
            "match wr { case Wrap.w(Coded.coded(c)) { c; } case Wrap.s(Sq.sq(n)) { n; } else { 0; } }",
            vec![error("Coded.coded(c)", "Error", "Coded"), error("Sq.sq(n)", "Shape", "Sq")],
        ),
        ("match e { case Coded.coded(Maybe.some(x)) { x; } else { 0; } }", vec![error("Coded.coded(Maybe.some(x))", "Error", "Coded")]),
        // A role is still matched by value and bound whole.
        ("match wr { case Wrap.w(inner) { 0; } case Wrap.s(shape) { shape.area(); } }", vec![]),
    ] {
        assert_eq!(messages(&program(body)), expected, "{body}");
    }
    // At the pattern.
    let text = format!("module app v1.0.0; {}", program("match sh { case Sq.sq(n) { n; } else { 0; } }"));
    let found = errors(&text);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].span.start as usize, text.find("Sq.sq(n)").unwrap());
}

/// #288: a match whose decision tree would grow past its budget is a semantic
/// error naming the way out, not a hang or a crash. Each arm tests field `i`
/// for `none` and field `i + 16` for `some`: no two paths share a subtree, so
/// the tree doubles with every two fields.
#[test]
fn a_nested_match_too_large_to_check_is_a_semantic_error() {
    let n = 32;
    let fields: Vec<String> = (0..n).map(|i| format!("f{i} is Maybe<int>")).collect();
    let mut cases = String::new();
    for i in 0..n {
        let args: Vec<&str> = (0..n)
            .map(|j| if j == i { "Maybe.none" } else if j == (i + n / 2) % n { "Maybe.some(_)" } else { "_" })
            .collect();
        cases.push_str(&format!("case W.w({}) {{ {i}; }} ", args.join(", ")));
    }
    let text = format!(
        "enum W = (w({})); object Q {{ Q(); f(x is W) is int {{ match x {{ {cases} else {{ -1; }} }} }} }} main() is int {{ 0; }}",
        fields.join(", ")
    );
    assert_eq!(messages(&text), ["Match is too complex to check; split it into nested matches"]);
}

/// #288 review: what the base compiler accepted stays accepted. A flat match
/// over 20,001 cases checks without the budget, and arms that each test two
/// adjacent fields of a wide case (a tree that would grow like Fibonacci)
/// share their equal subtrees.
#[test]
fn large_flat_and_wide_nested_matches_are_accepted() {
    // A variant: the first case carries a payload.
    let mut cases: Vec<String> = (0..20_001).map(|i| format!("c{i}")).collect();
    let mut arms: Vec<String> = cases.iter().map(|case| format!("case Big.{case}: 1;")).collect();
    cases[0] = "c0(n is int)".to_string();
    arms[0] = "case Big.c0(n): n;".to_string();
    let text = format!(
        "enum Big = ({}); object Q {{ Q(); f(b is Big) is int {{ match b {{ {} }} }} }} main() is int {{ 0; }}",
        cases.join(", "),
        arms.join(" ")
    );
    assert_eq!(messages(&text), Vec::<String>::new());
    for n in [20, 28] {
        let fields: Vec<String> = (0..n).map(|i| format!("a{i} is Maybe<int>")).collect();
        let mut arms = String::new();
        for i in 0..n - 1 {
            let args: Vec<&str> = (0..n).map(|j| if j == i || j == i + 1 { "Maybe.none" } else { "_" }).collect();
            arms.push_str(&format!("case W.w({}): {i}; ", args.join(", ")));
        }
        let text = format!(
            "enum W = (w({})); object Q {{ Q(); f(x is W) is int {{ match x {{ {arms} case _: -1; }} }} }} main() is int {{ 0; }}",
            fields.join(", ")
        );
        assert_eq!(messages(&text), Vec::<String>::new(), "n={n}");
    }
}

/// #288 review: a payload pattern is not grouped, in a match or a catch, as
/// before nesting; a catch takes no nested pattern; a refused nested pattern
/// leaves its names defined; a long list of missing values ends in "…"; an
/// error enum that is not recursive can be taken apart in a nested position.
#[test]
fn nested_pattern_edges_from_the_review() {
    let decls = "enum Shape = (dot, circle(r is int)); enum Bad is Error = (low, high(level is Maybe<int>)); \
                 enum Outcome = (done(v is int), failed(e is Bad)); \
                 enum K = (k0(x is int), k1(x is int), k2(x is int), k3(x is int), k4(x is int), k5(x is int), k6(x is int)); \
                 enum W = (w(a is Maybe<K>));";
    let program = |body: &str| format!("{decls} object Q {{ Q(); f(s is Shape, o is Outcome, w is W) is int {{ {body} }} }} main() is int {{ 0; }}");
    for (body, expected) in [
        ("match s { case Shape.circle((r)) { r; } case Shape.dot { 0; } }", vec!["Expected a binding or _ in variant pattern"]),
        ("try { throw Bad.low; } catch Bad.high((x)) { 1; } catch Bad.low { 2; }", vec!["Expected a binding or _ in variant pattern"]),
        (
            "try { throw Bad.low; } catch Bad.high(Maybe.some(x)) { x; } catch Bad.low { 2; }",
            vec!["Expected a binding or _ in variant pattern"],
        ),
        (
            "match s { case Shape.circle(Maybe.some(r)) { r; } case Shape.circle(_) { 1; } case Shape.dot { 0; } }",
            vec!["Pattern Maybe.some(r) cannot match payload \"r\" of type int"],
        ),
        // A call or a field of a local is no pattern at all.
        (
            "let q = 3; match s { case Shape.circle(q.string()) { 0; } case Shape.circle(q.foo) { 1; } case Shape.dot { 2; } }",
            vec!["Expected a binding or _ in variant pattern", "Expected a binding or _ in variant pattern"],
        ),
        (
            "match o { case Outcome.failed(Bad.high(Maybe.some(level))) { level; } case Outcome.failed(Bad.high(Maybe.none)) { -1; } \
             case Outcome.failed(Bad.low) { -2; } case Outcome.done(v) { v; } }",
            vec![],
        ),
        (
            "match o { case Outcome.failed(Bad.high(Maybe.some(level))) { level; } case Outcome.done(v) { v; } }",
            // A witness, not every gap: `Bad.high(Maybe.none)` is named once `low` is handled, so the list ends
            // with "…" (a complete list, as `Pair.both(Maybe.none, _)` above, does not).
            vec!["Non-exhaustive match: missing Outcome.failed(Bad.low), …"],
        ),
    ] {
        assert_eq!(messages(&program(body)), expected, "{body}");
    }
    let found = messages(&program("match w { case W.w(Maybe.none) { 0; } case W.w(Maybe.some(K.k0(_))) { 1; } }"));
    assert_eq!(
        found,
        ["Non-exhaustive match: missing W.w(Maybe.some(K.k1(_))), W.w(Maybe.some(K.k2(_))), W.w(Maybe.some(K.k3(_))), \
          W.w(Maybe.some(K.k4(_))), W.w(Maybe.some(K.k5(_))), …"]
    );
}

/// #1267: `xs[i] else throw …` and `m[k] else throw …` diverge on the absent path, so the expression has the
/// element's type; the value side keeps its checks and the thrown side the checks of every `throw`.
#[test]
fn an_index_fallback_that_throws_has_the_elements_type() {
    let decls = "enum E is Error = (missing(name is string), position(at is int));";
    let check = |body: &str| {
        messages(&format!(
            "{decls} main() is int {{ let m = [\"a\": 1]; let xs = [\"x\"]; let k = \"a\"; {body} 0; }}"
        ))
    };
    for body in [
        "let c is int = m[k] else throw E.missing(k);",
        "let s is string = xs[3] else throw E.position(3);",
        "let n = (m[k] else throw E.missing(k)) + 1; let total is int = n;",
        "let s = xs[0] else panic \"gone\"; let text is string = s;",
        "let c = m[\"b\"] else m[k] else throw E.missing(k); let n is int = c;",
        "let c = try? (m[k] else throw E.missing(k)) else 0; let n is int = c;",
    ] {
        assert!(check(body).is_empty(), "{body}: {:?}", check(body));
    }
    for (body, expected) in [
        ("let c is string = m[k] else throw E.missing(k);", "Cannot initialize variable \"c\" of type string with int"),
        ("let c = m[k] else \"none\";", "Branches produce different types: int and string"),
        ("let c = m[k] else throw 5;", "Type \"int\" cannot be thrown; only error enums are thrown: `enum Name is Error = (...)`"),
        ("let c = m[1] else throw E.missing(k);", "Map key must be string, got int"),
    ] {
        assert_eq!(check(body), [expected], "{body}");
    }
}

/// #1295 (owner's approval of Fable's option (a)): a type parameter used only as a result — the argument of
/// `Future<…>`, an action's result, an argument of another object that uses its own parameter only so — is
/// inferred as void from a void future or a void action. Awaiting it still produces no value.
#[test]
fn a_parameter_used_only_as_a_result_is_inferred_as_void() {
    let declarations = "object W { W() {} async run() is void {} async get() is int { 1; } } \
        object Bounded<T> { has origin is Future<T>; Bounded(:origin); async outcome() is T { throw Late.late; } } \
        enum Late is Error = (late); \
        object Relay<T> { has origin is Future<T>; Relay(:origin); limited() is Bounded<T> { Bounded(origin: origin); } } \
        object Outer<U> { has relay is Relay<U>; Outer(origin is Future<U>) { self.relay = Relay(origin: origin); } \
        limited() is Bounded<U> { relay.limited(); } } \
        object Runner<T> { has work is async () is T; Runner(:work); started() is Future<T> { let work = self.work; work(); } }";
    let entry = "async main() is int { await Bounded(origin: W().run()).outcome(); \
        await Relay(origin: W().run()).limited().outcome(); await Outer(origin: W().run()).limited().outcome(); \
        await Runner(work: W().run).started(); \
        let n = await Bounded(origin: W().get()).outcome() + await Outer(origin: W().get()).limited().outcome(); n; }";
    assert_eq!(messages(&format!("{declarations} {entry}")), Vec::<String>::new());
    assert_eq!(
        messages(&format!("{declarations} async main() is int {{ let x = await Bounded(origin: W().run()).outcome(); 0; }}")),
        ["Await of an async void action cannot be used as a value.", "Expression does not produce a value"]
    );
}

/// #1506: `Future.cancel()` produces no value. Used as one it is a semantic error at its place (it was an
/// internal compiler error); as a statement it is accepted.
#[test]
fn future_cancel_is_a_statement_not_a_value() {
    let declarations = "object W { W(); async work() is int { 1; } }";
    for body in ["let g = f.cancel();", "let n = await f.cancel();"] {
        assert_eq!(
            messages(&format!("{declarations} async main() is int {{ let f = spawn W().work(); {body} 0; }}")),
            ["Expression does not produce a value"],
            "{body}"
        );
    }
    assert_eq!(
        messages(&format!("{declarations} async main() is int {{ let f = spawn W().work(); f.cancel(); 0; }}")),
        Vec::<String>::new()
    );
}

/// #1295: any other use of the parameter makes void an error at the specialization, naming the parameter and
/// the use; a value type and void at once is the usual conflict; a variant's parameter is never void.
#[test]
fn void_is_refused_where_the_parameter_stands_for_a_value() {
    let job = "object W { W() {} async run() is void {} async get() is int { 1; } }";
    let make = "async main() is int { let h = H(origin: W().run()); 0; }";
    let refused = |uses: &str| format!("Generic parameter \"T\" for object \"H\" cannot be void: {uses}, and void stands only for a result");
    for (declaration, uses) in [
        ("object H<T> { has origin is Future<T>; has kept is T; H(origin is Future<T>) { self.origin = origin; } }",
          "field \"kept\" has type T"),
        ("object H<T> { has origin is Future<T>; H(:origin); H(origin is Future<T>, kept is T) { self.origin = origin; } }",
          "constructor parameter \"kept\" has type T"),
        ("object H<T> { has origin is Future<T>; has kept is Maybe<T> = Maybe<T>.none; H(:origin); }", "field \"kept\" has type Maybe<T>"),
        ("object H<T> { has origin is Future<T>; has all is @T = []; H(:origin); }", "field \"all\" has type @T"),
        ("object H<T> { has origin is Future<T>; H(:origin); put(x is T) is void {} }", "parameter \"x\" of action \"put\" has type T"),
        ("object H<T> { has origin is Future<T>; H(:origin); all() is @T { []; } }", "action \"all\" returns @T"),
        ("role Same<T> { same(other is T) is bool; } object H<T: Same<T>> { has origin is Future<T>; H(:origin); }",
          "\"T\" has the bound Same<T>"),
        ("role Kept<T> { kept() is Future<T>; } object H<T> does Kept<T> { has origin is Future<T>; H(:origin); \
          kept() is Future<T> { origin; } }", "it does Kept<T>"),
        ("object H<T> { has origin is Future<T>; H(:origin); async go() is T { let x = await origin; x; } }",
          "local \"x\" in action \"go\" has type T"),
        ("object H<T> { has origin is Future<T>; H(:origin); async go() is T { await origin; } }",
          "an expression in action \"go\" has type T"),
    ] {
        let found = messages(&format!("{job} {declaration} {make}"));
        let expected = refused(uses);
        assert!(found.contains(&expected), "{declaration}\nwants {expected}\ngot {found:?}");
    }
    // Said once: a void argument is not also checked against the bound.
    assert_eq!(
        messages(&format!("{job} role Same<T> {{ same(other is T) is bool; }} \
            object H<T: Same<T>> {{ has origin is Future<T>; H(:origin); }} {make}")),
        [refused("\"T\" has the bound Same<T>")]
    );
    // Passed on: the parameter of a generic caller stands for a value through the one it is passed to.
    let found = messages(&format!(
        "{job} object Inner<T> {{ has origin is Future<T>; has all is @T = []; Inner(:origin); }} \
         object H<U> {{ has inner is Inner<U>; H(origin is Future<U>) {{ self.inner = Inner(origin: origin); }} }} {make}"
    ));
    assert_eq!(
        found,
        ["Generic parameter \"U\" for object \"H\" cannot be void: it is passed on as \"T\" of \"Inner\", where field \"all\" \
          has type @T, and void stands only for a result"]
    );
    assert_eq!(
        messages(&format!(
            "{job} object P<T> {{ has a is Future<T>; has b is Future<T>; P(:a, :b); }} \
             async main() is int {{ let p = P(a: W().run(), b: W().get()); 0; }}"
        )),
        ["Generic parameter \"T\" for object \"P\" cannot be both void and int"]
    );
    assert_eq!(
        messages(&format!(
            "{job} object P<T> {{ has a is Future<T>; P(:a); }} async main() is int {{ let p is P<int> = P(a: W().run()); 0; }}"
        )),
        ["Generic parameter \"T\" for object \"P\" cannot be both int and void"]
    );
    assert_eq!(
        messages(&format!("{job} enum E<T> = (held(f is Future<T>), empty); async main() is int {{ let e = E.held(W().run()); 0; }}")),
        ["Cannot infer type arguments for E.held; provide an expected type or explicit type arguments"]
    );
}

/// #1402: the program's `...` sites (file and line, in source order) and the messages of the panics that the stubs
/// standing directly in action bodies became.
fn stub_sites(text: &str) -> (Vec<(String, u32)>, Vec<String>) {
    let source = SourceFile::new("lib/shop.ok", text).expect("small source");
    let program = prune::strip_test_items(syntax::parse(&source, &ParseOptions::default()).expect("valid syntax"));
    let module = SourceModule { path: "app".to_string(), program: &program, imports: Vec::new(), source: Some(&source), replaces_std: false };
    let analysis = analysis::analyze(vec![module]).expect("valid program");
    let mut panics = Vec::new();
    for body in &analysis.bodies {
        for stmt in &body.block.stmts {
            if let StmtKind::Expr(expr) = &stmt.kind
                && let ExprKind::Panic(message) = &expr.kind
                && let ExprKind::Constant(analysis::thir::Constant::Str(text)) = &message.kind
            {
                assert!(expr.diverges, "a stub never completes");
                panics.push(text.clone());
            }
        }
    }
    (analysis.registry.unimplemented_sites(), panics)
}

#[test]
fn a_stub_ends_its_path_and_the_other_paths_are_checked() {
    // #1402: any declared result; a path ending in `...` never completes normally, like a throw.
    let stubs = "object B { B(); book() is void { ... } available() is bool { ...; } \
                 price(known is bool) is int { if known { return 10; } ... } \
                 later() is @string { ...; } }";
    assert_eq!(messages(&format!("{stubs} main() is int {{ 0; }}")), Vec::<String>::new());
    assert_eq!(messages("main() is int { ... }"), Vec::<String>::new());
    // The other paths are not excused: a wrong result, or a path that ends without one.
    assert_eq!(
        messages("object B { B(); price(known is bool) is int { if known { return \"ten\"; } ... } } main() is int { 0; }"),
        ["Return value must be int, got string"]
    );
    assert_ne!(
        messages("object B { B(); price(known is bool) is int { if known { ... } } } main() is int { 0; }"),
        Vec::<String>::new()
    );
    // The declaration and the rest of the body are still checked.
    assert_eq!(
        messages("object B { B(); book() is Missing { ... } } main() is int { 0; }"),
        ["Type \"Missing\" is not declared"]
    );
}

#[test]
fn every_stub_site_is_kept_and_its_panic_names_it() {
    // #1402: unused actions and untaken branches count; the panic's text is the warning's.
    let text = "module app v1.0.0;\nobject B {\n    B();\n    book() is void {\n        ...\n    }\n    \
                price(known is bool) is int {\n        if known {\n            ...;\n        }\n        ...\n    }\n}\n\
                main() is int {\n    0;\n}\n";
    let (sites, panics) = stub_sites(text);
    assert_eq!(sites, [("lib/shop.ok".to_string(), 5), ("lib/shop.ok".to_string(), 9), ("lib/shop.ok".to_string(), 11)]);
    assert_eq!(
        panics,
        ["unimplemented at \"lib/shop.ok\" line 5", "unimplemented at \"lib/shop.ok\" line 11"]
    );
}

/// #1576: the guard of a `for` is a `bool` and sees the binding, which is gone after the loop (the regex
/// groups of a guard: tests/regex_literals.rs).
#[test]
fn a_for_guard_is_a_bool_and_its_names_stay_in_the_loop() {
    let check = |body: &str| messages(&format!("main() is int {{ {body} 0; }}"));
    assert_eq!(check("for [1, 2] -> n if n { }"), ["For guard must be bool, got int"]);
    assert_eq!(check("for [1, 2] -> n if Maybe.some(true) { }"), ["For guard must be bool, got Maybe<bool>"]);
    assert_eq!(check("for [1] -> n if n > 0 { } let _u = n;"), ["Undefined variable \"n\""]);
    assert_eq!(check("for [1] -> n if m > 0 { }"), ["Undefined variable \"m\""]);
}

/// #1566: a word list is an `@string`, also when it is empty, and nothing else.
#[test]
fn a_word_list_is_an_array_of_strings() {
    let check = |body: &str| messages(&format!("main() is int {{ {body} 0; }}"));
    assert!(check("let a is @string = qw//; let b is @string = qw{a b}; let _c = a + b; let _d = qw{}.contains(\"x\");").is_empty());
    assert_eq!(check("let _a is @int = qw/a/;"), ["Cannot initialize variable \"_a\" of type @int with @string"]);
    assert_eq!(check("let _a is @int = qw{};"), ["Cannot initialize variable \"_a\" of type @int with @string"]);
    assert_eq!(check("let _a = qw/1/ + [1];"), ["Operator + needs two collections of the same type, got @string and @int"]);
}

/// #1569: a guard is a bool; the type of a literal comes from every part, kept or skipped; constant
/// keys are one each, guards or not (the groups of a guard's match: regex_literals.rs).
#[test]
fn guarded_literal_parts_are_checked_like_all_others() {
    let check = |body: &str| messages(&format!("main() is int {{ {body} 0; }}"));
    assert!(check("let yes = true; let a is @string = [\"x\" if yes]; let m is %string:int = [\"k\": 1 if yes]; let _b = a + [\"y\"]; let _n = m;").is_empty());
    assert_eq!(check("let _a = [\"x\" if 42];"), ["Element guard must be bool, got int"]);
    assert_eq!(check("let _m = [\"k\": 1 if Maybe.some(true)];"), ["Entry guard must be bool, got Maybe<bool>"]);
    assert_eq!(
        check("let _a = [42 if false, \"hello\" if true];"),
        ["Array elements have incompatible types int and string; declare an explicit @any boundary to allow heterogeneous values"]
    );
    assert_eq!(check("let no = false; let _a is @int = [\"x\" if no];"), ["Array element must be int, got string"]);
    assert_eq!(
        check("let yes = true; let _m = [\"k\": 1 if yes, \"k\": 2 if !yes];"),
        ["Duplicate key in map literal: \"k\"", "Map key \"k\" first appears here"]
    );
}

/// #1600: a spread in an array literal takes an array or a variadic binding; its elements join as they are,
/// so their type is the array's element type, and a map literal takes no spread.
#[test]
fn an_array_literal_spreads_arrays_of_its_element_type() {
    let check = |body: &str| messages(&format!("main() is int {{ {body} 0; }}"));
    assert!(check("let xs = [1]; let yes = true; let a is @int = [0, xs..., 1..3, xs... if yes]; let _b = a + [xs...];").is_empty());
    assert!(check("let blank is @string = []; let a = [blank...]; let _b is @string = a;").is_empty());
    assert!(check("let n = [[1], [2]]; let _a is @@int = [n..., [3]];").is_empty());
    assert_eq!(
        check("let s = \"ab\"; let _a = ['x', s...];"),
        ["A spread in an array literal takes an array or a variadic binding, and this is string. For its characters, write: s.characters()..."]
    );
    assert_eq!(
        check("let n = 3; let _a = [0, n...];"),
        ["A spread in an array literal takes an array or a variadic binding, and this is int. Make an array of it first."]
    );
    assert_eq!(
        check("let xs is @int = [1]; let _a is @any = [\"a\", xs...];"),
        ["A spread adds its elements as they are: they are int, and this array holds any"]
    );
    assert_eq!(
        check("let xs is @int = [1]; let _a is @float = [xs...];"),
        ["A spread adds its elements as they are: they are int, and this array holds float"]
    );
    assert_eq!(
        check("let blank is @string = []; let _a is @int = [blank...];"),
        ["A spread adds its elements as they are: they are string, and this array holds int"]
    );
    assert_eq!(check("let xs = [1]; let _a = [xs... if 1];"), ["Element guard must be bool, got int"]);
    assert_eq!(
        check("let xs = [1]; let _m = [\"k\": xs...];"),
        ["Unpack is allowed only as a let value, a field value, a for source, a variadic argument, an element of an array literal or an array cast operand"]
    );
}

/// #1602: `[E...]` lists the cases of a payload-free enum in an array literal only; an enum with a payload
/// case is refused even under a false guard, and so is any other type.
#[test]
fn an_enum_spreads_its_cases_in_an_array_literal() {
    let check = |body: &str| {
        messages(&format!(
            "enum Color = (red, green); enum Shape = (square, circle(radius is int)); object Point {{ Point() {{}} }} main() is int {{ {body} 0; }}"
        ))
    };
    assert!(check("let no = false; let a is @Color = [Color.red, Color..., Color... if no]; let _b = a;").is_empty());
    assert!(check("let Color = [1]; let _a is @int = [Color...];").is_empty());
    let payload = "Only the cases of an enum without payloads spread, and case \"circle\" of Shape carries a payload. List the values you want: [Shape.circle(…), …]";
    assert_eq!(check("let _a = [Shape...];"), [payload]);
    assert_eq!(check("let no = false; let _a = [Shape... if no];"), [payload]);
    assert_eq!(
        check("let _a = [Maybe<int>...];"),
        ["Only the cases of an enum without payloads spread, and case \"some\" of Maybe carries a payload. List the values you want: [Maybe.some(…), …]"]
    );
    assert_eq!(check("let _a = [Point...];"), ["Point is a type, and only the cases of an enum spread: [Color...]"]);
    assert_eq!(
        check("let _a is @any = [Color...];"),
        ["A spread adds its elements as they are: they are Color, and this array holds any"]
    );
    assert_eq!(check("let _a = [Color... if 1];"), ["Element guard must be bool, got int"]);
    let elsewhere = ["The cases of an enum spread only inside an array literal: [Color...]"];
    assert_eq!(check("let _a = Color...;"), elsewhere);
    assert_eq!(check("for Color... -> c { c; }"), elsewhere);
    assert_eq!(check("let _a = @byte(Color...);"), elsewhere);
}

/// #1604: `if let` takes a `Maybe` and binds its value, of the exact payload type, in the block only; an
/// ordinary `if` keeps asking for a bool and points at `if let`.
#[test]
fn if_let_binds_the_value_of_a_maybe_in_its_block() {
    let check = |body: &str| messages(&format!("main() is int {{ {body} 0; }}"));
    assert!(check("let m is Maybe<int> = Maybe.some(1); if let x = m { let _y is int = x; }").is_empty());
    assert!(check("let m is Maybe<Maybe<int>> = Maybe.some(Maybe.none); if let x = m { let _y is Maybe<int> = x; }").is_empty());
    assert!(check("let m is Maybe<int> = Maybe.none; if let m = m { let _y is int = m; } else { let _z is Maybe<int> = m; }").is_empty());
    assert!(check("let m is Maybe<int> = Maybe.none; if let a = m { } else if let b = m { let _y is int = b; }").is_empty());
    assert_eq!(check("let m is Maybe<int> = Maybe.some(1); if let x = m { } let _y = x;"), ["Undefined variable \"x\""]);
    assert_eq!(check("let m is Maybe<int> = Maybe.some(1); if let x = m { } else { let _y = x; }"), ["Undefined variable \"x\""]);
    assert_eq!(check("let m is Maybe<int> = Maybe.some(1); if let x = m { let _y is string = x; }"), ["Cannot initialize variable \"_y\" of type string with int"]);
    assert_eq!(
        check("if let x = 5 { let _y = x; }"),
        ["`if let` needs a Maybe, and this is int; for a bool, write `if condition { … }`, for other values use match"]
    );
    assert_eq!(
        check("if let x = true { }"),
        ["`if let` needs a Maybe, and this is bool; for a bool, write `if condition { … }`, for other values use match"]
    );
    assert_eq!(check("if let x = nowhere { x.go(); }"), ["Undefined variable \"nowhere\""]);
    assert_eq!(
        check("let m is Maybe<int> = Maybe.some(1); if m { }"),
        ["If condition must be bool, got Maybe<int>. To run the block when it holds a value, and name the value, write: if let value = m { … }"]
    );
}

/// #1607: `.name` in a pattern is a case of the enum its position expects: the subject's, or a payload field's
/// after substitution. Coverage, duplicates and payload rules are the qualified pattern's.
#[test]
fn a_case_shorthand_resolves_against_the_expected_enum() {
    let decls = "enum D = (north, south); enum A = (x, y); enum B = (x, z); enum P = (cash(a is int), card(a is int, t is string)); enum E = (paid(p is P), lost); object O { O(); }";
    let check = |body: &str| messages(&format!("{decls} main() is int {{ {body} 0; }}"));
    assert!(check("let d = D.north; let _x is int = match d { case .north: 1; case .south: 2; };").is_empty());
    assert!(check("let b = B.x; let _x = match b { case .x: 1; case .z: 2; };").is_empty());
    assert!(check("let e = E.lost; let _x is int = match e { case .paid(.cash(a)): a; case E.paid(P.card(a, _)): a; case .lost: 0; };").is_empty());
    assert!(check("let e = E.lost; let _x is int = match e { case E.paid(.cash(a)): a; case .paid(P.card(a, t)) if t == \"x\": a; case _: 0; };").is_empty());
    assert!(check("let m is Maybe<Maybe<int>> = Maybe.none; let _x is int = match m { case .some(.some(n)): n; case .some(.none): 0; case .none: 0; };").is_empty());
    assert!(check("let m is Maybe<D> = Maybe.none; let _x = match m { case .some(.north): 1; case .some(D.south): 2; case .none: 3; };").is_empty());
    assert_eq!(check("let d = D.north; let _x = match d { case .nort: 1; case _: 2; };"), ["D has no case \"nort\"; did you mean `.north`?"]);
    assert_eq!(check("let b = B.x; let _x = match b { case .y: 1; case _: 2; };"), ["B has no case \"y\"; its cases: .x, .z"]);
    assert_eq!(check("let m is Maybe<int> = Maybe.none; let _x = match m { case .som(n): n; case _: 2; };"), ["Maybe<int> has no case \"som\"; did you mean `.some`?"]);
    let not_enum = |found: &str| format!("Case `.x` needs an enum at this place, and the value here is {found}; write the case with its enum");
    assert_eq!(check("let s = \"a\"; let _x = match s { case .x: 1; case _: 2; };"), [not_enum("string")]);
    assert_eq!(check("let n = 1; let _x = match n { case .x: 1; case _: 2; };"), [not_enum("int")]);
    assert_eq!(check("let o = O(); let _x = match o { case .x: 1; case _: 2; };"), [not_enum("O")]);
    assert_eq!(check("let p = P.cash(1); let _x = match p { case .cash(.x): 1; case _: 2; };"), [not_enum("int")]);
    assert_eq!(check("let p = P.cash(1); let _x = match p { case .cash(a, b): 1; case _: 2; };"), ["Wrong number of variant pattern bindings"]);
    assert_eq!(check("let d = D.north; let _x = match d { case .north(n): n; case _: 2; };"), ["Wrong number of variant pattern bindings"]);
    assert_eq!(check("let p = P.cash(1); let _x = match p { case .card(a, t): a; };"), ["Non-exhaustive match: missing cash"]);
    assert_eq!(check("let p = P.cash(1); let _x = match p { case .cash(a) if a > 0: a; case .card(a, _): a; };"), ["Non-exhaustive match: missing cash"]);
    assert_eq!(check("let p = P.cash(1); let _x = match p { case .cash(a): a; case P.cash(b): b; case _: 0; };"), ["Duplicate variant pattern"]);
    assert_eq!(check("let d = D.north; let _x = match d { case .north: 1; case D.north: 2; case _: 3; };"), ["Duplicate variant pattern"]);
}

/// #1605: `let x = source else next|last|return` binds the value of a Maybe, or of an index or key read, and
/// leaves through the exit when it is absent; the exit is checked as the standalone statement would be.
#[test]
fn a_let_exit_binds_the_value_and_checks_the_exit_as_a_statement() {
    let check = |body: &str| messages(&format!("main() is int {{ {body} 0; }}"));
    assert!(check("let m is Maybe<int> = Maybe.none; let n = m else return 1; let _k is int = n;").is_empty());
    assert!(check("let m is Maybe<Maybe<int>> = Maybe.none; let n = m else return 1; let _k is Maybe<int> = n;").is_empty());
    assert!(check("let xs = [1, 2]; let n = xs[5] else return 1; let _k is int = n;").is_empty());
    assert!(check("let d is %string:int = [\"a\": 1]; let n = d[\"b\"] else return 1; let _k is int = n;").is_empty());
    assert!(check("let m is Maybe<int> = Maybe.none; for 0..3 -> i { let n = m else next; let _k is int = n + i; }").is_empty());
    assert!(check("let m is Maybe<int> = Maybe.none; for 0..3 -> i { let _n = m else last; }").is_empty());
    assert_eq!(check("let m is Maybe<int> = Maybe.none; let n = m else return 1; let _k is string = n;"), ["Cannot initialize variable \"_k\" of type string with int"]);
    assert_eq!(check("let m is Maybe<int> = Maybe.none; let _n = m else return;"), ["`return;` requires a value of type int"]);
    assert_eq!(check("let m is Maybe<int> = Maybe.none; let _n = m else return \"x\";"), ["Return value must be int, got string"]);
    assert_eq!(check("let m is Maybe<int> = Maybe.none; let _n = m else next;"), ["`next` used outside of a loop"]);
    assert_eq!(check("let m is Maybe<int> = Maybe.none; let _n = m else last;"), ["`last` used outside of a loop"]);
    assert_eq!(
        check("for 0..3 -> i { let m is Maybe<int> = Maybe.none; let _f = () is void { let _n = m else next; }; }"),
        ["`next` used outside of a loop"]
    );
    assert_eq!(
        check("let _n = 5 else return 0;"),
        ["`let … else return` needs a Maybe or an index or key read as the whole value, and this is int"]
    );
    assert_eq!(
        check("for 0..3 -> i { let _n = i else next; }"),
        ["`let … else next` needs a Maybe or an index or key read as the whole value, and this is int"]
    );
}

/// #1603: an interval's bounds are constants of the subject's own type, it holds a value of its domain, and
/// intervals with literals cover the values, report the unreachable arm and name the value a match leaves out.
#[test]
fn interval_patterns_are_checked_against_the_domain() {
    let program = |arms: &str| messages(&format!("object K {{ has limit is int; K() {{ limit = 5; }} f(n is int, c is char, b is byte, s is string) is int {{ {arms} 0; }} }} main() is int {{ 0; }}"));
    assert_eq!(program("let x = match n { case ..0: -1; case 0: 0; case 1..: 1; }; let y = match b { case byte(0)..=byte(127): 1; case byte(128)..: 2; }; let z = match c { case ..='\\u{D7FF}': 1; case '\\u{E000}'..: 2; };"), Vec::<String>::new());
    for (arms, expected) in [
        ("match n { case 10..10: 1; else { 0; } };", "Interval 10..10 holds no value: its end is excluded; for the single value write `10..=10`"),
        ("match n { case 20..10: 1; else { 0; } };", "Interval 20..10 holds no value: its start is above its end"),
        ("match n { case 20..=10: 1; else { 0; } };", "Interval 20..=10 holds no value: its start is above its end"),
        ("match b { case ..byte(0): 1; else { 0; } };", "Interval ..byte(0) holds no byte value"),
        ("match n { case ..limit: 1; else { 0; } };", "An interval bound is a constant, and this one is not: it reads a variable. For a limit known at run time, use a guard: `case _ if …`"),
        ("match n { case 1..'z': 1; else { 0; } };", "Interval bound 'z' is char, and the match is on int; both bounds have the subject's type"),
        ("match c { case 'a'..byte(9): 1; else { 0; } };", "Interval bound byte(9) is byte, and the match is on char; both bounds have the subject's type"),
        ("match b { case byte(300)..: 1; else { 0; } };", "Interval bound: Cannot convert int value 300 to byte: expected 0..255"),
        ("match s { case \"a\"..: 1; else { 0; } };", "An interval pattern matches an int, a char or a byte, and the subject is string; use a guard: `case _ if …`"),
        ("match n { case 0..50: 1; case 50..100: 2; case 0..100: 3; else { 0; } };", "Unreachable case: earlier cases already cover 0..100 (0..50, 50..100)"),
        ("match n { case 200..300: 1; case 204: 2; else { 0; } };", "Unreachable case: earlier cases already cover 204 (200..300)"),
        ("match b { case byte(0)..: 1; else { 0; } };", "Unreachable else: the cases already cover every value"),
        ("let x = match n { case ..0: -1; case 1..: 1; };", "match over int does not cover 0, so it has no value here; add the cases or an `else` branch"),
        ("let x = match b { case ..byte(127): 1; case byte(128)..: 2; };", "match over byte does not cover byte(127), so it has no value here; add the cases or an `else` branch"),
    ] {
        assert_eq!(program(arms), [expected], "{arms}");
    }
    // A byte field takes `byte(…)` literals beside intervals, and together they cover it.
    assert_eq!(
        messages("enum Packet = (data(value is byte)); object K { K() {} f(p is Packet) is int { match p { case Packet.data(byte(0)): 0; case Packet.data(byte(1)..): 1; }; } } main() is int { 0; }"),
        Vec::<String>::new()
    );
    // A partial overlap and a literal before its interval are legal; a guarded interval covers nothing.
    assert_eq!(program("match n { case 0..100: 1; case 50..150: 2; case 204: 3; case 200..300: 4; else { 0; } };"), Vec::<String>::new());
    assert_eq!(program("let x = match n { case ..0 if limit > 0: -1; case ..0: -2; case 0..: 1; };"), Vec::<String>::new());
    // #1601: brackets are structural; an open interval now tests the array element.
    assert_eq!(
        messages("main() is int { let xs = [1]; match xs { case [..5]: 1; else { 0; } }; 0; }"),
        Vec::<String>::new()
    );
}

// #1586.
#[test]
fn by_delegation_basic() {
    assert!(messages("object T { T(); value(x is int) is int { x; } } object W { has origin is T; W(:origin); value(x is int = 4) is int by origin; }").is_empty());
}

#[test]
fn by_delegation_missing_field() {
    assert_eq!(messages("object W { W(); value() is int by origin; }"), [
        "Delegation requires a direct field of object \"W\"; field \"origin\" was not found. Write an explicit body for another receiver."
    ]);
}

// #1586: every signature component is exact, including same-type parameter names.
#[test]
fn by_delegation_signature_diagnostics() {
    for (target, wrapper, actual, expected) in [
        ("f(y is int) is int { y; }", "f(x is int) is int", "f(y is int) is int", "f(x is int) is int"),
        ("f(b is int, a is int) is int { a; }", "f(a is int, b is int) is int", "f(b is int, a is int) is int", "f(a is int, b is int) is int"),
        ("f(x is int, y is int = 2) is int { x; }", "f(x is int) is int", "f(x is int, y is int) is int", "f(x is int) is int"),
        ("f(x is string) is int { 1; }", "f(x is int) is int", "f(x is string) is int", "f(x is int) is int"),
        ("f() is bool { true; }", "f() is int", "f() is bool", "f() is int"),
        ("async f() is int { 1; }", "f() is int", "async f() is int", "f() is int"),
        ("f() is int { 1; }", "async f() is int", "f() is int", "async f() is int"),
        ("f() is void {}", "f() is int", "f() is void", "f() is int"),
        ("g() is int { 1; }", "f() is int", "no action with this name", "f() is int"),
        ("f() is ^T {}", "f() is T", "f() is ^T", "f() is T"),
        ("f(items is @int) is int { 0; }", "f(items is ...int) is int", "f(items is @int) is int", "f(items is ...int) is int"),
    ] {
        let text = format!("object T {{ T(); {target} }} object W {{ has origin is T; W(:origin); {wrapper} by origin; }}");
        assert_eq!(messages(&text), [format!("Delegation signature mismatch on T: expected {expected}; actual {actual}. Write an explicit body for adaptation.")], "{text}");
    }
    assert_eq!(messages("object T { T(); hidden f() is int { 1; } } object W { has origin is T; W(:origin); f() is int by origin; }"), ["Delegation target \"f\" on T is hidden; expected a public action. Write an explicit body."]);
    assert_eq!(messages("object W { W(); f(origin is int) is int by origin; }"), ["Delegation requires a direct field of object \"W\"; field \"origin\" was not found. Write an explicit body for another receiver."]);
    assert_eq!(messages("object T { T(); } object W { has origin is T; W(:origin); f() is ^W by origin; }"), ["Successor actions cannot delegate. Write an explicit body."]);
}

#[test]
fn by_delegation_generic_roles_overloads_and_receivers() {
    assert!(messages("role R { f(x is int) is int; } object W<T: R> { has origin is T; W(:origin); f(x is int) is int by origin; }").is_empty());
    assert_eq!(messages("role R<T> { f(x is T) is T; } object Target<T> does R<T> { has value is T; Target(:value); f(x is T) is T { x; } f(x is int, y is int) is int { x + y; } async close() is void {} } object W<T> does R<T> { has origin is R<T>; has lease is Target<T>; W(:origin, :lease); f(x is T) is T by origin; f(x is int, y is int = 2) is int by lease; async close() is void by lease; manual() is int { 1; } }"), Vec::<String>::new());
}

// #1586: delegation never supplies missing role actions or adds receiver overloads.
#[test]
fn by_delegation_keeps_explicit_contract() {
    assert_eq!(messages("role R { f() is int; g() is int; } object T { T(); f() is int { 1; } g() is int { 2; } } object W does R { has origin is T; W(:origin); f() is int by origin; }"), ["Object \"W\" does role \"R\" but does not implement action \"g\""]);
    assert_eq!(messages("role R { g() is int; } object W { has origin is R; W(:origin); f() is int by origin; }"), ["Delegation signature mismatch on R: expected f() is int; actual no action with this name. Write an explicit body for adaptation."]);
    assert_eq!(messages("object T { T(); f() is int { 1; } } object W { has origin is T; W(:origin); f() is int by origin; f() is int { 2; } }"), ["Action \"f\" on object \"W\" has conflicting overloads with signature f(); parameter names and return types do not distinguish overloads", "\"f\" is first declared here"]);
    assert_eq!(messages("object T { T(); f(x is int) is int { x; } f(x is string) is int { 1; } } object W { has origin is T; W(:origin); f(x is int) is int by origin; } main() is int { W(origin: T()).f(\"new\"); }"), ["No action \"f\" on object \"W\" accepts (string)\nAvailable: f(x is int)"]);
    // A same-named parameter cannot redirect the declared field receiver.
    assert!(messages("object T { T(); f(origin is int) is int { origin; } } object W { has origin is T; W(:origin); f(origin is int) is int by origin; }").is_empty());
    assert!(messages("object T { T(); sum(items is ...int) is int { 0; } } object W { has origin is T; W(:origin); sum(items is ...int) is int by origin; }").is_empty());
}

// #1586: builtin contracts come from the ordinary call table, without labels.
#[test]
fn by_delegation_builtin_signatures() {
    for (receiver, action) in [
        ("@int", "size() is int"),
        ("string", "contains(needle is string) is bool"),
        ("string", "slice(from is int, to is int) is string"),
        ("@int", "contains(value is int) is bool"),
        ("@int", "replaced(index is int, value is int) is @int"),
        ("int", "less(other is int) is bool"),
        ("%string:int", "has(key is string) is bool"),
        ("%string:int", "values() is @int"),
        ("string", "repeat(count is int) is string"),
    ] {
        let text = format!("object W {{ has origin is {receiver}; W(:origin); {action} by origin; }}");
        assert!(messages(&text).is_empty(), "{text}: {:?}", messages(&text));
    }
    for (receiver, action) in [
        ("@int", "size() is bool"),
        ("string", "contains(needle is int) is bool"),
        ("string", "contains() is bool"),
        ("string", "async contains(needle is string) is bool"),
        ("string", "contains(needle is ...string) is bool"),
        ("string", "slice(from is string, to is int) is string"),
        ("@int", "replaced(index is int, value is string) is @int"),
        ("@any", "replaced(index is int, value is int) is @any"),
        ("%string:int", "has(key is int) is bool"),
        ("@string", "replaced(value is string, index is int) is @string"),
    ] {
        let text = format!("object W {{ has origin is {receiver}; W(:origin); {action} by origin; }}");
        let errors = messages(&text);
        assert_eq!(errors.len(), 1, "{text}: {errors:?}");
        assert!(errors[0].contains("Delegation signature mismatch"), "{text}: {errors:?}");
        assert!(!errors[0].contains("no action with this name"), "{text}: {errors:?}");
    }
    // The table alone does not make an illegal ordinary call legal.
    assert!(messages("object W { has origin is @int; W(:origin); join(separator is string) is string by origin; }")
        .iter().any(|error| error.contains("requires an array of string")));
}

// #1571: type checking is independent of collection cardinality.
#[test]
fn reduce_postfix_types() {
    for expr in ["[+] [1, 2]", "[-] [10, 3, 2]", "[*] [2, 3]", "[%] [7, 3]", "[&] [7, 3]", "[|] [7, 3]", "[^] [7, 3]", "[/] [1.0, 2.0]", "[+] [\"a\", \"b\"]", "[*] (1..5)"] {
        assert!(messages(&format!("main() is int {{ let x = {expr}; 0; }}")).is_empty(), "{expr}");
    }
    for op in ["<", "<=", ">", ">="] {
        let source = format!("main() is int {{ let xs is @int = []; let b is bool = [{op}] xs; let c is bool = [{op}] [1]; 0; }}");
        assert!(messages(&source).is_empty(), "{source}");
    }
    assert!(messages("main() is int { let xs is @int = []; let n is Maybe<int> = [+] xs; let x is int = n else 0; 0; }").is_empty());
    for input in ["[10, 2, 5]", "[10]", "xs"] {
        let source = format!("main() is int {{ let xs is @int = []; let x = [/] {input}; 0; }}");
        assert_eq!(messages(&source), ["Cannot reduce @int with `/` because int / int produces rat. A reduction requires the operator result to have the same type as the collection element."]);
    }
}

#[test]
fn reduce_postfix_diagnostics() {
    for (expr, expected) in [
        ("[+] [\"a\": 1]", "Cannot apply [+] to %string:int. A map contains both keys and values. Select them first: [+] map.keys() or [+] map.values()."),
        ("[+] [[1]]", "Cannot apply [+] to @@int. Collection metaoperators support flat collections only. Reduce individual elements explicitly using map or reduce."),
        ("[+] \"abc\"", "Cannot apply [+] to string. Collection metaoperators require a flat array or integer range."),
        ("[+] []", "Cannot apply [+] to []. A statically known element type other than any is required."),
    ] {
        assert_eq!(messages(&format!("main() is int {{ let x = {expr}; 0; }}")), [expected], "{expr}");
    }
    assert_eq!(messages("main() is int { let xs is @any = [1]; let x = [+] xs; 0; }"),
        ["Cannot apply [+] to @any. A statically known element type other than any is required."]);
    assert_eq!(messages("main() is int { let x = [<] [true]; 0; }"),
        ["Operator < cannot be applied to bool and bool"]);
    assert_eq!(messages("main() is int { let x = [-] [\"a\"]; 0; }"),
        ["Operator - cannot be applied to string and string"]);
    assert_eq!(messages("main() is int { let xs is any = [1]; let x = [+] xs; 0; }"),
        ["Cannot apply [+] to any. Collection metaoperators require a flat array or integer range."]);
}

#[test]
fn reduce_postfix_operator_roles() {
    let decls = "import \"operators\" take Adding; import \"compare\" take Comparing, Order; object M does Adding<M, M>, Comparing<M> { has n is int; M(:n); plus(x is M) is M { M(n: n + x.n()); } n() is int { n; } order(x is M) is Order { n.order(x.n()); } }";
    for body in ["let x = [+] [M(n: 1), M(n: 2)];", "let x is bool = [<] [M(n: 1), M(n: 2)];", "let xs is @M = []; let x = [+] xs;"] {
        let found = std_messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
    assert_eq!(std_messages("import \"operators\" take Adding; object N does Adding<N, int> { N(); plus(x is N) is int { 1; } } main() is int { let x = [+] [N()]; 0; }"),
        ["Cannot reduce @N with `+` because N + N produces int. A reduction requires the operator result to have the same type as the collection element."]);
    for op in ["-", ">"] {
        let found = std_messages(&format!("object N {{ N(); }} main() is int {{ let x = [{op}] [N()]; 0; }}"));
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].contains(if op == "-" { "Subtracting" } else { "Comparing" }), "{found:?}");
    }
}

#[test]
fn reduce_postfix_tap_parses() {
    let text = include_str!("../../../../t/op/metaop-reduce.ok");
    let source = SourceFile::new("metaop-reduce.ok", text).unwrap();
    syntax::parse(&source, &ParseOptions::default()).expect("#1571 TAP syntax");
}

// #1571: static checking only; the owner runs the TAP program.
#[test]
fn reduce_postfix_tap_checks() {
    use okkama_compiler::lowering::{self, LoadedModule, ModuleLoader, RootFile};
    struct TapStd;
    impl ModuleLoader for TapStd {
        fn load(&mut self, path: &str, importer: &str) -> Result<Option<LoadedModule>, String> {
            if path != "tap" { return Std.load(path, importer); }
            let source = SourceFile::new("tap.ok", include_str!("../../../../t/support/tap.ok")).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
            Ok(Some(LoadedModule { id: source.name().into(), source, program }))
        }
        fn resolve(&mut self, path: &str, importer: &str) -> Result<Option<String>, String> {
            if path == "tap" { Ok(Some("tap.ok".into())) } else { Std.resolve(path, importer) }
        }
    }
    let source = SourceFile::new("metaop-reduce.ok", include_str!("../../../../t/op/metaop-reduce.ok")).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let result = lowering::check_linked_files(&[RootFile { program: &program, source: &source }], &mut TapStd);
    match result {
        Ok(_) => {},
        Err(Ok(errors)) => panic!("{:?}", errors.iter().map(|e| &e.error.message).collect::<Vec<_>>()),
        Err(Err(error)) => panic!("{error}"),
    }
}

// #1570: reuse explicit functional typing, including typed empty sources.
#[test]
fn element_shorthand_types_and_scopes() {
    for body in [
        "[1, 2].filter($ > 0).map($ * $).size();",
        "(1..4).filter($ > 1).map($.string()).size();",
        "let xs is @int = []; let ys is @string = xs.map($.string()); ys.size();",
        "let k = 2; [1].map($ + k).size();",
        "[1].map((() is int { $; })()).size();",
        "[1].map([2].reduce($) -> sum, x { sum + x; })[0];",
        "[true, false].filter($&&true).size();",
        "[[1]].map($.filter($ > 0)).size();",
        "[[1]].map() -> xs { xs.filter($ > 0); }.size();",
        "[[1]].map($.map() -> x { x + 1; }).size();",
        "let element = 2; let _element = 3; [1].map($ + element + _element).size();",
        "let values is %string:int = [\"a\": 1]; values.map() -> key, value { value; }.size();",

        "let _name = 1; match _name { case _: 0; }",
    ] {
        assert_eq!(messages(&format!("main() is int {{ {body} }}")), Vec::<String>::new(), "{body}");
    }
    assert_eq!(messages("main() is int { [1].filter($ + 1).size(); }"), ["Filter predicate must be bool, got int"]);
    assert!(messages("main() is int { $; 0; }")[0].starts_with("Unbound `$`"));
    for op in ["any", "all", "find", "reduce"] {
        let source = format!("main() is int {{ [1].{op}($ > 0); 0; }}");
        assert!(messages(&source)[0].contains("only for filter and map"));
    }
    for call in ["[1].map($, 2)", "[1].filter(value: $)", "[1].map($...)"] {
        assert!(messages(&format!("main() is int {{ {call}; 0; }}"))[0].contains("exactly one positional expression"));
    }
    assert!(messages("main() is int { [1].map([2].map($)); 0; }")[0].contains("must use its own `$`"));
}

#[test]
fn element_shorthand_diagnostics_have_source_spans() {
    for (body, offending, message) in [
        ("$; 0;", "$", "Unbound `$`"),
        ("[1].filter($ + 1); 0;", "$ + 1", "Filter predicate must be bool, got int"),
        ("[1].map($, 2); 0;", "$", "exactly one positional expression"),
        ("[1].map([2].map($)); 0;", "$", "must use its own `$`"),
        ("[1].any($ > 0); 0;", "$", "users.any() -> user { user.active(); }"),
        ("let xs is %string:int = [\"a\": 1]; xs.map($); 0;", "$", "typed maps require an explicit block"),
        ("let xs is %string:int = [\"a\": 1]; xs.filter($ > 0); 0;", "$", "typed maps require an explicit block"),
    ] {
        let text = format!("module app v1.0.0; main() is int {{ {body} }}");
        let found = errors(&text);
        assert!(found[0].message.contains(message), "{found:?}");
        assert_eq!(&text[found[0].span.range()], offending);
    }
    assert!(messages("main() is int { let xs is @int = []; xs.map($.missing()); 0; }")[0].contains("missing"));
    assert!(messages("enum E is Error = (bad(value is int)); main() is int { try { throw E.bad(1); } catch E.bad(_) { 0; } }").is_empty());
    assert!(messages("object Calls { Calls(); map(x is int) is int { x; } filter(x is int) is int { x; } } main() is int { Calls().map(2) + Calls().filter(3); }").is_empty());
}

// #1570: compare complete typed bodies after removing source positions and binding spellings.
#[test]
fn element_shorthand_thir_equivalence() {
    fn typed(body: &str) -> String {
        let text = format!("module app v1.0.0; main() is int {{ {body} }}");
        let source = SourceFile::new("test.ok", text).unwrap();
        let program = syntax::parse(&source, &Default::default()).unwrap();
        let module = SourceModule { path: "app".into(), program: &program, imports: vec![], source: Some(&source), replaces_std: false };
        let mut analysis = analysis::analyze(vec![module]).unwrap();
        for body in &mut analysis.bodies {
            for local in &mut body.locals { local.name.clear(); }
        }
        let mut dump = format!("{:?}", analysis.bodies);
        while let Some(start) = dump.find("Span {") {
            let end = start + dump[start..].find('}').unwrap() + 1;
            dump.replace_range(start..end, "<span>");
        }
        dump
    }
    for (short, full) in [
        ("[1].map($ * $).size();", "[1].map() -> x { x * x; }.size();"),
        ("[1].filter($ > 0).map($.string()).size();", "[1].filter() -> x { x > 0; }.map() -> x { x.string(); }.size();"),
        ("[[1]].map($.filter($ > 0)).size();", "[[1]].map() -> xs { xs.filter() -> x { x > 0; }; }.size();"),
        ("let xs = [1, 2]; (xs...).map($ * 2).size();", "let xs = [1, 2]; (xs...).map() -> x { x * 2; }.size();"),
        ("let xs = [1, 2]; (xs...).filter($ > 1).size();", "let xs = [1, 2]; (xs...).filter() -> x { x > 1; }.size();"),
    ] { assert_eq!(typed(short), typed(full), "{short}"); }
}

#[test]
fn element_shorthand_ordinary_nested_same_named_actions() {
    let unbound = messages("object Calls { Calls(); map(x is int) is int { x; } } main() is int { Calls().map($); }");
    assert!(unbound[0].starts_with("Unbound `$`"), "{unbound:?}");
    assert!(messages("object Calls { Calls(); map(x is int) is int { x; } any(x is int) is int { x; } } main() is int { [1].map(Calls().map($) + Calls().any($)).size(); }").is_empty());
}

// #1570: unpacked arrays and variadic bindings share explicit source handling.
#[test]
fn element_shorthand_unpacked_sources() {
    for operation in ["map", "filter"] {
        let body = if operation == "map" { "$ * 2" } else { "$ > 0" };
        let explicit = body.replace('$', "x");
        for call in [
            format!("(xs...).{operation}({body}).size()"),
            format!("(xs...).{operation}() -> x {{ {explicit}; }}.size()"),
        ] {
            for source in [
                format!("main() is int {{ let xs = [1, 2]; {call}; }}"),
                format!("object Counts {{ Counts(); count(xs is ...int) is int {{ {call}; }} }} main() is int {{ Counts().count(1, 2); }}"),
            ] {
                assert!(messages(&source).is_empty(), "{source}: {:?}", messages(&source));
            }
        }
    }
}

// #1599: selection result types, including empty and nested arrays.
#[test]
fn array_selection_types() {
    for expr in ["xs[..]", "xs[..3]", "xs[..=2]", "xs[2..]", "xs[2..3]", "xs[2..=2]", "xs[2..2]", "xs[0, #]", "xs[#, # - 1, # - 2]", "xs[1..#]", "xs[1..=#]", "xs[# - 2..]", "xs[0..2, # - 1..]", "xs[2..8, 10, 12..20, 23..=31, 34]", "xs[0, 0, 1]", "xs[0..3, 2..4]"] {
        let found = messages(&format!("main() is int {{ let xs = [10, 20, 30, 40, 50]; let selected is @int = {expr}; 0; }}"));
        assert!(found.is_empty(), "{expr}: {found:?}");
    }
    for body in [
        "let xs is @int = []; let a is @int = xs[..]; let b is @int = xs[0..0]; let n is int = xs[#] else 0;",
        "let m = [[1], [2, 3]]; let a is int = m[#][#]; let b is @@int = m[0, 1];",
        "let xs = [1, 2]; let indices = [0, 1]; let a is int = xs[indices[#]];",
        "let xs = [1]; let a is @int = xs[0, 100] else [];",
        "let xs = [1]; let a is @int = xs[0..8] else panic \"bounds\";",
        "let m = [true: 1]; let n is int = m[1 < 2];",
    ] {
        let found = messages(&format!("main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

#[test]
fn array_selection_diagnostics() {
    for (expr, diagnostic) in [
        ("\"abc\"[..]", "Array selections require an array; use text.slice(a, b) or text.characters() for strings."),
        ("[1: 2][0, 1]", "Array selections require a typed array receiver."),
        ("[][..]", "Array selections require a typed array receiver."),
        ("[1][true, 0]", "Array selection bound must be int, got bool"),
        ("[1][0..1.0]", "Array selection bound must be int, got float"),
        ("[1][byte(0), 0]", "Array selection bound must be int, got byte"),
        ("[1][0, \"x\"]", "Array selection bound must be int, got string"),
        ("\"abc\"[0]", "Strings cannot be subscripted; use text.slice(a, b) or text.characters()."),
        ("[1: 2][#]", "`#` requires an array subscript receiver."),
    ] {
        assert_eq!(messages(&format!("main() is int {{ let x = {expr}; 0; }}")), [diagnostic], "{expr}");
    }
    let text = "module app v1.0.0; main() is int { let xs = [1]; let x = xs[true, 0]; 0; }";
    let errors = errors(text);
    assert_eq!(&text[errors[0].span.start as usize..errors[0].span.end as usize], "true");
    assert!(!messages("main() is int { let a is @int = [1][0, 1] else 0; 0; }").is_empty());
}

// #1571: static checking only; the owner runs the TAP program.
#[test]
fn array_selection_tap_checks() {
    use okkama_compiler::lowering::{self, LoadedModule, ModuleLoader, RootFile};
    struct TapStd;
    impl ModuleLoader for TapStd {
        fn load(&mut self, path: &str, importer: &str) -> Result<Option<LoadedModule>, String> {
            if path != "tap" { return Std.load(path, importer); }
            let source = SourceFile::new("tap.ok", include_str!("../../../../t/support/tap.ok")).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
            Ok(Some(LoadedModule { id: source.name().into(), source, program }))
        }
        fn resolve(&mut self, path: &str, importer: &str) -> Result<Option<String>, String> {
            if path == "tap" { Ok(Some("tap.ok".into())) } else { Std.resolve(path, importer) }
        }
    }
    let source = SourceFile::new("array-selection.ok", include_str!("../../../../t/op/array-selection.ok")).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let result = lowering::check_linked_files(&[RootFile { program: &program, source: &source }], &mut TapStd);
    match result {
        Ok(_) => {},
        Err(Ok(errors)) => panic!("{:?}", errors.iter().map(|e| &e.error.message).collect::<Vec<_>>()),
        Err(Err(error)) => panic!("{error}"),
    }
}


fn array_selection_ir(text: &str) -> okkama_compiler::ir::Module {
    array_selection_ir_with_passes(text, "all")
}

fn array_selection_ir_with_passes(text: &str, passes: &str) -> okkama_compiler::ir::Module {
    let source = SourceFile::new("selection.ok", text).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let module = okkama_compiler::lowering::with_passes(passes, || okkama_compiler::lowering::lower_program(&program)).unwrap();
    okkama_compiler::ir::verify(&module).unwrap();
    let artifact = okkama_compiler::codegen::generate(&module, okkama_compiler::codegen::Backend::Sparrow,
        &okkama_compiler::codegen::Options { artifact_name: "selection".into() }).unwrap();
    okkama_sparrow::decode(artifact.main()).unwrap();
    module
}

#[test]
fn array_selection_ir_builder_and_slice() {
    // #1599: no concatenation, materialized index array or per-span slice.
    use okkama_compiler::ir::InstKind;
    let declarations = "module app v1.0.0; object Pick { Pick(); gather(xs is @int) is @int { xs[0..2, # - 1.., 0, 0] else []; } } main() is int { Pick().gather([0..10]).size(); }";
    let module = array_selection_ir(declarations);
    let function = module.functions.iter().find(|f| f.symbol == "Pick.gather").unwrap();
    let kinds: Vec<_> = function.blocks.iter().flat_map(|b| &b.insts).map(|i| &i.kind).collect();
    assert_eq!(kinds.iter().filter(|i| matches!(i, InstKind::BuilderNew)).count(), 1);
    assert_eq!(kinds.iter().filter(|i| matches!(i, InstKind::BuilderFinish(_))).count(), 1);
    assert!(!kinds.iter().any(|i| matches!(i, InstKind::ArraySlice { .. } | InstKind::ArrayConcat { .. })));
    let single = array_selection_ir("module app v1.0.0; object Pick { Pick(); gather(xs is @int) is @int { xs[1..=#] else []; } } main() is int { Pick().gather([0..10]).size(); }");
    assert!(single.to_string().contains("array.slice"));
}

#[test]
fn array_selection_ir_ownership_and_failures() {
    // #1599: checked ownership and SPB generation, without running Okkama binaries.
    for body in [
        "let a = [Res(n: 1), Res(n: 2)][0, 0, 1]; a[1].read();",
        "let a = [Res(n: 1), Res(n: 2)][0..2]; a[1].read();",
        "let a = [Res(n: 1), Res(n: 2)][0, 9] else [Res(n: 3)]; a[0].read();",
        "let a = [Res(n: 1)][9, 0] else panic \"bounds\"; a[0].read();",
        "let a = [Res(n: 1)][0, 9]; a[0].read();",
        "let a = [Res(n: 1)][0, self.fail()] else []; a.size();",
    ] {
        array_selection_ir(&format!("module app v1.0.0; enum Stop is Error = (now); object Res {{ has n is int; Res(:n); read() is int {{ n; }} destroy {{ confirm n > 0; }} }} object Run {{ Run(); fail() is int {{ throw Stop.now; }} go() is int {{ {body} }} }} main() is int {{ Run().go(); }}"));
    }
}

#[test]
fn array_selection_ir_scalar_fast_path() {
    // #1599: a hidden binding must not add runtime instructions to scalar access.
    let module = array_selection_ir("module app v1.0.0; object Pick { Pick(); one(xs is @int, i is int) is int { xs[i]; } } main() is int { Pick().one([1, 2], 0); }");
    let function = module.functions.iter().find(|f| f.symbol == "Pick.one").unwrap();
    use okkama_compiler::ir::InstKind;
    let kinds: Vec<_> = function.blocks.iter().flat_map(|b| &b.insts).map(|i| &i.kind).collect();
    assert_eq!(kinds.iter().filter(|i| matches!(i, InstKind::ArrayGet { .. })).count(), 1);
    assert!(!kinds.iter().any(|i| matches!(i, InstKind::ArrayLen(_) | InstKind::BuilderNew)));
}

#[test]
fn array_selection_ir_many_selectors() {
    // #1599: size of the generated selection is linear in its number of spans.
    use okkama_compiler::ir::InstKind;
    let mut sizes = Vec::new();
    for count in [16, 64, 128] {
        let selectors = vec!["0..2"; count].join(", ");
        let module = array_selection_ir(&format!("module app v1.0.0; object Pick {{ Pick(); gather(xs is @int) is @int {{ xs[{selectors}] else []; }} }} main() is int {{ Pick().gather([0..10000]).size(); }}"));
        let function = module.functions.iter().find(|f| f.symbol == "Pick.gather").unwrap();
        let kinds: Vec<_> = function.blocks.iter().flat_map(|b| &b.insts).map(|i| &i.kind).collect();
        assert_eq!(kinds.iter().filter(|i| matches!(i, InstKind::BuilderNew)).count(), 1);
        assert!(!kinds.iter().any(|i| matches!(i, InstKind::ArraySlice { .. } | InstKind::ArrayConcat { .. })));
        sizes.push(kinds.len());
        eprintln!("#1599: {count} spans: {} IR instructions, one builder", kinds.len());
    }
    assert!(sizes[1] < sizes[0] * 5 && sizes[2] < sizes[1] * 3, "{sizes:?}");
}

#[test]
fn array_selection_void_fallback_rejected() {
    for selection in ["[9, 0]", "[1..9]"] {
        let source = format!("main() is int {{ let bad = [1]{selection} else (() is void {{}})(); bad.size(); }}");
        assert_eq!(messages(&source), ["Expression does not produce a value"]);
    }
}

#[test]
fn array_selection_closure_last_index() {
    for body in [
        "xs[(() is int { #; })()];",
        "xs[(() is int { let saved = () is int { #; }; saved(); })()];",
        "xs[(() is int { let saved = () is int { #; }; let ys = [0]; ys[0] + saved(); })()];",
        "xs[(() is int { let ys = [0, 1]; ys[(() is int { #; })()] + # - 1; })()];",
        "xs[0, (() is int { #; })()].size();",
    ] {
        let source = format!("main() is int {{ let xs = [10, 20, 30]; {body} }}");
        assert!(messages(&source).is_empty(), "{source}: {:?}", messages(&source));
        array_selection_ir(&format!("module app v1.0.0; {source}"));
    }
}

#[test]
fn array_selection_ir_actual_bounds_failure() {
    let module = array_selection_ir("module app v1.0.0; main() is int { let xs = [10, 20]; xs[0, 100].size(); }");
    let ir = module.to_string();
    assert!(!ir.contains("-1"), "fabricated failure index: {ir}");
    let index = ir.lines().find(|line| line.ends_with(" = const 100")).unwrap()
        .trim().split(':').next().unwrap();
    assert!(ir.lines().any(|line| line.contains("array.get ") && line.ends_with(&format!(", {index}"))), "actual failed index must reach checked access: {ir}");
    for range in ["1..100", "1..=100", "2..1", "-2..1", "0..=9223372036854775807"] {
        let module = array_selection_ir(&format!("module app v1.0.0; main() is int {{ let xs = [10, 20]; xs[{range}].size(); }}"));
        let ir = module.to_string();
        assert!(ir.contains("Array selection out of bounds: range "), "missing range diagnostic: {ir}");
    }
}

#[test]
fn array_selection_ir_bounds_evaluated_once() {
    for selectors in ["self.bound(0), self.bound(100), self.bound(1)", "self.bound(1)..self.bound(100)", "self.bound(1)..=self.bound(100)"] {
        let module = array_selection_ir_with_passes(&format!("module app v1.0.0; object Pick {{ Pick(); bound(n is int) is int {{ n; }} go(xs is @int) is int {{ xs[{selectors}].size(); }} }} main() is int {{ Pick().go([10, 20]); }}"), "none");
        let expected = if selectors.contains(',') { 3 } else { 2 };
        // Each source bound has one call site, shared by validation and diagnostics.
        let printed = module.to_string();
        let calls = printed.lines().filter(|line| line.contains("call @Pick.bound")).count();
        assert_eq!(calls, expected, "{printed}");
    }
}

// Structural array patterns (#1601).
#[test]
fn array_patterns_bind_and_compose() {
    for text in [
        "object A { A(); f(xs is @byte) is int { match xs { case [byte(0), byte(1)..=byte(9)]: 1; else { 0; } } } }",
        "object A { A(); f(xs is @int) is int { match xs { case []: 0; case [x]: x; case [x, middle..., y]: x + y + middle.size(); } } }",
        "object A { A(); f(xs is @int) is int { let x = 99; match xs { case [x]: x; else { 0; } } } }",
        "enum E = (data(xs is @int)); object A { A(); f(e is E) is int { match e { case E.data([x, _...]): x; else { 0; } } } }",
        "enum E = (data(x is int)); object A { A(); f(xs is @E) is int { match xs { case [E.data(x)]: x; else { 0; } } } }",
        "object A { A(); f(xs is @@int) is int { match xs { case [[x], [y]]: x + y; else { 0; } } } }",
        "object A { A(); f(xs is @int) is int { let expected = [1, 2]; match xs { case expected: 1; case _ if xs == [2, 3]: 2; else { 0; } } } }",
        "object A { A(); f(xs is @int) is int { match xs { case [tail..., x] if x > 0: tail.size(); else { 0; } } } }",
    ] { assert_eq!(messages(text), Vec::<String>::new(), "{text}"); }
}

#[test]
fn array_patterns_diagnostics() {
    for (pattern, expected) in [
        ("[x, x]", "already"),
        ("[1 + 2]", "Computed elements are not structural array patterns"),
        ("[\"x\"]", "cannot match"),
    ] {
        let found = messages(&format!("object A {{ A(); f(xs is @int) is int {{ match xs {{ case {pattern}: 1; else {{ 0; }} }} }} }}"));
        assert!(found.iter().any(|m| m.contains(expected)), "{found:?}");
    }
    let found = messages("object A { A(); f(xs is @int) is int { match xs { case [1]: 1; } } }");
    assert!(found.iter().any(|m| m.contains("Non-exhaustive")), "{found:?}");
    let found = messages("object A { A(); f(xs is @int) is int { match xs { case [_...]: 1; case []: 2; } } }");
    assert!(found.iter().any(|m| m.contains("Unreachable pattern []")), "{found:?}");
}

#[test]
fn array_patterns_coverage_scope_and_types() {
    // #1601: lengths alone cannot cover failing element tests.
    for arms in [
        "case []: 0; case [true, _...]: 1;",
        "case [_...] if true: 0;",
        "case [true, _...]: 0; case [_..., false]: 1;",
    ] {
        let found = messages(&format!("object A {{ A(); f(xs is @bool) is int {{ match xs {{ {arms} }} }} }}"));
        assert!(found.iter().any(|m| m.contains("Non-exhaustive")), "{found:?}");
    }
    for arms in [
        "case []: 0; case [true, _...]: 1; case [false, _...]: 2;",
        "case []: 0; case [_, _...]: 1;",
        "case [_...]: 0;",
    ] {
        let found = messages(&format!("object A {{ A(); f(xs is @bool) is int {{ match xs {{ {arms} }} }} }}"));
        assert!(found.is_empty(), "{found:?}");
    }
    for (subject, pattern, expected) in [
        ("1", "[x]", "An array pattern matches an array"),
        ("[1]", "[1, 2]", ""),
        ("[1]", "[x]", ""),
    ] {
        let found = messages(&format!("object A {{ A(); f() is int {{ match {subject} {{ case {pattern}: 0; else {{ 1; }} }} }} }}"));
        if expected.is_empty() { assert!(found.is_empty(), "{found:?}"); }
        else { assert!(found.iter().any(|m| m.contains(expected)), "{found:?}"); }
    }
    let found = messages("object A { A(); f(xs is @int) is int { match xs { case [x]: x; else { 0; } }; x; } }");
    assert!(found.iter().any(|m| m.contains("Undefined variable \"x\"")), "{found:?}");
    let found = messages("object A { A(); f(xs is @int) is int { match xs { case [1, _...]: 1; case [1, _, _...]: 2; else { 0; } } } }");
    assert!(found.iter().any(|m| m.contains("Unreachable pattern")), "{found:?}");
}

#[test]
fn array_patterns_alternatives_reject_bindings() {
    for (ty, pattern, body) in [
        ("@int", "[x], []", "x"),
        ("@int", "[], [x]", "x"),
        ("@int", "[tail..., 1], []", "tail.size()"),
        ("@int", "[], [1, tail...]", "tail.size()"),
        ("@int", "[1, tail..., 2], []", "tail.size()"),
        ("@int", "[tail...], [1]", "tail.size()"),
        ("@int", "[x], [] if x > 0", "x"),
        ("@@int", "[[x]], []", "x"),
        ("@Maybe<int>", "[Maybe.some(x)], []", "x"),
    ] {
        let found = messages(&format!("main() is int {{ let xs is {ty} = []; match xs {{ case {pattern}: {body}; else {{ 0; }} }}; }}"));
        assert!(found.iter().any(|m| m == "Array binding patterns require a separate case arm"), "{pattern}: {found:?}");
    }
    for pattern in ["[1], []", "[_, _, _...], []"] {
        let found = messages(&format!("main() is int {{ let xs is @int = []; match xs {{ case {pattern}: 1; else {{ 0; }} }}; }}"));
        assert!(found.is_empty(), "{pattern}: {found:?}");
    }
}

#[test]
fn array_patterns_computed_calls_keep_literal_arguments() {
    for (subject, argument) in [("1", "[1 if true]"), ("2", "[left..., right...]")] {
        let found = messages(&format!("object A {{ A(); count(xs is @int) is int {{ xs.size(); }} f() is int {{ let left = [1]; let right = [2]; match {subject} {{ case self.count({argument}): 7; else {{ 0; }} }}; }} }} main() is int {{ A().f(); }}"));
        assert!(found.is_empty(), "{argument}: {found:?}");
    }
}


/// #1568: diagnostics use the existing equality rules and precise membership errors.
#[test]
fn membership_builtin_diagnostics() {
    for (body, expected) in [
        ("1 in \"123\"", "`in` does not look into a string; for a part of it, write text.contains(part)"),
        ("true in 1..5", "A range holds ints, and the value before `in` is bool"),
        ("1 in 2", "Type int does not support membership testing. Implement `Membership<int>` to use `1 in 2`"),
        ("true in [1]", "Array element must be bool, got int"),
        ("1 in [\"key\": 2]", "Cannot compare int and string"),
        ("1 in true..5", "Range start must be int, got bool"),
        ("1 in 0..false", "Range end must be int, got bool"),
    ] {
        let found = messages(&format!("main() is int {{ let found = {body}; 0; }}"));
        assert_eq!(found, [expected], "{body}");
    }
    assert_eq!(messages("main() is int { let xs = [1]; let b = true in xs; 0; }"),
        ["Cannot compare bool and int"]);
    assert_eq!(messages("role R { n() is int; } object Check { Check(); check(r is R, xs is @R) is bool { r in xs; } } main() is int { 0; }"),
        ["Cannot compare R and R: R is a role"]);
}

/// #1568: empty arrays and contextual array elements take the value's type.
#[test]
fn membership_array_inference() {
    for body in [
        "let xs is @int = []; let found is bool = 42 in xs;",
        "let found is bool = 42 in [];",
        "let found is bool = 42 in [1, 2];",
        "let found is bool = Maybe<int>.some(1) in [Maybe.some(1), Maybe.none];",
        "let in = 3; let found is bool = in in [3];",
    ] {
        let found = messages(&format!("main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{body}: {found:?}");
    }
}

/// #1568: nominal contracts, exact value types and Set references.
#[test]
fn membership_role_diagnostics() {
    let plain = "object Plain { Plain(); membership(value is int) is bool { true; } }";
    assert_eq!(messages(&format!("{plain} main() is int {{ let b = 1 in Plain(); 0; }}")),
        ["Type Plain does not support membership testing. Implement `Membership<int>` to use `1 in Plain()`"]);
    let decls = "import \"operators\" take Membership; object Domain does Membership<int> { Domain(); membership(value is int) is bool { true; } }";
    assert_eq!(std_messages(&format!("{decls} main() is int {{ let b = true in Domain(); 0; }}")),
        ["`in` on Domain takes a value of exactly the type its Membership<int> declares, and true is bool; a value is not converted"]);
    assert_eq!(std_messages("import \"collections/set\" take Set, KeyedSet; main() is int { let s is Set<int> = KeyedSet(values: [1]); let b = 1 in s; 0; }"),
        ["A Set<T> reference does not do Membership: write s.membership(1), or hold the set as Membership<int>"]);
    for body in ["let b is bool = 1 in Domain();", "let d is Membership<int> = Domain(); let b is bool = 1 in d;"] {
        let found = std_messages(&format!("{decls} main() is int {{ {body} 0; }}"));
        assert!(found.is_empty(), "{found:?}");
    }
}

/// #1568: iteration alone is not membership; role operands are never implicitly wrapped.
#[test]
fn membership_requires_an_explicit_exact_contract() {
    let found = std_messages("import \"collections/iteration\" take Iterating, Cursor; object Walk does Iterating<int> { Walk(); cursor() is Cursor<int> { [1].cursor(); } } main() is int { let b = 1 in Walk(); 0; }");
    assert_eq!(found, ["Type Walk does not support membership testing. Implement `Membership<int>` to use `1 in Walk()`"]);
    let decls = "import \"operators\" take Membership; role R { n() is int; } object V does R { V(); n() is int { 1; } } object Domain does Membership<R> { Domain(); membership(value is R) is bool { true; } }";
    assert_eq!(std_messages(&format!("{decls} main() is int {{ let b = V() in Domain(); 0; }}")),
        ["`in` on Domain takes a value of exactly the type its Membership<R> declares, and V() is V; a value is not converted"]);
    let valid = format!("{decls} object Test<T: Membership<int>> {{ has provider is T; Test(:provider); accepts(n is int) is bool {{ n in provider; }} }} main() is int {{ let r is R = V(); let b is bool = r in Domain(); 0; }}");
    assert!(std_messages(&valid).is_empty());
}

/// #1568: check and lower the TAP fixture without executing it or any backend.
#[test]
fn membership_tap_fixture_checks_and_lowers() {
    use okkama_compiler::lowering::{self, LoadedModule, ModuleLoader, RootFile};
    struct FixtureStd;
    impl ModuleLoader for FixtureStd {
        fn load(&mut self, path: &str, importer: &str) -> Result<Option<LoadedModule>, String> {
            if path != "tap" { return Std.load(path, importer); }
            let source = SourceFile::new("tap.ok", include_str!("../../../../t/support/tap.ok")).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
            Ok(Some(LoadedModule { id: "tap.ok".into(), source, program }))
        }
        fn resolve(&mut self, path: &str, importer: &str) -> Result<Option<String>, String> {
            if path == "tap" { Ok(Some("tap.ok".into())) } else { Std.resolve(path, importer) }
        }
    }
    let fixture = include_str!("../../../../t/op/membership.ok");
    let source = SourceFile::new("membership.ok", fixture).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    if let Err(result) = lowering::check_linked_files(&[RootFile { program: &program, source: &source }], &mut FixtureStd) {
        match result {
            Ok(errors) => panic!("{:?}", errors.iter().map(|error| &error.error.message).collect::<Vec<_>>()),
            Err(error) => panic!("{error}"),
        }
    }
    let module = lowering::lower_linked(&program, source.name(), &mut FixtureStd).unwrap();
    okkama_compiler::ir::verify(&module).expect("membership fixture IR verifies");
    assert_eq!(fixture.matches("t = t.is(").count(), 51, "TAP plan (#1568)");
}

/// #1568 review: array element context reaches an untyped constructor on the left.
#[test]
fn membership_review_left_constructor_context() {
    let found = messages("main() is int { let xs is @Maybe<int> = [Maybe.none]; let a = xs.contains(Maybe.none); let b is bool = Maybe.none in xs; let c is bool = Maybe.none in [Maybe<int>.none]; 0; }");
    assert!(found.is_empty(), "{found:?}");
}

/// #1568 review: built-in membership is constant, including nested operators.
#[test]
fn membership_review_constants() {
    let found = messages(r#"
        const XS = [1, 2];
        const KEYS = ["one": 1];
        const LOW = 1;
        const ARRAY = 2 in XS;
        const LITERAL = 2 in [1, 2];
        const EMPTY = 1 in [];
        const MAP = "one" in KEYS;
        const RANGE = 2 in LOW..=2;
        const EXCLUDED = 2 in LOW..2;
        const NESTED = (2 in XS) in [true];
        main() is int { if ARRAY && LITERAL && !EMPTY && MAP && RANGE && !EXCLUDED && NESTED { 0; } else { 1; } }
    "#);
    assert!(found.is_empty(), "{found:?}");
    let reversed = messages("const BAD = 2 in 3..1; main() is int { 0; }");
    assert!(reversed.iter().any(|s| s.contains("Range start must be less than or equal to range end")), "{reversed:?}");
    let action = messages("object Probe { Probe(); value() is int { 1; } } const BAD = 1 in [Probe().value()]; main() is int { 0; }");
    assert!(action.iter().any(|s| s.contains("calls an action or a constructor")), "{action:?}");
    let custom = std_messages("import \"operators\" take Membership; object Domain does Membership<int> { Domain(); membership(value is int) is bool { true; } } const BAD = 1 in Domain(); main() is int { 0; }");
    assert!(custom.iter().any(|s| s.contains("cannot be computed by the compiler")), "{custom:?}");
}

#[test]
fn membership_review_panic_left() {
    for collection in ["0..10", "[1]", "[1: true]", "0", "\"text\""] {
        let found = messages(&format!("main() is int {{ let found = (panic \"stop\") in {collection}; 0; }}"));
        assert!(found.is_empty(), "{collection}: {found:?}");
    }
}

#[test]
fn membership_review_panic_right() {
    let found = messages("main() is int { let found = 1 in (panic \"stop\"); 0; }");
    assert!(found.is_empty(), "{found:?}");
}

// #1795: an omitted constructor exposes all fields by name, including defaulted ones.
#[test]
fn automatic_constructor_binds_named_fields_and_infers_generic_arguments() {
    let found = messages(r#"
        object Marker {}
        object Box<T> {
            has value is T;
            has active = true;
            get() is T { value; }
        }
        object Count { has n is int = 0; }
        main() is int {
            let marker = Marker();
            let zero = Count();
            let first is int = Box(value: 2).get();
            let second = Box(active: false, value: "abc");
            first + second.get().length();
        }"#);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn automatic_constructor_checks_the_call() {
    for (args, expected) in [
        ("1", "takes named arguments only"),
        ("", "No constructor"),
        ("other: 1", "No constructor"),
        ("x: 1, x: 2", "Duplicate argument"),
        ("x: 1, active: 2", "bool"),
    ] {
        let found = messages(&format!(
            "object Point {{ has x is int; has active is bool = true; }}
             main() is int {{ let p = Point({args}); 0; }}"
        ));
        assert!(found.iter().any(|message| message.contains(expected)), "{args}: {found:?}");
    }
}

#[test]
fn automatic_constructor_never_bypasses_an_explicit_constructor() {
    for (ctor, args) in [
        ("Money(value is int) { confirm value >= 0; amount = value; }", "amount: -1"),
        ("Money(:amount);", "amount: 1, internal: false"),
    ] {
        let found = messages(&format!(
            "object Money {{ has amount is int; has internal is bool = true; {ctor} }}
             main() is int {{ let money = Money({args}); 0; }}"
        ));
        assert!(found.iter().any(|message| message.contains("No constructor")), "{args}: {found:?}");
    }
}

#[test]
fn automatic_constructor_exposes_input_types_but_an_explicit_list_can_hide_defaults() {
    let object = "hidden enum Secret = (a, b); object Token { has id is int; has key = Secret.a;";
    assert_eq!(
        messages(&format!("{object} }}")),
        [r#"Constructor of public object "Token" exposes hidden type "Secret""#]
    );
    assert!(messages(&format!("{object} Token(:id); }}")).is_empty());
}

#[test]
fn successor_self_alias() {
    for program in [
        "hidden object Box<T> { has item is T; Box(:item); replace(v is T) is ^Self { ^item = v; } }",
        "role Changed { change() is ^Changed; } object C does Changed { C(); change() is ^Self {} }",
        "object Self { Self(); } object C { C(); copy() is ^Self {} original() is Self { Self(); } }",
        "role Self { copy() is ^Self; } object C does Self { C(); copy() is ^C {} }",
    ] {
        assert_eq!(messages(program), Vec::<String>::new(), "{program}");
    }
    assert_eq!(messages("role R { copy() is ^Self; }"), ["Type \"Self\" is not declared"]);
    assert_eq!(messages("object C { C(); copy() is ^Self {} } main() is int { C().copy(); 0; }"),
        ["Successor action result must be used"]);
}

#[test]
fn compound_successor_checks() {
    let errors_for = |result: &str, body: &str| {
        messages(&format!("object C {{ has n is int = 4; C(); change() is {result} {{ {body} }} }}"))
    };
    for (short, long) in [("^n += 2;", "^n = n + 2;"), ("^n -= 1;", "^n = n - 1;"),
        ("^n *= 2 if true;", "^n = n * 2 if true;"), ("^n += false;", "^n = n + false;")] {
        let errors = errors_for("^C", short);
        assert_eq!(errors, errors_for("^C", long));
        assert_eq!(errors.is_empty(), !short.contains("false"));
    }
    assert_eq!(errors_for("void", "^n += 1;"), ["`^field = value` is allowed only in successor actions"]);
    assert_eq!(errors_for("^C", "^missing += 1;"), errors_for("^C", "^missing = 1;"));
}

#[test]
fn grouped_delegation_checks_each_signature() {
    let wrapper = |members: &str| messages(&format!("object T {{ T(); f(x is int) is int {{ x; }} f() is int {{ 0; }} async g() is void {{}} extra() is int {{ 2; }} }} object W {{ has a, b is T; W(:a, :b); {members} }}"));
    assert!(wrapper("by a { f(x is int = 5) is int; async g() is void; } by b { hidden f() is int; } by() is int { 1; }").is_empty());
    for (members, expected) in [
        ("by unknown { f() is int; }", "direct field"),
        ("by a { f() is int; f() is int; }", "conflicting overloads"),
        ("by a { f() is int; } f() is int by b;", "conflicting overloads"),
        ("by a { f() is int; g() is void; }", "signature mismatch"),
        ("by a { missing() is int; }", "no action with this name"),
        ("by a { f() is ^W; }", "Successor actions cannot delegate"),
        ("by a { f() is int; } test_extra() is int { self.extra(); }", "extra"),
    ] {
        let errors = wrapper(members);
        assert!(errors.iter().any(|e| e.contains(expected)), "{members}: {errors:?}");
    }
}

const CAP_BINDINGS: &str = r#"
object Card<T> {
    has secret is T;
    Card(:secret);
    shows Public {
        id is T { secret; }
        name is string { "Ada"; }
    }
}
"#;

#[test]
fn cap_bindings_read_generic_fields_and_scope_only_the_local_names() {
    let program = format!(r#"{CAP_BINDINGS}
    main() is int {{
        let card = Card(secret: 3)::Public;
        let (:id as left, :name) = card;
        let (:id as right) = Card(secret: "abc")::Public;
        let id = 1;
        let total is int = left + id + name.length() + right.length();
        total;
    }}"#);
    assert_eq!(messages(&program), Vec::<String>::new());
}

#[test]
fn cap_bindings_require_a_cap_unique_fields_and_fresh_names() {
    for (statement, expected) in [
        ("let (:id) = owner;", "View bindings require an explicit view value"),
        ("let (:id) = 12;", "View bindings require an explicit view value"),
        ("let (:secret) = card;", "View has no computed field \"secret\""),
        ("let (:missing as other) = card;", "View has no computed field \"missing\""),
        ("let (:id, :id as other) = card;", "View field \"id\" is selected more than once"),
        ("let (:id as x, :name as x) = card;", "Variable \"x\" is already defined in this scope"),
        ("let (:id as card) = card;", "Variable \"card\" is already defined in this scope"),
        ("let (:id as key) = card; let x = id;", "Undefined variable \"id\""),
    ] {
        let program = format!("{CAP_BINDINGS} main() is int {{ let owner = Card(secret: 1); let card = owner::Public; {statement} 0; }}");
        assert_eq!(messages(&program), [expected], "{statement}");
    }
}

#[test]
fn interpolation_checks_each_spec_at_its_own_source_span() {
    for (field, marked, diagnostic) in [
        ("missing", "missing", "Undefined variable"),
        ("name:.2f", ".2f", "does not accept string"),
        ("true:04", "04", "does not accept bool"),
        ("1.0:x", "x", "does not accept float"),
        ("1:>0", ">0", "Invalid format specification"),
        ("1:^10001", "^10001", "Invalid format specification"),
        ("1:.101f", ".101f", "Invalid format specification"),
        ("1:.2q", ".2q", "Invalid format specification"),
        ("1:z", "z", "Invalid format specification"),
        ("[1]", "[1]", "Cannot interpolate"),
    ] {
        let source = format!("module app; main() is int {{ let name = \"abc\"; let s = `π {{{field}}}`; 0; }}");
        let found = errors(&source);
        assert_eq!(found.len(), 1, "{field}: {found:?}");
        assert!(found[0].message.contains(diagnostic), "{field}: {found:?}");
        let span = found[0].span;
        assert_eq!(&source[span.start as usize..span.end as usize], marked, "{field}");
    }
}

#[test]
fn interpolation_is_a_string_and_uses_the_same_text_conversion_as_variadic_calls() {
    let found = messages(r#"object Item {
        Item();
        string() is string { "item"; }
    }
    main() is int {
        let name = "ok";
        let s is string = `{name} {Item():^6} {true} {1 / 2:.1%} {`{1 + 1}`}`;
        s.length();
    }"#);
    assert!(found.is_empty(), "{found:?}");
}
