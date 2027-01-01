//! `runtime/percent`: percent-encoding of URL components (RFC 3986, RFC 3987).
//! A text that is spelled as it should be comes back as `None`: the caller keeps its own.

/// What a component may hold as it is, by the place of `UrlComponent` in `url`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Component {
    Data,
    Userinfo,
    PathSegment,
    Path,
    Query,
    Fragment,
}

impl Component {
    pub fn new(place: i64) -> Option<Self> {
        use Component::*;
        [Data, Userinfo, PathSegment, Path, Query, Fragment].get(usize::try_from(place).ok()?).copied()
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The components that hold a byte as it is, a bit for each.
static SAFE: [u8; 256] = {
    let mut safe = [0; 256];
    let mut byte = 0;
    while byte < 128 {
        let octet = byte as u8;
        safe[byte] = match octet {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => 0b111111,
            b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' | b':' => 0b111110,
            b'@' => 0b111100,
            b'/' => 0b111000,
            b'?' => 0b110000,
            _ => 0,
        };
        byte += 1;
    }
    safe
};

const DIGITS: &[u8; 16] = b"0123456789ABCDEF";

fn escape(into: &mut String, byte: u8) {
    into.push('%');
    into.push(DIGITS[usize::from(byte >> 4)].into());
    into.push(DIGITS[usize::from(byte & 15)].into());
}

fn digit(byte: u8) -> Option<u8> {
    (byte as char).to_digit(16).map(|value| value as u8)
}

/// The byte that the escape at `at` stands for; `None` when it is not one.
fn escaped(bytes: &[u8], at: usize) -> Option<u8> {
    Some(digit(*bytes.get(at + 1)?)? << 4 | digit(*bytes.get(at + 2)?)?)
}

fn unreserved(byte: u8) -> bool {
    SAFE[usize::from(byte)] & 1 != 0
}

/// `text` as data of `component`: `%` is a character like any other.
pub fn encoded(text: &str, component: Component) -> Option<String> {
    let bit = component.bit();
    let safe = |byte: &u8| SAFE[usize::from(*byte)] & bit != 0;
    let first = text.bytes().position(|byte| !safe(&byte))?;
    let mut written = String::with_capacity(text.len() + text.len() / 2 + 8);
    written.push_str(&text[..first]);
    for byte in &text.as_bytes()[first..] {
        if safe(byte) {
            written.push((*byte).into());
        } else {
            escape(&mut written, *byte);
        }
    }
    Some(written)
}

/// What is wrong with a text: the character it starts at, and how.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fault {
    Escape(usize),
    Character(usize),
    Utf8(usize),
}

impl Fault {
    /// The offset in characters and the place of the reason.
    pub fn parts(self) -> (usize, i64) {
        match self {
            Fault::Escape(at) => (at, 0),
            Fault::Character(at) => (at, 1),
            Fault::Utf8(at) => (at, 2),
        }
    }
}

fn characters(text: &str, at: usize) -> usize {
    text[..at].chars().count()
}

/// `text`, already a component, in its canonical spelling: escapes in capitals, none of an unreserved
/// character, and every character outside ASCII escaped.
pub fn normalized(text: &str, component: Component) -> Result<Option<String>, Fault> {
    let bit = component.bit();
    let bytes = text.as_bytes();
    let canonical = |at: usize| {
        escaped(bytes, at).is_some_and(|byte| !unreserved(byte))
            && !bytes[at + 1].is_ascii_lowercase()
            && !bytes[at + 2].is_ascii_lowercase()
    };
    let mut at = 0;
    while at < bytes.len() {
        if SAFE[usize::from(bytes[at])] & bit != 0 {
            at += 1;
        } else if bytes[at] == b'%' && canonical(at) {
            at += 3;
        } else {
            break;
        }
    }
    if at == bytes.len() {
        return Ok(None);
    }
    let mut written = String::with_capacity(text.len() + text.len() / 2 + 8);
    written.push_str(&text[..at]);
    while at < bytes.len() {
        let byte = bytes[at];
        if SAFE[usize::from(byte)] & bit != 0 {
            written.push(byte.into());
            at += 1;
        } else if byte == b'%' {
            let value = escaped(bytes, at).ok_or_else(|| Fault::Escape(characters(text, at)))?;
            if unreserved(value) {
                written.push(value.into());
            } else {
                escape(&mut written, value);
            }
            at += 3;
        } else {
            let character = text[at..].chars().next().expect("a character at a boundary");
            if !international(character as u32, component) {
                return Err(Fault::Character(characters(text, at)));
            }
            let width = character.len_utf8();
            for byte in &bytes[at..at + width] {
                escape(&mut written, *byte);
            }
            at += width;
        }
    }
    Ok(Some(written))
}

/// The characters outside ASCII that an IRI may hold (RFC 3987, `ucschar`; a query `iprivate` too).
fn international(code: u32, component: Component) -> bool {
    match code {
        0xA0..=0xD7FF | 0xF900..=0xFDCF | 0xFDF0..=0xFFEF => true,
        0x10000..=0xDFFFD => code % 0x10000 <= 0xFFFD,
        0xE1000..=0xEFFFD => true,
        0xE000..=0xF8FF => component == Component::Query,
        0xF0000..=0x10FFFD => component == Component::Query && code % 0x10000 <= 0xFFFD,
        _ => false,
    }
}

/// The bytes that `text` stands for; `None` when they are its own.
pub fn decoded(text: &str, plus: bool) -> Result<Option<Vec<u8>>, Fault> {
    let bytes = text.as_bytes();
    let marked = |byte: u8| byte == b'%' || (plus && byte == b'+');
    let Some(first) = bytes.iter().position(|byte| marked(*byte)) else {
        return Ok(None);
    };
    let mut read = Vec::with_capacity(bytes.len());
    read.extend_from_slice(&bytes[..first]);
    let mut at = first;
    while at < bytes.len() {
        match bytes[at] {
            b'%' => {
                read.push(escaped(bytes, at).ok_or_else(|| Fault::Escape(characters(text, at)))?);
                at += 3;
            }
            b'+' if plus => {
                read.push(b' ');
                at += 1;
            }
            byte => {
                read.push(byte);
                at += 1;
            }
        }
    }
    Ok(Some(read))
}

/// The text that `text` stands for; `None` when it is itself.
pub fn decoded_text(text: &str, plus: bool) -> Result<Option<String>, Fault> {
    let Some(read) = decoded(text, plus)? else {
        return Ok(None);
    };
    String::from_utf8(read).map(Some).map_err(|error| {
        // The place in `text` of the first byte that is not UTF-8: an escape is three bytes for one.
        let mut at = 0;
        for _ in 0..error.utf8_error().valid_up_to() {
            at += if text.as_bytes()[at] == b'%' { 3 } else { 1 };
        }
        Fault::Utf8(characters(text, at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_escapes_everything_but_the_unreserved() {
        assert_eq!(encoded("Az09-._~", Component::Data), None);
        assert_eq!(encoded("a&b=c+d%2F", Component::Data).as_deref(), Some("a%26b%3Dc%2Bd%252F"));
        assert_eq!(encoded("é/?", Component::PathSegment).as_deref(), Some("%C3%A9%2F%3F"));
        for (component, kept) in [
            (Component::Userinfo, "!$&'()*+,;=:"),
            (Component::PathSegment, "!$&'()*+,;=:@"),
            (Component::Path, "!$&'()*+,;=:@/"),
            (Component::Query, "!$&'()*+,;=:@/?"),
            (Component::Fragment, "!$&'()*+,;=:@/?"),
        ] {
            assert_eq!(encoded(kept, component), None);
            for byte in 0..128u8 {
                let text = char::from(byte).to_string();
                let safe = byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) || kept.contains(&text);
                assert_eq!(encoded(&text, component).is_none(), safe, "{text:?}");
            }
        }
    }

    #[test]
    fn a_component_is_spelled_one_way() {
        assert_eq!(normalized("/a%20b/%2F", Component::Path), Ok(None));
        assert_eq!(normalized("/%7e/%2f/é", Component::Path), Ok(Some("/~/%2F/%C3%A9".into())));
        assert_eq!(normalized("é%", Component::Path), Err(Fault::Escape(1)));
        assert_eq!(normalized("%2", Component::Path), Err(Fault::Escape(0)));
        assert_eq!(normalized("é b", Component::Path), Err(Fault::Character(1)));
        assert_eq!(normalized("a?", Component::Path), Err(Fault::Character(1)));
        assert_eq!(normalized("\u{e000}", Component::Path), Err(Fault::Character(0)));
        assert_eq!(normalized("\u{e000}", Component::Query), Ok(Some("%EE%80%80".into())));
        assert_eq!(normalized("\u{80}", Component::Query), Err(Fault::Character(0)));
        assert_eq!(normalized("\u{fffe}", Component::Query), Err(Fault::Character(0)));
    }

    #[test]
    fn escapes_are_read_once() {
        assert_eq!(decoded("a+b", false), Ok(None));
        assert_eq!(decoded_text("a+b", true), Ok(Some("a b".into())));
        assert_eq!(decoded_text("%252F", false), Ok(Some("%2F".into())));
        assert_eq!(decoded("%ff", false), Ok(Some(vec![255])));
        assert_eq!(decoded_text("é%41%ff", false), Err(Fault::Utf8(4)));
        assert_eq!(decoded("ab%41c%4", false), Err(Fault::Escape(6)));
        assert_eq!(decoded("%é1", false), Err(Fault::Escape(0)));
    }
}
