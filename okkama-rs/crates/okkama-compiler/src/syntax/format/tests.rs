use super::*;

fn fmt(text: &str) -> String {
    let source = SourceFile::new("t.ok", text).unwrap();
    let once = format(&source).unwrap_or_else(|error| panic!("{error:?}"));
    let again = format(&SourceFile::new("t.ok", once.clone()).unwrap()).unwrap();
    assert_eq!(once, again, "formatting is not idempotent");
    once
}

#[test]
fn compressed_code_is_expanded_one_member_and_statement_per_line() {
    let text = "module app v1.0.0;\nimport \"io/stdout\" take Stdout;\nobject A{has x,y is int;has z is @int;A(x is int){self.x=x;y=x*2+1;z=[];}size() is int{z.size();}}\nmain() is int{let a=A(1);return a.size();}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

import \"io/stdout\" take Stdout;

object A {
    has x, y is int;
    has z is @int;

    A(x is int) {
        self.x = x;
        y = x * 2 + 1;
        z = [];
    }

    size() is int {
        z.size();
    }
}

main() is int {
    let a = A(1);
    return a.size();
}
"
    );
}

/// #1536.
#[test]
fn a_chain_of_comparisons_keeps_its_form() {
    let formatted = fmt("module app v1.0.0;\nmain() is int {\nlet x=5;\nreturn 1 if 0<x<=f(x)<10;\nreturn 2 if (0<x)==true;\n0;\n}\n");
    assert!(formatted.contains("    return 1 if 0 < x <= f(x) < 10;\n"), "{formatted}");
    assert!(formatted.contains("    return 2 if (0 < x) == true;\n"), "{formatted}");
    assert_eq!(fmt(&formatted), formatted);
}

/// #1535.
#[test]
fn a_postfix_if_on_an_assignment_keeps_its_form() {
    let text = "module app v1.0.0;\nobject P {\nhas n is int;\nP(c is bool) {\nself.n=1 if c;\nn=2 if !c;\n}\nup(c is bool) is ^P {\n^n=n+1   if c;\n}\n}\nmain() is int {\nlet q=P(true);\nq=q.up(true) if 1<2;\n0;\n}\n";
    let formatted = fmt(text);
    for line in ["        self.n = 1 if c;\n", "        n = 2 if !c;\n", "        ^n = n + 1 if c;\n", "    q = q.up(true) if 1 < 2;\n"] {
        assert!(formatted.contains(line), "{line}{formatted}");
    }
    assert_eq!(fmt(&formatted), formatted);
}

/// #1499.
#[test]
fn an_async_anonymous_action_keeps_its_async() {
    let formatted = fmt("module app v1.0.0;\nasync main() is int {\nlet work=async( n is int )is int{await load(n);};\nawait run(async()is void{await work(1);});\n0;\n}\n");
    assert!(formatted.contains("    let work = async (n is int) is int {\n        await load(n);\n    };\n"), "{formatted}");
    assert!(formatted.contains("    await run(async () is void {\n        await work(1);\n    });\n"), "{formatted}");
    assert_eq!(fmt(&formatted), formatted);
}

#[test]
fn else_if_in_if_expressions_and_postfix_exits_keep_their_form() {
    let text = "module app v1.0.0;\nmain() is int {\nlet s = if a { 1 } else if b { 2 } else { 3 };\nreturn s if s > 1;\nthrow Bad.x if s == 0;\n0;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let s = if a {
        1
    }
    else if b {
        2
    }
    else {
        3
    };
    return s if s > 1;
    throw Bad.x if s == 0;
    0;
}
"
    );
}

/// #1267: the thrown and the panicking fallback of an index or a key print back as written.
#[test]
fn an_index_fallback_that_throws_keeps_its_form() {
    let text = "module app v1.0.0;\nmain() is int {\nlet c = m[k]   else  throw  E.missing(k);\nlet d = (xs[5] else throw E.at(5)) + f(m[a] else throw E.missing(a), 2);\nlet p = xs[0] else panic \"gone\";\n0;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let c = m[k] else throw E.missing(k);
    let d = (xs[5] else throw E.at(5)) + f(m[a] else throw E.missing(a), 2);
    let p = xs[0] else panic \"gone\";
    0;
}
"
    );
}

#[test]
fn else_and_catch_start_their_own_line() {
    let text = "module app v1.0.0;\nmain() is int{if a{x();}else if b{y();}else{z();}let v=try{f();}catch e is Error{0;};return v;}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    if a {
        x();
    }
    else if b {
        y();
    }
    else {
        z();
    }
    let v = try {
        f();
    }
    catch e is Error {
        0;
    };
    return v;
}
"
    );
}

#[test]
fn comments_stay_with_their_code() {
    let text = "// header\n\nmodule app v1.0.0;\n// about A\nobject A {\n    // the value\n    has x is int; // trailing\n    /* block */\n}\nmain() is int {\n    return 0; // done\n    // last\n}\n";
    assert_eq!(
        fmt(text),
        "// header

module app v1.0.0;

// about A
object A {
    // the value
    has x is int; // trailing
    /* block */
}

main() is int {
    return 0; // done
    // last
}
"
    );
}

#[test]
fn long_lists_break_one_item_per_line_and_short_ones_stay_inline() {
    let text = "module app v1.0.0;\nmain() is int { let x = compute(first_argument_value, second_argument_value, third_argument_value, fourth_value_here); let y = f(a, b); return 0; }\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let x = compute(
        first_argument_value,
        second_argument_value,
        third_argument_value,
        fourth_value_here
    );
    let y = f(a, b);
    return 0;
}
"
    );
}

#[test]
fn author_line_breaks_and_trailing_commas_keep_lists_open() {
    let text = "module app v1.0.0;\nmain() is int {\n    let x = f(a,\n        b);\n    let y = g(c, d,);\n    return 0;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let x = f(
        a,
        b
    );
    let y = g(
        c,
        d,
    );
    return 0;
}
"
    );
}

#[test]
fn enum_cases_format_like_any_other_list() {
    // #594: a trailing comma or the author's line breaks keep the cases one per
    // line; a short enum stays inline; a payload keeps its own trailing comma.
    let text = "module app v1.0.0;\nenum State = (open, closed);\nenum Effect = (charge(cents is int), receipt(text is string),);\nenum Note = (\n    seen(word is string,),\n    stop\n);\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

enum State = (open, closed);

enum Effect = (
    charge(cents is int),
    receipt(text is string),
);

enum Note = (
    seen(
        word is string,
    ),
    stop
);
"
    );
}

#[test]
fn closures_hug_the_call_and_logical_chains_break_before_operators() {
    let text = "module app v1.0.0;\nmain() is int { let all = xs.map() -> x { x + 1; }; confirm first_condition_value && second_condition_value && third_condition_value_that_is_long && fourth else throw Failure(); return 0; }\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let all = xs.map() -> x {
        x + 1;
    };
    confirm first_condition_value
        && second_condition_value
        && third_condition_value_that_is_long
        && fourth
        else throw Failure();
    return 0;
}
"
    );
}

#[test]
fn glued_generic_close_and_assignment_split_safely() {
    let text =
        "module app v1.0.0;\nmain() is int { let a is Atomic<int>=Atomic(0); return a.value(); }\n";
    assert!(fmt(text).contains("let a is Atomic<int> = Atomic(0);"));
}

#[test]
fn match_cases_and_hidden_actions_are_laid_out() {
    let text = "module app v1.0.0;\nobject A { name() is string { match kind { case 1, 2 { \"a\"; } else { \"b\"; } } }\nhidden helper() is int { 1; } }\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

object A {
    name() is string {
        match kind {
            case 1, 2 {
                \"a\";
            }
            else {
                \"b\";
            }
        }
    }

    hidden helper() is int {
        1;
    }
}
"
    );
}

#[test]
fn tests_among_hidden_actions_keep_their_place() {
    // #277, #365: members print where they were written, with their comments.
    let text = "module app v1.0.0;\nobject A {\nA();\nhidden helper() is int { 1; }\n// checks\ntest \"t\" { test.ok(true); }\nasync test \"u\" { test.ok(true); }\nlast_one() is int { 2; }\n}\n";
    let formatted = "module app v1.0.0;

object A {
    A();

    hidden helper() is int {
        1;
    }

    // checks
    test \"t\" {
        test.ok(true);
    }

    async test \"u\" {
        test.ok(true);
    }

    last_one() is int {
        2;
    }
}
";
    assert_eq!(fmt(text), formatted);
    assert_eq!(fmt(formatted), formatted);
}

#[test]
fn map_values_that_start_with_a_parenthesis_keep_it() {
    // #263: the parentheses of a map value survive formatting, and so does
    // the entry; `[LIMIT:(4)]` gains the space every entry has.
    let text = "module app v1.0.0;\nmain() is int {\nlet d = [\"a\": 1, \"b\": (2 + 3) * 2];\nlet c = [\"x\": (-1)];\nlet g = [LIMIT:(4)];\n0;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let d = [\"a\": 1, \"b\": (2 + 3) * 2];
    let c = [\"x\": (-1)];
    let g = [LIMIT: (4)];
    0;
}
"
    );
}

#[test]
fn invalid_source_is_a_syntax_error() {
    let source =
        SourceFile::new("t.ok", "module app v1.0.0;\nmain() is int { let = 1; }\n").unwrap();
    assert!(matches!(format(&source), Err(FormatError::Syntax(_))));
}

/// #921: a compact `if` keeps its spelling, nested and grouped ones included, and a branch's grouped fallback
/// keeps its parentheses; the block form is unchanged.
#[test]
fn compact_if_keeps_its_form() {
    let text = "module app v1.0.0;\nmain() is int {\nlet x = if ready:1 else:0;\nlet y = if a: if b: 1 else: 2 else: 3;\nlet z = if a: (o else 10) else: (if b: 1 else: 2);\nlet w = if c { 1; } else { 2; };\nif ready: 0 else: 1;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

main() is int {
    let x = if ready: 1 else: 0;
    let y = if a: if b: 1 else: 2 else: 3;
    let z = if a: (o else 10) else: (if b: 1 else: 2);
    let w = if c {
        1;
    }
    else {
        2;
    };
    if ready: 0 else: 1;
}
"
    );
}

/// A version written with a space inside (`v1.0 .0`, the same version as v1.0.0) keeps its
/// spelling: `v1.0.0` would lex `0.0` as one float and change the tokens (#980). A version
/// written as one word stays canonical, and both forms are stable under a second pass.
#[test]
fn a_module_version_keeps_its_tokens() {
    assert_eq!(fmt("module x v1.0 .0;\nmain() is int { 0; }\n"), "module x v1.0 .0;\n\nmain() is int {\n    0;\n}\n");
    assert_eq!(fmt("module x v1.0   .0;\n"), "module x v1.0 .0;\n");
    assert_eq!(fmt("module x v1.2.3;\n"), "module x v1.2.3;\n");
    let once = fmt("module x v1.0 .0;\nmain() is int { 0; }\n");
    assert_eq!(fmt(&once), once);
}

/// Nested calls: each level measured its arguments again inside the measurement of its parent,
/// so the time doubled per level (depth 24 took 1.9 s in a 0.6.3 release build). The one-line
/// width of each list item is measured once now (#979). The bound is generous for a debug build.
#[test]
fn deeply_nested_calls_format_in_linear_time() {
    let mut call = String::from("x");
    for _ in 0..26 {
        call = format!("f(a, {call})");
    }
    let started = std::time::Instant::now();
    let text = fmt(&format!("module app v1.0.0;\n\nmain() is int {{\n    let v = {call};\n    0;\n}}\n"));
    let elapsed = started.elapsed();
    assert!(text.ends_with("    0;\n}\n"), "{text}");
    assert!(elapsed < std::time::Duration::from_secs(10), "formatting took {elapsed:?}");
}

/// #988: a comment inside an empty role, cap, object or fake body stays inside
/// it; a truly empty body is still `{}`.
#[test]
fn comments_in_empty_bodies_stay_inside() {
    let source = "module m v1.0.0;\nrole Marker {\n    // nothing yet\n}\nrole Empty {}\nrole Counter {\n    count() is int;\n    fake {\n        // no state\n    }\n}\nobject Thing {\n    Thing();\n    shows Extra {\n        // to be filled\n    }\n}\nobject Bare {\n    // only a note\n}\nmain() is int {\n    0;\n}\n";
    let out = fmt(source);
    assert!(out.contains("role Marker {\n    // nothing yet\n}"), "{out}");
    assert!(out.contains("role Empty {}"), "{out}");
    assert!(out.contains("fake {\n        // no state\n    }"), "{out}");
    assert!(out.contains("shows Extra {\n        // to be filled\n    }"), "{out}");
    assert!(out.contains("object Bare {\n    // only a note\n}"), "{out}");
    assert_eq!(fmt(&out), out, "idempotent");
}

/// #1006 (owner's decision): a block comment between a declaration's parameter list (or result)
/// and its `{` or `;` stays on the header line where the author wrote it, and the list stays on
/// one line: its end is the real `)`, so it never takes the comment in.
#[test]
fn block_comments_in_headers_stay_on_the_header_line() {
    let text = "module app v1.0.0;\nobject A /* object */ {\nA(x is int) /* ctor */ {\nx;\n}\nA(:x) /* short */;\ngo(a is int) is int /* result */ {\na;\n}\nempty() /* none */ is void {}\ntest \"t\" /* test */ {\ntest.ok(true);\n}\nshows Extra /* cap */ {\nsize is int /* field */ {\n1;\n}\n}\n}\nrole R /* role */ {\nsig(a is int) is int /* sig */;\n}\nnative host(a is int, b is string) is int /* host */;\nmain() is int {\nlet f = (a is int) is int /* closure */ { a; };\n0;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

object A /* object */ {
    A(x is int) /* ctor */ {
        x;
    }

    A(:x) /* short */;

    go(a is int) is int /* result */ {
        a;
    }

    empty() /* none */ is void {}

    test \"t\" /* test */ {
        test.ok(true);
    }

    shows Extra /* cap */ {
        size is int /* field */ {
            1;
        }
    }
}

role R /* role */ {
    sig(a is int) is int /* sig */;
}

native host(a is int, b is string) is int /* host */;

main() is int {
    let f = (a is int) is int /* closure */ {
        a;
    };
    0;
}
"
    );
}

/// #1006 (owner's decision): a `//` comment between a header and its `{` cannot stay before the
/// `{` on one line, so it opens the body, indented, empty bodies included; a bodiless header
/// (role signature, native action) prints it after its `;`.
#[test]
fn line_comments_in_headers_open_the_body() {
    let text = "module app v1.0.0;\nobject A {\nA(x is int) // ctor\n{\nx;\n}\ngo(a is int) is int // why\n{\na;\n}\nempty() is void // nothing\n{}\ntest \"t\" // test\n{\ntest.ok(true);\n}\nboth(a is int) /* kept */ is int // moved\n/* after */ {\na;\n}\n}\nrole R {\nsig(a is int) is int // sig\n;\nother() is int;\n}\nnative host(a is int) is int // host\n;\nmain() is int {\n0;\n}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

object A {
    A(x is int) {
        // ctor
        x;
    }

    go(a is int) is int {
        // why
        a;
    }

    empty() is void {
        // nothing
    }

    test \"t\" {
        // test
        test.ok(true);
    }

    both(a is int) /* kept */ is int {
        // moved
        /* after */
        a;
    }
}

role R {
    sig(a is int) is int; // sig
    other() is int;
}

native host(a is int) is int; // host

main() is int {
    0;
}
"
    );
}

/// Every line of `text` fits into [`WIDTH`].
fn assert_fits(text: &str) {
    for line in text.lines() {
        assert!(line.chars().count() <= WIDTH, "{} columns: {line}", line.chars().count());
    }
}

/// #1006: a line that a list, an operator chain or a call chain could break never passes the
/// width. These shapes reached 101–131 columns: the list measured itself but not the result,
/// the `{`, the `;` or the call after it, and operator and call chains broke only where the
/// author had. A body under a header that broke stays one level in from the statement, and a
/// continuation inside one list item does not shift the next item.
#[test]
fn lines_that_can_break_fit_the_width() {
    let text = "module app v1.0.0;\n\nobject Store does Comparing<Store>, Adding<Duration, Store>, Subtracting<Duration, Store>, Negating<Store> {\n    async transaction(options is TransactionOptions, mode is SqliteTransactionMode) is SqliteTransaction {\n        let raw = await TcpConnecting(address: IpAddress(\"127.0.0.1\"), port: server::Local::port).connection();\n        let line = first.string() + \" \" + second.string() + \" \" + third.string() + \" \" + fourth.string();\n        if chosen == \"h2\" || (chosen == \"\" && !policy.protocols().membership(HttpVersion.http_1_1)) {\n            return 1;\n        }\n        if PackedIpPrefix(origin: origin, prefix: \"00000000000000000000000000000000\", bits: 128).matches() {\n            return 65;\n        }\n        let reply = Reply(waiting: TlsServerHandshake(origin: connection, policy: tls[0], protocols: offered).connection(), limit: policy.timeouts().headers_timeout(), clock: clock);\n        match code {\n            case 33, 35, 36, 37, 38, 39, 42, 43, 45, 47, 61, 63, 94, 95, 96, 123, 124, 125, 126, 127 {\n                0;\n            }\n        }\n    }\n}\n";
    let formatted = fmt(text);
    assert_eq!(
        formatted,
        "module app v1.0.0;

object Store does Comparing<Store>, Adding<Duration, Store>, Subtracting<Duration, Store>,
    Negating<Store> {
    async transaction(
        options is TransactionOptions,
        mode is SqliteTransactionMode
    ) is SqliteTransaction {
        let raw = await TcpConnecting(address: IpAddress(\"127.0.0.1\"), port: server::Local::port)
            .connection();
        let line = first.string() + \" \" + second.string() + \" \" + third.string() + \" \" +
            fourth.string();
        if chosen == \"h2\"
            || (chosen == \"\" && !policy.protocols().membership(HttpVersion.http_1_1)) {
            return 1;
        }
        if PackedIpPrefix(origin: origin, prefix: \"00000000000000000000000000000000\", bits: 128)
            .matches() {
            return 65;
        }
        let reply = Reply(
            waiting: TlsServerHandshake(origin: connection, policy: tls[0], protocols: offered)
                .connection(),
            limit: policy.timeouts().headers_timeout(),
            clock: clock
        );
        match code {
            case 33, 35, 36, 37, 38, 39, 42, 43, 45, 47, 61, 63, 94, 95, 96, 123, 124, 125, 126,
                127 {
                0;
            }
        }
    }
}
"
    );
    assert_fits(&formatted);
}

/// #1006: a call on a plain receiver keeps it (`out.writeln(` does not break before `.writeln`),
/// and a native or a role signature breaks its parameters when its result passes the width.
#[test]
fn plain_receivers_stay_and_bodiless_headers_break_their_parameters() {
    let text = "module app v1.0.0;\n\nrole Opening {\n    upgrade_tls_server(versions is int, protocols is @string, certificates is @@byte, key is @byte) is TlsState;\n}\n\nnative tcp_bound(address is @byte, zone is string, reuse is bool, dual_stack is bool) is TcpListenerState;\n\nmain() is int {\n    out.writeln(total.string() + \" \" + ready.string() + \" \" + negated.string() + \" \" + pair.sum().string() + \" \" + nested.string());\n    let result = connection.transaction(options: TransactionOptions(), mode: mmmmmmmmmmmmmmmmmmmmmm);\n    0;\n}\n";
    let formatted = fmt(text);
    assert_eq!(
        formatted,
        "module app v1.0.0;

role Opening {
    upgrade_tls_server(
        versions is int,
        protocols is @string,
        certificates is @@byte,
        key is @byte
    ) is TlsState;
}

native tcp_bound(
    address is @byte,
    zone is string,
    reuse is bool,
    dual_stack is bool
) is TcpListenerState;

main() is int {
    out.writeln(total.string() + \" \" + ready.string() + \" \" + negated.string() + \" \" +
        pair.sum().string() + \" \" + nested.string());
    let result = connection.transaction(
        options: TransactionOptions(),
        mode: mmmmmmmmmmmmmmmmmmmmmm
    );
    0;
}
"
    );
    assert_fits(&formatted);
}

/// #1006: a break that does not shorten the overflow is not made. Breaking `x(` would move
/// the string from column 6 to column 8 and gain nothing, so the line stays as written.
#[test]
fn a_break_that_does_not_shorten_the_line_is_not_made() {
    let long = format!("    x(\"{}\");", "a".repeat(91));
    let text = format!("module app v1.0.0;\n\nmain() is int {{\n{long}\n    0;\n}}\n");
    assert_eq!(long.chars().count(), WIDTH + 1);
    assert_eq!(fmt(&text), text);
}


#[test]
fn signature_trailing_comments_keep_priority_over_pending_header_comments() {
    for declaration in ["role R {\n    sig() is int // a\n    ; // b\n}\n", "native sig() is int // a\n; // b\n", "role R {\n    sig() is int // a\n    /* extra */ ; // b\n}\n"] {
        let output = fmt(&format!("module app;\n{declaration}"));
        assert!(output.contains("sig() is int; // b\n"), "{output}");
        assert!(output.find("// b").unwrap() < output.find("// a").unwrap(), "{output}");
    }
}

#[test]
fn brackets_in_comments_do_not_change_list_boundaries() {
    for (expression, open, close) in [("f(/* ( */ a, b)", "f(", ")"), ("[/* [ */ a, b]", "[", "]"), ("f(/* c */ a, b)", "f(", ")")] {
        let output = fmt(&format!("module app; main() is int {{ let v = {expression}; 0; }}"));
        assert!(output.contains(&format!("let v = {open}\n        /*")), "{output}");
        assert!(output.contains(&format!("        a,\n        b\n    {close};")), "{output}");
    }
}

#[test]
fn declaration_header_comments_stay_before_the_following_clause() {
    let output = fmt("module app; object A /* object */ does R { async destroy /* destroy */ {} } role R {} enum E /* enum */ = (one, two); const N /* const */ = 1;");
    for header in ["object A /* object */ does R {", "async destroy /* destroy */ {}", "enum E /* enum */ = (one, two);", "const N /* const */ = 1;"] {
        assert!(output.contains(header), "{header}: {output}");
    }
    let output = fmt("module app; object A { async destroy // destroy\n {} }");
    assert!(output.contains("async destroy {\n        // destroy\n    }"), "{output}");
}

/// #1192: `test.case(name) { … }` (#809) keeps its spelling, compressed or laid out, like `test.throws`; a plain
/// `if` whose condition is another call is not taken for it.
#[test]
fn test_case_blocks_keep_their_form() {
    let text = "module h;\n\ntest \"rows\" {\ntest.case(\"x\") { test.ok(true); };\nfor [1, 2] -> n {\ntest.case(\"row \" + n.string()) {\ntest.ok(n > 0);\n}\n}\nif test.ok(true) { 1; } else {}\n}\n";
    assert_eq!(
        fmt(text),
        "module h;

test \"rows\" {
    test.case(\"x\") {
        test.ok(true);
    };
    for [1, 2] -> n {
        test.case(\"row \" + n.string()) {
            test.ok(n > 0);
        }
    }
    if test.ok(true) {
        1;
    }
    else {}
}
"
    );
}

/// #1296: the remainder of a `match` keeps its spelling. `case _ { … }` stayed
/// a token the formatter rewrote to `else`, and its own token check refused
/// the file.
#[test]
fn match_remainder_keeps_its_spelling() {
    let block = "module app;\n\nmain() is int {\n    let y = match x {\n        case Maybe.some(v): v;\n        case _ {\n            let z = 2;\n            z;\n        }\n    };\n    y;\n}\n";
    assert_eq!(fmt(block), block);
    let compact = "module app;\n\nmain() is int {\n    let y = match x {\n        case 1: 10;\n        case _: 20;\n    };\n    y;\n}\n";
    assert_eq!(fmt(compact), compact);
    let spelled_else = "module app;\n\nmain() is int {\n    let y = match x {\n        case 1: 10;\n        else {\n            20;\n        }\n    };\n    y;\n}\n";
    assert_eq!(fmt(spelled_else), spelled_else);
}

/// #1464: a comment is placed by the syntax around it, never by its text. The
/// remainder's start was found by searching the raw text backwards for
/// `case`/`else`, so a comment holding either word moved the remainder's start
/// into the comment, and the comment above the remainder's line.
#[test]
fn match_remainder_comments_are_placed_by_tokens_not_text() {
    let program = |keyword: &str, word: &str| {
        format!(
            "module app;\nmain() is int {{ match 1 {{ case 1 {{ 1; }} // {word} a\n /* {word} b */ {keyword} /* {word} c */ {{ // {word} d\n 2; }} }} 0; }}\n"
        )
    };
    for keyword in ["case _", "else"] {
        // As in a case: the comments before the keyword lead the remainder (the first trails the
        // previous case's line), and one between the keyword and `{` opens the block.
        let expected = format!(
            "module app;\n\nmain() is int {{\n    match 1 {{\n        case 1 {{\n            1;\n        }} // plain a\n        /* plain b */\n        {keyword} {{\n            /* plain c */\n            // plain d\n            2;\n        }}\n    }}\n    0;\n}}\n"
        );
        assert_eq!(fmt(&program(keyword, "plain")), expected, "{keyword}");
        for word in ["case", "else", "case _", "else {", "_ {"] {
            assert_eq!(
                fmt(&program(keyword, word)),
                expected.replace("plain", word),
                "{keyword} with comments holding {word:?}"
            );
        }
    }
    // A regular case places the same comments the same way.
    let case = fmt(&program("case 2", "plain"));
    assert!(case.contains("        /* plain b */\n        case 2 {\n            /* plain c */\n"), "{case}");
}

#[test]
fn match_remainder_case_block_is_laid_out() {
    let text = "module app;\nmain() is int { match x { case 1 { 1; } case _ { match y { case 2 { 2; } case _ { 3; } } } } }\n";
    assert_eq!(
        fmt(text),
        "module app;

main() is int {
    match x {
        case 1 {
            1;
        }
        case _ {
            match y {
                case 2 {
                    2;
                }
                case _ {
                    3;
                }
            }
        }
    }
}
"
    );
}

#[test]
fn match_remainder_case_block_keeps_comments() {
    let text = "module app;\n\nmain() is int {\n    match x {\n        case 1 {\n            1;\n        }\n        // the rest\n        case _ {\n            // inside\n            2; // trailing\n        }\n    }\n}\n";
    assert_eq!(fmt(text), text);
}

/// Only remainder arms: `case _ { … }` is the first line of the match.
#[test]
fn match_with_only_a_case_remainder() {
    let text = "module app;\n\nmain() is int {\n    match x {\n        case _ {\n            1;\n        }\n    }\n}\n";
    assert_eq!(fmt(text), text);
}

#[test]
fn a_stub_keeps_its_optional_semicolon_and_reparses() {
    // #1402: `...` is printed as written, its `;` kept or left out as an expression statement's; `fmt` formats
    // the output again, so it reparses to the same text.
    let text = "module app v1.0.0;\nobject B{B();book() is void{   ...   }\navailable() is bool{...  ;}\nprice(known is bool) is int{if known{return 1;}\n...;\nfinal() ;}\nfinal() is int{...}}\nmain() is int{let r=0..=3;0;}\n";
    assert_eq!(
        fmt(text),
        "module app v1.0.0;

object B {
    B();

    book() is void {
        ...
    }

    available() is bool {
        ...;
    }

    price(known is bool) is int {
        if known {
            return 1;
        }
        ...;
        final();
    }

    final() is int {
        ...
    }
}

main() is int {
    let r = 0..=3;
    0;
}
"
    );
}

/// A regex is copied as written (#1546); only the space around its operator is the formatter's.
#[test]
fn a_regex_is_copied_as_written() {
    let text = fmt("module a;\nmain() is int {\n    let re=qr/a  b/i;\n    if x=~m/(?<k>a) {2}/&&y!~m{^/} { k; }\n    let t = x=~s/ +/ /g=~s{a} {b};\n    0;\n}\n");
    let expected = "module a;\n\nmain() is int {\n    let re = qr/a  b/i;\n    if x =~ m/(?<k>a) {2}/ && y !~ m{^/} {\n        k;\n    }\n    let t = x =~ s/ +/ /g =~ s{a} {b};\n    0;\n}\n";
    assert_eq!(text, expected);
    let spread = "module a;\n\nmain() is int {\n    let found = x =~ m{\n        (\\d+)  # digits\n    }x;\n    0;\n}\n";
    assert_eq!(fmt(spread), spread);
}

#[test]
fn positional_prefix_round_trips() {
    let source = "module app; main() is int { let p=Payment(buyer,amount:1500,:currency); p.send(1,:target); 0; }";
    let formatted = fmt(source);
    assert!(formatted.contains("Payment(buyer, amount: 1500, :currency)"));
    assert!(formatted.contains("p.send(1, :target)"));
    assert_eq!(fmt(&formatted), formatted);
}

#[test]
fn a_shorthand_argument_keeps_its_form() {
    // #1567: `:name` stays short and `name: name` stays long; fmt rewrites neither.
    let text = "module app v1.0.0;\n\nmain() is int {\n    let a = Article(:id, title: title, :published);\n    let b = Mailer().send(\n        :recipient,\n        body: rendered,\n    );\n    0;\n}\n";
    assert_eq!(fmt(text), text);
}

#[test]
fn a_word_list_keeps_its_delimiters_and_lines() {
    // #1566: fmt keeps the delimiter the author chose and the lines of a long list.
    let text = "module app v1.0.0;\n\nmain() is int {\n    let methods = qw/GET POST/;\n    let routes = qw{/login   /logout};\n    let months = qw{\n        January February\n        March\n    };\n    let nothing = qw//;\n    0;\n}\n";
    assert_eq!(fmt(text), text);
}

#[test]
fn guarded_elements_and_entries_keep_their_guards() {
    // #1569: fmt prints `value if guard` and breaks a long literal one part per line.
    let text = "module app v1.0.0;\n\nmain() is int {\n    let args = [\"build\", \"--release\" if release, 1..=3 if wide];\n    let headers = [\"Accept\": json, \"Authorization\": token if signed];\n    let picked = [(if verbose: \"--verbose\" else: \"--quiet\") if logging];\n    let long = [\n        \"build\",\n        \"--release\" if release_requested_by_the_user,\n        \"--verbose\" if verbose_output_requested_by_the_user\n    ];\n    0;\n}\n";
    assert_eq!(fmt(text), text);
}

// #1586.
#[test]
fn by_delegation_round_trip() {
    let formatted = fmt("module app v1.0.0; object W { closed() is bool by origin; async close() is void by lease; uses() is int { 1; } }");
    assert!(formatted.contains("closed() is bool by origin;"));
    assert!(formatted.contains("async close() is void by lease;"));
    assert_eq!(fmt(&formatted), formatted);
}

// #1586: consecutive delegations stay together like fields; a body opens a new group.
#[test]
fn consecutive_delegations_stay_together() {
    let formatted = fmt("module app v1.0.0; object W { has origin is O; has lease is L; W(:origin, :lease); closed() is bool by origin; close() is void by lease; open() is bool { true; } accepting() is bool by origin; }");
    assert!(formatted.contains("    closed() is bool by origin;\n    close() is void by lease;\n\n    open() is bool {"));
    assert!(formatted.contains("    }\n\n    accepting() is bool by origin;"));
    assert_eq!(fmt(&formatted), formatted);
}

// #1586: comments and multiline input keep all source tokens through both rounds.
#[test]
fn by_delegation_comments_round_trip() {
    let text = "module app; object W { f(x is int = 1) is int /* result */ by /* receiver */ origin /* end */; async g() is void\nby lease; }";
    let formatted = fmt(text);
    assert!(formatted.contains("/* result */"));
    assert!(formatted.contains("/* receiver */"));
    assert!(formatted.contains("/* end */"));
}

// #1571.
#[test]
fn reduce_prefix_round_trip() {
    for op in ["+", "-", "*", "/", "%", "&", "|", "^", "<", "<=", ">", ">="] {
        let text = format!("module app v1.0.0; main() is int {{ let x=[{op}]order.values(); 0; }}");
        assert!(fmt(&text).contains(&format!("= [{op}] order.values();")));
    }
    let text = fmt("module app v1.0.0; main() is int { let x=[+] xs else 0; let y=xs[-1] else 0; let z=![<] xs; 0; }");
    assert!(text.contains("[+] xs else 0"));
    assert!(text.contains("xs[-1] else 0"));
    assert!(text.contains("![<] xs"));
}

// #1570: dollar placeholders and regex dollars retain their spelling.
#[test]
fn element_shorthand_round_trip() {
    let text = fmt(r#"module app v1.0.0; main() is int { let xs = ["a.txt"].filter($ =~ m/\.txt$/).map($ =~ s/(a)/$1/); xs.size(); }"#);
    assert!(text.contains("filter($ =~ m/\\.txt$/)"));
    assert!(text.contains("map($ =~ s/(a)/$1/)"));
    assert!(fmt("module app v1.0.0; main() is int { [1].map($ * $).size(); }").contains("map($ * $)"));
}

#[test]
fn array_selection_round_trip() {
    // #1599: open bounds, commas and receiver-relative arithmetic survive formatting.
    for expr in ["xs[..]", "xs[..3]", "xs[..=2]", "xs[2..]", "xs[2..=3]", "xs[# - 2..]", "xs[0, #]", "xs[f(1, 2), g(3, 4)..h(5, 6)]", "m[#][#]", "xs[indices[#]]", "xs[0..2, # - 1..] else []"] {
        let text = format!("module app v1.0.0; main() is int {{ let a = {expr}; 0; }}");
        let formatted = fmt(&text);
        assert!(formatted.contains(expr), "{formatted}");
        assert_eq!(fmt(&formatted), formatted);
    }
}

#[test]
fn array_patterns_round_trip() {
    fmt(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../t/op/array-patterns.ok")));
    // #1601: formatting preserves rest positions and nested composition.
    let text = fmt("module app v1.0.0; object A { A(); f(xs is @int) is int { match xs { case []: 0; case [first, middle..., last_item] if first > 0: middle.size(); case [head..., 0]: head.size(); case [_, _...]: 1; } } }");
    assert!(text.contains("[first, middle..., last_item]"));
    assert!(text.contains("[head..., 0]"));
    assert!(text.contains("[_, _...]"));
}


/// #1568: grouping around membership survives formatting and reparsing.
#[test]
fn membership_round_trip() {
    let formatted = fmt("module app; main() is int { let x=a   in   b; let y=!(a in b); let z=(a in b)==c; 0; }");
    for line in ["let x = a in b;", "let y = !(a in b);", "let z = (a in b) == c;"] {
        assert!(formatted.contains(line), "{formatted}");
    }
}

#[test]
fn metaoperator_grouping_round_trip() {
    let text = fmt("module a; main() is int { let a=[*](1..=10) else 1; let b=[+]matrix[0] else 0; let c=[+]xs[..3] else 0; let d=([+] xs else 0)-([+] ys else 0); let e=[+] xs.filter($>0).map($*2) else 0; 0; }");
    assert!(text.contains("[*] (1..=10) else 1"));
    assert!(text.contains("[+] matrix[0] else 0"));
    assert!(text.contains("[+] xs[..3] else 0"));
    assert!(text.contains("([+] xs else 0) - ([+] ys else 0)"));
    assert!(text.contains("[+] xs.filter($ > 0).map($ * 2) else 0"));
    assert_eq!(fmt(&text), text);
}

// #1661: literals, chains over lines, comments, nesting and negation around every operator.
#[test]
fn bracketed_metaoperators_round_trip() {
    for op in ["+", "-", "*", "/", "%", "&", "|", "^", "<", "<=", ">", ">="] {
        let text = fmt(&format!(
            "module a; main() is int {{ let a=[{op}][1,2]; let b=[[{op}]xs,[{op}](1..3)]; let c=[{op}]xs[[{op}]ys]; if ![{op}]xs{{1;}} 0; }}"
        ));
        for line in [
            format!("let a = [{op}] [1, 2];"),
            format!("let b = [[{op}] xs, [{op}] (1..3)];"),
            format!("let c = [{op}] xs[[{op}] ys];"),
            format!("if ![{op}] xs {{"),
        ] {
            assert!(text.contains(&line), "{line}: {text}");
        }
        assert_eq!(fmt(&text), text);
    }
    let text = fmt("module a; main() is int { let a=[+]orders.filter((order is Order) is bool { order.open_for_the_whole_of_this_month(); }).map((order is Order) is int { order.amount_after_every_discount(); }) else 0; let b=[+] /* why */ xs; let c=[+] // why\nxs; 0; }");
    assert!(text.contains("let a = [+] orders"), "{text}");
    assert!(text.contains("/* why */") && text.contains("// why"), "{text}");
    assert_eq!(fmt(&text), text);
}

#[test]
fn automatic_constructor_keeps_the_declaration_implicit() {
    let result = fmt("module app;object Point{has x is int;has y is int=0;}main() is int{let p=Point(y:2,x:1);0;}");
    assert!(result.contains("Point(y: 2, x: 1)"));
    assert_eq!(result.matches("Point(").count(), 1);
}

#[test]
fn successor_self_alias_round_trip() {
    let text = fmt("module app; object C<T> { C(); copy() is ^Self {} }");
    assert!(text.contains("copy() is ^Self"));
}

#[test]
fn compound_successor_round_trip() {
    let text = fmt("module app; object C { C(); change() is ^C { ^n+=1; ^n-=2; ^n*=3 if true; } }");
    for line in ["^n += 1;", "^n -= 2;", "^n *= 3 if true;"] {
        assert!(text.contains(line), "{text}");
    }
}

#[test]
fn grouped_delegation_round_trip() {
    let formatted = fmt("module app; object W { by store { // lookup\nf(x is int=1) is int; async g() is void; } by other { hidden h() is int; } close() is void by store; }");
    for text in ["by store {", "// lookup", "f(x is int = 1) is int;", "async g() is void;", "by other {", "hidden h() is int;", "close() is void by store;"] {
        assert!(formatted.contains(text), "{formatted}");
    }
}

#[test]
fn cap_bindings_round_trip() {
    let formatted = fmt("module app; main() is int {let(:id as customerId,:name)=customer::Public; customerId;}");
    assert!(formatted.contains("let (:id as customerId, :name) = customer::Public;"));
    let multiline = fmt("module app; main() is int {let(:id as key,\n/* two */ :name,)=card; key;}");
    assert!(multiline.contains("/* two */"));
    assert!(multiline.contains(":id as key,"));
}

#[test]
fn shows_round_trips_both_declarations_and_access() {
    let out = fmt("module app; object C{has x is int;shows Card{a is int{x;}}}shows C::Data{b is int{C::x;}}main() is int{let card is C::Card=C(x:1)::Card;card::a;}");
    for part in ["shows Card {", "shows C::Data {", "C::x", "C::Card", "::Card", "card::a"] {
        assert!(out.contains(part), "{out}");
    }
}

#[test]
fn interpolation_round_trip_keeps_whitespace_escapes_specs_and_inner_comments() {
    let literal = "`  {{ \\`\r\n   {x /* } */ + 1:>12.0f} {`{y:06}`}  }} `";
    let output = fmt(&format!("module app;main()is int{{let s={literal}.size(); // after\ns;}}"));
    assert!(output.contains(&format!("let s = {literal}.size();")), "{output}");
    assert_eq!(output.matches("/* } */").count(), 1);
    assert_eq!(output.matches("// after").count(), 1);
}
