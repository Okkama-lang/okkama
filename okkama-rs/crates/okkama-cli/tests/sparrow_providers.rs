//! Native providers of std modules through Sparrow:
//! encodings, bigint, decimal, host crypto, buffer.
#[path = "sparrow_support/mod.rs"]
mod support;
use okkama_compiler::{SourceFile, ir, lowering, syntax};

fn lower(module: &str, natives: &str, body: &str) -> ir::Module {
    let version = if module == "runtime/decimal" { 2 } else { 1 };
    let source = SourceFile::new(
        "providers.ok",
        format!("module {module} v{version}.0.0; {natives} main() is int {{ {body} }}"),
    )
    .unwrap();
    lowering::lower_program(&syntax::parse(&source, &syntax::ParseOptions::default()).unwrap())
        .unwrap()
}

/// `main` из `body` возвращает на Sparrow `expected`.
fn expect(module: &str, natives: &str, body: &str, expected: &str) {
    let lowered = lower(module, natives, body);

    support::assert_value(&lowered, expected);
}

const HEX: &str = "native hex_encode(origin is @byte) is string;
    native hex_valid_prefix(origin is string) is int;
    native hex_decode(origin is string) is @byte;";

#[test]
fn hex_round_trips_and_rejects_odd_input() {
    expect(
        "runtime/hex",
        HEX,
        r#"if hex_encode([0.byte(), 171.byte(), 255.byte()]) == "00abff" && hex_decode("00ABff").size() == 3 && hex_valid_prefix("12xz") == 2 { 42; } else { 0; }"#,
        "42",
    );
    let module = lower("runtime/hex", HEX, r#"hex_decode("abc").size();"#);
    assert!(!matches!(support::sparrow(&module), support::Ending::Value(_)));

}

#[test]
fn base64_alphabets_and_padding_follow_rfc_4648() {
    expect(
        "runtime/base64",
        "native base64_text(origin is @byte, url is bool, padded is bool) is string;
         native base64_fault(origin is string, url is bool, padded is bool) is int;
         native base64_bytes(origin is string, url is bool, padded is bool) is @byte;",
        r#"let data = [251.byte(), 255.byte()];
           if base64_text(data, false, true) == "+/8=" && base64_text(data, true, true) == "-_8="
              && base64_text(data, true, false) == "-_8" && base64_bytes("-_8", true, false).size() == 2
              && base64_bytes("+/8=", false, true).size() == 2 && base64_fault("Zh==", false, true) == 1 { 42; } else { 0; }"#,
        "42",
    );
}

#[test]
fn integer_and_decimal_are_exact() {
    expect(
        "runtime/integer",
        "native int_bits(value is int) is int;
         native int_gcd(left is int, right is int) is int;",
        r#"if int_bits(-256) == 9 && int_bits(99999999999999999999) == 67 && int_bits(-9223372036854775807 - 1) == 64
              && int_gcd(-12, 18) == 6 && int_gcd(99999999999999999999, 33) == 33
              && int_gcd(-9223372036854775807 - 1, 0) == 9223372036854775808 { 42; } else { 0; }"#,
        "42",
    );
    expect(
        "runtime/decimal",
        "native decimal_coefficient(text is string) is int;
         native decimal_exponent(text is string) is int;
         native decimal_text(coefficient is int, exponent is int) is string;
         native decimal_order(coefficient is int, exponent is int, other is int, power is int) is int;",
        r#"if decimal_coefficient("001.2000") == 12 && decimal_exponent("1000") == 3 && decimal_text(5997, -2) == "59.97"
              && decimal_order(11, -1, 11, -1) == 0 && decimal_order(-2, 0, 1, -9) == -1 { 42; } else { 0; }"#,
        "42",
    );
}

#[test]
fn host_crypto_digests_preserve_branches() {
    let natives = "native object DigestState;
        native digest_of(algorithm is string, key is @byte, length is int, origin is @byte) is DigestState;
        native digest_after(state is DigestState, origin is @byte) is DigestState;
        native digest_value(state is DigestState) is @byte;";
    // SHA-256("abc"): ba7816bf…; ветвь с другим продолжением не меняет исходную.
    let body = r#"let empty is @byte = [];
        let base = digest_of("sha256", empty, 0, empty);
        let abc = digest_after(base, [97.byte(), 98.byte(), 99.byte()]);
        let other = digest_after(base, [120.byte()]);
        let first = digest_value(abc);
        let again = digest_value(digest_of("sha256", empty, 0, [97.byte(), 98.byte(), 99.byte()]));
        if first[0] == 186.byte() && first[31] == 173.byte() && again == first && digest_value(other) != first { 42; } else { 0; }"#;
    expect("runtime/digest", natives, body, "42");
}

#[test]
fn buffers_are_mutable_handles_with_typed_close_failures() {
    let natives = "native object BufferState;
        native buffer_state_create(initial is @byte) is BufferState;
        native buffer_state_read(state is BufferState, limit is int) is @byte;
        native buffer_state_append(state is BufferState, value is @byte) is int;
        native buffer_state_size(state is BufferState) is int;
        native buffer_state_close(state is BufferState) is bool;";
    let body = "let buffer = buffer_state_create([1.byte(), 2.byte()]);
        let added = buffer_state_append(buffer, [3.byte()]);
        let head = buffer_state_read(buffer, 2);
        let closed = buffer_state_close(buffer);
        let twice = buffer_state_close(buffer);
        if added == 1 && head.size() == 2 && closed && !twice { buffer_state_size(buffer); } else { 0; }";
    let module = lower("runtime/buffer", natives, body);
    let report = support::report(&module);
    assert!(report.contains("already_closed"), "{report}");
    assert!(report.contains("Byte buffer is already closed"), "{report}");
}
