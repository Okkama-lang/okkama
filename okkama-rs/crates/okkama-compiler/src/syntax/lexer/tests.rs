//! Lexer unit tests. Many cases are ported from `okkama-pl/t/lexer/*.t`.

use super::*;
use crate::source::SourceFile;

/// `KIND lexeme` for every token, including EOF.
fn kinds_and_lexemes(text: &str) -> Vec<String> {
    let output = lex(text);
    assert!(
        output.diagnostics.is_empty(),
        "unexpected diagnostics for {text:?}: {:?}",
        output.diagnostics
    );
    output
        .tokens
        .iter()
        .map(|token| format!("{} {}", token.kind.name(), &text[token.span.range()]))
        .collect()
}

fn kinds(text: &str) -> Vec<&'static str> {
    lex(text).tokens.iter().map(|t| t.kind.name()).collect()
}

fn single(text: &str) -> Token {
    let output = lex(text);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    assert_eq!(output.tokens.len(), 2, "expected one token plus EOF");
    output.tokens[0].clone()
}

fn errors(text: &str) -> Vec<String> {
    lex(text)
        .diagnostics
        .iter()
        .map(|d| d.message.clone())
        .collect()
}

fn string_value(token: &Token) -> (&str, StringForm) {
    match &token.value {
        Some(TokenValue::Str(literal)) => (literal.value.as_str(), literal.form),
        other => panic!("not a string token: {other:?}"),
    }
}

#[test]
fn active_keywords() {
    let text = "module import as take native object does role fake enum test main has allow \
                async await confirm else panic throw defer try catch for loop next last \
                if match case self true false return spawn destroy";
    assert_eq!(
        kinds(text),
        vec![
            "MODULE",
            "IMPORT",
            "AS",
            "TAKE",
            "NATIVE",
            "OBJECT",
            "DOES",
            "ROLE",
            "FAKE",
            "ENUM",
            "TEST",
            "IDENTIFIER",
            "HAS",
            "IDENTIFIER",
            "ASYNC",
            "AWAIT",
            "CONFIRM",
            "ELSE",
            "PANIC",
            "THROW",
            "DEFER",
            "TRY",
            "CATCH",
            "FOR",
            "LOOP",
            "NEXT",
            "LAST",
            "IF",
            "MATCH",
            "CASE",
            "SELF",
            "TRUE",
            "FALSE",
            "RETURN",
            "SPAWN",
            "DESTROY",
            "EOF",
        ]
    );
}

#[test]
fn reserved_words_tokenize_distinctly() {
    assert_eq!(
        kinds("isa super none null nil abstract protected with finally ?. ? **"),
        vec![
            "ISA",
            "SUPER",
            "NONE",
            "NULL",
            "NIL",
            "ABSTRACT",
            "PROTECTED",
            "WITH",
            "FINALLY",
            "QUESTION_DOT",
            "QUESTION",
            "STAR_STAR",
            "EOF"
        ]
    );
}

#[test]
fn contextual_and_former_words_are_identifiers() {
    for word in [
        "cap",
        "view",
        "void",
        "projected",
        "main",
        "any",
        "optional",
        "setters",
        "mutable",
        "var",
        "while",
        "allow",
        "xor",
        "native_clock",
        "nativeProvider",
        "withdrawal",
        "endl_value",
    ] {
        assert_eq!(kinds(word), vec!["IDENTIFIER", "EOF"], "{word}");
    }
}

#[test]
fn module_header_punctuation() {
    assert_eq!(
        kinds_and_lexemes("module app/api v1.0.0; @ @@ % : ^ ->"),
        vec![
            "MODULE module",
            "IDENTIFIER app",
            "SLASH /",
            "IDENTIFIER api",
            "IDENTIFIER v1",
            "DOT .",
            "FLOAT 0.0",
            "SEMICOLON ;",
            "AT @",
            "AT @",
            "AT @",
            "PERCENT %",
            "COLON :",
            "CAP ^",
            "ARROW ->",
            "EOF ",
        ]
    );
}

#[test]
fn longest_match_for_overlapping_operators() {
    assert_eq!(
        kinds("& && | || ~ ^ << >> >>> <- < <= > >= -> :: : ?. ? ** * == = != !"),
        vec![
            "AMP",
            "AMP_AMP",
            "PIPE",
            "PIPE_PIPE",
            "TILDE",
            "CAP",
            "SHIFT_LEFT",
            "SHIFT_RIGHT",
            "SHIFT_UNSIGNED",
            "STREAM_WRITE",
            "LESS",
            "LESS_EQUAL",
            "GREATER",
            "GREATER_EQUAL",
            "ARROW",
            "DOUBLE_COLON",
            "COLON",
            "QUESTION_DOT",
            "QUESTION",
            "STAR_STAR",
            "STAR",
            "EQUAL_EQUAL",
            "EQUAL",
            "BANG_EQUAL",
            "BANG",
            "EOF"
        ]
    );
    assert_eq!(
        kinds("... .. ..= ."),
        vec!["ELLIPSIS", "DOT_DOT", "DOT_DOT_EQUAL", "DOT", "EOF"]
    );
    // Adjacent punctuation is never dropped or merged incorrectly.
    assert_eq!(
        kinds(".... ..... ...="),
        vec![
            "ELLIPSIS", "DOT", "ELLIPSIS", "DOT_DOT", "ELLIPSIS", "EQUAL", "EOF"
        ]
    );
    assert_eq!(
        kinds("<<< <<= <-="),
        vec![
            "SHIFT_LEFT",
            "LESS",
            "SHIFT_LEFT",
            "EQUAL",
            "STREAM_WRITE",
            "EQUAL",
            "EOF"
        ]
    );
    assert_eq!(kinds(">>="), vec!["SHIFT_RIGHT", "EQUAL", "EOF"]);
}

#[test]
fn stream_write_versus_less_than_negative() {
    assert_eq!(
        kinds("a<-b; a < -b;"),
        vec![
            "IDENTIFIER",
            "STREAM_WRITE",
            "IDENTIFIER",
            "SEMICOLON",
            "IDENTIFIER",
            "LESS",
            "MINUS",
            "IDENTIFIER",
            "SEMICOLON",
            "EOF"
        ]
    );
}

#[test]
fn ampersand_forms_and_projection_hash() {
    assert_eq!(
        kinds("& && &Object() #projected(of) # projected"),
        vec![
            "AMP",
            "AMP_AMP",
            "AMP",
            "IDENTIFIER",
            "LEFT_PAREN",
            "RIGHT_PAREN",
            "HASH",
            "IDENTIFIER",
            "LEFT_PAREN",
            "IDENTIFIER",
            "RIGHT_PAREN",
            "HASH",
            "IDENTIFIER",
            "EOF"
        ]
    );
}

#[test]
fn integer_literals_keep_digits_and_radix() {
    let check = |text: &str, radix: Radix, digits: &str| {
        let token = single(text);
        assert_eq!(token.kind, TokenKind::Int, "{text}");
        assert_eq!(
            token.value,
            Some(TokenValue::Int(IntLiteral {
                radix,
                digits: digits.into()
            })),
            "{text}"
        );
    };
    check("0", Radix::Decimal, "0");
    check("42", Radix::Decimal, "42");
    check("007", Radix::Decimal, "007");
    check("1_000_000", Radix::Decimal, "1000000");
    check("0b1010", Radix::Binary, "1010");
    check("0B11", Radix::Binary, "11");
    check("0x2A", Radix::Hexadecimal, "2A");
    check("0XfF", Radix::Hexadecimal, "fF");
    check(
        "0X7FFF_FFFF_FFFF_FFFF",
        Radix::Hexadecimal,
        "7FFFFFFFFFFFFFFF",
    );
    // Decimal literals are not limited by a machine type in the lexer.
    check(
        "123456789012345678901234567890",
        Radix::Decimal,
        "123456789012345678901234567890",
    );
}

#[test]
fn malformed_based_literals_are_errors() {
    for text in [
        "0x", "0b", "0b_1", "0b1_", "0b1__0", "0b102", "0xFG", "0x1.5",
    ] {
        let messages = errors(text);
        assert_eq!(messages.len(), 1, "{text}: {messages:?}");
        assert!(
            messages[0].starts_with("Invalid integer literal"),
            "{text}: {messages:?}"
        );
    }
}

/// Number literals next to dots, separators, exponents and the 64-bit
/// bounds: fixed tokens, or one error over an exact span (#45, #57).
#[test]
fn number_literal_table() {
    let render = |text: &str| -> Vec<String> {
        let output = lex(text);
        if output.diagnostics.is_empty() {
            return output
                .tokens
                .iter()
                .filter(|token| token.kind != TokenKind::Eof)
                .map(|token| format!("{} {}", token.kind.name(), &text[token.span.range()]))
                .collect();
        }
        output
            .diagnostics
            .iter()
            .map(|d| format!("error {} {:?}: {}", &text[d.span.range()], d.span.range(), d.message))
            .collect()
    };
    let table: &[(&str, &[&str])] = &[
        ("1..2", &["INT 1", "DOT_DOT ..", "INT 2"]),
        ("1..=2", &["INT 1", "DOT_DOT_EQUAL ..=", "INT 2"]),
        ("1...2", &["INT 1", "ELLIPSIS ...", "INT 2"]),
        ("1.5", &["FLOAT 1.5"]),
        ("1.x", &["INT 1", "DOT .", "IDENTIFIER x"]),
        ("1.", &["INT 1", "DOT ."]),
        ("1_000.000_1", &["FLOAT 1_000.000_1"]),
        ("1._5", &["INT 1", "DOT .", "IDENTIFIER _5"]),
        ("9223372036854775807", &["INT 9223372036854775807"]),
        ("9223372036854775808", &["INT 9223372036854775808"]),
        ("-9223372036854775808", &["MINUS -", "INT 9223372036854775808"]),
        ("0x7FFF_FFFF_FFFF_FFFF", &["INT 0x7FFF_FFFF_FFFF_FFFF"]),
        ("0x8000000000000000", &["INT 0x8000000000000000"]),
        ("-0x8000_0000_0000_0001", &["MINUS -", "INT 0x8000_0000_0000_0001"]),
        ("0b1..0b10", &["INT 0b1", "DOT_DOT ..", "INT 0b10"]),
        ("1__0", &["error 1__0 0..4: Invalid integer literal 1__0: `_` may only separate two digits."]),
        ("1_", &["error 1_ 0..2: Invalid integer literal 1_: `_` may only separate two digits."]),
        ("x = 1_ + 2", &["error 1_ 4..6: Invalid integer literal 1_: `_` may only separate two digits."]),
        ("1.5_", &["error 1.5_ 0..4: Invalid float literal 1.5_: `_` may only separate two digits."]),
        ("1e5", &["FLOAT 1e5"]),
        ("1.5E-3", &["FLOAT 1.5E-3"]),
        ("(2e+10)", &["LEFT_PAREN (", "FLOAT 2e+10", "RIGHT_PAREN )"]),
        ("1_000e1_0", &["FLOAT 1_000e1_0"]),
        ("1e5..2", &["FLOAT 1e5", "DOT_DOT ..", "INT 2"]),
        ("1e1_", &["error 1e1_ 0..4: Invalid float literal 1e1_: `_` may only separate two digits."]),
        ("1_e5", &["error 1_e5 0..4: Invalid float literal 1_e5: `_` may only separate two digits."]),
        ("1e_5", &["INT 1", "IDENTIFIER e_5"]),
        ("1e", &["INT 1", "IDENTIFIER e"]),
        ("1e+", &["INT 1", "IDENTIFIER e", "PLUS +"]),
        ("0x1.5", &["error 0x1 0..3: Invalid integer literal 0x1."]),
        ("0b1__0", &["error 0b1__0 0..6: Invalid integer literal 0b1__0."]),
    ];
    for (text, expected) in table {
        assert_eq!(render(text), *expected, "{text}");
    }
}

/// `0x` and `0b` literals have no width limit, like decimal ones (owner,
/// 2026-12-07, #1433): past `INT64_MAX` and past `u128`, with and without
/// separators, either case of prefix and digits.
#[test]
fn based_literals_have_no_width_limit() {
    let value = |text: &str| -> String {
        let output = lex(text);
        assert!(output.diagnostics.is_empty(), "{text}: {:?}", output.diagnostics);
        match &output.tokens[0].value {
            Some(TokenValue::Int(literal)) => literal.value().expect("digits").to_string(),
            other => panic!("{text}: {other:?}"),
        }
    };
    assert_eq!(value("0x7FFFFFFFFFFFFFFF"), "9223372036854775807");
    assert_eq!(value("0x8000_0000_0000_0000"), "9223372036854775808");
    assert_eq!(value("0XFFFF_FFFF_FFFF_FFFF"), "18446744073709551615");
    assert_eq!(
        value("0x1_0000_0000_0000_0000_0000_0000_0000_0000"),
        "340282366920938463463374607431768211456"
    );
    assert_eq!(
        value("0X100000000000000000000000000000000"),
        "340282366920938463463374607431768211456"
    );
    assert_eq!(
        value(&format!("0B1{}", "0".repeat(129))),
        "680564733841876926926749214863536422912"
    );
    assert_eq!(
        value(&format!("0b1_{}", vec!["0000"; 32].join("_"))),
        "340282366920938463463374607431768211456"
    );
    // Still one malformed literal each, however wide.
    for text in ["0x1_0000_0000_0000_0000_0000_0000_0000_000G", "0b1_0000_0000_0000_0000_0000_0000_0000_0000_", "0X__1"] {
        assert_eq!(errors(text).len(), 1, "{text}");
    }
}

#[test]
fn float_literals_need_digits_after_the_dot() {
    let token = single("3.14");
    assert_eq!(token.kind, TokenKind::Float);
    assert_eq!(
        token.value,
        Some(TokenValue::Float(Box::new(FloatLiteral {
            whole: "3".into(),
            fraction: "14".into(),
            exponent: String::new(),
        })))
    );
    assert_eq!(
        single("2_5E-0_3").value,
        Some(TokenValue::Float(Box::new(FloatLiteral {
            whole: "25".into(),
            fraction: "0".into(),
            exponent: "-03".into(),
        })))
    );
    assert_eq!(kinds("1.x"), vec!["INT", "DOT", "IDENTIFIER", "EOF"]);
    assert_eq!(kinds("1..2"), vec!["INT", "DOT_DOT", "INT", "EOF"]);
    assert_eq!(kinds("1.e5"), vec!["INT", "DOT", "IDENTIFIER", "EOF"]);
    assert_eq!(kinds("1_0.2_5"), vec!["FLOAT", "EOF"]);
}

#[test]
fn string_escapes_decode_and_keep_lexeme() {
    for (text, expected) in [
        (r#""\n""#, "\n"),
        (r#""\r""#, "\r"),
        (r#""\t""#, "\t"),
        (r#""\"""#, "\""),
        (r#""\\""#, "\\"),
        (r#""\\n""#, "\\n"),
        (
            r#""say \"hello\"\nnext\\line""#,
            "say \"hello\"\nnext\\line",
        ),
        ("\"multi\nline\"", "multi\nline"),
        ("\"Unicode é 🙂\"", "Unicode é 🙂"),
    ] {
        let token = single(text);
        assert_eq!(token.kind, TokenKind::String);
        assert_eq!(
            string_value(&token),
            (expected, StringForm::Quoted),
            "{text}"
        );
        assert_eq!(&text[token.span.range()], text);
    }
}

#[test]
fn unicode_escapes_name_scalar_values() {
    for (text, expected) in [
        (r#""\u{0}""#, "\u{0}"),
        (r#""\u{1f}\u{7F}""#, "\u{1f}\u{7f}"),
        (r#""\u{e9}t\u{E9}""#, "été"),
        (r#""\u{1F642}""#, "🙂"),
        (r#""\u{10FFFF}""#, "\u{10ffff}"),
        (r#""\u{000041}""#, "A"),
        (r#""\\u{41}""#, "\\u{41}"),
    ] {
        let token = single(text);
        assert_eq!(string_value(&token), (expected, StringForm::Quoted), "{text}");
        assert_eq!(&text[token.span.range()], text);
    }
    assert_eq!(single(r"'\u{1b}'").value, Some(TokenValue::Char('\u{1b}')));
    assert_eq!(single(r"'\u{1F642}'").value, Some(TokenValue::Char('🙂')));
}

#[test]
fn malformed_unicode_escapes_are_lexer_errors() {
    let malformed = "Unicode escape must be \\u{HEX} with 1 to 6 hexadecimal digits";
    for text in [
        r#""\u""#,
        r#""\u41""#,
        r#""\u{}""#,
        r#""\u{1234567}""#,
        r#""\u{41""#,
        r#""\u{4G}""#,
        r#""\u{ 41}""#,
    ] {
        assert_eq!(errors(text), vec![format!("{malformed} in string literal.")], "{text}");
    }
    assert_eq!(errors(r"'\u{}'"), vec![format!("{malformed} in char literal.")]);
    assert_eq!(
        errors(r#""\u{D800}""#),
        vec!["Unicode escape \\u{D800} is not a Unicode scalar value in string literal."]
    );
    assert_eq!(
        errors(r"'\u{110000}'"),
        vec!["Unicode escape \\u{110000} is not a Unicode scalar value in char literal."]
    );
    // One error per literal: the scan resumes at the closing quote.
    assert_eq!(errors(r#""\u{}" "ok""#).len(), 1);
    assert_eq!(errors(r"'\u{41}\u{42}'"), vec!["Char literal must contain exactly one character."]);
}

#[test]
fn char_escapes_decode_before_the_length_check() {
    for (text, expected) in [
        (r"'\n'", '\n'),
        (r"'\r'", '\r'),
        (r"'\t'", '\t'),
        (r"'\''", '\''),
        (r"'\\'", '\\'),
        ("'\"'", '"'),
        ("'é'", 'é'),
        ("'🙂'", '🙂'),
    ] {
        let token = single(text);
        assert_eq!(token.kind, TokenKind::Char, "{text}");
        assert_eq!(token.value, Some(TokenValue::Char(expected)), "{text}");
    }
}

#[test]
fn literal_errors() {
    assert_eq!(
        errors(r#""\q""#),
        vec!["Unknown escape sequence \\q in string literal."]
    );
    assert_eq!(
        errors(r"'\q'"),
        vec!["Unknown escape sequence \\q in char literal."]
    );
    assert_eq!(
        errors("\"value\\"),
        vec!["Unfinished escape sequence in string literal."]
    );
    assert_eq!(
        errors("'x\\"),
        vec!["Unfinished escape sequence in char literal."]
    );
    assert_eq!(errors("\"open"), vec!["Unterminated string."]);
    assert_eq!(
        errors("'ab'"),
        vec!["Char literal must contain exactly one character."]
    );
    assert_eq!(
        errors("''"),
        vec!["Char literal must contain exactly one character."]
    );
    assert_eq!(
        errors("'a\n'"),
        vec!["Unterminated char.", "Unterminated char."]
    );
    assert_eq!(
        errors("'\\\"'"),
        vec!["Unknown escape sequence \\\" in char literal."]
    );
    // Combining sequences are two scalar values, hence two characters.
    assert_eq!(errors("'e\u{301}'").len(), 1);
}

#[test]
fn bad_escape_does_not_turn_the_rest_into_code() {
    let output = lex(r#""\q and more" x"#);
    assert_eq!(output.diagnostics.len(), 1);
    let kinds: Vec<_> = output.tokens.iter().map(|t| t.kind.name()).collect();
    assert_eq!(kinds, vec!["IDENTIFIER", "EOF"]);
}

#[test]
fn fenced_raw_strings() {
    let token = single("```{\"name\":\"Ada\"}```");
    assert_eq!(
        string_value(&token),
        ("{\"name\":\"Ada\"}", StringForm::Fenced)
    );
    let empty = single("``````");
    assert_eq!(string_value(&empty), ("", StringForm::Fenced));
    let text = "```\n{\n    \"quote\": \"\\\"\",\n    \"c\": \"// and /* are text */\"\n}\n```";
    let token = single(text);
    assert_eq!(
        string_value(&token).0,
        "\n{\n    \"quote\": \"\\\"\",\n    \"c\": \"// and /* are text */\"\n}\n"
    );
    assert_eq!(&text[token.span.range()], text);
}

#[test]
fn fenced_raw_strings_keep_carriage_returns() {
    // #310: CRLF, a lone CR and mixed line endings stay as written.
    for (text, value) in [
        ("```a\r\nb```", "a\r\nb"),
        ("```a\rb```", "a\rb"),
        ("```a\nb```", "a\nb"),
        ("```\r\n  x\n\ry\r```", "\r\n  x\n\ry\r"),
        ("``````", ""),
        ("```é\r\n😀```", "é\r\n😀"),
    ] {
        let token = single(text);
        assert_eq!(string_value(&token), (value, StringForm::Fenced), "{text:?}");
        assert_eq!(&text[token.span.range()], text);
    }
}

#[test]
fn fenced_raw_string_errors() {
    assert_eq!(
        errors("```unfinished\nvalue"),
        vec!["Unterminated fenced raw string."]
    );
}

/// #1811. Triple fences still take priority. An adjacent pair of backticks
/// now opens and closes an empty interpolated string.
#[test]
fn interpolation_boundaries() {
    assert_eq!(kinds("``x"), ["INTERPOLATION_START", "INTERPOLATION_END", "IDENTIFIER", "EOF"]);
    assert_eq!(kinds("````````"), ["STRING", "INTERPOLATION_START", "INTERPOLATION_END", "EOF"]);
    assert_eq!(errors("` value"), ["Unterminated interpolated string. Expect a closing backtick."]);
    assert!(errors("`{n}")[0].contains("Unterminated interpolated string"));
    for unfinished in ["`{n", "`{n`", "`{n`; }"] {
        let output = lex(unfinished);
        assert!(output.diagnostics[0].message.contains("Unclosed interpolation"));
        assert_eq!(output.diagnostics[0].span, Span::new(1, 2));
    }
    assert!(errors("`}`")[0].contains("Unmatched"));
    assert!(errors(r#"`\q`"#)[0].contains("Unknown escape"));
    assert!(errors(r#""\`""#)[0].contains("Unknown escape"));
}

#[test]
fn interpolation_tokens_preserve_spans_and_decode_text() {
    let source = "`α\r\n{{\\`\\t\\u{1F642}{year + 1:06}}}`";
    let output = lex(source);
    assert!(output.diagnostics.is_empty(), "{:?}", output.diagnostics);
    let pieces: Vec<_> = output.tokens.iter().map(|t| &source[t.span.range()]).collect();
    assert_eq!(pieces, ["`", "α\r\n{{\\`\\t\\u{1F642}", "{", "year", "+", "1", ":", "06", "}", "}}", "`", ""]);
    assert_eq!(string_value(&output.tokens[1]).0, "α\r\n{`\t🙂");
    assert_eq!(string_value(&output.tokens[9]).0, "}");
    assert_eq!(string_value(&single(r#""{year}""#)).0, "{year}");
    assert_eq!(string_value(&single(r#"```{year}\n```"#)).0, r#"{year}\n"#);
}

#[test]
fn endl_is_an_exact_newline_alias() {
    let output = lex("endl endl_value \"endl\"");
    let kinds: Vec<_> = output.tokens.iter().map(|t| t.kind.name()).collect();
    assert_eq!(kinds, vec!["STRING", "IDENTIFIER", "STRING", "EOF"]);
    assert_eq!(string_value(&output.tokens[0]), ("\n", StringForm::Endl));
    assert_eq!(
        string_value(&output.tokens[2]),
        ("endl", StringForm::Quoted)
    );
}

#[test]
fn comments_are_skipped_and_do_not_nest() {
    assert_eq!(
        kinds("a // ^ xor ~ \"x\nb /* c /* d */ e */"),
        vec![
            "IDENTIFIER",
            "IDENTIFIER",
            "IDENTIFIER",
            "STAR",
            "SLASH",
            "EOF"
        ]
    );
    assert_eq!(
        errors("a /* never closed"),
        vec!["Unterminated block comment."]
    );
    assert_eq!(
        kinds("\"^ & | << >> <-\" // ^ xor ~\n xor"),
        vec!["STRING", "IDENTIFIER", "EOF"]
    );
}

#[test]
fn unexpected_characters_are_reported_and_skipped() {
    let output = lex("a \u{7f} b é c \u{feff}");
    assert_eq!(output.diagnostics.len(), 3);
    let kinds: Vec<_> = output.tokens.iter().map(|t| t.kind.name()).collect();
    assert_eq!(kinds, vec!["IDENTIFIER", "IDENTIFIER", "IDENTIFIER", "EOF"]);
    // The non-ASCII character is skipped as a whole character.
    assert_eq!(output.diagnostics[1].span, Span::new(6, 8));
}

#[test]
fn whitespace_includes_cr_and_tabs_only() {
    assert_eq!(kinds("a\r\n\tb"), vec!["IDENTIFIER", "IDENTIFIER", "EOF"]);
    assert_eq!(errors("a\u{0c}b").len(), 1, "form feed is not whitespace");
}

#[test]
fn token_spans_map_to_lines_and_columns() {
    let text = "module a v1.0.0;\r\n  sink\n  <- \"é\" 🙂x";
    let source = SourceFile::new("t.ok", text).unwrap();
    let output = lex(text);
    let positions: Vec<_> = output
        .tokens
        .iter()
        .map(|t| {
            let at = source.location(t.span.start);
            format!("{} {}:{}", t.kind.name(), at.line, at.column)
        })
        .collect();
    assert_eq!(
        positions,
        vec![
            "MODULE 1:1",
            "IDENTIFIER 1:8",
            "IDENTIFIER 1:10",
            "DOT 1:12",
            "FLOAT 1:13",
            "SEMICOLON 1:16",
            "IDENTIFIER 2:3",
            "STREAM_WRITE 3:3",
            "STRING 3:6",
            "IDENTIFIER 3:11",
            "EOF 3:12",
        ]
    );
    // The emoji is an unexpected character at 3:10.
    assert_eq!(output.diagnostics.len(), 1);
    assert_eq!(source.location(output.diagnostics[0].span.start).column, 10);
}

#[test]
fn line_accounting_across_multiline_literals_and_comments() {
    let text = "```first\nsecond```\n/* a\nb */ \"x\ny\" next";
    let source = SourceFile::new("t.ok", text).unwrap();
    let output = lex(text);
    let next = &output.tokens[2];
    assert_eq!(next.kind, TokenKind::Next);
    assert_eq!(source.location(next.span.start).line, 5);
}

#[test]
fn eof_is_always_last_with_an_empty_span() {
    for text in ["", "a", "\"open", "/* open", "```open", "é"] {
        let output = lex(text);
        let last = output.tokens.last().unwrap();
        assert_eq!(last.kind, TokenKind::Eof, "{text:?}");
        assert_eq!(last.span, Span::empty(text.len() as u32), "{text:?}");
        assert_eq!(
            output
                .tokens
                .iter()
                .filter(|t| t.kind == TokenKind::Eof)
                .count(),
            1
        );
    }
}

#[test]
fn spans_are_contiguous_with_source_spelling() {
    let text = "a.b(1, \"x\")...[k: v]";
    let output = lex(text);
    let joined: String = output
        .tokens
        .iter()
        .map(|t| &text[t.span.range()])
        .collect::<Vec<_>>()
        .join("");
    assert_eq!(joined, text.replace(' ', ""));
}

#[test]
fn lexer_terminates_on_arbitrary_bytes() {
    // A small deterministic pseudo-random sweep over printable and special
    // characters; the property is "no panic, EOF last".
    let alphabet: Vec<char> = "ab_09.'\"`\\/*\n\r\t <>=-!&|^~@#%:;,()[]{}é🙂\u{0}"
        .chars()
        .collect();
    let mut state: u64 = 0x2545_f491_4f6c_dd1d;
    for _ in 0..2000 {
        let mut text = String::new();
        for _ in 0..(state % 40) {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            text.push(alphabet[(state % alphabet.len() as u64) as usize]);
        }
        let output = lex(&text);
        assert_eq!(output.tokens.last().map(|t| t.kind), Some(TokenKind::Eof));
        for token in &output.tokens {
            assert!(text.get(token.span.range()).is_some(), "{text:?}");
        }
    }
}

/// #471: a token's payload is sized by its largest literal; the float
/// literal (three strings) is boxed, so a token stays within seven words.
#[test]
fn a_token_stays_within_seven_words() {
    assert!(std::mem::size_of::<Token>() <= 56, "{}", std::mem::size_of::<Token>());
}

/// #968: there are no octal literals, but `0o…` is one bad literal over its
/// whole run, like `0b102`, and the message writes the value as a literal
/// that exists; other numbers and identifiers starting with `o` are unchanged.
#[test]
fn octal_looking_literals_are_one_error_with_the_written_value() {
    let render = |text: &str| -> Vec<String> {
        let output = lex(text);
        if output.diagnostics.is_empty() {
            return output
                .tokens
                .iter()
                .filter(|token| token.kind != TokenKind::Eof)
                .map(|token| format!("{} {}", token.kind.name(), &text[token.span.range()]))
                .collect();
        }
        output
            .diagnostics
            .iter()
            .map(|d| format!("error {} {:?}: {}", &text[d.span.range()], d.span.range(), d.message))
            .collect()
    };
    let table: &[(&str, &[&str])] = &[
        ("0o17", &["error 0o17 0..4: Invalid integer literal 0o17: octal literals are not supported; write 15 or 0xF."]),
        ("x = 0O7_7 + 1", &["error 0O7_7 4..9: Invalid integer literal 0O7_7: octal literals are not supported; write 63 or 0x3F."]),
        ("0o", &["error 0o 0..2: Invalid integer literal 0o: octal literals are not supported."]),
        ("0o19", &["error 0o19 0..4: Invalid integer literal 0o19: octal literals are not supported."]),
        ("0o1__2", &["error 0o1__2 0..6: Invalid integer literal 0o1__2: octal literals are not supported."]),
        // Unchanged: decimal with a leading zero, based literals, `o` after other digits.
        ("017", &["INT 017"]),
        ("0x1F", &["INT 0x1F"]),
        ("0b11", &["INT 0b11"]),
        ("10o7", &["INT 10", "IDENTIFIER o7"]),
        ("o17", &["IDENTIFIER o17"]),
    ];
    for (text, expected) in table {
        assert_eq!(render(text), *expected, "{text}");
    }
}

/// #1221: `string_scalars` decodes one literal with the lexer's own scanner and says where each scalar is spelled:
/// an escape at its backslash, a multi-byte character at its first byte, the closing delimiter last.
#[test]
fn string_scalars_name_where_each_scalar_is_spelled() {
    let quoted = string_scalars(r#""a\\é\u{29}\n""#).expect("one literal");
    assert_eq!(quoted.value, "a\\é)\n");
    assert_eq!(quoted.starts, vec![1, 2, 4, 6, 12]);
    assert_eq!(quoted.close, Span::new(14, 15));
    let fenced = string_scalars("```a\\é```").expect("fenced");
    assert_eq!((fenced.value.as_str(), fenced.starts.as_slice(), fenced.close), ("a\\é", &[3, 4, 5][..], Span::new(7, 10)));
    let empty = string_scalars(r#""""#).expect("empty");
    assert_eq!((empty.starts.len(), empty.close), (0, Span::new(1, 2)));
    // `endl` has no spelling per scalar.
    let endl = string_scalars("endl").expect("endl");
    assert_eq!((endl.value.as_str(), endl.starts.len()), ("\n", 0));
}

/// Anything but exactly one valid string literal has no scalars: a concatenation, a name, parentheses, a literal
/// with a bad escape, an unterminated one, a literal with a comment or space around it.
#[test]
fn string_scalars_take_one_valid_literal_only() {
    for text in [r#""a" + "b""#, "PATTERN", r#"("a")"#, r#""a\q""#, r#""a"#, r#""a" // c"#, r#" "a""#, "'a'", "1"] {
        assert_eq!(string_scalars(text), None, "{text}");
    }
}

/// The words of the one `qw` list in `text`.
fn words(text: &str) -> Vec<String> {
    let output = lex(text);
    assert!(output.diagnostics.is_empty(), "{text:?}: {:?}", output.diagnostics);
    let found: Vec<&Token> = output.tokens.iter().filter(|token| token.kind == TokenKind::WordList).collect();
    assert_eq!(found.len(), 1, "{text:?}");
    match &found[0].value {
        Some(TokenValue::Words(words)) => words.clone(),
        other => panic!("{other:?}"),
    }
}

/// #1566: `qw/…/` and `qw{…}` split on runs of ASCII whitespace at compile time, keeping order, spelling,
/// punctuation and duplicates; only the delimiter and the backslash are escaped.
#[test]
fn a_word_list_splits_its_words_at_compile_time() {
    for (text, expected) in [
        ("qw/GET POST PUT/", vec!["GET", "POST", "PUT"]),
        ("qw{GET POST PUT}", vec!["GET", "POST", "PUT"]),
        ("qw{  one \t two\n\n  three  }", vec!["one", "two", "three"]),
        ("qw/one one two/", vec!["one", "one", "two"]),
        ("qw/1 2 true/", vec!["1", "2", "true"]),
        ("qw/привет мир/", vec!["привет", "мир"]),
        ("qw/foo-bar foo.bar GET, \"x\"/", vec!["foo-bar", "foo.bar", "GET,", "\"x\""]),
        ("qw{/login /logout}", vec!["/login", "/logout"]),
        (r"qw/\/login a\\b c\d/", vec!["/login", r"a\b", r"c\d"]),
        (r"qw{\{ \} a{b}c {nested {deep}}}", vec!["{", "}", "a{b}c", "{nested", "{deep}}"]),
        ("qw/a#b \\x/", vec!["a#b", "\\x"]),
    ] {
        assert_eq!(words(text), expected, "{text:?}");
    }
    assert!(words("qw//").is_empty());
    assert!(words("qw{}").is_empty());
    assert!(words("qw{ \n }").is_empty());
}

/// #1566: `qw` starts a list only when the delimiter follows at once; a name `qw` keeps dividing, calling and
/// commenting with a space; an unfinished list names its closing delimiter and stops at its line.
#[test]
fn a_word_list_starts_only_at_qw_and_its_delimiter() {
    assert_eq!(kinds("qw / 2"), ["IDENTIFIER", "SLASH", "INT", "EOF"]);
    assert_eq!(kinds("qw(1)"), ["IDENTIFIER", "LEFT_PAREN", "INT", "RIGHT_PAREN", "EOF"]);
    assert_eq!(kinds("qw // note"), ["IDENTIFIER", "EOF"]);
    assert_eq!(kinds("qwerty/2"), ["IDENTIFIER", "SLASH", "INT", "EOF"]);
    assert_eq!(kinds("a.qw{"), ["IDENTIFIER", "DOT", "WORD_LIST", "EOF"]);
    assert_eq!(errors("let a = qw/GET POST;\nlet b = 1;"), ["The word list has no closing \"/\"."]);
    assert_eq!(kinds("let a = qw/GET POST;\nlet b = 1;")[4..], ["LET", "IDENTIFIER", "EQUAL", "INT", "SEMICOLON", "EOF"]);
    assert_eq!(errors("let a = qw{GET {POST}"), ["The word list has no closing \"}\"."]);
}

// #1570: regex and string scanners own their dollars; prefixed names stay refused.
#[test]
fn element_shorthand_lexer() {
    assert_eq!(kinds("$ * $"), ["DOLLAR", "STAR", "DOLLAR", "EOF"]);
    assert!(errors("$name")[0].contains("A variable is written without"));
    assert!(errors("$1")[0].contains("There is no $1"));
    assert!(errors(r#""$"; x =~ m/a$/; x =~ s/(a)/$1/;"#).is_empty());
}

// #1570: a boolean operator adjacent to the element is still one operator.
#[test]
fn element_shorthand_adjacent_and() {
    assert_eq!(errors("$&&true"), Vec::<String>::new());
    assert_eq!(kinds("$&&true"), ["DOLLAR", "AMP_AMP", "TRUE", "EOF"]);
    assert!(errors("$&")[0].contains("There is no $&"));
}

/// #1813: what more text may complete. A plain string and a regex are errors of their own line.
#[test]
fn unfinished_texts() {
    for text in ["```a", "`a", "`a {b", "`a {f(\"}\")", "`{`x`", "/* a", "`a\n"] {
        assert!(lex(text).unfinished, "{text:?}");
    }
    for text in ["", "```a```", "`a {b} {{`", "`{`x`}`", "/* a */", "// `a", "\"a", "\"`\"", "f("] {
        assert!(!lex(text).unfinished, "{text:?}");
    }
}
