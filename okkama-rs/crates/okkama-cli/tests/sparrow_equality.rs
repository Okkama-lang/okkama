#[path = "sparrow_support/mod.rs"]
mod support;
use okkama_compiler::{SourceFile, lowering, syntax};

fn check(declarations: &str, body: &str) {
    let source = SourceFile::new("equality.ok", format!("module app v1.0.0; {declarations} main() is int {{ if {body} {{ 42; }} else {{ 1; }} }}")).unwrap();
    let module =
        lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap())
            .unwrap();

    support::assert_value(&module, "42");
}

#[test]
fn arrays_and_generic_private_fields_compare_structurally() {
    check(
        "",
        "[[1, 2], [3]] == [[1, 2], [3]] && [1, 2] != [2, 1] && [1] != [1, 2]",
    );
    let declarations = "object Box<T> { has value is T; Box(:value); }";
    check(
        declarations,
        "Box(value: [1, 2]) == Box(value: [1, 2]) && Box(value: [1, 2]) != Box(value: [1, 3])",
    );
    check(
        "enum Color = (red, blue);",
        "[Color.red, Color.blue] == [Color.red, Color.blue] && [Color.red] != [Color.blue]",
    );
}

/// Since #1352 two values of a role do not compare: the consumer gets no implementation's structural equality
/// (#1348); it compares what the role declares instead.
#[test]
fn role_values_do_not_compare_and_declared_results_do() {
    let source = SourceFile::new("equality.ok", "module app v1.0.0; role Reading { read() is int; } object A does Reading { has n is int; A(:n); read() is int { n; } } object Compare { Compare(); equal(a is Reading, b is Reading) is bool { a == b; } } main() is int { 0; }").unwrap();
    let error = lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap()).unwrap_err();
    assert!(error.to_string().contains("Reading is a role"), "{error}");
    check(
        "role Reading { read() is int; } object A does Reading { has n is int; A(:n); read() is int { n; } } object Compare { Compare(); equal(a is Reading, b is Reading) is bool { a.read() == b.read(); } }",
        "Compare().equal(A(n: 1), A(n: 1)) && !Compare().equal(A(n: 1), A(n: 2))",
    );
}

#[test]
fn successor_keeps_the_original_comparison_value() {
    check(
        "object Counter { has n is int; Counter(:n); inc() is ^Counter { ^n = n + 1; } } object Check { Check(); run() is bool { let original = Counter(n: 1); let alias = original; let changed = original; changed = changed.inc(); original == alias && original == Counter(n: 1) && changed == Counter(n: 2) && original != changed; } }",
        "Check().run()",
    );
}
