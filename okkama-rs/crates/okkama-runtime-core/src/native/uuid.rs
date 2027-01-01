//! `runtime/uuid`: a UUID between its text, its bytes and its fields (RFC 9562).

const DIGITS: &[u8; 16] = b"0123456789abcdef";

/// The first character that a UUID does not have there, or the length of a text that ends early.
pub fn fault(text: &str) -> Option<usize> {
    let mut at = 0;
    for character in text.chars() {
        let fits = match at {
            8 | 13 | 18 | 23 => character == '-',
            36.. => false,
            _ => character.is_ascii_hexdigit(),
        };
        if !fits {
            return Some(at);
        }
        at += 1;
    }
    (at < 36).then_some(at)
}

/// The text of sixteen bytes; a version other than 0 is put in, with the variant of RFC 9562.
pub fn text(mut bytes: [u8; 16], version: u8) -> String {
    if version != 0 {
        bytes[6] = bytes[6] & 0x0f | version << 4;
        bytes[8] = bytes[8] & 0x3f | 0x80;
    }
    let mut text = String::with_capacity(36);
    for (at, byte) in bytes.iter().enumerate() {
        if matches!(at, 4 | 6 | 8 | 10) {
            text.push('-');
        }
        text.push(DIGITS[usize::from(byte >> 4)].into());
        text.push(DIGITS[usize::from(byte & 15)].into());
    }
    text
}

/// The text of 48, 12 and 62 bits around the version and the variant.
pub fn fields(high: u64, middle: u64, low: u64, version: u8) -> String {
    let bits = u128::from(high & 0xffff_ffff_ffff) << 80 | u128::from(middle & 0xfff) << 64 | u128::from(low);
    text(bits.to_be_bytes(), version)
}

/// The sixteen bytes of a text; `None` when it is not a UUID.
pub fn bytes(text: &str) -> Option<[u8; 16]> {
    if fault(text).is_some() {
        return None;
    }
    let mut digits = text.bytes().filter_map(|byte| char::from(byte).to_digit(16));
    let mut bytes = [0; 16];
    for byte in &mut bytes {
        *byte = (digits.next()? << 4 | digits.next()?) as u8;
    }
    Some(bytes)
}

/// The text of the UUID of `name` in `namespace`: version 3 by MD5, any other by SHA-1.
pub fn named(namespace: [u8; 16], name: &str, version: u8) -> String {
    use sha1::Digest;
    let mut head = [0; 16];
    if version == 3 {
        head.copy_from_slice(&md5::Md5::new().chain_update(namespace).chain_update(name).finalize());
    } else {
        head.copy_from_slice(&sha1::Sha1::new().chain_update(namespace).chain_update(name).finalize()[..16]);
    }
    text(head, version)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DNS: &str = "6ba7b810-9dad-11d1-80b4-00c04fd430c8";

    #[test]
    fn a_fault_is_counted_in_characters() {
        assert_eq!(fault(DNS), None);
        assert_eq!(fault(&DNS.to_uppercase()), None);
        assert_eq!(fault(""), Some(0));
        assert_eq!(fault(&DNS[..35]), Some(35));
        assert_eq!(fault(&format!("{DNS}0")), Some(36));
        assert_eq!(fault(&format!("{}é", &DNS[..35])), Some(35));
        assert_eq!(fault(&format!("é{}", &DNS[1..])), Some(0));
        assert_eq!(fault(&DNS.replace('-', "")), Some(8));
    }

    #[test]
    fn text_and_bytes_are_one_another() {
        let read = bytes(DNS).expect("a UUID");
        assert_eq!(text(read, 0), DNS);
        assert_eq!(bytes(&DNS.to_uppercase()), Some(read));
        assert_eq!(bytes("x"), None);
        assert_eq!(text([0xff; 16], 7), "ffffffff-ffff-7fff-bfff-ffffffffffff");
        assert_eq!(fields(u64::MAX, u64::MAX, u64::MAX >> 2, 8), "ffffffff-ffff-8fff-bfff-ffffffffffff");
        assert_eq!(fields(1, 2, 3, 8), "00000000-0001-8002-8000-000000000003");
    }

    #[test]
    fn names_are_those_of_rfc_9562() {
        let space = bytes(DNS).expect("a UUID");
        assert_eq!(named(space, "www.example.com", 3), "5df41881-3aed-3515-88a7-2f4a814cf09e");
        assert_eq!(named(space, "www.example.com", 5), "2ed6657d-e927-568b-95e1-2665a8aea6a2");
    }
}
