//! Module structure, imports, objects, members, roles, enums, natives, caps
//! and test/fake blocks. Many cases are ported from okkama-pl/t/parser
//! (01–04, 08, 10, 11, 14, 15, 17, 22–25).

mod common;

use common::{assert_rejects, parse_err_in, parse_in, parse_ok, program_sexpr};
use okkama_compiler::syntax::ParseMode;
use okkama_compiler::syntax::ast::{
    ConstructorForm, Item, ObjectMember, RoleMember, TestBody, Visibility,
};

#[test]
fn module_header_forms() {
    let program = parse_ok("module app/api v1.2.3; main() is int { 0; }");
    let path: Vec<_> = program
        .module
        .path
        .iter()
        .map(|n| n.text.as_str())
        .collect();
    assert_eq!(path, ["app", "api"]);
    assert_eq!(program.module.version_text(), "v1.2.3");
    // Keyword-shaped lower-case path segments are namespace data.
    parse_ok("module test/more v1.0.0; object Assertions { Assertions(); }");
    // `v1.2 .3` lexes differently from `v1.2.3` but means the same version.
    assert_eq!(
        parse_ok("module app v1.2 .3;").module.version_text(),
        "v1.2.3"
    );
    // Library modules may omit main.
    parse_ok("module money v1.0.0; object Cash {} role Payable { pay() is ^Payable; }");
    parse_ok("module empty v1.0.0;");
}

#[test]
fn module_header_errors() {
    for (source, expected) in [
        (
            "main() is int { 0; }",
            "Program must start with module declaration.",
        ),
        ("", "Program must start with module declaration."),
        ("module App v1.0.0;", "Expect module name."),
        (
            "module app/; main() is int {}",
            "Expect module name part after \"/\".",
        ),
        (
            "module app v1.0.0 main() is int {}",
            "Expect \";\" after module declaration.",
        ),
        (
            "module app v1; main() is int {}",
            "Expect \".\" in module version.",
        ),
        (
            "module app v1.0; main() is int {}",
            "Expect \".\" in module version.",
        ),
        (
            "module app 1.0.0; main() is int {}",
            "Expect module version.",
        ),
        (
            "module app version.0.0;",
            "Expect module version like v1.0.0.",
        ),
        (
            "module app v1.x.0; main() is int {}",
            "Expect minor version number.",
        ),
        ("module app v1.0.x;", "Expect patch version number."),
    ] {
        assert_rejects(source, expected);
    }
}

#[test]
fn imports() {
    assert_eq!(
        program_sexpr(
            "module app v1.0.0; import \"money\"; import \"sql/pool\" as db_pool; \
             import \"io/stdout\" as out take println, printf;"
        ),
        "(Program module=(ModuleDecl path=[app] version=v1.0.0) imports=[\
         (ImportDecl path=\"money\" alias=_ take=[]) \
         (ImportDecl path=\"sql/pool\" alias=db_pool take=[]) \
         (ImportDecl path=\"io/stdout\" alias=out take=[println printf])] items=[])"
    );
    // A take list may name types, lower-case natives or keyword-shaped words.
    parse_ok("module app v1.0.0; import \"runtime/time\" take monotonic_clock, Clock;");
}

#[test]
fn import_errors() {
    for (source, expected) in [
        (
            "module app v1.0.0; object Cash {} import \"late\";",
            "Imports must appear before module declarations.",
        ),
        (
            "module app v1.0.0; import money;",
            "Expect import path after \"import\".",
        ),
        (
            "module app v1.0.0; import \"money\" as;",
            "Expect import alias after \"as\".",
        ),
        (
            "module app v1.0.0; import \"money\" take;",
            "Expect imported name after \"take\".",
        ),
        (
            "module app v1.0.0; import \"money\" take Cash,;",
            "Expect imported name after \",\".",
        ),
        (
            "module app v1.0.0; import \"money\"",
            "Expect \";\" after import declaration.",
        ),
    ] {
        assert_rejects(source, expected);
    }
}

#[test]
fn only_main_is_declared_at_module_scope() {
    assert_rejects(
        "module app v1.0.0; helper() is void {} main() is int {}",
        "Only main() may be declared at module scope.",
    );
    assert_rejects(
        "module app v1.0.0; main(args is @string) is int {}",
        "main() cannot declare parameters.",
    );
    assert_rejects(
        "module app v1.0.0; let x = 1;",
        "Expect \"(\" before action parameters.",
    );
    let program = parse_ok("module app v1.0.0; async main() is int { 0; }");
    let Item::Action(main) = &program.items[0] else {
        panic!()
    };
    assert!(main.is_async);
}

#[test]
fn object_members() {
    let source = "module app v1.0.0; object Cash { \
        has digit, cents is int; \
        has currency is string = \"USD\"; \
        has opened = false; \
        Cash(value is int) { digit = value; self.cents = 0; confirm currency == \"USD\"; } \
        destroy { digit; } \
        test \"currency\" { test.is(currency, \"USD\"); } \
        async test \"later\" { await x; } \
        is(actual is any, expected is any) is void {} \
        has(expected is string) is bool { false; } \
        withdrawal() is int { 1; } \
        hidden helper() is void {} hidden async value() is int { 1; } \
        }";
    let program = parse_ok(source);
    let Item::Object(object) = &program.items[0] else {
        panic!()
    };
    let kinds: Vec<&str> = object
        .members
        .iter()
        .map(|member| match member {
            ObjectMember::Has(_) => "has",
            ObjectMember::Cap(_) => "cap",
            ObjectMember::Constructor(_) => "constructor",
            ObjectMember::Destroy(_) => "destroy",
            ObjectMember::Test(_) => "test",
            ObjectMember::Action(_) => "action",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "has",
            "has",
            "has",
            "constructor",
            "destroy",
            "test",
            "test",
            "action",
            "action",
            "action",
            "action",
            "action"
        ]
    );
    let visibility: Vec<(Visibility, bool)> = object.members[7..]
        .iter()
        .map(|member| match member {
            ObjectMember::Action(action) => (action.visibility, action.is_async),
            _ => panic!(),
        })
        .collect();
    assert_eq!(
        visibility,
        [
            (Visibility::Public, false),
            (Visibility::Public, false),
            (Visibility::Public, false),
            (Visibility::Hidden, false),
            (Visibility::Hidden, true)
        ]
    );
    // The span of a hidden action starts at `hidden`.
    let ObjectMember::Action(helper) = &object.members[10] else {
        panic!()
    };
    assert_eq!(&source[helper.span.start as usize..][..13], "hidden helper");
    let ObjectMember::Test(test) = &object.members[6] else {
        panic!()
    };
    assert!(test.is_async);
}

#[test]
fn hidden_is_a_modifier_of_actions_only() {
    // #365: `hidden` marks one action; members keep their source order, and
    // an action may still be named `hidden`.
    let source = "module app v1.0.0; object Cash { Cash(); \
        hidden helper() is void {} \
        test \"first\" { test.ok(true); } \
        hidden() is int { 1; } \
        hidden hidden() is int { 2; } \
        hidden has() is bool { false; } \
        async test \"later\" { await x; } \
        }";
    for mode in [ParseMode::Full, ParseMode::Production] {
        let program = parse_in(source, mode).expect("parses");
        let Item::Object(object) = &program.items[0] else {
            panic!()
        };
        let shape: Vec<String> = object
            .members
            .iter()
            .map(|member| match member {
                ObjectMember::Action(action) => format!("{} {}", action.visibility.as_str(), action.name.text),
                ObjectMember::Test(test) => format!("test {}", test.is_async),
                ObjectMember::Constructor(_) => "constructor".to_string(),
                _ => panic!(),
            })
            .collect();
        assert_eq!(
            shape,
            [
                "constructor",
                "hidden helper",
                "test false",
                "public hidden",
                "hidden hidden",
                "hidden has",
                "test true"
            ]
        );
    }
}

#[test]
fn constructor_forms_stay_distinct() {
    let program = parse_ok(
        "module app v1.0.0; object Foo { has foo is int; has bar is string; \
         Foo(:bar, :foo); Foo(); Foo() {} Foo(:bar) { self.foo = 1; } Foo(first is int, rest is ...int) {} }",
    );
    let Item::Object(object) = &program.items[0] else {
        panic!()
    };
    let forms: Vec<String> = object
        .members
        .iter()
        .filter_map(|member| match member {
            ObjectMember::Constructor(ctor) => Some(match &ctor.form {
                ConstructorForm::Shorthand { fields, body } => format!(
                    "shorthand[{}]{}",
                    fields
                        .iter()
                        .map(|f| f.text.as_str())
                        .collect::<Vec<_>>()
                        .join(","),
                    if body.is_some() { "+body" } else { ";" }
                ),
                ConstructorForm::Full { params, .. } => format!(
                    "full({})",
                    params
                        .iter()
                        .map(|p| format!("{}{}", if p.variadic { "..." } else { "" }, p.name.text))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            }),
            _ => None,
        })
        .collect();
    assert_eq!(
        forms,
        [
            "shorthand[bar,foo];",
            "shorthand[];",
            "full()",
            "shorthand[bar]+body",
            "full(first,...rest)"
        ]
    );
}

#[test]
fn shorthand_accepts_the_grammar_trailing_comma() {
    // field_param_list = field_param ("," field_param)* trailing_comma?
    // (conformance L01.gram.constructor.shorthand-trailing-comma; the Perl
    // reference rejects it, recorded as conformance defect DEF-001).
    parse_ok("module app v1.0.0; object Pair { has a is int; has b is int; Pair(:a, :b,); }");
    assert_rejects(
        "module app v1.0.0; object Pair { has a is int; Pair(:a,,); }",
        "Expect \":\" before constructor shorthand field.",
    );
}

#[test]
fn enum_cases_accept_the_grammar_trailing_comma() {
    // enum_cases = enum_case ("," enum_case)* trailing_comma? (#594), like
    // parameters, arguments and literals.
    let program = parse_ok("module app v1.0.0; enum State = (open, closed,);");
    let Item::Enum(decl) = &program.items[0] else { panic!("expected an enum") };
    let cases: Vec<_> = decl.cases.iter().map(|case| case.text.as_str()).collect();
    assert_eq!(cases, ["open", "closed"]);
    let program = parse_ok(
        "module app v1.0.0; enum Effect = (\n    charge(cents is int,),\n    receipt(text is string),\n);",
    );
    let Item::Enum(decl) = &program.items[0] else { panic!("expected an enum") };
    assert_eq!(decl.cases.len(), 2);
    assert_eq!(decl.payloads[0].len(), 1);
    assert_eq!(decl.case_spans.len(), 2);
}

#[test]
fn constructor_and_member_errors() {
    for (source, expected) in [
        ("object Foo { Foo(:); }", "Expect field name after \":\"."),
        (
            "object Foo { has foo is int; Foo(:foo, bar is string); }",
            "Constructor shorthand cannot mix field entries and typed parameters.",
        ),
        (
            "object Foo { has bar is string; Foo(bar is string, :bar); }",
            "Constructor shorthand cannot mix field entries and typed parameters.",
        ),
        (
            "object Foo { has foo is int; Foo(:foo) }",
            "Expect \";\" after constructor shorthand.",
        ),
        (
            "object User { Other(value is int) { other = value; } }",
            "Constructor name must match enclosing object.",
        ),
        (
            "object User(id is int) {}",
            "Object headers do not accept parameters in v1.0.",
        ),
        (
            "object Dog isa Animal {}",
            "Inheritance is not part of Okkama v1.0 syntax.",
        ),
        (
            "object User { has ; }",
            "Expect attribute name after \"has\".",
        ),
        (
            "object Box { has next is int; Box(); }",
            "Expect attribute name after \"has\".",
        ),
        (
            "object Box { Box(); echo(next is int) is int { 1; } }",
            "Expect parameter name.",
        ),
        (
            "object Box { Box(); value() { 1; } }",
            "Action requires an explicit result",
        ),
        (
            "object Box { Box(); value() is void; }",
            "Expect \"{\" before block.",
        ),
        (
            "object Box { Box(); &value() is int { 1; } }",
            "Constructor projections have been removed; use Type(args).method().",
        ),
        (
            "object Box { Box(); #projectd(of) value() is int { 1; } }",
            "Action directives have been removed",
        ),
        (
            "object Box { Box(); #projected() value() is int { 1; } }",
            "Action directives have been removed",
        ),
        (
            "object Box { Box(); #projected #projected value() is int { 1; } }",
            "Action directives have been removed",
        ),
        (
            "object Box { hidden Box(); }",
            "A constructor cannot be hidden",
        ),
        (
            "object Box { Box(); hidden Box(value is int) {} }",
            "A constructor cannot be hidden",
        ),
        (
            "object Box { Box(); hidden has x is int; }",
            "Inside an object only an action can be hidden",
        ),
        (
            "object Box { Box(); hidden test \"t\" { } }",
            "Inside an object only an action can be hidden",
        ),
        (
            "object Box { Box(); hidden async test \"t\" { } }",
            "Inside an object only an action can be hidden",
        ),
        (
            "object Box { Box(); hidden destroy { } }",
            "Inside an object only an action can be hidden",
        ),
        (
            "object Box { Box(); hidden shows C { x is int { 1; } } }",
            "Inside an object only an action can be hidden",
        ),
        (
            "object Box { Box(); hidden native f() is int; }",
            "Native declarations are allowed only at module scope.",
        ),
        ("object Box { 42; }", "Expect object member declaration."),
    ] {
        assert_rejects(&format!("module app v1.0.0; {source}"), expected);
    }
}

#[test]
fn with_names_are_forbidden_in_action_positions() {
    let diagnostic = "Action names \"with\" and \"with_*\" are forbidden";
    for source in [
        "object Box { Box(); with_value(value is int) is void {} }",
        "object Box { Box(); with() is void {} }",
        "role Boxed { with_value(value is int) is void; }",
        "object Box { Box(); hidden with_value(value is int) is void {} }",
        "native with_value(value is int) is int;",
        "object Box { Box(); } main() is int { Box().with_value(1); }",
    ] {
        assert_rejects(&format!("module app v1.0.0; {source}"), diagnostic);
    }
    assert!(
        parse_err_in(
            "module app v1.0.0; role Boxed { value() is int; fake { with_value(value is int) is void {} } }",
            ParseMode::Full
        )
        .contains(diagnostic)
    );
    parse_ok("module app v1.0.0; object Account { Account(); withdrawal() is int { 1; } }");
}

#[test]
fn variadic_parameters() {
    parse_ok(
        "module app v1.0.0; object Format { format(pattern is string, values is ...int) is string { \"ok\"; } \
         collect(groups is ...@int) is int { 0; } }",
    );
    for (source, expected) in [
        (
            "bad(values is ...int, suffix is string) is string { suffix; }",
            "Variadic parameter \"values\" must be the last parameter.",
        ),
        (
            "bad(left is ...int, right is ...int) is int { 0; }",
            "Action may declare only one variadic parameter.",
        ),
        (
            "bad(values is ...) is int { 0; }",
            "Expect element type after \"...\".",
        ),
        (
            "bad(values is ...int = 1) is int { 0; }",
            "Variadic parameter \"values\" cannot have a default value.",
        ),
    ] {
        assert_rejects(
            &format!("module app v1.0.0; object Format {{ {source} }}"),
            expected,
        );
    }
}

/// #987: the element of a variadic parameter is any type, as the grammar
/// says (`parameter = LOWER_NAME "is" ["..."] type`): an action type with or
/// without `async`.
#[test]
fn variadic_elements_are_any_type() {
    parse_ok(
        "module app v1.0.0; object Calls { all(fs is ...(int) is int) is int { 0; } \
         later(fs is ...async (int) is int) is int { 0; } \
         maybe(xs is ...Maybe<int>) is int { 0; } }",
    );
}

/// #987: a variadic native parameter names the native rule wherever it
/// stands, not the placement rules of action parameters.
#[test]
fn a_variadic_native_parameter_anywhere_names_the_native_rule() {
    for text in [
        "module app v1.0.0;\nnative collect(values is ...int, last is int) is int;",
        "module app v1.0.0;\nnative collect(values is ...int, more is ...int) is int;",
    ] {
        let (message, found, line) = common::parse_in(text, ParseMode::Full).expect_err(text);
        assert_eq!((message.as_str(), found.as_str(), line), ("Native parameters cannot be variadic.", "values", 2), "{text}");
    }
}

#[test]
fn generic_declarations() {
    let program = parse_ok(
        "module app v1.0.0; role Comparing<T> { order(other is T) is int; } \
         object Box<T: Comparing<T>> { Box(); } object Pair<K, V,> { Pair(); }",
    );
    let Item::Object(boxed) = &program.items[1] else {
        panic!()
    };
    assert_eq!(boxed.generics.len(), 1);
    assert!(boxed.generics[0].bound.is_some());
    let Item::Object(pair) = &program.items[2] else {
        panic!()
    };
    assert_eq!(pair.generics.len(), 2);
    for (source, expected) in [
        (
            "object Box<> { Box(); }",
            "Generic object parameter list requires at least one type parameter.",
        ),
        (
            "object Box<T, T> { Box(); }",
            "Generic type parameter \"T\" is declared more than once.",
        ),
        (
            "object Box<int> { Box(); }",
            "Generic type parameter must be a type name.",
        ),
        (
            "object Box<Box> { Box(); }",
            "Generic type parameter \"Box\" cannot shadow object \"Box\".",
        ),
        (
            "role Mapping<> { put() is int; }",
            "Generic role parameter list requires at least one type parameter.",
        ),
        (
            "role Mapping<Mapping> { put() is int; }",
            "Generic type parameter \"Mapping\" cannot shadow role \"Mapping\".",
        ),
        (
            "role Bounded<T: Comparing<T>> { value() is T; }",
            "Generic bounds are currently supported only on object declarations.",
        ),
    ] {
        assert_rejects(&format!("module app v1.0.0; {source}"), expected);
    }
}

#[test]
fn type_references() {
    let source = "module app v1.0.0; role Store { \
        save(items is @@Item, index is Map<string, Item>, m is %string:@int) is Result<Item>; \
        apply(op is (int, string) is bool, f is () is void, g is async (Request) is Response) is ^Store; \
        card(c is Customer::Public, q is io.Package) is any; }";
    assert_eq!(
        program_sexpr(source),
        "(Program module=(ModuleDecl path=[app] version=v1.0.0) imports=[] items=[(RoleDecl name=Store generics=[] members=[\
         (ActionSignature async=false name=save params=[items @@Item index Map<string, Item> m %string:@int] result=Result<Item>) \
         (ActionSignature async=false name=apply params=[op (int, string) is bool f () is void g async (Request) is Response] result=^Store) \
         (ActionSignature async=false name=card params=[c Customer::Public q io.Package] result=any)])])"
    );
    for (source, expected) in [
        ("save(item is Result<>) is int;", "Expect type argument."),
        ("save(item is Result<Item,>) is int;", "Expect name."),
        (
            "save(item is %string) is int;",
            "Expect \":\" between map key and value types.",
        ),
        (
            "apply(op is (int) int) is int;",
            "Expect \"is\" after action parameter types.",
        ),
        (
            "apply(op is (int,) is int) is int;",
            "Expect action parameter type after \",\".",
        ),
        ("factory() is () is;", "Expect name."),
        (
            "value(v is void) is int;",
            "void is only allowed as an action result marker.",
        ),
        (
            "value(v is async int) is int;",
            "Expect \"(\" after \"async\" in an async action type.",
        ),
        (
            "value() is User?;",
            "Single ? is not supported; use Maybe<T> or Presence<T> for optional types.",
        ),
    ] {
        assert_rejects(
            &format!("module app v1.0.0; role R {{ {source} }}"),
            expected,
        );
    }
}

#[test]
fn roles_fakes_and_tests() {
    let source = "module app v1.0.0; role Package { open() is ^Package; async load() is int; \
        has(expected is string) is bool; \
        fake { has opened = false; Package(); open() is ^Package { ^opened = true; } destroy {} } \
        test \"fake\" { test.ok(true); } }";
    let program = parse_ok(source);
    let Item::Role(role) = &program.items[0] else {
        panic!()
    };
    assert_eq!(role.members.len(), 5);
    let RoleMember::Fake(fake) = &role.members[3] else {
        panic!()
    };
    assert_eq!(fake.members.len(), 4);
    for (source, expected) in [
        (
            "role Package { has opened = false; }",
            "Expect \"(\" before action signature parameters.",
        ),
        (
            "role Value { #projected value() is int; }",
            "Expect role member declaration.",
        ),
        (
            "role Named { shows Card {} }",
            "Declare a view inside an object or at module scope.",
        ),
        (
            "role Named { fake { shows Card {} } }",
            "Declare a view inside an object or at module scope.",
        ),
        (
            "role Named { value() is int { 1; } }",
            "Expect \";\" after action signature.",
        ),
    ] {
        assert_rejects(&format!("module app v1.0.0; {source}"), expected);
    }
}

#[test]
fn production_mode_skips_test_bodies_and_parses_fakes() {
    let source = "module app v1.0.0;\n\
        test \"ignored grammar\" { if true { let = ; } }\n\
        role Readable { read() is int; fake { read() is int { 1; } } }\n\
        main() is int { 7; }\n";
    let program = parse_in(source, ParseMode::Production).expect("test bodies are not parsed");
    let Item::Test(test) = &program.items[0] else {
        panic!()
    };
    assert!(matches!(test.body, TestBody::Skipped(_)));
    let Item::Role(role) = &program.items[1] else {
        panic!()
    };
    let RoleMember::Fake(fake) = &role.members[1] else {
        panic!()
    };
    // #1494: a fake is code of every build, so production parses it.
    assert_eq!(fake.members.len(), 1);
    assert_eq!(
        parse_err_in(
            "module app v1.0.0; role Readable { read() is int; fake { read() is int { let = ; } } }",
            ParseMode::Production
        ),
        "Expect variable name after \"let\"."
    );
    // Full mode parses the test body too and reports its inner error.
    assert_eq!(
        parse_err_in(source, ParseMode::Full),
        "Expect variable name after \"let\"."
    );
    // Production still needs balanced braces and a string test name.
    assert_eq!(
        parse_err_in(
            "module app v1.0.0; test \"open\" { {",
            ParseMode::Production
        ),
        "Expect \"}\" after test block."
    );
    assert_eq!(
        parse_err_in("module app v1.0.0; test unquoted {}", ParseMode::Production),
        "Expect test name after \"test\"."
    );
    // Lexical errors inside skipped bodies still count.
    assert!(
        parse_in(
            "module app v1.0.0; test \"x\" { \"unterminated }",
            ParseMode::Production
        )
        .is_err()
    );
}

#[test]
fn enums() {
    let program = parse_ok("module app v1.0.0; enum State = (open, closed); enum Empty = ();");
    let Item::Enum(state) = &program.items[0] else {
        panic!()
    };
    assert_eq!(state.cases.len(), 2);
    assert!(state.role.is_none());
    let program =
        parse_ok("module app v1.0.0; enum DatabaseError is Error = (closed(reason is string));");
    let Item::Enum(error) = &program.items[0] else {
        panic!()
    };
    assert_eq!(error.role.as_ref().map(|role| role.text.as_str()), Some("Error"));
    let program = parse_ok(
        "module app v1.0.0; hidden enum Stage = (a); hidden object Box { Box(); } \
         hidden role Shape { area() is int; } object Tag { has hidden is int; Tag(:hidden); }",
    );
    let flags: Vec<bool> = program
        .items
        .iter()
        .map(|item| match item {
            Item::Enum(decl) => decl.hidden,
            Item::Object(decl) => decl.hidden,
            Item::Role(decl) => decl.hidden,
            _ => false,
        })
        .collect();
    assert_eq!(flags, [true, true, true, false]);
    for (source, expected) in [
        ("enum State is = (a);", "Expect role name after \"is\" in an enum declaration."),
        ("enum state = (a);", "Expect enum name after \"enum\"."),
        ("enum State (a);", "Expect \"=\" after enum name."),
        ("enum State = (a,,);", "Expect enum case name."),
        ("enum State = (,);", "Expect enum case name."),
        ("enum State = (Open);", "Expect enum case name."),
        ("enum State = (a)", "Expect \";\" after enum declaration."),
    ] {
        assert_rejects(&format!("module app v1.0.0; {source}"), expected);
    }
}

#[test]
fn native_declarations() {
    let program = parse_ok(
        "module runtime/time v1.0.0; native monotonic_clock() is int; \
         native async sleep_async(duration is int) is bool; native spawn(program is @byte) is int; \
         native object FileHandle; native close(handle is FileHandle) is void;",
    );
    assert_eq!(program.items.len(), 5);
    let Item::NativeAction(sleep) = &program.items[1] else {
        panic!()
    };
    assert!(sleep.is_async);
    for (source, expected) in [
        (
            "native monotonic_clock();",
            "Native declaration \"monotonic_clock\" requires a return type.",
        ),
        (
            "native monotonic_clock() is int",
            "Expect \";\" after native declaration.",
        ),
        (
            "native monotonic_clock() is int { 1; }",
            "Native declaration requires \";\" and cannot have a body.",
        ),
        (
            "native main() is int;",
            "Native declaration cannot be named \"main\".",
        ),
        (
            "async native monotonic_clock() is int;",
            "Native declarations cannot be async.",
        ),
        (
            "native collect(values is ...int) is int;",
            "Native parameters cannot be variadic.",
        ),
        (
            "native clock(unit is string = \"ns\") is int;",
            "Native parameters cannot have default values.",
        ),
        (
            "native object file_handle;",
            "Expect native object type name.",
        ),
        (
            "native object FileHandle<T>;",
            "Native object declarations cannot have type parameters.",
        ),
        (
            "native object FileHandle {}",
            "Native object declaration requires \";\" and cannot have a body.",
        ),
        (
            "native object FileHandle",
            "Expect \";\" after native object declaration.",
        ),
        (
            "object Clock { native tick() is int; }",
            "Native declarations are allowed only at module scope.",
        ),
        (
            "role Clock { native tick() is int; }",
            "Native declarations are allowed only at module scope.",
        ),
        (
            "main() is int { native tick() is int; }",
            "Native declarations are allowed only at module scope.",
        ),
        (
            "object Wrapper { Wrapper(); native object FileHandle; }",
            "Native declarations are allowed only at module scope.",
        ),
    ] {
        assert_rejects(&format!("module app v1.0.0; {source}"), expected);
    }
}

#[test]
fn old_capability_declarations_point_to_shows() {
    for declaration in ["object C { cap Card {} }", "cap C::Card {}"] {
        assert_rejects(
            &format!("module app v1.0.0; {declaration}"),
            "Replace 'cap' with 'shows' to declare a view.",
        );
    }
}

#[test]
fn caps_and_owner_field_reads() {
    let source = "module app v1.0.0;\n\
        object Customer { has email is string; Customer(:email);\n\
          shows Public { email is string { email; } } }\n\
        shows Customer::Card { fullName is string { Customer::name; } }\n\
        main() is int { let card is Customer::Public = Customer(email: \"m\")::Public; card::email; 0; }\n";
    let sexpr = program_sexpr(source);
    assert!(sexpr.contains("(CapDecl owner=_ name=Public"), "{sexpr}");
    assert!(sexpr.contains("(CapDecl owner=Customer name=Card fields=[(ComputedField name=fullName type=string body={(owner:: Customer name)})])"), "{sexpr}");
    assert!(
        sexpr.contains("(:: (call Customer email:\"m\") Public)"),
        "{sexpr}"
    );
    assert!(sexpr.contains("(:: card email)"), "{sexpr}");
    // Outside an external cap, `Owner::x` is an ordinary selection.
    assert!(
        program_sexpr("module app v1.0.0; main() is int { Customer::name; }")
            .contains("(:: Customer name)")
    );
    for member in [
        "does Named {}",
        "{ has state is int; }",
        "{ method() is int { 1; } }",
        "{ async value is int { 1; } }",
        "{ Card() {} }",
        "{ change() is ^Owner { ^n=2; } }",
        "{ destroy {} }",
        "{ shows Nested {} }",
        "{ test \"field\" {} }",
        "{ value is ^int { 1; } }",
    ] {
        let message = common::parse_err(&format!(
            "module app v1.0.0; object Owner {{ Owner(); shows Card {member} }}"
        ));
        assert!(
            message.contains("view") || message.contains("computed field"),
            "{member}: {message}"
        );
    }
    assert_rejects(
        "module app v1.0.0; shows Card {}",
        "A module-level view requires Owner::Name.",
    );
    // `shows`, `cap` and `view` stay ordinary identifiers elsewhere.
    parse_ok(
        "module app v1.0.0; object Values { has mask is int; Values(:mask); cap() is int { mask; } shows() is int { mask; } }",
    );
    parse_ok(
        "module app v1.0.0; object C { has view is int; C(:view); view() is int { view; } } main() is int { let view = C(1); view.view(); 0; }",
    );
}

#[test]
fn removed_object_views() {
    for declaration in ["view Presentation(email);", "view All(*);", "view Empty();"] {
        assert_rejects(
            &format!(
                "module app v1.0.0; object Customer {{ has email is string; Customer(:email); {declaration} }}"
            ),
            "The old 'view Name(...)' syntax was removed. Declare a view with 'shows Name { ... }'.",
        );
    }
    assert_rejects(
        "module app v1.0.0; view Public(email);",
        "The old 'view Name(...)' syntax was removed. Declare a view with 'shows Name { ... }'.",
    );
    assert_rejects(
        "module app v1.0.0; role R { view Public(email); }",
        "The old 'view Name(...)' syntax was removed. Declare a view with 'shows Name { ... }'.",
    );
}

#[test]
fn removed_allow_and_while_forms_stay_invalid() {
    // `allow` grants were removed (docs/allow-removal.md); `allow` is an
    // ordinary identifier now, so the old declarations no longer parse.
    for member in ["allow B;", "allow B.read;", "allow Reader, Writer;"] {
        assert_rejects(
            &format!("module app v1.0.0; object A {{ has x is int; A(:x); {member} }}"),
            "Expect \"(\" before action parameters.",
        );
    }
    assert_rejects(
        "module app v1.0.0; main() is int { while true { 1; } }",
        "Okkama has no `while`",
    );
    // As ordinary names they remain usable.
    parse_ok("module app v1.0.0; main() is int { let allow = 1; let while = 2; allow + while; }");
}

/// Words from other languages get the construct Okkama uses (#227).
#[test]
fn class_interface_extends_implements_and_static_are_explained() {
    for (source, expected) in [
        ("module app v1.0.0; object A { A(); } object B extends A { B(); } main() is int { 0; }", "Okkama has no inheritance"),
        ("module app v1.0.0; object B implements R { B(); } main() is int { 0; }", "does Role"),
        ("module app v1.0.0; class Dog { } main() is int { 0; }", "Okkama has no classes"),
        ("module app v1.0.0; interface Named { } main() is int { 0; }", "declare a `role`"),
        ("module app v1.0.0; object C { static total is int; C(); } main() is int { 0; }", "no static members"),
    ] {
        assert_rejects(source, expected);
    }
}

/// Module constants (#153): `const`, an optional type, `hidden const`.
#[test]
fn module_constants_parse_and_print() {
    let text = "module app v1.0.0; const LANG = \"en\"; hidden const MB is int = 1024 * 1024; main() is int { 0; }";
    let program = parse_ok(text);
    let consts: Vec<&okkama_compiler::syntax::ast::ConstDecl> = program
        .items
        .iter()
        .filter_map(|item| match item {
            okkama_compiler::syntax::ast::Item::Const(decl) => Some(decl),
            _ => None,
        })
        .collect();
    assert_eq!(consts.len(), 2);
    assert_eq!((consts[0].name.text.as_str(), consts[0].hidden, consts[0].ty.is_some()), ("LANG", false, false));
    assert_eq!((consts[1].name.text.as_str(), consts[1].hidden, consts[1].ty.is_some()), ("MB", true, true));
    assert_rejects("module app v1.0.0; const = 1; main() is int { 0; }", "Expect constant name after \"const\".");
    assert_rejects("module app v1.0.0; const X 1; main() is int { 0; }", "Expect \"=\" after constant name.");
}

/// `async destroy { … }` (#154).
#[test]
fn async_destroy_parses() {
    let program = parse_ok("module app v1.0.0; object Conn { has n is int; Conn(:n); async destroy { n; } } object Res { destroy { 1; } } main() is int { 0; }");
    let destroys: Vec<bool> = program
        .items
        .iter()
        .filter_map(|item| match item {
            okkama_compiler::syntax::ast::Item::Object(object) => Some(object),
            _ => None,
        })
        .flat_map(|object| &object.members)
        .filter_map(|member| match member {
            okkama_compiler::syntax::ast::ObjectMember::Destroy(destroy) => Some(destroy.is_async),
            _ => None,
        })
        .collect();
    assert_eq!(destroys, [true, false]);
}

/// #964: a variadic native parameter is rejected at its name in the words a
/// user knows, like a native default value; an array parameter is fine.
#[test]
fn native_parameters_cannot_be_variadic() {
    for text in [
        "module app v1.0.0;\nnative collect(values is ...int) is int;",
        "module app v1.0.0;\nnative collect(first is int, values is ...string) is int;",
    ] {
        let (message, found, line) = common::parse_in(text, ParseMode::Full).expect_err(text);
        assert_eq!((message.as_str(), found.as_str(), line), ("Native parameters cannot be variadic.", "values", 2), "{text}");
    }
    common::parse_ok("module app v1.0.0;\nnative collect(values is @int) is int;\nmain() is int { 0; }");
}

// #1586: by is contextual and retains the written receiver.
#[test]
fn by_delegation_preserves_source() {
    let program = parse_ok("module app v1.0.0; object W { closed() is bool by origin; uses() is int { let uses = 1; uses; } }");
    let Item::Object(object) = &program.items[0] else { panic!("object") };
    let ObjectMember::Action(action) = &object.members[0] else { panic!("action") };
    assert_eq!(action.delegate.as_ref().unwrap().text, "origin");
    assert!(action.body.stmts.is_empty());
}

// #1586: no receivers other than a single direct field, and no second body.
#[test]
fn by_delegation_rejects_unsupported_forms() {
    for suffix in ["origin.other;", "origin[0];", "origin();", "origin(1);", "origin as renamed;", "origin, lease;", "origin {}", "origin; {}"] {
        let expected = if suffix == "origin; {}" { "Expect object member declaration." } else { "Expect \";\" after the delegation field. Write an explicit body for additional logic." };
        assert_eq!(parse_err_in(&format!("module app; object W {{ f() is int by {suffix} }}"), ParseMode::Full), expected);
    }
    for receiver in ["(origin)", "self.origin", "42", "*"] {
        assert_eq!(parse_err_in(&format!("module app; object W {{ f() is int by {receiver}; }}"), ParseMode::Full), "Expect a direct field name after \"by\". Write an explicit body for another receiver.");
    }
    for member in ["W() by origin;", "destroy by origin;", "async destroy by origin;"] {
        assert_eq!(parse_err_in(&format!("module app; object W {{ {member} }}"), ParseMode::Full), "Constructors and destruction cannot delegate. Write an explicit body.");
    }
    assert_eq!(parse_err_in("module app; main() is int by origin;", ParseMode::Full), "Delegation is allowed only on ordinary object actions. Write an explicit body.");
}

// #1586: syntax-check the runtime fixture without executing an Okkama binary.
#[test]
fn by_delegation_tap_fixture_parses() {
    parse_ok(include_str!("../../../../t/lang/uses-delegation.ok"));
}

#[test]
fn delegation_migration_is_contextual() {
    assert_eq!(
        parse_err_in("module app; object W { f() is int uses store; }", ParseMode::Full),
        "Replace 'uses store;' with 'by store;'"
    );
    parse_ok("module app; object W { by() is int by uses; uses() is int { let by = 1; let uses = by; uses; } }");
}
