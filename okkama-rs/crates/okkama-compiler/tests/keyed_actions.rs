//! Static keys are independent of overload identity and ordinary argument binding.
use okkama_compiler::{SourceFile, analysis::{self, SourceModule}, syntax::{self, ParseOptions}};

fn errors(text: &str) -> Vec<analysis::SemanticError> {
    let file = SourceFile::new("keyed.ok", format!("module keyed; {text}")).unwrap();
    let program = syntax::parse(&file, &ParseOptions::default()).unwrap();
    analysis::analyze(vec![SourceModule { path: "keyed".into(), program: &program, imports: vec![], source: Some(&file) }]).err().unwrap_or_default()
}
const FAMILY: &str = r#"
object Messages {
    Messages();
    text(=> "hello", name is string) is string { name; }
    text(=> "debug" as key, message is string) is string { key + ": " + message; }
    text(=> "empty") is string { "empty"; }
}
"#;
#[test]
fn identical_shapes_and_ordinary_action_coexist() {
    assert!(errors(&format!(r#"{FAMILY} main() is int {{ let m = Messages(); m.text(=> "hello", "Ada"); m.text(=> "debug", message: "OK"); 0; }}"#)).is_empty());
    assert!(errors(r#"object A { A(); f() is int { self.f(=> "x"); } f(=> "x") is int { 1; } } main() is int { A().f(); }"#).is_empty());
}
#[test]
fn unused_variant_result_is_checked() {
    let found = errors(r#"object A { A(); f(=> "unused") is int { "bad"; } }"#);
    assert!(found.iter().any(|e| e.message.contains("int") && e.message.contains("string")), "{found:?}");
}
#[test]
fn duplicate_keys_compare_evaluated_values_and_report_both_sites() {
    let text = r#"const KEY = "a" + "/b"; object A { A(); f(=> KEY) is int { 1; }
    f(=> "a/b") is int { 2; } }"#;
    let found = errors(text);
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].message.contains("duplicate key"));
    let prefix = "module keyed; ".len() as u32;
    let at = text.rfind("\"a/b\"").unwrap() as u32 + prefix;
    assert_eq!(found[0].span, okkama_compiler::source::Span::new(at, at + 5));
}
#[test]
fn selected_key_does_not_fall_back_to_another_signature() {
    let found = errors(&format!(r#"{FAMILY} main() is int {{ Messages().text(=> "hello", message: "wrong"); 0; }}"#));
    assert!(found.iter().any(|e| e.message.contains("hello") && e.message.contains("name")), "{found:?}");
    assert!(found.iter().all(|e| !e.message.contains("debug") && !e.message.contains("$key$")), "{found:?}");
}
#[test]
fn missing_arrow_has_a_hint() {
    let found = errors(&format!(r#"{FAMILY} main() is int {{ Messages().text("empty"); 0; }}"#));
    assert!(found.iter().any(|e| e.message.contains("add `=>`")), "{found:?}");
}
#[test]
fn key_is_constant_and_cannot_clash_with_parameters() {
    for body in [r#"f(=> "x" as key, key is string) is string { key; }"#, r#"f(=> "x" as key) is string { key = "y"; key; }"#] {
        let found = errors(&format!("object A {{ A(); {body} }}"));
        assert!(!found.is_empty());
    }
}
fn reject_key_at_its_span(key: &str) {
    let text = format!(r#"{FAMILY} main() is int {{ let page = "empty"; Messages().text(=> {key}); 0; }}"#);
    let found = errors(&text);
    assert_eq!(found.len(), 1, "{found:?}");
    let at = text.rfind(key).unwrap() as u32 + "module keyed; ".len() as u32;
    assert_eq!(found[0].span, okkama_compiler::source::Span::new(at, at + key.len() as u32));
}
#[test]
fn local_variable_key_is_refused_at_key_span() { reject_key_at_its_span("page"); }
#[test]
fn wrong_key_type_is_refused_at_key_span() { reject_key_at_its_span("42"); }
#[test]
fn computed_key_expression_is_refused_at_key_span() { reject_key_at_its_span("\"empty\" + \"\""); }

#[test]
fn unknown_key_suggests_close_spelling_at_key_span() {
    let found = errors(&format!(r#"{FAMILY} main() is int {{ Messages().text(=> "helo", name: "Ada"); 0; }}"#));
    assert_eq!(found[0].message, "Messages.text has no key \"helo\". Did you mean \"hello\"?");
}
#[test]
fn formatting_round_trip_preserves_comments_and_key_argument() {
    let text = format!(r#"module keyed; {FAMILY} main() is int {{ Messages().text(=> /* key */ "hello", /* arg */ name: "Ada"); 0; }}"#);
    let once = syntax::format::format(&SourceFile::new("keyed.ok", text).unwrap()).unwrap();
    let again = syntax::format::format(&SourceFile::new("keyed.ok", once.clone()).unwrap()).unwrap();
    assert_eq!(once, again);
    for part in ["=>", "/* key */", "/* arg */", "\"hello\""] { assert!(once.contains(part), "{once}"); }
}

macro_rules! rejected_call {
    ($test:ident, $call:expr, $message:expr) => {
        #[test]
        fn $test() {
            let call = $call;
            let text = format!(r#"{FAMILY} main() is int {{ let name = "Ada"; let message = "x"; {call}; 0; }}"#);
            let found = errors(&text);
            assert!(found.iter().any(|error| error.message.contains($message)), "{found:?}");
            assert!(found.iter().all(|error| !error.message.contains("$key$")), "{found:?}");
            let start = text.rfind(call).unwrap() as u32 + "module keyed; ".len() as u32;
            assert!(found.iter().any(|error| error.span == okkama_compiler::source::Span::new(start, start + call.len() as u32)), "{found:?}");
        }
    }
}
rejected_call!(missing_required_argument, "Messages().text(=> \"hello\")", "name is string");
rejected_call!(extra_argument_on_empty_variant, "Messages().text(=> \"empty\", :name)", "empty");
rejected_call!(wrong_argument_name, "Messages().text(=> \"hello\", :message)", "name is string");
rejected_call!(wrong_argument_type, "Messages().text(=> \"hello\", name: 42)", "name is string");
rejected_call!(mixed_argument_forms, "Messages().text(=> \"hello\", name, :message)", "cannot mix");

#[test]
fn duplicate_argument_marks_the_second_name() {
    let text = format!(r#"{FAMILY} main() is int {{ let name = "Ada"; Messages().text(=> "hello", :name, :name); 0; }}"#);
    let found = errors(&text);
    let duplicate = found.iter().find(|error| error.message == "Duplicate argument \"name\"; selected Messages.text(=> \"hello\", name is string) is string").unwrap();
    let start = text.rfind(":name").unwrap() as u32 + 1 + "module keyed; ".len() as u32;
    assert_eq!(duplicate.span, okkama_compiler::source::Span::new(start, start + 4));
}

fn bad_arrow_recovers(call: &str, token: &str) {
    let text = format!("module app; main() is int {{ {call}; 0; }} object Survives {{ Survives(); }}");
    let file = SourceFile::new("keyed.ok", &text).unwrap();
    let parsed = syntax::parse_recovering(&file, &ParseOptions::default());
    assert!(!parsed.diagnostics.is_empty());
    let span = parsed.diagnostics[0].span;
    assert_eq!(&text[span.start as usize..span.end as usize], token);
    assert!(parsed.program.unwrap().items.iter().any(|item| matches!(item, syntax::ast::Item::Object(object) if object.name.text == "Survives")));
}
#[test]
fn missing_key_has_local_syntax_error_and_recovers() { bad_arrow_recovers("m.text(=>)", ")"); }
#[test]
fn misplaced_arrow_has_local_syntax_error_and_recovers() { bad_arrow_recovers("m.text(:name, => \"hello\")", "=>"); }
#[test]
fn repeated_arrow_has_local_syntax_error_and_recovers() { bad_arrow_recovers("m.text(=> => \"hello\")", "=>"); }

#[test]
fn lowering_uses_distinct_direct_targets_and_substitutes_key_constants() {
    let text = r#"module keyed;
object M {
    M();
    f(=> "a/b") is int { 1; }
    f(=> "a_b") is int { 2; }
    f(=> "a-b") is int { 3; }
    text(=> "debug" as key, message is string) is string { key + ": " + message; }
}
main() is int { let m = M(); m.f(=> "a/b") + m.f(=> "a_b") + m.f(=> "a-b") + m.text(=> "debug", "OK").length(); }
"#;
    let file = SourceFile::new("keyed.ok", text).unwrap();
    let program = syntax::parse(&file, &ParseOptions::default()).unwrap();
    let module = okkama_compiler::lowering::with_passes("none", || okkama_compiler::lowering::lower_program(&program)).unwrap();
    okkama_compiler::ir::verify(&module).unwrap();
    let ir = module.to_string();
    for i in 0..3 {
        assert!(ir.contains(&format!("func @M.f$key${i}(%0: M) -> int")), "{ir}");
        assert!(ir.contains(&format!("call @M.f$key${i}(")), "{ir}");
    }
    for key in ["a/b", "a_b", "a-b"] { assert!(!ir.contains(&format!("const {key:?}")), "{ir}"); }
    assert!(ir.contains("func @M.text$key$3(%0: M, %1: str) -> str"), "{ir}");
    assert!(ir.contains("const \"debug\""), "{ir}");
}

#[test]
fn lexer_keeps_key_arrow_atomic() {
    use syntax::token::TokenKind;
    let tokens = syntax::lexer::lex("=> = >").tokens;
    assert_eq!(tokens.iter().map(|token| token.kind).collect::<Vec<_>>(), [TokenKind::KeyArrow, TokenKind::Equal, TokenKind::Greater, TokenKind::Eof]);
    assert_eq!(tokens[0].span, okkama_compiler::source::Span::new(0, 2));
}

#[test]
fn nested_header_is_rejected_with_flat_hint() {
    let file = SourceFile::new("keyed.ok", "module app; object M { M(); f(=> key is string) is int {} }").unwrap();
    let found = syntax::parse(&file, &ParseOptions::default()).unwrap_err();
    assert!(found.iter().any(|error| error.message.contains("flat keyed action")), "{found:?}");
    let at = file.text().find("key is").unwrap() as u32 + 4;
    assert_eq!(found[0].span, okkama_compiler::source::Span::new(at, at + 2));
}

#[test]
fn dynamic_call_key_is_refused_without_executing_it() {
    let found = errors(&format!(r#"{FAMILY} main() is int {{ Messages().text(=> Messages().text(=> "empty")); 0; }}"#));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("literal, qualified enum variant or const"));
}

const LOGIN: &str = r#"object Pages { Pages(); render(=> "auth/login", email is string, password is string) is string { email + password; }
    render(=> "feedback/thanks", name is string) is string { name; }
    render(=> "about2", title is string) is string { title; }
    render(=> "about") is string { "about"; } }"#;
macro_rules! missing_login {
    ($test:ident, $call:expr) => {
        #[test]
        fn $test() {
            let call = $call;
            let text = format!("{LOGIN} main() is int {{ let email = \"a\"; {call}; 0; }}");
            let found = errors(&text);
            let error = found.iter().find(|error| error.message.contains("auth/login")).unwrap();
            assert!(error.message.contains("email is string") && error.message.contains("password is string"), "{found:?}");
            for key in ["feedback/thanks", "about2", "about\""] { assert!(!error.message.contains(key)); }
            let at = text.rfind(call).unwrap() as u32 + "module keyed; ".len() as u32;
            assert_eq!(error.span, okkama_compiler::source::Span::new(at, at + call.len() as u32));
        }
    }
}
missing_login!(login_requires_both_parameters, "Pages().render(=> \"auth/login\")");
missing_login!(login_requires_the_remaining_parameter, "Pages().render(=> \"auth/login\", :email)");

#[test]
fn multiline_formatter_keeps_the_key_on_its_own_line() {
    let text = format!("module keyed; {LOGIN} main() is int {{ Pages().render(\n=> \"auth/login\",\nemail: \"a\",\npassword: \"b\"\n); 0; }}");
    let formatted = syntax::format::format(&SourceFile::new("keyed.ok", text).unwrap()).unwrap();
    assert!(formatted.lines().any(|line| line.trim() == "=> \"auth/login\","), "{formatted}");
    let again = syntax::format::format(&SourceFile::new("keyed.ok", formatted.clone()).unwrap()).unwrap();
    assert_eq!(formatted, again);
}

#[test]
fn declaration_keys_obey_the_expression_tree_budget_before_std_path_rewriting() {
    let key = std::iter::repeat_n("ns", 300).collect::<Vec<_>>().join(".");
    let file = SourceFile::new("keyed.ok", format!("module app; object M {{ M(); f(=> {key}) is int {{ 1; }} }}")).unwrap();
    let errors = syntax::parse(&file, &ParseOptions::default()).unwrap_err();
    assert!(errors.iter().any(|error| error.message.contains("nesting is too deep")), "{errors:?}");
}


fn error_at(text: &str, fragment: &str, message: &str) {
    let found = errors(text);
    let at = text.rfind(fragment).unwrap() as u32 + "module keyed; ".len() as u32;
    let span = okkama_compiler::source::Span::new(at, at + fragment.len() as u32);
    assert!(found.iter().any(|error| error.span == span && error.message.contains(message)), "{found:?}, wanted {span:?}");
}
macro_rules! key_type_error {
    ($name:ident, $first:expr, $second:expr) => { #[test] fn $name() {
        error_at(&format!("object A {{ A(); f(=> {}) is int {{ 1; }} f(=> {}) is int {{ 2; }} }}", $first, $second), $second, "inconsistent key type");
        error_at(&format!("object A {{ A(); f(=> {}) is int {{ 1; }} }} main() is int {{ A().f(=> {}); }}", $first, $second), $second, "incompatible key type");
    }};
}
key_type_error!(int_string_are_distinct, "1", "\"1\"");
key_type_error!(char_string_are_distinct, "'1'", "\"1\"");
key_type_error!(bool_int_are_distinct, "true", "1");
#[test]
fn enum_identity_is_its_declaration() {
    error_at("enum Format = (markdown); enum Other = (markdown); object A { A(); f(=> Format.markdown) is int { 1; } } main() is int { A().f(=> Other.markdown); }", "Other.markdown", "incompatible key type");
}
#[test]
fn family_results_must_agree_even_when_unused_and_separated() {
    error_at("object A { A(); f(=> 1) is int { 1; } f() is bool { true; } f(=> 2) is string { \"s\"; } }", "string", "inconsistent result type");
}
#[test]
fn canonical_values_detect_duplicates_at_both_positions() {
    for (prefix, first, second) in [
        ("const MISSING = 404;", "404", "MISSING"),
        ("", "404", "0x194"), ("", "-1", "-0x1"),
        ("const HUGE = 99999999999999999999999999999999999999;", "99999999999999999999999999999999999999", "HUGE"),
        ("const YES = true;", "true", "YES"), ("const PLUS = '+';", "'+'", "PLUS"),
        ("enum Format = (plain, markdown); const MD = Format.markdown;", "Format.markdown", "MD"),
        ("", r#""a\u{62}""#, r#""ab""#),
    ] {
        let text = format!("{prefix} object A {{ A(); f(=> {first}) is int {{ 1; }} f(=> {second}, x is int) is int {{ x; }} }}");
        error_at(&text, second, "duplicate key");
        let found = errors(&text);
        let at = text.find(&format!("=> {first}")).unwrap() as u32 + 3 + "module keyed; ".len() as u32;
        assert!(found.iter().any(|error| error.span == okkama_compiler::source::Span::new(at, at + first.len() as u32) && error.message.contains("first declared")), "{found:?}");
    }
}
#[test]
fn disallowed_key_types_and_payload_free_case_of_payload_enum_are_refused() {
    for (prefix, key) in [("const BAD = byte(1);", "BAD"), ("const BAD = 1 / 2;", "BAD"), ("const BAD = 1.5;", "BAD"), ("const BAD = [1];", "BAD"), ("enum E = (empty, data(x is int));", "E.empty")] {
        error_at(&format!("{prefix} object A {{ A(); f(=> {key}) is int {{ 1; }} }}"), key, "payload-free enum");
    }
}
#[test]
fn unknown_non_string_key_reports_value_at_key_span() {
    error_at("object A { A(); f(=> 404) is int { 1; } } main() is int { A().f(=> 200); }", "200", "A.f has no key 200");
}
#[test]
fn call_binding_is_a_local_syntax_error() {
    let text = "module app; main() is int { A().f(=> 404 as code); 0; }";
    let file = SourceFile::new("keyed.ok", text).unwrap();
    let found = syntax::parse(&file, &ParseOptions::default()).unwrap_err();
    let error = &found[0];
    assert_eq!(&text[error.span.start as usize..error.span.end as usize], "as");
    assert!(error.message.contains("only in declarations"));
}
#[test]
fn binding_has_no_implicit_name_and_preserves_exact_type() {
    assert!(errors("object A { A(); f(=> 404 as code) is int { code; } g(=> true as flag) is bool { flag; } h(=> '+' as sign) is char { sign; } }").is_empty());
    error_at("object A { A(); f(=> 404) is int { code; } }", "code", "code");
}
#[test]
fn typed_binding_lowers_without_hidden_argument() {
    let file = SourceFile::new("keyed.ok", "module app; object A { A(); status(=> 404 as code) is int { code; } } main() is int { A().status(=> 0x194); }").unwrap();
    let parsed = syntax::parse(&file, &ParseOptions::default()).unwrap();
    let ir = okkama_compiler::lowering::with_passes("none", || okkama_compiler::lowering::lower_program(&parsed)).unwrap().to_string();
    assert!(ir.contains("func @A.status$key$0(%0: A) -> int"), "{ir}");
    assert!(ir.contains("const 404"), "{ir}");
}
#[test]
fn separated_variants_keep_flat_source_order_and_comments() {
    let text = "module app; object A { A(); f(=> /*before*/ 2 as code, x is int) is int { code + x; } /*between*/ ordinary() is void {} f(=> 1) is int { 1; } }";
    let once = syntax::format::format(&SourceFile::new("keyed.ok", text).unwrap()).unwrap();
    let twice = syntax::format::format(&SourceFile::new("keyed.ok", once.clone()).unwrap()).unwrap();
    assert_eq!(once, twice);
    assert!(once.find("2 as code").unwrap() < once.find("ordinary").unwrap());
    assert!(once.contains("/*between*/") && once.contains("/*before*/"));
}

#[test]
fn imported_enum_and_const_canonicalize_across_modules_and_respect_visibility() {
    let lib = SourceFile::new("lib.ok", "module lib; enum Format = (plain, markdown); const MD = Format.markdown; hidden const SECRET = 404; object Pages { Pages(); render(=> MD) is int { 1; } }").unwrap();
    let lib_program = syntax::parse(&lib, &ParseOptions::default()).unwrap();
    for tail in [
        "main() is int { Pages().render(=> Format.markdown); }",
        "object A { A(); f(=> MD) is int { 1; } f(=> Format.markdown) is int { 2; } }",
        "object A { A(); f(=> lib.SECRET) is int { 1; } }",
    ] {
        let source = SourceFile::new("app.ok", format!("module app; import \"lib\" take Format, MD, Pages; import \"lib\"; {tail}")).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
        let modules = vec![
            SourceModule { path: "lib".into(), program: &lib_program, imports: vec![], source: Some(&lib) },
            SourceModule { path: "app".into(), program: &program, imports: program.imports.iter().map(|import| (0, import)).collect(), source: Some(&source) },
        ];
        let result = analysis::analyze(modules);
        if tail.starts_with("main") { assert!(result.is_ok(), "{:?}", result.err()); }
        else {
            let found = result.err().unwrap();
            assert!(!found.is_empty());
            if tail.contains("Format.markdown)") {
                let at = source.text().rfind("Format.markdown").unwrap() as u32;
                assert!(found.iter().any(|error| error.message.contains("duplicate key") && error.span == okkama_compiler::source::Span::new(at, at + 15)), "{found:?}");
                assert!(found.iter().any(|error| error.message.contains("first declared")), "{found:?}");
            }
        }
    }
}

#[test]
fn declaration_and_call_refuse_arbitrary_key_expressions_at_the_key() {
    for key in ["1 + 2", "int(1)", "A().value()", "A().field"] {
        error_at(&format!("object A {{ A(); f(=> {key}) is int {{ 1; }} }}"), key, "literal, qualified enum variant or const reference");
        error_at(&format!("object A {{ A(); f(=> 1) is int {{ 1; }} }} main() is int {{ A().f(=> {key}); }}"), key, "literal, qualified enum variant or const reference");
    }
}
#[test]
fn key_binding_conflict_and_assignment_have_local_spans() {
    error_at("object A { A(); f(=> 404 as code, code is int) is int { 1; } }", "code", "conflicts with the constant key binding");
    let text = "object A { A(); f(=> 404 as code) is int { code = 200; 0; } }";
    error_at(text, "code", "constant");
}
#[test]
fn visible_const_is_shadowed_by_local_and_object_field() {
    error_at("const KEY = 404; object A { A(); f(=> 404) is int { 1; } } main() is int { let KEY = 404; A().f(=> KEY); }", "KEY", "const reference");
    error_at("const key = 404; object A { has key is int; A(:key); f(=> 404) is int { self.f(=> key); } }", "key", "const reference");
}
#[test]
fn same_values_on_different_objects_and_different_named_families_do_not_collide() {
    assert!(errors("object A { A(); f(=> 1) is int { 1; } g(=> 1) is bool { true; } } object B { B(); f(=> 1) is string { \"x\"; } } main() is int { A().f(=> 1); B().f(=> 1); 0; }").is_empty());
}

#[test]
fn enum_as_binding_uses_the_original_declaration_and_no_key_abi_parameter() {
    let file = SourceFile::new("keyed.ok", "module app; enum Format = (plain, markdown); object A { A(); format(=> Format.markdown as value) is Format { value; } } main() is int { if A().format(=> Format.markdown) == Format.markdown { 1; } else { 0; } }").unwrap();
    let program = syntax::parse(&file, &ParseOptions::default()).unwrap();
    let ir = okkama_compiler::lowering::with_passes("none", || okkama_compiler::lowering::lower_program(&program)).unwrap();
    okkama_compiler::ir::verify(&ir).unwrap();
    assert!(ir.to_string().contains("func @A.format$key$0(%0: A) -> Format"), "{ir}");
}

macro_rules! rejected_page {
    ($test:ident, $call:expr, $message:expr) => { #[test] fn $test() {
        let call = $call;
        let text = format!(r#"{LOGIN} main() is int {{ let title = "T"; let email = "a"; let password = "p"; {call}; 0; }}"#);
        error_at(&text, call, $message);
        let found = errors(&text);
        assert!(found.iter().all(|error| !error.message.contains("$key$")), "{found:?}");
        let chosen = call.split("=> ").nth(1).unwrap().split('"').nth(1).unwrap();
        for other in ["auth/login", "feedback/thanks", "about2", "about"] {
            if other != chosen && !chosen.starts_with(other) {
                assert!(found.iter().all(|error| !error.message.contains(&format!("\"{other}\""))), "{found:?}");
            }
        }
    }};
}
rejected_page!(about_refuses_title, "Pages().render(=> \"about\", :title)", "about");
rejected_page!(thanks_refuses_title_without_falling_back_to_about2, "Pages().render(=> \"feedback/thanks\", :title)", "name is string");
rejected_page!(thanks_requires_string_name, "Pages().render(=> \"feedback/thanks\", name: 42)", "name is string");
rejected_page!(login_refuses_mixed_arguments, "Pages().render(=> \"auth/login\", email, :password)", "cannot mix");

#[test]
fn login_duplicate_argument_reports_only_selected_flat_signature_at_second_name() {
    let text = format!(r#"{LOGIN} main() is int {{ let email = "a"; Pages().render(=> "auth/login", :email, :email); 0; }}"#);
    error_at(&text, "email", "Duplicate argument");
    let found = errors(&text);
    assert!(found.iter().all(|error| !error.message.contains("feedback/thanks") && !error.message.contains("about2")), "{found:?}");
}

#[test]
fn any_typed_const_cannot_supply_an_action_key() {
    error_at("const BAD is any = 12345; object A { A(); f(=> BAD) is int { 0; } }", "12345", "any");
}

#[test]
fn binding_header_comments_survive_without_parameters() {
    let text = "module app; object M { M(); status(=> /*key*/ 404 /*as*/ as /*binding*/ code /*close*/) /*result*/ is int /*body*/ { code; } }";
    let first = syntax::format::format(&SourceFile::new("keyed.ok", text).unwrap()).unwrap();
    let second = syntax::format::format(&SourceFile::new("keyed.ok", first.clone()).unwrap()).unwrap();
    assert_eq!(first, second);
    for comment in ["/*key*/", "/*as*/", "/*binding*/", "/*close*/", "/*result*/", "/*body*/"] {
        assert_eq!(first.matches(comment).count(), 1, "{first}");
    }
    let file = SourceFile::new("keyed.ok", first).unwrap();
    assert!(syntax::parse(&file, &ParseOptions::default()).is_ok());
}
