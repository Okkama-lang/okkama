#[path = "sparrow_support/mod.rs"]
mod support;
use okkama_compiler::{SourceFile, codegen, ir, lowering, syntax};

fn lower(body: &str) -> ir::Module {
    let source = SourceFile::new("failures.ok", format!("module app v1.0.0; object Worker {{ Worker(); fail(message is string) is int {{ panic message; }} }} main() is int {{ {body} }}")).unwrap();
    lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap())
        .unwrap()
}

#[test]
fn panic_preserves_computed_unicode_message_across_calls() {
    let module = lower("Worker().fail(\"ошибка: \" + \"42\");");

    support::assert_panic(&module, "ошибка: 42");
}

#[test]
fn untaken_panic_is_lazy_and_bytecode_message_must_be_a_string() {
    let module = lower("if false { Worker().fail(\"unused\"); } else { 42; }");

    support::assert_value(&module, "42");
    // Проверка SPB типизирована: не строка в `panic` отвергается до
    // исполнения (#16).
    let module = lower("panic \"stop\";");
    let mut invalid = codegen::sparrow::generate(&module).unwrap();
    let main = invalid.entry.unwrap().0 as usize;
    let load = invalid.functions[main]
        .code
        .iter_mut()
        .find(|inst| matches!(inst, okkama_sparrow::Instruction::Const { value: okkama_sparrow::Constant::Str(_), .. }))
        .unwrap();
    let okkama_sparrow::Instruction::Const { value, .. } = load else {
        unreachable!()
    };
    *value = okkama_sparrow::Constant::Bool(false);
    let error = invalid.verify().unwrap_err().to_string();
    assert!(error.contains("str cannot hold the bool result"), "{error}");
}

#[test]
fn unwind_runs_defer_in_reverse_order_and_keeps_primary_failure() {
    let module = lower(
        "defer Worker().fail(\"first\"); defer Worker().fail(\"second\"); Worker().fail(\"primary\");",
    );
    let error = support::report(&module);
    assert_eq!(
        error.to_string(),
        "Panic: primary\nSecondary cleanup failure:\n  Panic: second\nSecondary cleanup failure:\n  Panic: first"
    );
}

#[test]
fn program_errors_unwind_and_panic_bypasses_error_catches() {
    let module = lower("defer Worker().fail(\"cleanup\"); 7 % 0;");
    let error = support::report(&module);
    assert_eq!(
        error.to_string(),
        "RuntimeError: Modulo by zero\nSecondary cleanup failure:\n  Panic: cleanup"
    );
    let module = lower("try { Worker().fail(\"primary\"); } catch e is Error { 42; }");
    support::assert_panic(&module, "primary");

    let module = lower("try { 7 % 0; } catch e is Error { 42; }");
    support::assert_trap(&module, "Modulo by zero");

}

/// #1531: an operand that does not return ends the operator (an internal compiler error before): the operands before it
/// have run, those after it have not, for arithmetic, comparisons and concatenation alike.
#[test]
fn an_operand_that_panics_ends_the_operator() {
    for body in [
        "let a = 1 + panic \"x\"; a;",
        "let a = (panic \"x\") * 2; a;",
        "if 1 > panic \"x\" { 1; } else { 0; }",
        "confirm (panic \"x\") == 1; 0;",
        "let a = [1] + panic \"x\"; 0;",
        "let a = \"a\" + panic \"x\"; 0;",
        "let a = 1.5 - panic \"x\"; 0;",
        "confirm 1 > 0 && 1 > panic \"x\"; 0;",
        "1 + (panic \"x\") + Worker().fail(\"right\");",
    ] {
        support::assert_panic(&lower(body), "x");
    }
    support::assert_panic(&lower("Worker().fail(\"left\") + panic \"x\";"), "left");
}

/// A repeated variant key in a map literal is named as the source writes it, enum and case, never by the case's
/// internal layout object (`$variant_Reading_0.value`, #1463); a generic variant without its arguments.
#[test]
fn a_repeated_variant_key_names_its_enum_and_case() {
    for (literal, key) in [
        ("[Reading.value(1): \"a\", Reading.value(1): \"b\"]", "a Reading.value key"),
        ("[Reading.empty: \"a\", Reading.value(2): \"b\", Reading.empty: \"c\"]", "a Reading.empty key"),
        ("[Maybe.some(4): \"a\", Maybe.some(4): \"b\"]", "a Maybe.some key"),
    ] {
        let text = format!("module app v1.0.0; enum Reading = (empty, value(item is int)); main() is int {{ let m = {literal}; m.size(); }}");
        let source = SourceFile::new("keys.ok", text).unwrap();
        let module = lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap()).unwrap();
        let report = support::report(&module);
        assert!(report.starts_with(&format!("RuntimeError: Duplicate key in map literal: {key} (entry ")), "{report}");
        assert!(!report.contains('$'), "{report}");
    }
}

fn typed(body: &str) -> ir::Module {
    let source = SourceFile::new("typed.ok", format!("module app v1.0.0; enum Missing is Error = (code(value is int)); enum Denied is Error = (denied); object Sender {{ Sender(); fail() is int {{ throw Missing.code(42); }} }} main() is int {{ {body} }}")).unwrap();
    lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap())
        .unwrap()
}

#[test]
fn typed_failure_matches_nominal_catches_and_role_references() {
    for body in [
        "try { Sender().fail(); } catch e is Denied { 1; } catch e is Missing { if e.text() == \"Missing.code(42)\" { 42; } else { 2; } }",
        "let problem is Error = Missing.code(42); try { throw problem; 0; } catch e is Missing { 42; }",
        "try { throw Denied.denied; 0; } catch e is Error { 42; } catch e is Denied { 1; }",
        "try { try { throw Missing.code(42); 0; } catch e is Denied { 1; } } catch e is Missing { 42; }",
        "try { try { throw Missing.code(42); 0; } catch e is Missing { throw; 1; } } catch e is Missing { 42; }",
    ] {

        support::assert_value(&typed(body), "42");
    }
}

/// #1470: the embedder's structured report (`Uncaught::message`) cuts a long message as the printed one does: a
/// thrown error's `text()` and a panic's message, at `REPORT_TEXT_LIMIT` characters with the count of the rest; the
/// program's own `text()` is whole.
#[test]
fn a_long_message_is_cut_in_the_structured_and_the_printed_report() {
    use okkama_runtime_core::failure::REPORT_TEXT_LIMIT;
    let source = SourceFile::new("long.ok", "module app v1.0.0; enum Long is Error = (text(s is string)); main() is int { let e = Long.text(\"x\".repeat(200000)); if e.text().length() != 200013 { return 1; } throw e; }").unwrap();
    let module = lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap()).unwrap();
    // `Long.text("` is 11 characters of the 200013 of `text()`.
    let message = format!("Long.text(\"{}… (195917 more characters)", "x".repeat(REPORT_TEXT_LIMIT - 11));
    assert_eq!(support::sparrow(&module), support::Ending::Failure { category: "uncaught-error".into(), message: message.clone() });
    assert_eq!(support::report(&module), format!("Long: {message}"));
    let panicked = lower("Worker().fail(\"é\".repeat(5000));");
    let message = format!("{}… (904 more characters)", "é".repeat(REPORT_TEXT_LIMIT));
    assert_eq!(support::sparrow(&panicked), support::Ending::Failure { category: "panic".into(), message: message.clone() });
    assert_eq!(support::report(&panicked), format!("Panic: {message}"));
}

#[test]
fn uncaught_typed_failure_formats_text_only_at_the_boundary() {
    let error = support::report(&typed("Sender().fail();"));
    assert_eq!(error.to_string(), "Missing: Missing.code(42)");
    let module = typed("defer Sender().fail(); panic \"primary\";");
    assert_eq!(
        support::report(&module),
        "Panic: primary\nSecondary cleanup failure:\n  Missing: Missing.code(42)"
    );
}

#[test]
fn new_failure_keeps_handled_failure_as_its_cause() {
    let module = typed("try { throw Missing.code(42); 0; } catch e is Missing { throw Denied.denied; 0; }");
    assert_eq!(support::report(&module), "Denied: Denied.denied\nCaused by:\n  Missing: Missing.code(42)");
}

#[test]
fn sparrow_unwind_preserves_primary_and_cleanup_failures_across_calls() {
    for (body, expected) in [
        ("defer Worker().fail(\"first\"); defer Worker().fail(\"second\"); Worker().fail(\"primary\");", "Panic: primary\nSecondary cleanup failure:\n  Panic: second\nSecondary cleanup failure:\n  Panic: first"),
        ("defer Worker().fail(\"cleanup\"); 7 % 0;", "RuntimeError: Modulo by zero\nSecondary cleanup failure:\n  Panic: cleanup"),
        ("defer 1 + 2; Worker().fail(\"primary\");", "Panic: primary"),
    ] {
        let module = lower(body);
        assert_eq!(support::report(&module), expected, "{body}");
    }
}

#[test]
fn typed_diagnostics_and_uncatchable_failures() {
    for (body, expected) in [
        ("Sender().fail();", "Missing: Missing.code(42)"),
        ("defer Sender().fail(); panic \"primary\";", "Panic: primary\nSecondary cleanup failure:\n  Missing: Missing.code(42)"),
        ("try { panic \"primary\"; } catch e is Error { 42; }", "Panic: primary"),
        ("try { 7 % 0; } catch e is Error { 42; }", "RuntimeError: Modulo by zero"),
    ] {
        assert_eq!(support::report(&typed(body)), expected, "{body}");
    }
}

/// A cancellation caught by the Error role in a program that never names `Cancelled` (#744).
fn cancelled_as_error() -> ir::Module {
    let source = SourceFile::new("cancelled.ok", r#"module app v1.0.0;
object Job {
    has result is int;
    Job(:result);
    async run() is int { result; }
}
async main() is int {
    let pending = Job(result: 1).run();
    pending.cancel();
    let text = try {
        (await pending).string();
    } catch e is Error {
        "error: " + e.text();
    };
    confirm text == "error: Operation was cancelled";
    0;
}"#).unwrap();
    lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap()).unwrap()
}

/// The catch binds a `Cancelled` value whose text is Sparrow's (#744; it was an unbound word and `e.text()`
/// crashed): every catch of the Error role brings the system `Cancelled` object into the program.
#[test]
fn a_cancellation_caught_as_error_binds_cancelled_without_naming_it() {
    let module = cancelled_as_error();
    let program = codegen::sparrow::generate(&module).unwrap();
    assert!(program.objects.iter().any(|object| object.builtin && object.name == "Cancelled"));
    support::assert_value(&module, "0");
}

/// A program without the builtin `Cancelled` object (only a crafted one can lack it) has no value to bind:
/// the Error catch does not take the cancellation, which ends the program as an uncaught cancellation.
#[test]
fn without_the_builtin_cancelled_an_error_catch_leaves_the_cancellation_uncaught() {
    let mut program = codegen::sparrow::generate(&cancelled_as_error()).unwrap();
    let object = program.objects.iter_mut().find(|object| object.builtin && object.name == "Cancelled").unwrap();
    object.builtin = false;
    match support::run_program(&program) {
        support::Ending::Failure { message, .. } => assert_eq!(message, "Operation was cancelled"),
        other => panic!("expected the uncaught cancellation, got {other:?}"),
    }
}
