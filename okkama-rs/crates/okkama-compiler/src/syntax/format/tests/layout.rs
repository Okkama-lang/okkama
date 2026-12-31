//! #1812. Each fixture runs the formatter's token and comment checks twice through `fmt`.
use super::{WIDTH, assert_fits, fmt};

#[test]
fn collection_blocks_and_named_calls_ignore_input_wrapping() {
    let source = "module app;
main() is int {
let names=customers.map() -> customer {
    customer::Public::name;
};
let positive=amounts.filter() -> amount {
    amount>0;
};
let total=values.reduce(0) -> sum,value {
    sum+value;
};
let amount=price
    .times(quantity)
    .rounded(
        scale:2,
        rounding:Rounding.half_up
    );
total;
}";
    let expected = "module app;

main() is int {
    let names = customers.map() -> customer { customer::Public::name; };
    let positive = amounts.filter() -> amount { amount > 0; };
    let total = values.reduce(0) -> sum, value { sum + value; };
    let amount = price.times(quantity).rounded(scale: 2, rounding: Rounding.half_up);
    total;
}
";
    assert_eq!(fmt(source), expected);
    assert_eq!(fmt(&source.replace('\n', " ")), expected);
}

#[test]
fn short_declarations_keep_types_shorthand_and_optional_terminators() {
    let source = "module app;
object Row {
    shows Dimensions {
        size is int {
            xs.filter($>0).size()
        }
    }
    count(xs is @int) is int {
        xs.map($+1).size();
    }
}";
    let out = fmt(source);
    assert!(out.contains("        size is int { xs.filter($ > 0).size() }\n"), "{out}");
    assert!(out.contains("    count(xs is @int) is int { xs.map($ + 1).size(); }\n"), "{out}");
}

#[test]
fn declaration_width_counts_characters_including_the_header_and_closing_brace() {
    let prefix = "    label() is string { \"";
    let suffix = "\" }";
    for extra in [0, 1] {
        let literal = "é".repeat(WIDTH + extra - prefix.len() - suffix.len());
        let line = format!("{prefix}{literal}{suffix}");
        let out = fmt(&format!("module app; object Row {{ {line} }}"));
        assert_fits(&out);
        if extra == 0 {
            assert!(out.lines().any(|s| s == line), "{out}");
        } else {
            assert!(out.contains(&format!("is string {{\n        \"{literal}\"\n    }}")), "{out}");
        }
    }
}

#[test]
fn collection_width_includes_indent_bindings_braces_and_final_semicolon() {
    // The longer candidate would still fit if only its semicolon were omitted.
    let prefix = "        let all = xs.map() -> item { ";
    let suffix = "; };";
    for extra in [0, 1] {
        let name = "a".repeat(WIDTH + extra - prefix.len() - suffix.len());
        let line = format!("{prefix}{name}{suffix}");
        let out = fmt(&format!("module app; main() is int {{ if ok {{ {line} }} 0; }}"));
        assert_fits(&out);
        if extra == 0 {
            assert!(out.lines().any(|s| s == line), "{out}");
        } else {
            assert!(out.contains(&format!("-> item {{\n            {name};\n        }};")), "{out}");
        }
    }
}

#[test]
fn match_preserves_the_spelling_of_each_arm_and_expands_long_bodies() {
    let source = "module app; main() is int {
match euros {
case [item]: item;
case []: throw RateError.missing_eur;
case [a,b] { a+b }
case [a,b,c] { let sum=a+b; sum+c; }
else {
    throw RateError.invalid_feed;
}
}
}";
    let expected = "module app;

main() is int {
    match euros {
        case [item]: item;
        case []: throw RateError.missing_eur;
        case [a, b] { a + b }
        case [a, b, c] {
            let sum = a + b;
            sum + c;
        }
        else { throw RateError.invalid_feed; }
    }
}
";
    assert_eq!(fmt(source), expected);
}

#[test]
fn comments_control_flow_and_multiline_literals_keep_bodies_open() {
    let source = "module app;

main() is int {
    let first = xs.map() -> x {
        // belongs to x
        x + 1; // offset
    };
    let second = xs.map() -> x {
        if x > 0 {
            x;
        }
        else {
            0;
        }
    };
    let third = xs.map() -> x {
        ```  a
 b  ```;
    };
    match n {
        case 0 {
            /* reason */
            throw Error.empty;
        }
        else { n; }
    }
}
";
    assert_eq!(fmt(source), source);
}

#[test]
fn long_chains_break_at_calls_with_consistent_continuations() {
    let calls = ".rounded(scale: 2, rounding: Rounding.half_up)".repeat(6);
    let source = format!("module app; main() is int {{ let amount = price.times(quantity){calls}; 0; }}");
    let out = fmt(&source);
    assert_fits(&out);
    assert_eq!(out, fmt(&source.replace(".rounded", "\n.rounded")));
    assert_eq!(out.matches(".rounded(scale: 2, rounding: Rounding.half_up)").count(), 6, "{out}");
    let mut continuations = 0;
    for line in out.lines().filter(|s| s.trim_start().starts_with('.')) {
        assert!(line.starts_with("        ."), "{line}");
        continuations += 1;
    }
    assert!(continuations >= 2, "{out}");
}

#[test]
fn a_comment_after_a_call_stays_with_that_call() {
    let source = "module app;

main() is int {
    let amount = price.times(quantity) // before rounding
        .rounded(scale: 2);
    0;
}
";
    assert_eq!(fmt(source), source);
}

#[test]
fn nested_collection_blocks_do_not_explore_every_layout_combination() {
    let mut value = String::from("x");
    for _ in 0..20 {
        value = format!("xs.map() -> x {{ x && {value}; }}");
    }
    let source = format!("module app; main() is int {{ let nested = {value}; 0; }}");
    let started = std::time::Instant::now();
    let out = fmt(&source);
    let elapsed = started.elapsed();
    assert_eq!(out.matches("-> x").count(), 20);
    assert!(elapsed < std::time::Duration::from_secs(10), "formatting took {elapsed:?}");
}

#[test]
fn a_constructor_receiving_a_collection_block_keeps_its_chain_stable() {
    let source = "module app; object Ordering {
    hidden ranked() is @Ranked<T, K> {
        once let sorted = BulkOrdering(values: origin.map() -> value {
            Ranked(item: value, key: key(value));
        }).items();
        sorted;
    }
}";
    let out = fmt(source);
    assert_fits(&out);
    assert_eq!(out, fmt(&source.replace("values:", "\nvalues:")));
}

#[test]
fn internal_comments_stay_at_the_same_expression_boundary() {
    let source = "module app;

main() is int {
    let first = xs.map() -> x {
        x /* operand */ + 1 /* end */;
    };
    let second = xs.filter() -> x {
        x && /* condition */ flag;
    };
    let result = first.foo /* call */(1).bar();
    match n {
        case 1: /* first */ result;
        case _: /* fallback */ 0;
    }
}
";
    assert_eq!(fmt(source), source);
}

#[test]
fn complete_declaration_includes_its_parameters() {
    let out = fmt("module app; object A { answer(\n x is int,\n y is int\n) is int { x+y; } }");
    assert!(out.contains("answer(x is int, y is int) is int { x + y; }"));
    let name = "x".repeat(79);
    let long = fmt(&format!("module app; object A {{ answer({name} is int) is int {{ 1; }} }}"));
    assert!(long.contains(") is int {\n        1;\n    }"), "{long}");
}

#[test]
fn nested_calls_with_a_multiline_final_argument_do_not_double_the_work() {
    let calls = "foo(".repeat(24);
    let ends = ")".repeat(24);
    let source = format!("module app; main() is int {{ let result = {calls}xs.map() -> x {{ let y = 1; y; }}{ends}; 0; }}");
    let out = fmt(&source);
    assert_eq!(out.matches("foo(").count(), 24);
}

#[test]
fn an_array_nested_inside_call_arguments_is_stable() {
    let source = r#"module app; main() is int {
        if a { if b { if c { if d { if e {
            result.replace(result.value() + [Piece.literal(
                source.slice(i.value(), j.value()) + "%",
                i.value()
            )]);
        } } } } }
        0;
    }"#;
    let out = fmt(source);
    assert_fits(&out);
    assert_eq!(out, fmt(&source.replace('\n', " ")));
}
