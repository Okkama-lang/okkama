//! `runtime/http`: the check of a header field (RFC 9110 5.5, 5.6.2).

/// 0 for a field that is good as it is, 1 for a name that is not a token, 2 for a value with spaces around it, a control or a
/// character beyond one byte.
pub fn field_fault(name: &str, value: &str) -> u8 {
    if name.is_empty() || !name.bytes().all(in_token) {
        return 1;
    }
    let bytes = value.as_bytes();
    let space = |byte: Option<&u8>| matches!(byte, Some(b' ' | b'\t'));
    // A character of two bytes that begins with C2 or C3 is one of U+0080 to U+00FF.
    let fits = |&byte: &u8| matches!(byte, b'\t' | b' '..=b'~' | 0x80..=0xbf | 0xc2 | 0xc3);
    if space(bytes.first()) || space(bytes.last()) || !bytes.iter().all(fits) {
        return 2;
    }
    0
}

fn in_token(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(&byte)
}

#[cfg(test)]
mod tests {
    use super::field_fault;

    #[test]
    fn every_byte_of_a_name_and_every_character_of_a_value() {
        for code in 0..=0x180u32 {
            let character = char::from_u32(code).unwrap();
            let token = character.is_ascii_alphanumeric() || (character.is_ascii_graphic() && !"\"(),/:;<=>?@[\\]{}".contains(character));
            assert_eq!(field_fault(&character.to_string(), "") == 0, token, "{code:x}");
            let inside = code == 9 || (0x20..0x7f).contains(&code) || (0x80..=0xff).contains(&code);
            assert_eq!(field_fault("X", &format!("a{character}b")), if inside { 0 } else { 2 }, "{code:x}");
        }
        assert_eq!(field_fault("X", "\u{4e2d}"), 2);
        assert_eq!(field_fault("X", "\u{1f642}"), 2);
        assert_eq!(field_fault("", ""), 1);
        assert_eq!(field_fault("X", " "), 2);
        assert_eq!(field_fault("X", "a "), 2);
    }
}
