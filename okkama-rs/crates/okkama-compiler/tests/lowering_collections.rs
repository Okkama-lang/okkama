//! Lowering массивов, словарей и строк: сборщики, циклы обхода,
//! `first()`/`last()`, `m[k] else` и диагностика в формате Perl-интерпретатора.

use okkama_compiler::SourceFile;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoweringError, lower_program};
use okkama_compiler::syntax::{self, ParseOptions, prune};

fn lower(body: &str) -> Result<ir::Module, LoweringError> {
    let text = format!("module app v1.0.0; main() is int {{ {body} }}");
    let source = SourceFile::new("test.ok", &text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    okkama_compiler::lowering::with_passes("all", || lower_program(&prune::strip_test_items(program)))
}

fn main_listing(body: &str) -> String {
    let module = lower(body).unwrap_or_else(|error| panic!("{body}: {error}"));
    ir::verify(&module).expect("lowering output verifies");
    let text = module.to_string();
    let start = text.find("func @main").expect("main is printed");
    // Только `main`: lowering по достижимости печатает её первой.
    let end = text[start..]
        .find("\n}\n")
        .map_or(text.len(), |end| start + end + 3);
    text[start..end].to_string()
}

#[test]
fn map_threads_a_linear_builder_through_the_loop_header() {
    assert_eq!(
        main_listing("let xs = [1, 2].map() -> v { v * 2; }; xs.size();"),
        concat!(
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: int = const 1\n",
            "    %1: int = const 2\n",
            "    %2: array<int> = array.new [%0, %1]\n",
            // #1171: длина источника известна заранее — сборщик сразу с местом под неё,
            // а цикл читает ту же длину.
            "    %3: int = array.len %2\n",
            "    %4: builder<int> = builder.sized %3\n",
            "    %5: int = const 0\n",
            // Константы тела цикла вынесены во вход (`ir::hoist`).
            "    %10: int = const 2\n",
            "    %13: int = const 1\n",
            "    br ^b1(%5, %4)\n",
            "^b1(%6: int, %7: builder<int>):\n",
            "    %8: bool = int.lt %6, %3\n",
            "    cond %8, ^b2, ^b3\n",
            // Шаг тела и переход к заголовку — один блок (`ir::cfg::merge_blocks`).
            "^b2:\n",
            "    %9: int = array.get %2, %6\n",
            "    %11: int = int.mul %9, %10\n",
            "    %12: builder<int> = builder.push %7, %11\n",
            "    %14: int = int.add %6, %13\n",
            "    br ^b1(%14, %12)\n",
            "^b3:\n",
            "    %15: array<int> = builder.finish %7\n",
            "    %16: int = array.len %15\n",
            "    ret %16\n",
            "}\n",
        )
    );
}

#[test]
fn first_and_last_trap_with_the_empty_sequence_text() {
    assert_eq!(
        main_listing("[4, 5].first();"),
        concat!(
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: int = const 4\n",
            "    %1: int = const 5\n",
            "    %2: array<int> = array.new [%0, %1]\n",
            "    %3: int = const 0\n",
            "    array.lookup %2, %3, ^b1, ^b2\n",
            "^b1(%4: int):\n",
            "    ret %4\n",
            "^b2:\n",
            "    trap empty \"Cannot read first item of an empty sequence\"\n",
            "}\n",
        )
    );
    let last = main_listing("[4, 5].last();");
    assert!(last.contains("int.sub"), "{last}");
    assert!(
        last.contains("trap empty \"Cannot read last item of an empty sequence\""),
        "{last}"
    );
}

#[test]
fn collection_rule_violations_are_semantic_errors() {
    for (body, expected) in [
        (
            "\"ab\".greater(\"a\"); 0;",
            "Type \"string\" has no builtin action \"greater\"; did you mean \"less\"?",
        ),
        (
            "\"ab\".greater_or_equal(\"a\"); 0;",
            "Type \"string\" has no builtin action \"greater_or_equal\"; did you mean \"less_or_equal\"?",
        ),
        (
            "let xs = [3, 1]; let ys = @int(0, xs..., \"9\"); 0;",
            "@int() argument 3: Cannot convert string to int",
        ),
        ("int(\"9\");", "Cannot convert string to int"),
        (
            "let m = [\"a\": 1]; for m -> k { 0; } 0;",
            // #955: the message of every other source, and a map's way in.
            "For source must be an array, range, Iterating or Batching, got %string:int; iterate a map through keys() or values()",
        ),
        (
            "let m = [\"a\": 1]; m.map() -> v { v; }; 0;",
            "Map map requires exactly 2 bindings, got 1",
        ),
        (
            "let m = [\"a\": 1]; m.reduce(0) -> acc, v { acc; };",
            "Map reduce requires exactly 3 bindings, got 2",
        ),
        (
            "[1].map() -> a, b { a; }; 0;",
            "Array map requires exactly 1 binding, got 2",
        ),
        (
            "let e = [:]; e.filter() -> k, v { true; }; 0;",
            "Functional map operations require a typed %K:V receiver",
        ),
        (
            "let e = []; e.map() -> v { v; }; 0;",
            "Cannot infer map result type from empty source",
        ),
        (
            "let m = [\"a\": 1]; m[1];",
            "Map key must be string, got int",
        ),
        (
            "let x is @int = 1; 0;",
            "Cannot initialize variable \"x\" of type @int with int",
        ),
    ] {
        let error = lower(body).unwrap_err();
        assert!(
            matches!(error, LoweringError::Invalid { .. }),
            "{body}: {error:?}"
        );
        assert_eq!(error.message(), expected, "{body}");
    }
}

#[test]
fn map_literals_and_lookups_have_their_own_instructions() {
    assert_eq!(
        main_listing("let m = [\"b\": 1, \"a\": 2]; m[\"c\"] else m.size();"),
        concat!(
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: str = const \"b\"\n",
            "    %1: int = const 1\n",
            "    %2: str = const \"a\"\n",
            "    %3: int = const 2\n",
            "    %4: map<str,int> = map.new [%0: %1, %2: %3]\n",
            "    %5: str = const \"c\"\n",
            "    map.lookup %4, %5, ^b1, ^b2\n",
            "^b1(%6: int):\n",
            "    br ^b3(%6)\n",
            "^b2:\n",
            "    %7: int = map.len %4\n",
            "    br ^b3(%7)\n",
            "^b3(%8: int):\n",
            "    ret %8\n",
            "}\n",
        )
    );
    // `filter` словаря собирает новый словарь линейным `mbuilder`.
    let filtered =
        main_listing("let m = [1: true, 2: false]; let f = m.filter() -> k, v { v; }; f.size();");
    for expected in [
        "map.keys %",
        "map.values %",
        "mbuilder<int,bool> = mbuilder.new",
        "mbuilder.put %",
        "map<int,bool> = mbuilder.finish %",
    ] {
        assert!(filtered.contains(expected), "{expected} in\n{filtered}");
    }
    // `[]`/`[:]` в ветви получают тип другой ветви.
    let branches = main_listing(
        "let f = 1 > 0; let m = if f { [1: true]; } else { [:]; }; \
         let xs = if f { []; } else { [2]; }; m.size() + xs.size();",
    );
    assert!(
        branches.contains("map<int,bool> = map.retag %"),
        "{branches}"
    );
    assert!(
        branches.contains("array<int> = array.retag %"),
        "{branches}"
    );
}

/// #994: an untagged `last` value is retagged to the loop's joined type, as a
/// branch value is, and the IR verifies.
#[test]
fn loop_exits_retag_untagged_last_values() {
    for (body, retag) in [
        (
            "let a = true; let v = loop { if a { last [[]]; } last [[1]]; }; v.size();",
            "array<array<int>> = array.retag %",
        ),
        (
            "let a = true; let v = loop { if a { last [:]; } last [\"k\": 1]; }; v.size();",
            "map<str,int> = map.retag %",
        ),
    ] {
        let main = main_listing(body);
        assert!(main.contains(retag), "{body}\n{main}");
    }
}

/// #1002: `any`, `all` and `find` over an untagged `[]` have no item to
/// decide, so they give their defaults (`false`, `true`, `Maybe.none`), as
/// map and filter give `[]`; the IR verifies.
#[test]
fn early_exits_over_an_untagged_empty_array_give_their_defaults() {
    for (body, default) in [
        ("let a = [].any() -> x { true; }; if a { 1; } else { 0; }", "bool = const false"),
        ("let a = [].all() -> x { false; }; if a { 1; } else { 0; }", "bool = const true"),
        ("let e = []; let a = e.any() -> x { true; }; if a { 1; } else { 0; }", "bool = const false"),
        (
            "let k is Maybe<@int> = [].find() -> x { true; }; match k { case Maybe.some(v) { 1; } case Maybe.none { 0; } }",
            "= variant.new 1 ()",
        ),
    ] {
        let main = main_listing(body);
        assert!(main.contains(default), "{body}\n{main}");
        assert!(!main.contains("array.len"), "no loop over the empty source: {body}\n{main}");
    }
}

#[test]
fn constants_outside_loops_stay_in_their_branch() {
    let listing = main_listing("let n = \"abcdefg\".length(); if n > 3 { 40 + n; } else { 50; }");
    let entry = listing.split("^b1").next().expect("entry block");
    assert!(!entry.contains("const 40") && !entry.contains("const 50"), "{listing}");
    assert!(listing.contains("const 40") && listing.contains("const 50"), "{listing}");
}

#[test]
fn a_literal_if_keeps_the_analyzed_collection_type() {
    // #298: only the selected `[]` is emitted, retagged to `@int`; no branch.
    for (body, retag) in [
        ("let ok = (if false { [1]; } else { []; }) == [3]; 0;", "array<int> = array.retag"),
        ("let ok = (if true { []; } else { [1]; }) == [3]; 0;", "array<int> = array.retag"),
        ("let ok = (if false { [\"k\": 1]; } else { [:]; }) == [\"j\": 2]; 0;", "map<str,int> = map.retag"),
    ] {
        let main = main_listing(body);
        assert!(main.contains(retag), "{body}\n{main}");
        assert!(!main.contains("cond "), "{body}\n{main}");
    }
    // A variable condition still branches and joins with the tagged type.
    let main = main_listing("let c = true; let ok = (if c { [1]; } else { []; }) == [3]; 0;");
    assert!(main.contains("cond "), "{main}");
}

/// #969: `join` reads no element, so an untyped `[]` (a literal or a variable
/// bound to one) is joined as an empty `@string`: the IR retags it to
/// `array<str>` before `array.join` and verifies.
#[test]
fn join_of_an_untyped_empty_array_joins_an_empty_string_array() {
    for body in [
        "let s = [].join(\",\"); s.length();",
        "let e = []; let s = e.join(\", \"); s.length();",
    ] {
        let listing = main_listing(body);
        let join = listing.lines().find(|line| line.contains("array.join")).unwrap_or_else(|| panic!("{body}:\n{listing}"));
        let array = join.split("array.join ").nth(1).unwrap().split(',').next().unwrap().trim();
        assert!(
            listing.lines().any(|line| line.trim_start().starts_with(&format!("{array}: array<str> = "))),
            "{body}: the joined array is array<str>\n{listing}"
        );
    }
}

/// Loads std from the repository, so a program can `import "compare"`.
struct Std;

impl okkama_compiler::lowering::ModuleLoader for Std {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<okkama_compiler::lowering::LoadedModule>, String> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(format!("{path}.ok"));
        let text = std::fs::read_to_string(&file).map_err(|error| format!("{}: {error}", file.display()))?;
        let source = SourceFile::new(file.to_string_lossy(), text).expect("std source");
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|error| format!("{error:?}"))?;
        Ok(Some(okkama_compiler::lowering::LoadedModule {
            id: source.name().to_string(), source, program: prune::strip_test_items(program),
        }))
    }
}

/// `main` of a program that imports `Comparing`, lowered with std and verified.
fn compared_main(body: &str) -> String {
    let text = format!("module app v1.0.0; import \"compare\" take Comparing; main() is int {{ {body} }}");
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    let module = okkama_compiler::lowering::lower_linked(&prune::strip_test_items(program), source.name(), &mut Std)
        .unwrap_or_else(|error| panic!("{body}: {error:?}"));
    ir::verify(&module).unwrap_or_else(|error| panic!("{body}: {error}"));
    let text = module.to_string();
    let start = text.find("func @main").expect("main is printed");
    let end = text[start..].find("\n}\n").map_or(text.len(), |end| start + end + 3);
    text[start..end].to_string()
}

/// #971: an untyped `[]` has no element to compare, so its ordering is an
/// empty array (as `[].join(",")` is "", #969): `main` builds a fresh empty
/// array and never calls the runtime sort, which needs an ordered element.
#[test]
fn ordering_of_an_untyped_empty_array_is_an_empty_array() {
    for body in [
        "let o = [].ordering(); o.size();",
        "let e = []; let o = e.ordering(); o.size();",
    ] {
        let listing = compared_main(body);
        assert!(!listing.contains("okkama.array.ordering"), "{body}: no runtime sort\n{listing}");
        let size = listing.lines().find(|line| line.contains("array.len")).unwrap_or_else(|| panic!("{body}:\n{listing}"));
        let array = size.split("array.len ").nth(1).unwrap().trim();
        assert!(
            listing.lines().any(|line| line.trim_start() == format!("{array}: array<never> = array.new []")),
            "{body}: the ordering is a fresh empty array\n{listing}"
        );
    }
}

/// #969: the typed empty array joins as before, and an array that is not of
/// string is still rejected: the retag covers only the untyped `[]`.
#[test]
fn join_keeps_typed_receivers_and_rejects_non_string_elements() {
    main_listing("let xs is @string = []; let s = xs.join(\",\"); s.length();");
    for (body, expected) in [
        ("let s = [1, 2].join(\",\"); 0;", "Builtin action \"join\" requires an array of string, got @int"),
        ("let s = [[]].join(\",\"); 0;", "Builtin action \"join\" requires an array of string"),
    ] {
        let error = lower(body).unwrap_err();
        assert!(matches!(error, LoweringError::Invalid { .. }), "{body}: {error:?}");
        assert!(error.message().starts_with(expected), "{body}: {}", error.message());
    }
}

/// #971: a typed empty array is still sorted by the runtime, by its element order.
#[test]
fn ordering_of_a_typed_empty_array_still_sorts() {
    for body in [
        "let xs is @int = []; let o = xs.ordering(); o.size();",
        "let o = [3, 1, 2].ordering(); o.size();",
    ] {
        let listing = compared_main(body);
        assert!(listing.contains("okkama.array.ordering"), "{body}: the runtime sorts\n{listing}");
    }
}

// #1571: the shared traversals must produce valid SSA, including a carried previous element.
#[test]
fn reduce_postfix_lowering() {
    for body in [
        "[+] [1, 2, 3] else 0;",
        "[-] [10, 3, 2] else 0;",
        "[+] [42] else 0;",
        "if [<] [42] { 1; } else { 0; }",
        "let xs is @int = []; [+] xs else 17;",
        "if [<] [1, 2, 3] { 1; } else { 0; }",
        "let xs is @int = []; if [>=] xs { 1; } else { 0; }",
        "[*] (1..6) else 1;",
        "[+] (1..1) else 17;",
        "[+] (1..=1) else 0;",
        "if [<] (1..1) { 1; } else { 0; }",
        "if [<] (1..=1) { 1; } else { 0; }",
        "let r = 1..6; [+] r else 0;",
        "if [<=] (1..6) { 1; } else { 0; }",
        "let rows = [[1, 2], [3, 4]]; let sums = rows.map() -> row { [+] row else 0; }; sums[0];",
        "let m = [1: 2, 3: 4]; [+] m.values() else 0;",
        "let s = [+] [\"a\", \"b\"] else \"\"; s.length();",
    ] {
        main_listing(body);
    }
}

#[test]
fn reduce_postfix_range_has_no_materialization() {
    for body in ["[+] (1..100) else 0;", "if [<] (1..100) { 1; } else { 0; }"] {
        let listing = main_listing(body);
        assert!(!listing.contains("array.new") && !listing.contains("builder."), "{listing}");
    }
}

// #1571: Maybe allocation belongs after the numeric loop, never on a back edge.
#[test]
fn reduce_postfix_numeric_loops_do_not_allocate_variants() {
    for body in [
        "[+] [1, 2, 3] else 0;",
        "if [<] [1, 2, 3] { 1; } else { 0; }",
        "[+] (0..1_000_000) else 0;",
        "if [<] (0..1_000_000) { 1; } else { 0; }",
    ] {
        let module = lower(body).expect("postfix lowering");
        ir::verify(&module).expect("valid SSA");
        let main = module.functions.iter().find(|f| f.symbol == "main").expect("main");
        // Transitive reachability identifies every block on a cycle, including
        // conditional blocks inside the loop, without depending on block numbers.
        let count = main.blocks.len();
        let mut reaches = vec![vec![false; count]; count];
        for (i, block) in main.blocks.iter().enumerate() {
            for target in block.term.kind.targets() {
                reaches[i][target.block.0] = true;
            }
        }
        for via in 0..count {
            for from in 0..count {
                for to in 0..count {
                    reaches[from][to] |= reaches[from][via] && reaches[via][to];
                }
            }
        }
        assert!((0..count).any(|i| reaches[i][i]), "expected a numeric loop: {body}");
        for (i, block) in main.blocks.iter().enumerate() {
            if reaches[i][i] {
                assert!(block.insts.iter().all(|inst| !matches!(inst.kind, ir::InstKind::VariantNew { .. })),
                    "variant.new inside loop: {body}\n{module}");
            }
        }
        if body.contains("[<]") {
            assert!(main.blocks.iter().flat_map(|b| &b.insts)
                .all(|inst| !matches!(inst.kind, ir::InstKind::VariantNew { .. })),
                "comparison needs no Maybe: {body}\n{module}");
        }
    }
}

// #1570: exact OIR equality includes reads, builders and traversals before optimization.
#[test]
fn element_shorthand_oir_equivalence() {
    for (short, full) in [
        ("[1, 2].map($ * $).size();", "[1, 2].map() -> x { x * x; }.size();"),
        ("[1, 2].filter($ > 0).map($ + 1).size();", "[1, 2].filter() -> x { x > 0; }.map() -> x { x + 1; }.size();"),
        ("[[1, 2]].map($.filter($ > 1)).size();", "[[1, 2]].map() -> xs { xs.filter() -> x { x > 1; }; }.size();"),
        ("(1..4).map($ * 2).size();", "(1..4).map() -> x { x * 2; }.size();"),
    ] {
        for passes in ["none", "all"] {
            let listing = |body: &str| {
                let text = format!("module app v1.0.0; main() is int {{ {body} }}");
                let source = SourceFile::new("test.ok", text).unwrap();
                let ast = syntax::parse(&source, &Default::default()).unwrap();
                let module = okkama_compiler::lowering::with_passes(passes, || lower_program(&ast)).unwrap();
                ir::verify(&module).unwrap();
                module.to_string()
            };
            assert_eq!(listing(short), listing(full), "passes={passes}: {short}");
        }
    }
}

// #1570: no special runtime or optimizer path is needed.
#[test]
fn element_shorthand_sparrow_equivalence() {
    for (short, full, expected) in [
        ("[1].map([2].reduce($) -> sum, x { sum + x; })[0];", "[1].map() -> outer { [2].reduce(outer) -> sum, x { sum + x; }; }[0];", 3),
        ("[true, false].filter($&&true).size();", "[true, false].filter() -> x { x && true; }.size();", 1),
        ("let xs = [1, 2]; (xs...).map($ * 2)[1];", "let xs = [1, 2]; (xs...).map() -> x { x * 2; }[1];", 4),
        ("let xs = [1, 2]; (xs...).filter($ > 1)[0];", "let xs = [1, 2]; (xs...).filter() -> x { x > 1; }[0];", 2),
        ("[1, 2, 3].map($ * $).reduce(0) -> a, x { a + x; };", "[1, 2, 3].map() -> x { x * x; }.reduce(0) -> a, x { a + x; };", 14),
        ("(1..5).filter($ > 2).map($ * 2).first();", "(1..5).filter() -> x { x > 2; }.map() -> x { x * 2; }.first();", 6),
        ("[[1, 2], [3]].map($.filter($ > 1)).first().first();", "[[1, 2], [3]].map() -> xs { xs.filter() -> x { x > 1; }; }.first().first();", 2),
    ] {
        for passes in ["none", "all"] {
            for body in [short, full] {
                let text = format!("module app v1.0.0; main() is int {{ {body} }}");
                let source = SourceFile::new("test.ok", text).unwrap();
                let ast = syntax::parse(&source, &Default::default()).unwrap();
                let module = okkama_compiler::lowering::with_passes(passes, || lower_program(&ast)).unwrap();
                let spb = okkama_compiler::codegen::sparrow::generate(&module).unwrap();
                assert_eq!(sparrow_core::run(okkama_sparrow::encode(&spb).unwrap()).unwrap(), expected);
            }
        }
    }
}

// #1570: opt-in release A/B; report observations, avoid a noisy timing assertion.
#[test]
#[ignore = "release-mode measurement; run explicitly with --ignored --nocapture"]
fn element_shorthand_release_ab() {
    use std::time::Instant;
    let bodies = [
        "(0..1000).filter($ > 100).map($ * $).size();",
        "(0..1000).filter() -> x { x > 100; }.map() -> x { x * x; }.size();",
    ];
    let compile = |body: &str| {
        let text = format!("module app v1.0.0; main() is int {{ {body} }}");
        let source = SourceFile::new("ab.ok", text).unwrap();
        let ast = syntax::parse(&source, &Default::default()).unwrap();
        let module = okkama_compiler::lowering::with_passes("none", || lower_program(&ast)).unwrap();
        let spb = okkama_compiler::codegen::sparrow::generate(&module).unwrap();
        okkama_sparrow::encode(&spb).unwrap()
    };
    let bytes = bodies.map(compile);
    assert_eq!(bytes[0], bytes[1], "identical SPB includes the same runtime work");
    let mut compilation = [Vec::new(), Vec::new()];
    let mut execution = [Vec::new(), Vec::new()];
    // Alternate A/B and B/A; discard warmup. Batch timings reduce clock noise.
    for sample in 0..25 {
        for index in if sample % 2 == 0 { [0, 1] } else { [1, 0] } {
            let start = Instant::now();
            for _ in 0..20 { std::hint::black_box(compile(bodies[index])); }
            let compiled = start.elapsed() / 20;
            let start = Instant::now();
            for _ in 0..20 { assert_eq!(sparrow_core::run(bytes[index].clone()).unwrap(), 899); }
            if sample >= 4 {
                compilation[index].push(compiled);
                execution[index].push(start.elapsed() / 20);
            }
        }
    }
    for (index, name) in ["short", "full"].iter().enumerate() {
        compilation[index].sort();
        execution[index].sort();
        eprintln!("#1570 {name}: median compile={:?}, execution={:?} (21 samples x20, passes=none, 1000 elements, identical SPB)", compilation[index][10], execution[index][10]);
    }
}

// #1570: type-check and lower the TAP fixture without running it.
#[test]
fn element_shorthand_tap_fixture_checks() {
    let module = element_shorthand_linked(include_str!("../../../../t/op/element-shorthand.ok"));
    ir::verify(&module).unwrap();
}

// #1570: resolve imported iteration roles in focused regression programs.
fn element_shorthand_linked(text: &str) -> ir::Module {
    use okkama_compiler::lowering::{LoadedModule, ModuleLoader};
    struct Library;
    impl ModuleLoader for Library {
        fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
            let file = if path == "tap" { root.join("t/support/tap.ok") } else { root.join("std").join(format!("{path}.ok")) };
            if !file.is_file() { return Ok(None); }
            let source = SourceFile::new(file.to_string_lossy().to_string(), std::fs::read_to_string(&file).unwrap()).unwrap();
            let program = syntax::parse(&source, &Default::default()).unwrap();
            Ok(Some(LoadedModule { id: source.name().into(), source, program: prune::strip_test_items(program) }))
        }
    }
    let source = SourceFile::new("element-shorthand.ok", text).unwrap();
    let program = syntax::parse(&source, &Default::default()).unwrap();
    okkama_compiler::lowering::lower_linked(&program, source.name(), &mut Library).unwrap()
}

// #1570: an Iterating object's own actions do not bind a nested element.
#[test]
fn element_shorthand_iterating_ordinary_methods() {
    let text = r#"module app v1.0.0;
import "collections/iteration" take Iterating, Cursor;
object C does Iterating<int> {
    C();
    cursor() is Cursor<int> { [7].cursor(); }
    map(x is int) is @int { [x + 10]; }
    filter(x is int) is @int { [x + 20]; }
}
main() is int { BODY }
"#;
    for (body, expected) in [
        ("[1].map(C().map($)[0] + $)[0];", 12),
        ("[1].map(C().filter($)[0] + $)[0];", 22),
        ("[1].map(C().map($)[0] + C().filter($)[0] + $)[0];", 33),
    ] {
        for passes in ["none", "all"] {
            let module = okkama_compiler::lowering::with_passes(passes, || element_shorthand_linked(&text.replace("BODY", body)));
            ir::verify(&module).unwrap();
            let spb = okkama_compiler::codegen::sparrow::generate(&module).unwrap();
            assert_eq!(sparrow_core::run(okkama_sparrow::encode(&spb).unwrap()).unwrap(), expected);
        }
    }
}

// #1570: preserve unpacked variadic values for both short and explicit bodies.
#[test]
fn element_shorthand_unpacked_variadic_equivalence() {
    for operation in ["map", "filter"] {
        let body = if operation == "map" { "$ * 2" } else { "$ > 1" };
        for call in [
            format!("(xs...).{operation}({body})"),
            format!("(xs...).{operation}() -> x {{ {}; }}", body.replace('$', "x")),
        ] {
            let text = format!("module app v1.0.0; object Values {{ Values(); select(xs is ...int) is @int {{ {call}; }} }} main() is int {{ Values().select(1, 2)[0]; }}");
            let source = SourceFile::new("test.ok", text).unwrap();
            let ast = syntax::parse(&source, &Default::default()).unwrap();
            for passes in ["none", "all"] {
                let module = okkama_compiler::lowering::with_passes(passes, || lower_program(&ast)).unwrap();
                ir::verify(&module).unwrap();
                let spb = okkama_compiler::codegen::sparrow::generate(&module).unwrap();
                assert_eq!(sparrow_core::run(okkama_sparrow::encode(&spb).unwrap()).unwrap(), 2);
            }
        }
    }
}


/// #1568: constant literal membership must not allocate a temporary sequence.
#[test]
fn membership_avoids_materialization() {
    for body in [
        "if 2 in [1, 2, 3] { 1; } else { 0; }",
        "if \"b\" in [\"a\", \"b\"] { 1; } else { 0; }",
        "if true in [false, true] { 1; } else { 0; }",
        "if 2 in 1..1000000 { 1; } else { 0; }",
        "let r = 1..=1000000; if 2 in r { 1; } else { 0; }",
    ] {
        let listing = main_listing(body);
        for forbidden in ["array.new", "builder.", "array.get", "array.len"] {
            assert!(!listing.contains(forbidden), "{body}: {forbidden}\n{listing}");
        }
    }
}

/// #1568: membership retains the ordinary reversed-range trap, before any bounds query.
#[test]
fn membership_reversed_range_traps() {
    for body in [
        "if 2 in 5..1 { 1; } else { 0; }",
        "let r = 5..=1; if 2 in r { 1; } else { 0; }",
    ] {
        let listing = main_listing(body);
        assert!(listing.contains("trap range \"Range start must be less than or equal to range end\""), "{listing}");
        assert!(!listing.contains("array.new"), "{listing}");
    }
}

/// #1568 review: a diverging value stops before the collection is evaluated.
#[test]
fn membership_review_panic_evaluation_order() {
    let left = main_listing("let found = (panic \"left\") in (panic \"right\"); 0;");
    assert!(left.contains("panic ") && left.contains("\"left\""), "{left}");
    assert!(!left.contains("\"right\""), "{left}");
    let right = main_listing("let found = 1 in (panic \"right\"); 0;");
    assert!(right.contains("panic ") && right.contains("\"right\""), "{right}");
}
