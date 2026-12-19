//! Lowering `enum` и `match`: `enum.case`, `enum.eq`, ленивые образцы,
//! полное покрытие enum и диагностика в формате Perl-интерпретатора.

use okkama_compiler::SourceFile;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoweringError, lower_program};
use okkama_compiler::syntax::{self, ParseOptions, prune};

fn lower(text: &str) -> Result<ir::Module, LoweringError> {
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    lower_program(&prune::strip_test_items(program))
}

fn listing(text: &str) -> String {
    let module = lower(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    ir::verify(&module).expect("lowering output verifies");
    module.to_string()
}

#[test]
fn a_covering_enum_match_skips_the_last_test() {
    assert_eq!(
        listing(
            "module app v1.0.0; enum Light = (red, amber, green); main() is int { \
             let l = Light.amber; \
             match l { case Light.red { 1; } case Light.amber, Light.green { 2; } } }"
        ),
        concat!(
            "oir 2 high\n",
            "module app v1.0.0\n",
            "requires core\n",
            "entry @main\n",
            "\n",
            "enum Light = (red, amber, green)\n",
            "\n",
            "func @main() -> int [entry] {\n",
            "^b0:\n",
            "    %0: Light = enum.case Light.amber\n",
            "    %1: Light = enum.case Light.red\n",
            "    %2: bool = enum.eq %0, %1\n",
            "    cond %2, ^b1, ^b2\n",
            "^b1:\n",
            "    %3: int = const 1\n",
            "    br ^b3(%3)\n",
            "^b2:\n",
            "    %4: int = const 2\n",
            "    br ^b3(%4)\n",
            "^b3(%5: int):\n",
            "    ret %5\n",
            "}\n",
        )
    );
}

#[test]
fn case_patterns_are_tested_lazily_left_to_right() {
    // The subject is a parameter: constants would fold (`fold`, #56).
    let text = listing(
        "module app v1.0.0; object M { M(); pick(n is int) is int { match n { case 1, 2 { 5; } else { 6; } } } } main() is int { M().pick(2); }",
    );
    let start = text.find("func @M.pick").expect("pick is printed");
    let end = start + text[start..].find("\n}\n").expect("end of pick") + 3;
    assert_eq!(
        &text[start..end],
        concat!(
            "func @M.pick(%0: M, %1: int) -> int [method M] {\n",
            "^b0:\n",
            "    %2: int = const 1\n",
            "    %3: bool = int.eq %1, %2\n",
            "    cond %3, ^b1, ^b2\n",
            "^b1:\n",
            "    %4: bool = const true\n",
            "    br ^b3(%4)\n",
            "^b2:\n",
            "    %5: int = const 2\n",
            "    %6: bool = int.eq %1, %5\n",
            "    br ^b3(%6)\n",
            "^b3(%7: bool):\n",
            "    cond %7, ^b4, ^b5\n",
            "^b4:\n",
            "    %8: int = const 5\n",
            "    br ^b6(%8)\n",
            "^b5:\n",
            "    %9: int = const 6\n",
            "    br ^b6(%9)\n",
            "^b6(%10: int):\n",
            "    ret %10\n",
            "}\n",
        )
    );
}

#[test]
fn enum_and_match_rule_violations_are_semantic_errors() {
    let decls = "enum Color = (red, blue); enum Light = (red, green);";
    for (text, expected) in [
        (
            "enum Color = (red, red); main() is int { 0; }".to_string(),
            "Enum \"Color\" already has case \"red\"",
        ),
        (
            "enum Color = (red); enum Color = (blue); main() is int { 0; }".to_string(),
            "Enum \"Color\" is already declared",
        ),
        (
            "object Color { Color() {} } enum Color = (red); main() is int { 0; }".to_string(),
            "Enum \"Color\" is already declared",
        ),
        (
            format!("{decls} main() is int {{ let c = Color.purple; 0; }}"),
            "Enum \"Color\" has no case \"purple\"",
        ),
        (
            format!("{decls} main() is int {{ let s = Color.red == Light.red; 0; }}"),
            "Cannot compare Color and Light",
        ),
        (
            format!("{decls} main() is int {{ let c is Color = Light.green; 0; }}"),
            "Cannot initialize variable \"c\" of type Color with Light",
        ),
        (
            format!(
                "{decls} main() is int {{ match Color.red {{ case 1 {{ 5; }} else {{ 6; }} }} }}"
            ),
            "Cannot compare Color and int",
        ),
        (
            "main() is int { let n = 1; match n { case \"1\" { 1; } else { 2; } } }".to_string(),
            "Cannot compare int and string",
        ),
    ] {
        let error = lower(&format!("module app v1.0.0; {text}")).unwrap_err();
        assert!(
            matches!(error, LoweringError::Invalid { .. }),
            "{text}: {error:?}"
        );
        assert_eq!(error.message(), expected, "{text}");
    }
}

/// #966: a value of an enum is one of its cases, so an enum with no cases is
/// a semantic error at its name, plain or `is Error`, before any IR exists.
#[test]
fn an_enum_without_cases_is_rejected_at_its_name() {
    for decl in ["enum E = ();", "enum E is Error = ();", "enum E<T> = ();"] {
        let text = format!("module app v1.0.0; {decl} main() is int {{ 0; }}");
        let error = lower(&text).unwrap_err();
        assert!(matches!(error, LoweringError::Invalid { .. }), "{decl}: {error:?}");
        assert_eq!(error.message(), "Enum \"E\" has no cases; an enum needs at least one", "{decl}");
        let name = text.find("enum E").unwrap() + 5;
        assert_eq!((error.span().start as usize, error.span().end as usize), (name, name + 1), "{decl}");
    }
}

/// #966: one case is enough; such an enum lowers to verified IR.
#[test]
fn an_enum_with_one_case_lowers() {
    for decl in ["enum E = (only);", "enum E is Error = (failed(message is string));", "enum E = (only,);"] {
        let text = format!("module app v1.0.0; {decl} main() is int {{ 0; }}");
        let module = lower(&text).unwrap_or_else(|error| panic!("{decl}: {error}"));
        ir::verify(&module).unwrap_or_else(|error| panic!("{decl}: {error}"));
    }
}

/// The listing of action `name` in `text`.
fn action_listing(text: &str, name: &str) -> String {
    let text = listing(text);
    let start = text.find(&format!("func @{name}")).expect("the action is printed");
    let end = start + text[start..].find("\n}\n").expect("end of the action") + 3;
    text[start..end].to_string()
}

/// #288: a flat variant match reads the tag once, tests the cases in source
/// order, skips the last test when the cases are complete, and reads a
/// payload only in the arm whose case was proven.
#[test]
fn a_flat_variant_match_tests_the_tag_in_order() {
    let text = "module app v1.0.0; enum Shape = (dot, circle(r is int), rect(w is int, h is int)); \
                object G { G(); area(s is Shape) is int { match s { case Shape.circle(r) { r; } \
                case Shape.rect(w, _) { w; } case Shape.dot { 0; } } } } main() is int { G().area(Shape.dot); }";
    assert_eq!(
        action_listing(text, "G.area"),
        concat!(
            "func @G.area(%0: G, %1: $variant_Shape_0) -> int [method G] {\n",
            "^b0:\n",
            "    %2: int = variant.tag %1\n",
            "    %3: int = const 1\n",
            "    %4: bool = int.eq %2, %3\n",
            "    cond %4, ^b1, ^b2\n",
            "^b1:\n",
            "    %5: int = variant.get %1, 1.0\n",
            "    br ^b5(%5)\n",
            "^b2:\n",
            "    %6: int = const 2\n",
            "    %7: bool = int.eq %2, %6\n",
            "    cond %7, ^b3, ^b4\n",
            "^b3:\n",
            "    %8: int = variant.get %1, 2.0\n",
            "    br ^b5(%8)\n",
            "^b4:\n",
            "    %9: int = const 0\n",
            "    br ^b5(%9)\n",
            "^b5(%10: int):\n",
            "    ret %10\n",
            "}\n",
        )
    );
}

/// #288: a nested match follows a decision tree. Each payload it tests is
/// read once on a path, under the branch that proved its parent's case, and
/// its tag read once; an arm's binding reuses the payload the tree read; an
/// arm several paths reach is lowered once, in its own block.
#[test]
fn a_nested_variant_match_reads_each_payload_once_under_its_case() {
    let text = "module app v1.0.0; enum Pair = (both(first is Maybe<int>, second is Maybe<int>), none); \
                object G { G(); pick(p is Pair) is int { match p { case Pair.both(Maybe.some(x), Maybe.none) { x; } \
                case Pair.both(_, Maybe.some(y)) { y; } case Pair.both(_, _) { 7; } case Pair.none { 0; } } } } \
                main() is int { G().pick(Pair.none); }";
    assert_eq!(
        action_listing(text, "G.pick"),
        concat!(
            "func @G.pick(%0: G, %1: $variant_Pair_0) -> int [method G] {\n",
            "^b0:\n",
            "    %2: int = variant.tag %1\n",
            "    %3: int = const 0\n",
            "    %4: bool = int.eq %2, %3\n",
            "    cond %4, ^b1, ^b7\n",
            // `first` is read only once the case `both` is proven; `some` is case 0.
            "^b1:\n",
            "    %5: $variant_Maybe_1 = variant.get %1, 0.0\n",
            "    %6: int = variant.tag %5\n",
            "    %7: int = const 0\n",
            "    %8: bool = int.eq %6, %7\n",
            "    cond %8, ^b2, ^b4\n",
            "^b2:\n",
            "    %9: $variant_Maybe_1 = variant.get %1, 0.1\n",
            "    %10: int = variant.tag %9\n",
            "    %11: int = const 1\n",
            "    %12: bool = int.eq %10, %11\n",
            "    cond %12, ^b3, ^b5\n",
            // `x` is the payload of the `first` the tree read.
            "^b3:\n",
            "    %13: int = variant.get %5, 0.0\n",
            "    br ^b8(%13)\n",
            "^b4:\n",
            "    %14: $variant_Maybe_1 = variant.get %1, 0.1\n",
            "    %15: int = variant.tag %14\n",
            "    %16: int = const 0\n",
            "    %17: bool = int.eq %15, %16\n",
            "    cond %17, ^b5, ^b6\n",
            // The arm `both(_, some(y))`, reached from two paths, lowered once.
            "^b5:\n",
            "    %18: $variant_Maybe_1 = variant.get %1, 0.1\n",
            "    %19: int = variant.get %18, 0.0\n",
            "    br ^b8(%19)\n",
            "^b6:\n",
            "    %20: int = const 7\n",
            "    br ^b8(%20)\n",
            "^b7:\n",
            "    %21: int = const 0\n",
            "    br ^b8(%21)\n",
            "^b8(%22: int):\n",
            "    ret %22\n",
            "}\n",
        )
    );
}

#[test]
fn array_patterns_lower_checked_structure() {
    // #1601: no comparison arrays, no slice for ignored rests, safe nested composition.
    for pattern in ["[1, _..., 2]", "[[1], [2]]", "[E.data(1)]"] {
        let (ty, value, decl) = if pattern.starts_with("[[") { ("@@int", "[[1], [2]]", "") }
            else if pattern.contains("E.") { ("@E", "[E.data(1)]", "enum E = (data(x is int));") }
            else { ("@int", "[1, 2]", "") };
        let text = listing(&format!("module app v1.0.0; {decl} object A {{ A(); f(xs is {ty}) is int {{ match xs {{ case {pattern}: 1; else {{ 0; }} }} }} }} main() is int {{ A().f({value}); }}"));
        let method = text.split("func @A.f").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert!(!method.contains("array.new"), "{method}");
        assert!(!method.contains("array.slice"), "{method}");
        assert!(method.find("array.len").unwrap() < method.find("array.get").unwrap(), "{method}");
    }
    listing("module app v1.0.0; enum E = (data(xs is @int)); object A { A(); f(e is E) is int { match e { case E.data([x, tail...]) if x > 0: tail.size(); else { 0; } } } } main() is int { A().f(E.data([1, 2])); }");
}

#[test]
fn array_patterns_rest_is_lazy_and_shared_with_guard() {
    // #1601: count the slice in a method whose input cannot be constant folded.
    for (body, slices) in [
        ("case [rest...]: 1;", 0),
        ("case [rest...] if rest.size() > 0: rest.size(); else { 0; }", 1),
        ("case [first, rest...]: rest.size(); else { 0; }", 1),
    ] {
        let text = listing(&format!("module app v1.0.0; object A {{ A(); f(xs is @int) is int {{ match xs {{ {body} }} }} }} main() is int {{ A().f([1, 2]); }}"));
        let method = text.split("func @A.f").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert_eq!(method.matches("array.slice").count(), slices, "{method}");
    }
}

#[test]
fn array_patterns_resource_subjects_verify() {
    listing("module app v1.0.0; object A { A(); f(xs is @int) is () is int { match xs { case [rest...]: () is int { rest.size(); }; } } } main() is int { A().f([1, 2])(); }");
    // #1601: borrowed elements, rejected guards, retained slices and temporary subjects.
    listing("module app v1.0.0; object R { R(); destroy {} } object A { A(); f(xs is @R) is @R { match xs { case [head, tail...] if tail.size() > 1: [head]; case [_, tail...]: tail; else { []; } } } } main() is int { let kept = A().f([R(), R()]); kept.size(); }");
}

#[test]
fn array_patterns_tap_compiles_without_execution() {
    // #1601: compile the real TAP source and its imports, but never execute it on the host.
    use okkama_compiler::lowering::{self, LoadedModule, ModuleLoader};
    struct Imports;
    impl ModuleLoader for Imports {
        fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
            let file = if path == "tap" { root.join("t/support/tap.ok") } else { root.join("std").join(format!("{path}.ok")) };
            if !file.is_file() { return Ok(None); }
            let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
            let id = file.to_string_lossy().to_string();
            let source = SourceFile::new(id.clone(), text).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).map_err(|e| format!("{id}: {e:?}"))?;
            Ok(Some(LoadedModule { id, source, program: prune::strip_test_items(program) }))
        }
        fn read(&mut self, id: &str) -> Option<String> { std::fs::read_to_string(id).ok() }
    }
    let source = SourceFile::new("array-patterns.ok", include_str!("../../../../t/op/array-patterns.ok")).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let module = lowering::lower_linked(&program, source.name(), &mut Imports).expect("TAP source compiles");
    ir::verify(&module).unwrap();
}

#[test]
fn array_patterns_prefix_suffix_cost_matches_manual_checks() {
    // #1601: work depends on fixed positions, independently of the skipped array length.
    for (body, label) in [
        ("match xs { case [1, _..., 9]: true; else { false; } }", "pattern"),
        ("xs.size() >= 2 && xs[0] == 1 && xs[xs.size() - 1] == 9", "manual"),
    ] {
        let text = listing(&format!("module app v1.0.0; object A {{ A(); f(xs is @int) is bool {{ {body}; }} }} main() is int {{ if A().f([1, 9]) {{ 1; }} else {{ 0; }} }}"));
        let method = text.split("func @A.f").nth(1).unwrap().split("\n}\n").next().unwrap();
        assert_eq!(method.matches("array.get").count(), 2, "{label}: {method}");
        assert!(!method.contains("array.slice"), "{label}: {method}");
        assert!(!method.contains("array.new"), "{label}: {method}");
    }
}
