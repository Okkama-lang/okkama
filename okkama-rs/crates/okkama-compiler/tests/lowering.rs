//! Lowering Okkama → OIR-2: канонические листинги и диагностика.

use okkama_compiler::SourceFile;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoweringError, lower_program};
use okkama_compiler::syntax::{self, ParseOptions, prune};

fn lower(text: &str) -> Result<ir::Module, LoweringError> {
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    okkama_compiler::lowering::with_passes("all", || lower_program(&prune::strip_test_items(program)))
}

fn listing(body: &str) -> String {
    let module = lower(&format!("module app v1.0.0; main() is int {{ {body} }}"))
        .unwrap_or_else(|error| panic!("{body}: {error}"));
    ir::verify(&module).expect("lowering output verifies");
    module.to_string()
}

fn main_listing(body: &str) -> String {
    let text = listing(body);
    let start = text.find("func @main").expect("main is printed");
    // Только `main`: lowering по достижимости печатает её первой.
    let end = text[start..]
        .find("\n}\n")
        .map_or(text.len(), |end| start + end + 3);
    text[start..end].to_string()
}

#[test]
fn integer_addition_has_the_canonical_module_text() {
    assert_eq!(
        listing("1 + 1;"),
        concat!(
            "oir 2 high\n",
            "module app v1.0.0\n",
            "requires core\n",
            "entry @main\n",
            "\n",
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: int = const 2\n",
            "    ret %0\n",
            "}\n",
        )
    );
}

#[test]
fn literals_are_exact_canonical_integers() {
    let text = main_listing(
        "let a = 0x2a; let b = 0b10_1010; let c = 00042; let d = -0; let e = -7; \
         let f = 340282366920938463463374607431768211456; [a, b, c, d, e, f].size();",
    );
    for constant in [
        "const 42\n",
        "const 0\n",
        "const -7\n",
        "const 340282366920938463463374607431768211456\n",
    ] {
        assert!(text.contains(constant), "{constant} in\n{text}");
    }
    assert_eq!(text.matches("const 42\n").count(), 3, "{text}");
    // Унарный минус перед литералом сворачивается, перед выражением — нет.
    let negated = main_listing("let x = \"xxxxx\".length(); -x;");
    assert!(negated.contains("= int.neg %"), "{negated}");
}

#[test]
fn let_bindings_reuse_values_and_check_declared_types() {
    assert_eq!(
        main_listing("let left = 40; let right is int = 2; let copy = left; copy + right;"),
        concat!(
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: int = const 42\n",
            "    ret %0\n",
            "}\n",
        )
    );
    // Неявный результат — значение последнего оператора, включая `let`.
    assert!(main_listing("let x = 7;").contains("ret %0"));
}

#[test]
fn if_expression_joins_through_a_block_parameter() {
    assert_eq!(
        main_listing("let flag = true; let value = if flag { 1; } else { 2; }; value;"),
        concat!(
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: bool = const true\n",
            "    cond %0, ^b1, ^b2\n",
            "^b1:\n",
            "    %1: int = const 1\n",
            "    br ^b3(%1)\n",
            "^b2:\n",
            "    %2: int = const 2\n",
            "    br ^b3(%2)\n",
            "^b3(%3: int):\n",
            "    ret %3\n",
            "}\n",
        )
    );
}

#[test]
fn logical_operators_short_circuit() {
    assert_eq!(
        main_listing("let a = true; let b = false; let c = a && b; 0;"),
        concat!(
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: bool = const true\n",
            "    %1: bool = const false\n",
            "    cond %0, ^b1, ^b2\n",
            "^b1:\n",
            "    br ^b3(%1)\n",
            "^b2:\n",
            "    %2: bool = const false\n",
            "    br ^b3(%2)\n",
            "^b3(%3: bool):\n",
            "    %4: int = const 0\n",
            "    ret %4\n",
            "}\n",
        )
    );
    let or = main_listing("let a = true; let c = a || false; 0;");
    // `||`: истинная ветвь — короткое замыкание с `true`.
    assert!(or.contains("cond %0, ^b1, ^b2"), "{or}");
    assert!(or.contains("^b1:\n    %1: bool = const true\n"), "{or}");
}

#[test]
fn statement_if_chains_and_early_returns_leave_no_dead_blocks() {
    let text =
        main_listing("let x = 5; if x < 0 { return 1; } else if x == 0 { return 2; } return 3;");
    assert_eq!(text.matches("ret ").count(), 3, "{text}");
    assert!(!text.contains("unreachable"), "{text}");
    // Код после `return` проверяется, но не попадает в IR.
    let dead = main_listing("return 1; 2 + 3;");
    assert_eq!(
        dead,
        "func @main() -> int [entry] {\n^b0:\n    %0: int = const 1\n    ret %0\n}\n"
    );
    let error = lower("module app v1.0.0; main() is int { return 1; missing; }").unwrap_err();
    assert_eq!(error.message(), "Undefined variable \"missing\"");
}

#[test]
fn loops_carry_last_values_and_ranges_check_their_bounds() {
    // Единственный выход цикла не требует блока слияния, а тело без
    // обратного перехода сливается со входом (#292).
    assert_eq!(
        main_listing("let n = loop { last 7; }; n;"),
        "func @main() -> int [entry] {\n^b0:\n    %0: int = const 7\n    ret %0\n}\n"
    );

    let range = main_listing("for 1..=3 -> i { next if i == 2; } 0;");
    assert!(
        range.contains("trap range \"Range start must be less than or equal to range end\""),
        "{range}"
    );
    assert!(range.contains("int.le %"), "{range}");
    // Счётчик цикла — точное `int.add` (R01: int — bigint, переполнения нет),
    // без промежуточного диапазона на каждой итерации.
    assert!(range.contains("int.add"), "{range}");
    assert!(!range.contains("range.new"), "{range}");
    let exclusive = main_listing("for 0..3 -> i { last if i == 1; } 0;");
    assert!(exclusive.contains("int.lt %"), "{exclusive}");

    // Бесконечный цикл без `last`: продолжение недостижимо, хвост не нужен.
    let forever = main_listing("loop { 1; }");
    assert!(!forever.contains("ret"), "{forever}");
}

/// #995: under an expected `Maybe<U>`, the item `find` returns is coerced to
/// `U` (a role wrap, a retag of an untagged `[]`) and the IR verifies.
#[test]
fn find_coerces_the_found_item_to_the_expected_element() {
    let decls = "role Shape { area() is int; } object Sq does Shape { has s is int; Sq(:s); area() is int { s * s; } }";
    for (body, coercion) in [
        (
            "let d is Maybe<Shape> = [Sq(s: 1), Sq(s: 3)].find() -> x { x.area() > 1; }; match d { case Maybe.some(v) { v.area(); } case Maybe.none { 0; } }",
            "Shape = role.wrap %",
        ),
        (
            "let h is Maybe<@int> = [[]].find() -> x { x.size() == 0; }; (h else [5]).size();",
            "array<int> = array.retag %",
        ),
    ] {
        let module = lower(&format!("module app v1.0.0; {decls} main() is int {{ {body} }}"))
            .unwrap_or_else(|error| panic!("{body}: {error}"));
        ir::verify(&module).unwrap_or_else(|error| panic!("{body}: {error:?}"));
        let text = module.to_string();
        assert!(text.contains(coercion), "{body}\n{text}");
    }
}

/// #997: a defer that reads a successor binding takes it; the failure chain
/// of the scope still passes the `^C` its next block expects, on the normal
/// exit and on an early one, and the IR verifies.
#[test]
fn defers_that_take_a_successor_lower_to_valid_ir() {
    let decls = "object C { has n is int = 0; C(); inc() is ^C { ^n = n + 1; } value() is int { n; } }";
    for body in [
        "let d = C().inc(); defer d.value(); 0;",
        "let d = C().inc(); defer d.value(); return 1 if 1 > 0; 0;",
        "let d = C().inc(); defer d.value(); let e = C().inc(); defer e.value(); 0;",
        "for 1..=3 -> i { let d = C().inc(); defer d.value(); next if i == 1; last if i == 2; } 0;",
    ] {
        let module = lower(&format!("module app v1.0.0; {decls} main() is int {{ {body} }}"))
            .unwrap_or_else(|error| panic!("{body}: {error}"));
        ir::verify(&module).unwrap_or_else(|error| panic!("{body}: {error:?}"));
    }
}

#[test]
fn confirm_and_panic_become_terminators() {
    let text = main_listing("confirm 1 == 1; confirm true else panic \"boom\"; 0;");
    assert!(text.contains("trap confirm \"confirm failed\""), "{text}");
    let boom = text.lines().find(|line| line.ends_with("= const \"boom\"")).expect("the panic message");
    let value = boom.trim().split(':').next().unwrap();
    assert!(text.contains(&format!("panic {value}")), "{text}");
}

#[test]
fn strings_concatenate_and_compare_and_print_escaped() {
    let text = main_listing("let s = \"a\\\"b\" + \"\\n\"; confirm s != \"x\"; 0;");
    assert!(text.contains("const \"a\\\"b\""), "{text}");
    assert!(text.contains("const \"\\n\""), "{text}");
    assert!(text.contains("str.concat %0, %1"), "{text}");
    assert!(text.contains("str.ne %2, %3"), "{text}");
}

/// #1177: `a + b + c …` над строками — части по порядку, затем одна `str.concat_n`;
/// вложенность справа разворачивается так же (склейка ассоциативна, порядок вычисления — слева направо).
#[test]
fn a_chain_of_string_plus_is_one_concat_of_its_parts_in_order() {
    let text = main_listing("let n = \"xy\".length(); let s = \"a=\" + n.string() + \";b=\" + (n * 2).string(); s.length();");
    assert_eq!(text.matches("str.concat_n [").count(), 1, "{text}");
    assert!(!text.contains("str.concat %"), "{text}");
    let line = text.lines().find(|line| line.contains("str.concat_n [")).unwrap();
    let parts: Vec<&str> = line.split('[').nth(1).unwrap().trim_end_matches(']').split(", ").collect();
    assert_eq!(parts.len(), 4, "{line}");
    // The parts are defined in the order of the source: each before the next.
    let defined = |value: &str| text.find(&format!("    {value}:")).unwrap_or_else(|| panic!("{value} in {text}"));
    for pair in parts.windows(2) {
        assert!(defined(pair[0]) < defined(pair[1]), "{line}\n{text}");
    }
    let nested = main_listing("let t = \"x\" + (\"y\" + \"z\"); t.length();");
    assert_eq!(nested.matches("str.concat_n [").count(), 1, "{nested}");
}

#[test]
fn every_operator_maps_to_one_instruction_family() {
    let ops = main_listing(
        "let a = \"666666\".length(); let b = \"333\".length(); let s = a - b; let m = a * b; let r = a % b; let x = a & b; \
         let o = a | b; let y = a ^ b; let l = a << b; let h = a >> b; let u = a >>> b; \
         let n = ~a; let lt = a < b; let le = a <= b; let gt = a > b; let ge = a >= b; \
         let ne = a != b; let t = !(true == false); 0;",
    );
    for mnemonic in [
        "int.sub", "int.mul", "int.mod", "int.and", "int.or", "int.xor", "int.shl", "int.shr",
        "int.ushr", "int.not", "int.lt", "int.le", "int.gt", "int.ge", "int.ne", "bool.eq",
        "bool.not",
    ] {
        assert!(
            ops.contains(&format!("= {mnemonic} ")),
            "{mnemonic} in\n{ops}"
        );
    }
}

/// #1686: `(a / b).int()` and `int(a / b)` are one integer operation, and so is a quotient with a name that is only
/// truncated, however often (#1909). Read in any other way it stays a `rat`, and its whole part is taken of it.
#[test]
fn whole_division_makes_no_rational() {
    let listing = |body: &str| main_listing(&format!("let a = \"666666\".length(); let b = \"333\".length(); {body}"));
    for whole in [
        "(a / b).int();",
        "int(a / b);",
        "(byte(200) / byte(7)).int();",
        "let q = a / b; q.int();",
        "let q = a / b; if a > 3 { q.int() + 1; } else { q.int(); }",
        "let q = a / b; (0..a).reduce(0) -> sum, n { sum + q.int() * n; };",
    ] {
        let text = listing(whole);
        assert_eq!(text.matches("= int.div ").count(), 1, "{whole}\n{text}");
        assert!(!text.contains("rat."), "{whole}\n{text}");
    }
    for read in [
        "let q = a / b; if q > b / a { q.int(); } else { 0; }",
        "let q = a / b; let p = if a > 3 { q; } else { a / 2; }; p.int() + q.int();",
        "let q = a / b; q.int() + q.string().length();",
        "let q = a / b; q.int() + (q * q).int();",
    ] {
        let text = listing(read);
        assert!(text.contains("rat.new") && !text.contains("int.div"), "{read}\n{text}");
    }
}

#[test]
fn semantic_errors_are_reported_with_okkama_messages() {
    for (body, expected) in [
        ("missing;", "Undefined variable \"missing\""),
        (
            "let x = 1; let x = 2; x;",
            "Variable \"x\" is already defined in this scope",
        ),
        (
            "let x is bool = 1; 0;",
            "Cannot initialize variable \"x\" of type bool with int",
        ),
        (
            "let x is @int = 1; 0;",
            "Cannot initialize variable \"x\" of type @int with int",
        ),
        (
            "let x = 1; x = 2; x;",
            "Cannot rebind variable \"x\": type \"int\" has no successor actions",
        ),
        ("next; 0;", "`next` used outside of a loop"),
        ("last; 0;", "`last` used outside of a loop"),
        (
            "let v = loop { last; }; 0;",
            "Bare `last` cannot produce the value of this loop",
        ),
        (
            "let c = 1 > 0; let v = if c { 1; } else { \"a\"; }; 0;",
            "Branches produce different types: int and string",
        ),
        ("if 1 { 0; } 0;", "If condition must be bool, got int"),
        ("1 == true;", "Cannot compare int and bool"),
        (
            "1 + \"a\";",
            "Operator + cannot be applied to int and string",
        ),
        ("!1;", "Operator ! cannot be applied to int"),
        ("confirm 1;", "Confirm condition must be bool, got int"),
        ("panic 1;", "Panic message must be string, got int"),
        ("let b = true; b;", "Action result must be int, got bool"),
        (
            "{}",
            "Action \"main\" must produce a return value of type int.",
        ),
        ("return;", "`return;` requires a value of type int"),
    ] {
        let error = lower(&format!("module app v1.0.0; main() is int {{ {body} }}")).unwrap_err();
        assert!(
            matches!(error, LoweringError::Invalid { .. }),
            "{body}: {error:?}"
        );
        assert_eq!(error.message(), expected, "{body}");
    }
}

#[test]
fn unsupported_constructs_are_errors_not_silent_drops() {
    // A test the caller did not prune: the lowering refuses it, it does not
    // leave it out of the module.
    let text = "module app v1.0.0; main() is int { 0; } test \"kept\" { let n = 1; }";
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    let error = lower_program(&program).unwrap_err();
    assert!(matches!(error, LoweringError::Unsupported { .. }), "{error:?}");
    assert!(error.message().contains("must be pruned"), "{}", error.message());
    for (text, expected) in [
        (
            "main() is string { \"a\"; }",
            "must be declared `main() is int`",
        ),
        (
            "main() is int { 1; } main() is int { 2; }",
            "Duplicate action name \"main\"",
        ),
    ] {
        let error = lower(&format!("module app v1.0.0; {text}")).unwrap_err();
        assert!(
            error.message().contains(expected),
            "{text}: {}",
            error.message()
        );
    }
}

#[test]
fn test_declarations_are_pruned_before_lowering() {
    let module = lower("module app v1.0.0; main() is int { 0; } test \"t\" { test.ok(true); }")
        .expect("tests are removed by the explicit pruning pass");
    assert_eq!(module.functions.len(), 1);
}

/// Bound action роли, `spawn` синхронного действия (вход воркера, §18.1) и
/// корневой `native object` понижаются в проверенный IR.
#[test]
fn role_bound_actions_worker_spawn_and_root_native_objects_lower() {
    for (text, needle) in [
        (
            "role R { f() is int; } object O does R { O(); f() is int { 1; } } main() is int { let r is R = O(); let g is () is int = r.f; g(); }",
            "fn.closure @member.f",
        ),
        (
            "object W { has n is int; W(:n); f(x is int) is int { n + x; } } async main() is int { await spawn W(n: 1).f(x: 2); }",
            "worker.spawn.direct",
        ),
        (
            "object W { has n is int; W(:n); f(x is int) is int { n + x; } } async main() is int { let g is (int) is int = W(n: 1).f; await spawn g(2); }",
            "worker.bind",
        ),
        ("main() is int { 1; } native object Handle;", "@main"),
    ] {
        let module = lower(&format!("module app v1.0.0; {text}"))
            .unwrap_or_else(|error| panic!("{text}: {error:?}"));
        let printed = module.to_string();
        assert!(printed.contains(needle), "{text}:\n{printed}");
    }
}

/// Generic code that asks for ever deeper specializations stops with the
/// request chain instead of exhausting memory (H-15, #32).
#[test]
fn endless_specialization_is_a_diagnostic_with_its_chain() {
    let through_construction = "module app;
        object Box<T> { has value is T; Box(value is T) { self.value = value; } }
        object Grow<T> {
            has value is T;
            Grow(value is T) { self.value = value; }
            deep(n is int) is int { if n == 0 { 0; } else { Grow(value: Box(value: value)).deep(n - 1) + 1; } }
        }
        main() is int { Grow(value: 1).deep(3); }";
    let through_result_type = "module app;
        object Box<T> { has value is T; Box(value is T) { self.value = value; } }
        object Node<T> {
            has value is T;
            Node(value is T) { self.value = value; }
            wrap() is Node<Box<T>> { Node(value: Box(value: value)); }
            unwrap_all(n is int) is int { if n == 0 { 0; } else { self.wrap().unwrap_all(n - 1) + 1; } }
        }
        main() is int { Node(value: 1).unwrap_all(3); }";
    for (source, action) in [(through_construction, ".deep"), (through_result_type, ".unwrap_all")] {
        let error = lower(source).unwrap_err().to_string();
        assert!(error.contains("requests a chain of more than 256 generic specializations"), "{error}");
        assert!(error.contains(&format!("{action} <- ")), "{error}");
    }
}

#[test]
fn collection_operator_chains_are_one_instruction() {
    // `a + b + c` and `a + (b + c)` allocate one result for all parts (#145).
    let text = main_listing("let a = [1]; let b = [2]; let c = [3]; let d = a + b + c; let e = a + (b + c); d.size() + e.size();");
    assert_eq!(text.matches("array.concat [").count(), 2, "{text}");
    // Each line is the result and its three parts.
    assert!(text.lines().filter(|l| l.contains("array.concat")).all(|l| l.matches('%').count() == 4), "{text}");
    // `(a - b) - c` subtracts both at once; `a - (b - c)` stays nested.
    let text = main_listing("let a = [1, 2, 3]; let b = [1]; let c = [2]; let d = a - b - c; let e = a - (b - c); d.size() + e.size();");
    let differences: Vec<&str> = text.lines().filter(|l| l.contains("array.difference")).collect();
    assert_eq!(differences.len(), 3, "{text}");
    assert!(differences[0].contains(", [%") && differences[0].matches('%').count() == 4, "{text}");
    // Maps merge and subtract the same way.
    let text = main_listing("let m = [\"a\": 1] + [\"b\": 2] + [\"c\": 3]; let n = m - [\"a\": 0] - [\"b\": 0]; n.size();");
    assert_eq!(text.matches("map.merge [").count(), 1, "{text}");
    assert_eq!(text.matches("map.difference").count(), 1, "{text}");
}

#[test]
fn collection_operators_need_one_collection_type() {
    for body in ["let c = [1] + [[1]];", "let c = [1] + [\"k\": 1];", "let a is @any = [1]; let c = a - a;", "let c = [1] * [2];"] {
        let source = format!("module app v1.0.0; main() is int {{ {body} 0; }}");
        assert!(lower(&source).is_err(), "{body} must be rejected");
    }
}

/// An anonymous action captures `self` only when its body reads the receiver
/// — a field, `self`, an action of `self`, or through a nested anonymous
/// action (#53).
#[test]
fn anonymous_actions_capture_self_only_when_they_read_it() {
    let module = lower(
        "module app v1.0.0;
object Box {
    has n is int;
    Box(:n);
    plain(k is int) is (int) is int { (x is int) is int { x + k; }; }
    field() is (int) is int { (x is int) is int { x + n; }; }
    explicit() is () is Box { () is Box { self; }; }
    value() is int { n; }
    method() is () is int { () is int { self.field()(1); }; }
    nested() is () is int { () is int { let inner = () is int { n; }; inner(); }; }
}
main() is int { Box(n: 1).plain(2)(3) + Box(n: 1).field()(1) + Box(n: 1).method()() + Box(n: 1).nested()() + Box(n: 2).explicit()().value(); }",
    )
    .unwrap();
    ir::verify(&module).expect("lowering output verifies");
    let text = module.to_string();
    // The receiver is the first parameter of an action: a capture of `self`
    // in a method body is `%0`.
    let captures = |method: &str| {
        let start = text.find(&format!("func @Box.{method}(")).unwrap_or_else(|| panic!("{method} in\n{text}"));
        let body = &text[start..start + text[start..].find("\n}\n").unwrap()];
        let line = body.lines().find(|line| line.contains("fn.closure")).unwrap_or_else(|| panic!("{method}:\n{body}"));
        line[line.find('[').unwrap()..].to_string()
    };
    assert_eq!(captures("plain"), "[%1]", "{text}");
    for method in ["field", "explicit", "method", "nested"] {
        assert!(captures(method).starts_with("[%0"), "{method}: {}", captures(method));
    }
}

/// Constant arithmetic folds exactly (H-36): a sum beyond 64 bits is the big
/// integer the engines promote to; what may fail (`% 0`) stays.
#[test]
fn constant_arithmetic_folds_exactly() {
    let text = main_listing("let a = 10 + 20 * 3; let b = 9223372036854775807 + 1; let c = 7 % 0; if a < 100 && -a == 0 - 70 { a + b.string().length() + c; } else { 0; }");
    assert!(text.contains("const 70"), "{text}");
    assert!(text.contains("const 9223372036854775808"), "{text}");
    assert!(text.contains("int.mod"), "{text}");
    assert!(!text.contains("int.add") || text.matches("int.add").count() <= 2, "{text}");
    assert!(text.contains("const true") || text.contains("const 1"), "{text}");
}

/// A `reduce` accumulator used only as the block's value — alone or as the
/// left end of `acc + ...` — lives in a builder and grows in place (#243);
/// any other use keeps the copying `+`.
#[test]
fn reduce_accumulators_grow_in_place_when_nothing_else_sees_them() {
    let grows = |body: &str| {
        let text = main_listing(body);
        (text.contains("builder.push") || text.contains("mbuilder.put"), text.contains("array.concat") || text.contains("map.merge"))
    };
    assert_eq!(grows("let xs = (1..=3).reduce([0]) -> acc, n { acc + [n]; }; xs.size();"), (true, false));
    assert_eq!(grows("let xs = (1..=3).reduce([0]) -> acc, n { if n > 1 { acc + [n, n]; } else { acc; } }; xs.size();"), (true, false));
    assert_eq!(grows("let m is %int:int = (1..=3).reduce([:]) -> acc, n { acc + [n: n]; }; m.size();"), (true, false));
    // A name bound to `[:]` is the empty map (#1710); another map is where the builder begins (#1852).
    assert_eq!(grows("let none_yet is %int:int = [:]; let m = (1..=3).reduce(none_yet) -> acc, n { acc + [n: n]; }; m.size();"), (true, false));
    assert_eq!(grows("let one is %int:int = [0: 0]; let m = (1..=3).reduce(one) -> acc, n { acc + [n: n]; }; m.size();"), (true, false));
    assert!(main_listing("let one is %int:int = [0: 0]; let m = (1..=3).reduce(one) -> acc, n { acc + [n: n]; }; m.size();").contains("mbuilder.from"));
    // An anonymous action captures it as empty.
    let captured = lower("module app v1.0.0; main() is int { let none_yet is %int:int = [:];
        let count = () is int { (1..=3).reduce(none_yet) -> acc, n { acc + [n: n]; }.size(); }; count(); }").expect("lowers").to_string();
    assert!(captured.contains("mbuilder.put") && !captured.contains("map.merge"), "{captured}");
    // Read in the block, or merged with a map that is not a literal: copied.
    assert_eq!(grows("let xs = (1..=3).reduce([0]) -> acc, n { acc + [acc.size()]; }; xs.size();"), (false, true));
    assert_eq!(grows("let base is %int:int = [1: 1]; let m is %int:int = (1..=3).reduce([:]) -> acc, n { acc + base; }; m.size();"), (false, true));
    // Captured by an anonymous action: copied.
    assert_eq!(grows("let xs = (1..=3).reduce([0]) -> acc, n { let f = () is int { acc.size(); }; acc + [f()]; }; xs.size();"), (false, true));
    // A map may be read (#1698): a read keeps nothing of it.
    for block in [
        "acc + [n: (acc[n] else 0) + 1];",
        "if acc.has(n) { acc; } else { acc + [n: acc.size()]; }",
        "let seen = acc[n] else 0; acc + [n: seen + 1];",
        "acc + [n: (1..=2).reduce(0) -> sum, k { sum + (acc[k] else 0); }];",
    ] {
        assert_eq!(grows(&format!("let m is %int:int = (1..=3).reduce([:]) -> acc, n {{ {block} }}; m.size();")), (true, false), "{block}");
    }
    // Seen by what outlives the step, or whole: copied.
    for block in [
        "let f = () is int { acc.size(); }; acc + [n: f()];",
        "defer acc.size(); acc + [n: n];",
        "acc + [n: acc.keys().size()];",
        "let kept = acc; acc + [n: kept.size()];",
    ] {
        assert_eq!(grows(&format!("let m is %int:int = (1..=3).reduce([:]) -> acc, n {{ {block} }}; m.size();")), (false, true), "{block}");
    }
    // A literal that may repeat a key fails then (#1697), which a builder does not see.
    assert_eq!(grows("let m is %int:int = (1..=3).reduce([:]) -> acc, n { acc + [n: n, 1: 0]; }; m.size();"), (false, true));
    assert_eq!(grows("let m is %int:int = (1..=3).reduce([:]) -> acc, n { acc + [1: n, 2: n]; }; m.size();"), (true, false));
}

#[test]
fn an_early_self_inside_a_loop_or_branch_is_built_once_before_its_statement() {
    // #279: the first `self` value in a map/filter/reduce block or in one branch
    // built the object there, and later uses were not dominated by it.
    let objects = "object Leaf { has up is Tree; has tag is int; Leaf(:up, :tag); }
        object Judge { Judge(); keep(tree is Tree, tag is int) is bool { tag > 0; } }";
    for body in [
        "leaves = tags.map() -> tag { Leaf(up: self, tag: tag); }; extra = Maybe.none;",
        "leaves = tags.filter() -> tag { Judge().keep(self, tag); }.map() -> tag { Leaf(up: self, tag: tag); }; extra = Maybe.none;",
        "leaves = []; extra = Maybe.some(tags.reduce(0) -> sum, tag { if Judge().keep(self, tag) { sum + tag; } else { sum; } });",
        "leaves = tags.map() -> row { tags.map() -> col { Leaf(up: self, tag: row + col); }[0]; }; extra = Maybe.none;",
        "if tags.size() > 1 { extra = Maybe.some(if Judge().keep(self, 1) { 1; } else { 0; }); } else { extra = Maybe.none; } leaves = [];",
    ] {
        let text = format!(
            "module app v1.0.0; {objects}
            object Tree {{ has leaves is @Leaf; has extra is Maybe<int>;
                Tree(tags is @int) {{ {body} }} }}
            main() is int {{ Tree([1, 2]); 0; }}"
        );
        let module = lower(&text).unwrap_or_else(|error| panic!("{body}: {error}"));
        ir::verify(&module).unwrap_or_else(|error| panic!("{body}: {error}"));
        let listing = module.to_string();
        let start = listing.find("func @Tree.new").expect("the constructor is printed");
        let end = listing[start..].find("\n}\n").map_or(listing.len(), |end| start + end);
        // One Tree per call, never one per iteration (since #1112 the Leaf constructor is inlined here too).
        assert_eq!(listing[start..end].matches("obj.new Tree").count(), 1, "{body}");
    }
}

/// #946: receiver once slots are runtime state, never constructor inputs.
#[test]
fn worker_bound_receiver_transfers_declared_fields_not_once_slots() {
    let module = lower(r#"module app v1.0.0;
        object W {
            has n is int;
            W(:n);
            cached() is int { once let answer = n * 2; answer; }
            f(x is int) is int { self.cached() + x; }
        }
        async main() is int {
            let g is (int) is int = W(n: 10).f;
            await spawn g(2);
        }
    "#).unwrap();
    ir::verify(&module).unwrap();
    let entry = module.functions.iter().find(|f| f.symbol.contains(".f$worker")).unwrap();
    assert_eq!(entry.params.len(), 2, "one declared field, one item; no once slot");
    let binding = module.functions.iter().find(|f| f.symbol.contains(".f$bind")).unwrap();
    let printed = module.to_string();
    assert!(!binding.params.is_empty(), "{printed}");
    for block in &binding.blocks {
        for instruction in &block.insts {
            if let ir::InstKind::WorkerBind { fields, .. } = &instruction.kind {
                assert_eq!(fields.len(), 1, "only declared fields cross the boundary");
                return;
            }
        }
    }
    panic!("missing worker binding: {printed}");
}

/// #1003: the printer promises `<invalid>` for a damaged reference; a global
/// whose initializer index is out of range prints so instead of panicking.
#[test]
fn the_printer_marks_a_damaged_global_initializer_invalid() {
    let mut module = lower("module app v1.0.0;\nconst NAMES = [\"a\", \"b\"];\nmain() is int { NAMES.size(); }\n").expect("lowers");
    assert!(!module.globals.is_empty(), "the const is a global");
    module.globals[0].init = ir::FuncId(module.functions.len() + 7);
    let text = module.to_string();
    assert!(text.contains("= @<invalid>()"), "{text}");
}

/// #1064: a role slot the role lacks prints `<invalid>` too, in `call.role`
/// (`R.<invalid>(…)`) and in an object's `does` list, instead of panicking in
/// `Role::slot_name`.
#[test]
fn the_printer_marks_a_role_slot_the_role_lacks_invalid() {
    let source = "module app v1.0.0;\nrole R { go() is int; }\nobject C does R { C() {} go() is int { 1; } }\nmain() is int { let r is R = C(); r.go(); }\n";
    let mut module = lower(source).expect("lowers");
    let printed = module.to_string();
    assert!(printed.contains("call.role") && printed.contains("R.go("), "{printed}");
    let call = module
        .functions
        .iter_mut()
        .flat_map(|function| function.blocks.iter_mut())
        .flat_map(|block| block.insts.iter_mut())
        .find_map(|inst| match &mut inst.kind {
            ir::InstKind::CallRole { slot, .. } => Some(slot),
            _ => None,
        })
        .expect("a call.role");
    *call = 5;
    let text = module.to_string();
    assert!(text.contains("R.<invalid>("), "{text}");
    let refused = ir::verify(&module).unwrap_err().to_string();
    assert!(refused.contains("role R has no slot #5"), "{refused}");
    // A witness with more slots than the role has methods.
    let witness = module.objects.iter_mut().flat_map(|object| object.does.iter_mut()).next().expect("C does R");
    let first = witness.slots[0];
    witness.slots.push(first);
    let text = module.to_string();
    assert!(text.contains("go = @") && text.contains(", <invalid> = @"), "{text}");
}
