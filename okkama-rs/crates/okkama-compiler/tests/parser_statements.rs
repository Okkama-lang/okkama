//! Statements. Many cases are ported from okkama-pl/t/parser (05, 09, 13,
//! 16, 21-return).

mod common;

use common::{assert_rejects, body_sexpr, parse_in, parse_ok};
use okkama_compiler::syntax::ParseMode;

fn wrap(body: &str) -> String {
    format!("module app v1.0.0; main() is int {{ {body} }}")
}

#[test]
fn confirm_else_after_an_index_belongs_to_confirm() {
    // #521: the index does not take the `else` of `confirm` as its fallback,
    // with or without a line break; parentheses keep an inner fallback.
    let expected = "(ConfirmStatement condition=(>= size (index pair 1)) fallback=(ConfirmPanic value=\"short\"))";
    assert_eq!(body_sexpr("confirm size >= pair[1] else panic \"short\";"), expected);
    assert_eq!(body_sexpr("confirm size >= pair[1]\n    else panic \"short\";"), expected);
    assert_eq!(
        body_sexpr("confirm size >= (pair[5] else 0) else throw Short();"),
        "(ConfirmStatement condition=(>= size (group (index pair 5 else 0))) fallback=(ConfirmThrow value=(call Short)))"
    );
    // Outside `confirm` an index fallback is unchanged.
    assert_eq!(body_sexpr("let x = pair[9] else 42;"), "(LetStatement name=x type=_ value=(index pair 9 else 42))");
}

#[test]
fn let_defer_confirm_and_bindings() {
    assert_eq!(
        body_sexpr(
            "let x is int = 1 + 2; defer log.close(); confirm x > 0 else panic InvalidX(x); confirm ok else throw Problem();"
        ),
        "(LetStatement name=x type=int value=(+ 1 2)); \
         (DeferStatement value=(call (. log close))); \
         (ConfirmStatement condition=(> x 0) fallback=(ConfirmPanic value=(call InvalidX x))); \
         (ConfirmStatement condition=ok fallback=(ConfirmThrow value=(call Problem)))"
    );
    // Binding names may use any case.
    assert_eq!(
        body_sexpr("let USER_NAME = 1; let UserName = 2;"),
        "(LetStatement name=USER_NAME type=_ value=1); (LetStatement name=UserName type=_ value=2)"
    );
    assert_eq!(
        body_sexpr("total = total + 1; self.value = input; ^opened = true;"),
        "(FieldBindStatement name=total value=(+ total 1)); \
         (SelfFieldBindStatement name=value value=input); \
         (SuccessorAssignStatement name=opened value=true)"
    );
}

#[test]
fn statement_errors() {
    for (body, expected) in [
        ("let x is int 1;", "Expect \"=\" after variable name."),
        ("let x = 1", "Expect \";\" after let declaration."),
        (
            "confirm false else 42;",
            "Expect \"throw\" or \"panic\" after confirm else.",
        ),
        ("confirm false else throw;", "Expect expression."),
        (
            "confirm false else panic;",
            "\"panic;\" is not supported; use \"throw;\" to rethrow.",
        ),
        (
            "other.value = 2;",
            "Only \"self.field\" may be assigned; object fields are not mutable.",
        ),
        ("self.value = ;", "Expect expression."),
        (
            "^Opened = true;",
            "Expect successor field name after \"^\".",
        ),
        ("^n /= 2;", "Expect \"=\" after successor field name."),
        ("^n.update();", "Expect \"=\" after successor field name."),
        ("^n + = 1;", "Write +=, -= or *= as one operator after a successor field."),
        ("^opened true;", "Expect \"=\" after successor field name."),
        ("defer close()", "Expect \";\" after defer statement."),
        ("1 2;", "Expect \";\" after expression."),
        (
            "let value = throw Problem();",
            "Expect \";\" after let declaration.",
        ),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

/// #1604: `if let name = source` binds the value of a `Maybe`; a block form statement only.
#[test]
fn if_let_binds_a_name_before_the_source() {
    assert_eq!(
        body_sexpr("if let text = ticket.line() { text; }"),
        "(IfStatement binding=text condition=(call (. ticket line)) then={text} else=_)"
    );
    assert_eq!(
        body_sexpr("if let a = f() { a; } else if let b = g() { b; } else if ready { 0; } else { 1; }"),
        "(IfStatement binding=a condition=(call f) then={a} else=(IfStatement binding=b condition=(call g) then={b} else=(IfStatement condition=ready then={0} else={1})))"
    );
    for (body, expected) in [
        ("if let x = m: 1 else: 2;", "`if let` takes a block: `if let name = value { … }`."),
        ("if let x is int = m { }", "`if let` takes no type: the name gets the type of the Maybe's value."),
        ("if let x m { }", "Expect \"=\" after the name of `if let`."),
        ("if let = m { }", "Expect a name after \"if let\"."),
        ("let v = if let x = m { x; } else { 0; };", "`if let` is a statement, not a value; for a value, match the Maybe or write `maybe else default`."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0;\n\nmain() is int {\n    if let text = ticket.line() {\n        out.writeln(text);\n    }\n    else if let other = backup() {\n        out.writeln(other);\n    }\n    else {\n        out.writeln(\"none\");\n    }\n    0;\n}\n";
    let formatted = syntax::format::format(&SourceFile::new("if-let.ok", text).unwrap()).unwrap();
    assert_eq!(formatted, text);
}

/// #1607: `.name` is a case shorthand in a `match` pattern only, at any depth of the pattern; a guard, a body,
/// the subject, a catch pattern and every other place refuse it.
#[test]
fn a_case_shorthand_stands_only_in_match_patterns() {
    assert_eq!(
        body_sexpr("match d { case .north, .south: 1; case .received(.cash(a)) if a > 0 { a; } else { 0; } }"),
        "(MatchStatement subject=d cases=[(MatchCase patterns=[(ImpliedCase name=north) (ImpliedCase name=south)] body={1}) (MatchCase patterns=[(call (ImpliedCase name=received) (call (ImpliedCase name=cash) a))] guard=(> a 0) body={a})] else={0})"
    );
    assert_eq!(
        body_sexpr("match f { case .continue: 1; case Flow.stop: 2; }"),
        "(MatchStatement subject=f cases=[(MatchCase patterns=[(ImpliedCase name=continue)] body={1}) (MatchCase patterns=[(. Flow stop)] body={2})] else=_)"
    );
    let refused = "A case written `.name` stands only in a match pattern, where the subject gives its enum; elsewhere write the enum: `Type.name`.";
    for body in [
        "let d = .north;",
        "match d { case .north if d == .south: 1; }",
        "match d { case .north: .south; }",
        "match .north { case D.north: 1; }",
        "f(.north);",
    ] {
        assert_rejects(&wrap(body), refused);
    }
    assert_rejects(&wrap("try { f(); } catch .bad { 0; }"), "Expect an error name or an error pattern after \"catch\".");
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0;\n\nmain() is int {\n    match e {\n        case .received(.cash(amount)): amount;\n        case .north, D.south: 0;\n    }\n    0;\n}\n";
    let formatted = syntax::format::format(&SourceFile::new("implied.ok", text).unwrap()).unwrap();
    assert_eq!(formatted, text);
}

/// #1580: right after `case`, `m/…/` and `m{…}` are a regex, the whole pattern of the case, before its guard and
/// body; a name `m` divided there takes a space, and a regex anywhere else in a pattern list is not one.
#[test]
fn a_regex_case_is_the_whole_pattern_of_its_case() {
    assert_eq!(
        body_sexpr(r#"match s { case "": 0; case m/^\s*#/: 1; case m{^/u/(?<id>\d+)$} if id != "0" { 2; } case m/a\/b/i: 3; case m / 2: 4; }"#),
        r#"(MatchStatement subject=s cases=[(MatchCase patterns=[""] body={0}) (MatchCase patterns=[(RegexLiteral command=m pattern="^\\s*#" replacement=_ flags="")] body={1}) (MatchCase patterns=[(RegexLiteral command=m pattern="^/u/(?<id>\\d+)$" replacement=_ flags="")] guard=(!= id "0") body={2}) (MatchCase patterns=[(RegexLiteral command=m pattern="a\\/b" replacement=_ flags="i")] body={3}) (MatchCase patterns=[(/ m 2)] body={4})] else=_)"#
    );
    let refused = "A regex case is the whole pattern of its case: `case m/…/ { … }`, with an optional guard `if …`. For another pattern, write another case.";
    for body in [r#"match s { case m/a/, "b": 1; }"#, "match s { case m/a/ + 1: 1; }", "match s { case m/a/ -> 1; }"] {
        assert_rejects(&wrap(body), refused);
    }
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0;\n\nmain() is int {\n    let s = \"a\";\n    match s {\n        case m/^\\s*#/: 1;\n        case m{^/u/(?<id>\\d+)$} if id != \"0\": 2;\n        case m/a\\/b/ix: 3;\n        case _: 4;\n    }\n    0;\n}\n";
    let formatted = syntax::format::format(&SourceFile::new("regex-case.ok", text).unwrap()).unwrap();
    assert_eq!(formatted, text);
}

/// #1605: `let x = source else return|next|last` ends a whole let; the source is bare, the exit a statement.
#[test]
fn a_let_may_end_with_an_exit() {
    for (body, expected) in [
        ("let email = user.email() else return;", "(LetStatement name=email type=_ value=(call (. user email)) exit=(ReturnStatement value=_))"),
        ("let price = quote() else return 0;", "(LetStatement name=price type=_ value=(call quote) exit=(ReturnStatement value=0))"),
        ("let r = user.email() else next;", "(LetStatement name=r type=_ value=(call (. user email)) exit=(NextStatement condition=_))"),
        ("let item = reader.read() else last;", "(LetStatement name=item type=_ value=(call (. reader read)) exit=(LastStatement value=_ condition=_))"),
        ("let c is int = reader.read() else last 0;", "(LetStatement name=c type=int value=(call (. reader read)) exit=(LastStatement value=0 condition=_))"),
        ("let p = prices[product] else next;", "(LetStatement name=p type=_ value=(index prices product) exit=(NextStatement condition=_))"),
        ("let n = m else next();", "(LetStatement name=n type=_ value=(OptionalFallback value=m fallback=(call next)))"),
    ] {
        assert_eq!(body_sexpr(body), expected, "{body}");
    }
    assert_rejects(&wrap("let x = m else return 0 if ready;"), "`let` takes no postfix `if`: the name needs a value either way; write `if … { … } else { … }` as the value.");
    assert_rejects(&wrap("let x = m else { 0; };"), "Expect \";\" after let declaration.");
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0;\n\nmain() is int {\n    for users -> user {\n        let email = user.email() else next;\n        let id is int = ids[user] else last;\n        let code = codes[email] else return 1;\n    }\n    0;\n}\n";
    let formatted = syntax::format::format(&SourceFile::new("let-exit.ok", text).unwrap()).unwrap();
    assert_eq!(formatted, text);
}

#[test]
fn if_statements_chain_else_if() {
    assert_eq!(
        body_sexpr("if a { 1; } else if b { 2; } else { 3; }"),
        "(IfStatement condition=a then={1} else=(IfStatement condition=b then={2} else={3}))"
    );
    assert_eq!(
        body_sexpr("if a { 1; }"),
        "(IfStatement condition=a then={1} else=_)"
    );
    for (body, expected) in [
        // #921: after the condition comes a block or, in the compact form, a colon
        ("if a 1;", "Expect \"{\" or \":\" after the if condition."),
        ("else { 1; }", "Expect \";\" after expression."),
        ("if a { 1; } else 2;", "Expect \"{\" before block."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

#[test]
fn match_statements() {
    assert_eq!(
        body_sexpr("match x { case 1, 2 { small(); } else { big(); } }"),
        "(MatchStatement subject=x cases=[(MatchCase patterns=[1 2] body={(call small)})] else={(call big)})"
    );
    for (body, expected) in [
        (
            "match x { else {} else {} }",
            "Match cannot have multiple else branches.",
        ),
        ("match x { 1 {} }", "Expect \"case\" or \"else\" in match."),
        ("match x case 1 {}", "Expect \"{\" after match subject."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
    assert_rejects(
        "module app v1.0.0; main() is int { match x { case 1 {}",
        "Expect \"}\" after match.",
    );
}

/// #1603: in a case pattern a range may lack one bound, `..b`, `..=b` or `a..`; a closed `a..b` stays a range.
/// A bare `..`, `a..=` and chained ranges are refused, and outside a pattern the open forms are not parsed.
#[test]
fn a_case_pattern_takes_an_interval_with_one_bound() {
    assert_eq!(
        body_sexpr("match x { case ..0: 1; case 0..10, 10..=20: 2; case ..=-1 if f(): 3; case 100..: 4; case Response.status(200..): 5; }"),
        "(MatchStatement subject=x cases=[(MatchCase patterns=[(interval .. _ 0)] body={1}) \
         (MatchCase patterns=[(.. 0 10) (..= 10 20)] body={2}) \
         (MatchCase patterns=[(interval ..= _ (- 1))] guard=(call f) body={3}) \
         (MatchCase patterns=[(interval .. 100 _)] body={4}) \
         (MatchCase patterns=[(call (. Response status) (interval .. 200 _))] body={5})] else=_)"
    );
    for (body, expected) in [
        ("match x { case ..: 1; }", "An interval needs at least one bound"),
        ("match x { case 1..=: 1; }", "An interval `a..=` needs its last value"),
        ("match x { case 1..2..3: 1; }", "Range expressions cannot be chained."),
        ("match x { case ..1..2: 1; }", "Range expressions cannot be chained."),
        ("let r = 1..;", "Expect expression."),
        ("let r = ..5;", "Expect expression."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

/// #1242: `case P [, P…] if cond` before a block or `: value;` is a guarded
/// case; the guard covers every pattern of the case. A `catch` takes none.
#[test]
fn a_case_guard_follows_the_patterns() {
    for (body, expected) in [
        (
            "match m { case Maybe.some(x) if x > 0 { x; } else { 0; } }",
            "(MatchStatement subject=m cases=[(MatchCase patterns=[(call (. Maybe some) x)] guard=(> x 0) body={x})] else={0})",
        ),
        (
            "match n { case _ if n < 0: 1; case _: 0; }",
            "(MatchStatement subject=n cases=[(MatchCase patterns=[_] guard=(< n 0) body={1})] else={0})",
        ),
        (
            "match n { case 1, 2 if f(n): 1; }",
            "(MatchStatement subject=n cases=[(MatchCase patterns=[1 2] guard=(call f n) body={1})] else=_)",
        ),
    ] {
        assert_eq!(body_sexpr(body), expected, "{body}");
    }
    for (body, expected) in [
        ("match n { case 1 if { 1; } }", "Expect expression."),
        ("match n { case 1 if : 1; }", "Expect expression."),
        ("try { f(); } catch E.bad(x) if x > 0 { 0; }", "Catch patterns take no guard; test the error inside the catch."),
        ("try { f(); } catch e is Error if true { 0; }", "Catch patterns take no guard; test the error inside the catch."),
    ] {
        let (message, _, _) = parse_in(&wrap(body), ParseMode::Full).expect_err(body);
        assert_eq!(message, expected, "{body}");
    }
}

/// #987: the else branch of a match comes after every case, in both forms,
/// as the formatter prints it; an earlier one is refused at the next case.
#[test]
fn a_match_else_branch_comes_last() {
    for body in [
        "match x { else { 0; } case 1 { 1; } }",
        "match x { case _ { 0; } case 1 { 1; } }",
        "match x { case 1 { 1; } else { 0; } case 2 { 2; } }",
        "match x { case _: 0; case 1: 1; }",
    ] {
        let (message, found, _) = parse_in(&wrap(body), ParseMode::Full).expect_err(body);
        assert_eq!((message.as_str(), found.as_str()), ("Match else branch must come after every case.", "case"), "{body}");
    }
    for body in ["match x { case 1 { 1; } else { 0; } }", "match x { case 1 { 1; } case _ { 0; } }"] {
        parse_ok(&wrap(body));
    }
}

#[test]
fn for_statements_own_the_top_level_arrow() {
    assert_eq!(
        body_sexpr("for users -> user { user.name; }"),
        "(ForStatement source=users bindings=[(ForBinding name=user)] body={(. user name)})"
    );
    assert_eq!(
        body_sexpr("for pairs -> key, value { key; }"),
        "(ForStatement source=pairs bindings=[(ForBinding name=key) (ForBinding name=value)] body={key})"
    );
    // A member call before the arrow is the source, not a functional suffix.
    assert_eq!(
        body_sexpr("for mapper.map() -> value { value; }"),
        "(ForStatement source=(call (. mapper map)) bindings=[(ForBinding name=value)] body={value})"
    );
    assert_eq!(
        body_sexpr("for (values.map() -> item { item; }) -> value { value; }"),
        "(ForStatement source=(group (map values -> [item] {item})) bindings=[(ForBinding name=value)] body={value})"
    );
    // Only the top level of the source gives the arrow to the `for`; nested
    // expressions such as arguments complete their functional calls.
    assert_eq!(
        body_sexpr("for mapper.items(values.map() -> item { item; }) -> value { value; }"),
        "(ForStatement source=(call (. mapper items) (map values -> [item] {item})) bindings=[(ForBinding name=value)] body={value})"
    );
    assert_eq!(
        body_sexpr("for a + mapper.map() -> value { value; }"),
        "(ForStatement source=(+ a (call (. mapper map))) bindings=[(ForBinding name=value)] body={value})"
    );
    for (body, expected) in [
        (
            "for users user { user; }",
            "Expect \"->\" and a binding after for source.",
        ),
        (
            "for { last; }",
            "Source-less \"for\" is not supported; use \"loop { ... }\".",
        ),
        (
            "for [1, 2] { 1; }",
            "Expect \"->\" and a binding after for source.",
        ),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

#[test]
fn loop_next_and_last() {
    assert_eq!(
        body_sexpr(
            "loop { next; next if retry; last; last if done; last answer; last answer if done; }"
        ),
        "(loop {(NextStatement condition=_); (NextStatement condition=retry); \
         (LastStatement value=_ condition=_); (LastStatement value=_ condition=done); \
         (LastStatement value=answer condition=_); (LastStatement value=answer condition=done)})"
    );
    // A statement-level loop needs no semicolon, but may have one.
    assert_eq!(
        body_sexpr("loop { last 1; } loop { last 2; };"),
        "(loop {(LastStatement value=1 condition=_)}); (loop {(LastStatement value=2 condition=_)})"
    );
    assert_eq!(
        body_sexpr("loop { last (if ready { 1; } else { 2; }); }"),
        "(loop {(LastStatement value=(group (if ready {1} {2})) condition=_)})"
    );
    // Like `return` and `throw` (#303): an `if` followed by a block is the
    // value; an `if` followed by `;` is the condition.
    let value = body_sexpr("loop { last if ready { 1; } else { 2; }; }");
    assert!(value.contains("(LastStatement value=(") && !value.contains("condition=ready"), "{value}");
    let nested = body_sexpr("loop { last if a { if b { 1; } else { 2; }; } else { 3; }; }");
    assert!(nested.contains("(LastStatement value=(") && nested.contains("condition=_"), "{nested}");
    let guarded = body_sexpr("loop { last if a { 1; } else { 2; } if b; }");
    assert!(guarded.contains(" condition=b)"), "{guarded}");
    assert_eq!(
        body_sexpr("loop { last if done; }"),
        "(loop {(LastStatement value=_ condition=done)})"
    );
    for (body, expected) in [
        ("loop 1;", "Expect \"{\" after \"loop\"."),
        ("loop { next 1; }", "\"next\" does not accept a value."),
        ("loop { last 1 if; }", "Expect expression."),
        ("next if;", "Expect expression."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

#[test]
fn postfix_if_on_expression_statements() {
    assert_eq!(body_sexpr("log(x) if ready;"), "(call log x) if ready");
}

/// #1535: every form of an assignment; right after the `=`, an `if` is still an expression.
#[test]
fn postfix_if_on_assignments() {
    assert_eq!(
        body_sexpr("total = total + 1 if more; self.value = input if given; ^opened = true if c;"),
        "(FieldBindStatement name=total value=(+ total 1) condition=more); \
         (SelfFieldBindStatement name=value value=input condition=given); \
         (SuccessorAssignStatement name=opened value=true condition=c)"
    );
    let value = body_sexpr("x = if a { 1; } else { 2; };");
    assert!(value.starts_with("(FieldBindStatement name=x value=(") && !value.contains("condition="), "{value}");
    let guarded = body_sexpr("x = if a { 1; } else { 2; } if b;");
    assert!(guarded.ends_with(" condition=b)"), "{guarded}");
    assert_rejects(&wrap("let x = 1 if c;"), "`let` takes no postfix `if`");
    assert_rejects(&wrap("x = 1 2;"), "Expect \";\" after assignment.");
}

#[test]
fn postfix_if_on_return_and_throw() {
    assert_eq!(
        body_sexpr("return x if found; return if done; throw Empty.list if empty; throw if again;"),
        "(ReturnStatement value=x condition=found); (ReturnStatement value=_ condition=done); \
         (ThrowStatement value=(. Empty list) condition=empty); (ThrowStatement value=_ condition=again)"
    );
    // Right after the keyword, an `if` whose condition is followed by a
    // block is an `if` expression value, which may carry its own condition.
    let value = body_sexpr("return if a { 1; } else { 2; };");
    assert!(value.starts_with("(ReturnStatement value=(") && !value.contains("condition="), "{value}");
    let guarded = body_sexpr("return if a { 1; } else { 2; } if b;");
    assert!(guarded.ends_with(" condition=b)"), "{guarded}");
}

#[test]
fn constructs_of_other_languages_name_the_okkama_form() {
    for (body, expected) in [
        ("while i < 3 { }", "Okkama has no `while`"),
        ("while (i < 3) { }", "Okkama has no `while`"),
        ("do { } while i < 3;", "Okkama has no `do ... while`"),
        ("i += 1;", "Okkama has no compound assignment"),
        ("i <<= 1;", "Okkama has no compound assignment"),
        ("i++;", "Okkama has no `++` or `--`"),
        ("i--;", "Okkama has no `++` or `--`"),
    ] {
        assert_rejects(&wrap(body), expected);
    }
    // The words stay names, and `x - -y` stays a subtraction.
    parse_ok(&wrap("let while = 1; let y = while - -1; let z = y--1; z;"));
}

#[test]
fn try_throw_and_return() {
    assert_eq!(
        body_sexpr(
            "try { panic \"x\"; } catch text is string { text; } catch problem is Problem {} throw Problem(42); throw; return 1; return;"
        ),
        "(TryStatement body={(panic \"x\")} catches=[(CatchClause name=text type=string body={text}) \
         (CatchClause name=problem type=Problem body={})]); (ThrowStatement value=(call Problem 42)); \
         (ThrowStatement value=_); (ReturnStatement value=1); (ReturnStatement value=_)"
    );
    parse_ok(&wrap(
        "try { x; } catch a is @int {} catch b is %string:int {} catch c is State {}",
    ));
    parse_ok(&wrap(
        "try { x; } catch e is DbError, NetError {} catch DbError.failed(code, _) {} \
         catch DbError.closed, net.NetError.reset, Denied {}",
    ));
    parse_ok(&wrap("let a = try? f() else 0; try! g(); let b = match try? h() { case Maybe.some(v): v; case Maybe.none: 0; };"));
    for (body, expected) in [
        ("try {}", "Expect \"catch\" after try block."),
        (
            "try {} catch is Problem {}",
            "Expect error name after \"catch\".",
        ),
        (
            "try {} catch error Problem {}",
            "Expect \"is\" after catch error name.",
        ),
        ("try {} catch e {}", "Expect \"is\" after catch error name."),
        (
            "try {} catch 42 {}",
            "Expect an error name or an error pattern after \"catch\".",
        ),
        (
            "try {} catch error is {}",
            "Expect error type after \"is\".",
        ),
        (
            "try {} catch error is Problem error;",
            "Expect \"{\" before catch body.",
        ),
        (
            "catch error is Problem {}",
            "\"catch\" must follow a try block.",
        ),
        (
            "try {} catch error is Problem {} finally {}",
            "finally is not supported.",
        ),
        ("finally {}", "finally is not supported."),
        (
            "return 1, 2;",
            "Expect \";\" after return; only one value is allowed.",
        ),
        ("throw 1, 2;", "Expect \";\" after throw statement."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

#[test]
fn nested_block_statements() {
    assert_eq!(
        body_sexpr("{ let a = 1; { a; } }"),
        "(BlockStatement statements=[(LetStatement name=a type=_ value=1) (BlockStatement statements=[a])])"
    );
    // Tail expressions and a statement-level if have optional terminators.
    assert_eq!(
        body_sexpr("if a { 1 } else { 0 };"),
        body_sexpr("if a { 1; } else { 0; }")
    );
    assert_eq!(body_sexpr("if a { 1; } ;"), body_sexpr("if a { 1; }"));
    // Empty statements remain invalid; only one optional terminator is consumed.
    assert_rejects(&wrap("if a { 1 } ;;"), "Expect expression.");
}

/// #1471: `none` is refused in every binding position with the message of
/// `let none`, and pointed at the `none` token; it stays a member name.
#[test]
fn none_is_refused_in_every_binding_position() {
    const NULL: &str = "Null/none/nil values are not part of Okkama v1.0 syntax.";
    let object = |member: &str| format!("module app v1.0.0; object O {{ O(); {member} }} main() is int {{ 0; }}");
    for source in [
        wrap("let none = 1;"),
        wrap("once let none = 1;"),
        wrap("none = 1;"),
        wrap("for items -> none { 0; }"),
        wrap("for pairs -> key, none { 0; }"),
        wrap("try { f(); } catch none is Error { 0; }"),
        wrap("let x = match m { case Maybe.some(none): 1; case _: 0; };"),
        wrap("let f = (none is int) is int { 0; };"),
        wrap("let f = (a, none is int) is int { 0; };"),
        wrap("values.map() -> none { 0; };"),
        wrap("values.reduce(0) -> sum, none { sum; };"),
        object("value(none is int) is int { 0; }"),
        object("value(none, other is int) is int { 0; }"),
        object("value(first, none is int) is int { 0; }"),
        object("value(none is ...int) is int { 0; }"),
        "module app v1.0.0; object O { O(none is int) {} } main() is int { 0; }".to_string(),
        "module app v1.0.0; role R { value(none is int) is int; } main() is int { 0; }".to_string(),
        "module app v1.0.0; enum E = (a(none is int)); main() is int { 0; }".to_string(),
        "module app v1.0.0; const none = 1; main() is int { 0; }".to_string(),
        "module app v1.0.0; import \"lib\" as none; main() is int { 0; }".to_string(),
    ] {
        match common::parse_in(&source, ParseMode::Full) {
            Ok(_) => panic!("`none` was accepted as a binding:\n{source}"),
            Err((message, found, _)) => {
                assert_eq!(message, NULL, "{source}");
                assert_eq!(found, "none", "{source}");
            }
        }
    }
    // A member name: an enum case, a field, `Maybe.none`.
    parse_ok("module app v1.0.0; enum E = (none, some(value is int)); main() is int { 0; }");
    parse_ok(
        "module app v1.0.0; object O { has none is int; O(:none); \
         again() is ^O { ^none = 1; } } main() is int { Maybe<int>.none; 0; }",
    );
}

/// #1472: a field named `none` is assigned like any other member name.
#[test]
fn a_field_named_none_is_assigned_through_self_and_successors() {
    assert_eq!(
        body_sexpr("self.none = input; ^none = 2;"),
        "(SelfFieldBindStatement name=none value=input); (SuccessorAssignStatement name=none value=2)"
    );
    // Another receiver is still refused, as for any field.
    assert_rejects(&wrap("other.none = 1;"), "Only \"self.field\" may be assigned; object fields are not mutable.");
}

/// #1471: a rebinding accepts exactly the names a binding accepts.
#[test]
fn rebinding_accepts_every_binding_name() {
    assert_eq!(
        body_sexpr("let Value = 1; Value = Value + 1; let SNAKE_CASE = 2; SNAKE_CASE = 3; lower = 4;"),
        "(LetStatement name=Value type=_ value=1); \
         (FieldBindStatement name=Value value=(+ Value 1)); \
         (LetStatement name=SNAKE_CASE type=_ value=2); \
         (FieldBindStatement name=SNAKE_CASE value=3); \
         (FieldBindStatement name=lower value=4)"
    );
    // A keyword-shaped word is refused as in `let`.
    assert_rejects(&wrap("let take = 1;"), "Expect variable name after \"let\".");
    assert_rejects(&wrap("take = 1;"), "Expect field name.");
}

#[test]
fn reserved_words_cannot_be_bindings() {
    for keyword in [
        "else", "false", "for", "if", "true", "let", "object", "is", "as", "does", "role",
        "import", "has", "confirm", "enum", "match", "case", "defer", "try", "catch",
        "finally", "next", "last", "async", "await", "panic", "self", "module", "take", "native",
        "test", "fake", "destroy", "with",
    ] {
        let message = common::parse_err(&wrap(&format!("let {keyword} = 1;")));
        assert!(
            message.contains("Expect variable name after \"let\"")
                || message.contains("is reserved"),
            "{keyword}: {message}"
        );
    }
    for (word, expected) in [
        (
            "none",
            "Null/none/nil values are not part of Okkama v1.0 syntax.",
        ),
        (
            "null",
            "Null/none/nil values are not part of Okkama v1.0 syntax.",
        ),
        (
            "nil",
            "Null/none/nil values are not part of Okkama v1.0 syntax.",
        ),
        (
            "super.action()",
            "Inheritance is not part of Okkama v1.0 syntax.",
        ),
        (
            "user?.name",
            "Optional chaining is not part of Okkama v1.0 syntax.",
        ),
        (
            "abstract",
            "\"abstract\" is reserved and not part of Okkama v1.0 syntax.",
        ),
        (
            "protected",
            "\"protected\" is reserved and not part of Okkama v1.0 syntax.",
        ),
    ] {
        assert_rejects(&wrap(&format!("{word};")), expected);
    }
    // Words that are not reserved (owner decision D-005).
    parse_ok(&wrap(
        "let var = 1; let optional = 2; let mutable = 3; let setters = 4;",
    ));
}

#[test]
fn statement_match_and_try_take_one_optional_semicolon() {
    // Like `if` and `loop` (#302).
    assert_eq!(
        body_sexpr("match x { case 1 { a; } else { b; } }; try { c; } catch e is E { d; }; f;"),
        body_sexpr("match x { case 1 { a; } else { b; } } try { c; } catch e is E { d; } f;")
    );
    assert_rejects(&wrap("match x { case 1 { a; } else { b; } };;"), "Expect expression.");
    assert_rejects(&wrap("try { c; } catch e is E { d; };;"), "Expect expression.");
    // `try?` and `try!` stay expressions with their own `;`.
    parse_ok(&wrap("let a = try? f() else 0; try! g();"));
    assert_rejects(&wrap("let a = try? f() else 0 try! g();"), "Expect \";\" after let declaration.");
    // The formatter keeps the chosen spelling and reads its own output.
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0; main() is int { match 1 { case 1 { } else { } }; \
                try { f(); } catch e is E { }; match 2 { case 2 { } else { } } \
                let v = loop { last if true { 1; } else { 2; }; }; v; }";
    let source = SourceFile::new("semi.ok", text).unwrap();
    let formatted = syntax::format::format(&source).unwrap();
    assert_eq!(formatted.matches("};").count(), 2 + 2, "{formatted}");
    let again = SourceFile::new("semi.ok", &formatted).unwrap();
    assert_eq!(formatted, syntax::format::format(&again).unwrap());
}

/// #1576: a guard after the bindings, before the body; `for await` takes one as well.
#[test]
fn a_for_takes_a_guard_after_its_bindings() {
    assert_eq!(
        body_sexpr("for users -> user if user.active() { user.notify(); }"),
        "(ForStatement source=users bindings=[(ForBinding name=user)] guard=(call (. user active)) body={(call (. user notify))})"
    );
    assert_eq!(
        body_sexpr("for pairs -> key, value if key != value && ready { key; }"),
        "(ForStatement source=pairs bindings=[(ForBinding name=key) (ForBinding name=value)] guard=(&& (!= key value) ready) body={key})"
    );
    assert!(body_sexpr("for await source -> row if row > 0 { next; }").contains("ForAwaitStatement source=source bindings=[(ForBinding name=row)] guard=(> row 0)"));
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0;\n\nmain() is int {\n    for lines -> line if line =~ m/^(?<key>\\w+)=/ && key != \"debug\" {\n        next;\n    }\n    0;\n}\n";
    let formatted = syntax::format::format(&SourceFile::new("guard.ok", text).unwrap()).unwrap();
    assert_eq!(formatted, text);
    let wrap = |body: &str| format!("module app v1.0.0;\nmain() is int {{\n{body}\n0; }}");
    assert!(parse_in(&wrap("for rows -> row if { }"), ParseMode::Full).is_err());
    assert!(parse_in(&wrap("for rows -> row if ready;"), ParseMode::Full).is_err());
}

#[test]
fn for_await_preserves_syntax_and_formatting() {
    use okkama_compiler::{SourceFile, syntax};
    let text = "module app v1.0.0; async main() is int { for await source -> row { next; } 0; }";
    let source = SourceFile::new("async.ok", text).unwrap();
    let formatted = syntax::format::format(&source).unwrap();
    assert!(formatted.contains("for await source -> row"));
    let again = SourceFile::new("async.ok", &formatted).unwrap();
    assert_eq!(formatted, syntax::format::format(&again).unwrap());
    assert!(body_sexpr("for await source -> row { next; }").contains("ForAwaitStatement"));
}

/// #967: a `for` binding is one name; `name[N]` is rejected by design at the
/// `[`, with a message that says batching belongs to the source.
#[test]
fn batched_for_bindings_are_rejected_by_design() {
    let wrap = |body: &str| format!("module app v1.0.0;\nmain() is int {{\n{body}\n0; }}");
    let expected = "A for binding is one name; batched bindings like \"name[2]\" are not part of Okkama. Batch the source instead: a source that does Batching<T> binds one @T batch per step.";
    for body in [
        "for rows -> batch[10] { batch; }",
        "for rows -> batch[n] { }",
        "for table -> key, value[2] { }",
        "for await stream -> item[2] { }",
        "for rows -> row { for row -> cell[3] { } }",
    ] {
        let (message, found, line) = parse_in(&wrap(body), ParseMode::Full).expect_err(body);
        assert_eq!((message.as_str(), found.as_str(), line), (expected, "[", 3), "{body}");
    }
}

/// #967: ordinary, multiple and nested bindings are unchanged; indexing in
/// the source or the body still parses.
#[test]
fn single_multiple_and_nested_for_bindings_still_parse() {
    assert_eq!(
        body_sexpr("for rows[0] -> row { for row -> cell { cell[1]; } }"),
        "(ForStatement source=(index rows 0) bindings=[(ForBinding name=row)] body={(ForStatement source=row bindings=[(ForBinding name=cell)] body={(index cell 1)})})"
    );
    assert_eq!(
        body_sexpr("for table -> key, value { key; }"),
        "(ForStatement source=table bindings=[(ForBinding name=key) (ForBinding name=value)] body={key})"
    );
}

#[test]
fn an_ellipsis_statement_is_a_stub() {
    // #1402: `...` stands alone. Its `;` follows the expression statement's rule: optional before the block's `}`,
    // required before another statement.
    assert_eq!(body_sexpr("..."), "(UnimplementedStatement)");
    assert_eq!(body_sexpr("...;"), "(UnimplementedStatement)");
    assert_eq!(
        body_sexpr("if ready { ... } else { ...; } ...; 1;"),
        "(IfStatement condition=ready then={(UnimplementedStatement)} else={(UnimplementedStatement)}); \
         (UnimplementedStatement); 1"
    );
    // Ranges and variadic unpacking parse as before.
    assert_eq!(
        body_sexpr("let r = 0..3; let s = 0..=3; take(xs...);"),
        "(LetStatement name=r type=_ value=(.. 0 3)); (LetStatement name=s type=_ value=(..= 0 3)); \
         (call take (... xs))"
    );
    // It is not a value or an argument placeholder.
    for (body, expected) in [
        ("... 1;", "Expect \";\" after \"...\"."),
        ("...\nlet y = 1;", "Expect \";\" after \"...\"."),
        ("let x = ...;", "Expect expression."),
        ("book(...);", "Expect expression."),
        ("return ...;", "Expect expression."),
        ("throw ...;", "Expect expression."),
        ("defer ...;", "Expect expression."),
        ("let y = if ready: ... else: 1;", "Expect expression."),
        ("let y = if ready: 1 else: ...;", "Expect expression."),
        ("match code { case 1: ...; case _: 2; }", "Expect expression."),
        ("let z = match code { case 1: ...; case _: 2; };", "Expect expression."),
    ] {
        assert_rejects(&wrap(body), expected);
    }
}

#[test]
fn array_patterns_parse_separately_from_literals() {
    // #1601: one rest at each level; commas are inside the array.
    for pattern in ["[]", "[x]", "[x, rest...]", "[rest..., x]", "[x, _..., y]", "[[a, tail...], E.data([b])]", "[1..=3, _]"] {
        parse_ok(&wrap(&format!("match xs {{ case {pattern}: 1; else {{ 0; }} }}")));
    }
    for pattern in ["[a..., b...]", "[a..., _...]", "[f()...]", "[[a]...]"] {
        assert_rejects(&wrap(&format!("match xs {{ case {pattern}: 1; else {{ 0; }} }}")), if pattern.contains("a...") { "Only one rest" } else { "name... or _..." });
    }
}

#[test]
fn array_patterns_tap_source_parses() {
    // #1601: compile-only syntax validation; the owner runs this TAP program.
    parse_ok(include_str!("../../../../t/op/array-patterns.ok"));
}

#[test]
fn array_patterns_computed_call_arguments_are_literals() {
    for argument in ["[1 if true]", "[left..., right...]", "[left... if true, right...]", "[1: 2 if true]"] {
        parse_ok(&wrap(&format!("match 1 {{ case self.count({argument}): 7; else {{ 0; }} }}")));
    }
    // Structural payloads keep their own rest validation and nesting.
    parse_ok(&wrap("match e { case E.data([[x, tail...]]): x; else { 0; } }"));
    assert_rejects(&wrap("match e { case E.data([a..., b...]): 0; else { 1; } }"), "Only one rest");
}

#[test]
fn cap_bindings_require_nonempty_named_selections_and_well_formed_aliases() {
    parse_ok(&wrap("let (:id as customerId, :name) = customer::Public; 0;"));
    for selection in ["()", "(id)", "(:id as)", "(:id as _)", "(:id as 42)", "(:id as :other)", "(:id, name)"] {
        assert!(parse_in(&wrap(&format!("let {selection} = card;")), ParseMode::Full).is_err(), "{selection}");
    }
}
