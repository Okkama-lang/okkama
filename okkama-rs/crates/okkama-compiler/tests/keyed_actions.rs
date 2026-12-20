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
    text(=> key is string) is string {
        "hello"(name is string) { name; }
        "debug"(message is string) { key + ": " + message; }
        "empty"() { "empty"; }
    }
}
"#;
#[test]
fn identical_shapes_and_ordinary_action_coexist() {
    assert!(errors(&format!(r#"{FAMILY} main() is int {{ let m = Messages(); m.text(=> "hello", "Ada"); m.text(=> "debug", message: "OK"); 0; }}"#)).is_empty());
    assert!(errors(r#"object A { A(); f() is int { self.f(=> "x"); } f(=> key is string) is int { "x"() { 1; } } } main() is int { A().f(); }"#).is_empty());
}
#[test]
fn unused_variant_result_is_checked() {
    let found = errors(r#"object A { A(); f(=> key is string) is int { "unused"() { "bad"; } } }"#);
    assert!(found.iter().any(|e| e.message.contains("int") && e.message.contains("string")), "{found:?}");
}
#[test]
fn duplicate_keys_compare_evaluated_values_and_report_both_sites() {
    let text = r#"const KEY = "a" + "/b"; object A { A(); f(=> key is string) is int { KEY() { 1; } "a/b"() { 2; } } }"#;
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
    for body in [r#""x"(key is string) { key; }"#, r#""x"() { key = "y"; key; }"#] {
        let found = errors(&format!("object A {{ A(); f(=> key is string) is string {{ {body} }} }}"));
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
fn non_string_key_is_refused_at_key_span() { reject_key_at_its_span("42"); }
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
    f(=> key is string) is int {
        "a/b"() { 1; }
        "a_b"() { 2; }
        "a-b"() { 3; }
    }
    text(=> key is string) is string { "debug"(message is string) { key + ": " + message; } }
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
fn header_rejects_non_string_default_and_variadic_keys() {
    for parameter in ["key is int", "key is string = \"x\"", "key is ...string"] {
        let found = errors(&format!("object M {{ M(); f(=> {parameter}) is int {{ \"x\"() {{ 1; }} }} }}"));
        assert!(found.iter().any(|error| error.message.contains("one string key parameter")), "{found:?}");
    }
}

#[test]
fn a_second_family_is_refused_even_if_the_first_is_empty() {
    let found = errors(r#"object M { M(); f(=> key is string) is int {} f(=> key is string) is int { "x"() { 1; } } }"#);
    assert!(found.iter().any(|error| error.message.contains("only one family")), "{found:?}");
}

#[test]
fn dynamic_call_key_is_refused_without_executing_it() {
    let found = errors(&format!(r#"{FAMILY} main() is int {{ Messages().text(=> Messages().text(=> "empty")); 0; }}"#));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("literal or string const"));
}

const LOGIN: &str = r#"object Pages { Pages(); render(=> key is string) is string {
    "auth/login"(email is string, password is string) { email + password; }
    "feedback/thanks"(name is string) { name; }
    "about2"(title is string) { title; }
    "about"() { "about"; }
} }"#;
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
    let file = SourceFile::new("keyed.ok", format!("module app; object M {{ M(); f(=> key is string) is int {{ {key}() {{ 1; }} }} }}")).unwrap();
    let errors = syntax::parse(&file, &ParseOptions::default()).unwrap_err();
    assert!(errors.iter().any(|error| error.message.contains("nesting is too deep")), "{errors:?}");
}

#[test]
fn an_empty_family_still_requires_the_arrow() {
    let found = errors(r#"object M { M(); f(=> key is string) is int {} } main() is int { M().f("x"); 0; }"#);
    assert!(found.iter().any(|error| error.message.contains("add `=>`")), "{found:?}");
}
