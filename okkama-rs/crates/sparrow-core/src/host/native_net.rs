//! Numeric addresses only: no resolver, network I/O or ambient DNS access.
//! An address is its 4 or 16 bytes. A socket native takes an endpoint: the
//! bytes 79, 75, 1, the family (1 or 2), the port and the address.
use crate::host::*;
use okkama_runtime_abi::{Native, NativeFailure};
pub(crate) fn handles(native: Native) -> bool {
    matches!(native, Native::NetIpParse | Native::NetIpFormat | Native::NetIpEndpoint)
}
impl Heap {
    pub(crate) fn native_net(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        if native == Native::NetIpParse {
            let bytes = parse(self.text(args[0])?);
            return self.native_byte_array(bytes).map(Outcome::Value);
        }
        let bytes = self.native_bytes(args[0])?;
        let family = match bytes.len() {
            4 => 1,
            16 => 2,
            _ => return self.net_failure(native, "an IP address has 4 or 16 bytes"),
        };
        if native == Native::NetIpFormat {
            return self.allocate_text(format(&bytes)).map(Outcome::Value);
        }
        let Some(port) = self.int64(args[1])?.and_then(|port| u16::try_from(port).ok()) else {
            return self.net_failure(native, "a port is in the range 0..65535");
        };
        let mut endpoint = vec![79, 75, 1, family, (port >> 8) as u8, port as u8];
        endpoint.extend_from_slice(&bytes);
        self.native_byte_array(endpoint).map(Outcome::Value)
    }
    fn net_failure(&mut self, native: Native, message: &str) -> Result<Outcome, Error> {
        let payload = self.native_failure_new(NativeFailure {
            domain: "core.net".into(),
            code: "invalid_input".into(),
            operation: native.symbol().into(),
            message: message.into(),
        })?;
        self.failure_new(crate::host::FailureKind::Native(payload))
            .map(Outcome::Failure)
    }
}
/// The bytes of a numeric address, none for any other text.
fn parse(source: &str) -> Vec<u8> {
    match source.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(address)) => address.octets().to_vec(),
        Ok(std::net::IpAddr::V6(address)) => address.octets().to_vec(),
        Err(_) => Vec::new(),
    }
}
/// BSD-style `inet_ntop`: compress the longest run of at least two zero groups to `::`.
pub(crate) fn format(raw: &[u8]) -> String {
    if raw.len() == 4 {
        return format!("{}.{}.{}.{}", raw[0], raw[1], raw[2], raw[3]);
    }
    let words: Vec<u16> = (0..8)
        .map(|index| u16::from_be_bytes([raw[index * 2], raw[index * 2 + 1]]))
        .collect();
    let (mut best, mut best_length): (i64, usize) = (-1, 0);
    let mut index = 0;
    while index < 8 {
        if words[index] != 0 {
            index += 1;
            continue;
        }
        let start = index;
        while index < 8 && words[index] == 0 {
            index += 1;
        }
        if index - start > best_length {
            best = start as i64;
            best_length = index - start;
        }
    }
    if best_length < 2 {
        best = -1;
    }
    let mut out = String::new();
    for index in 0..8 {
        if best >= 0 && (index as i64) >= best && (index as i64) < best + best_length as i64 {
            if index as i64 == best {
                out.push(':');
            }
            continue;
        }
        if index != 0 {
            out.push(':');
        }
        // `::a.b.c.d` and `::ffff:a.b.c.d` end in dotted quads. BSD's third
        // case (a run of seven, `::0.0.0.2`) never reaches here: index 6 is
        // inside that run. Such an address prints `::2`, as in Rust and Python.
        if index == 6 && best == 0 && (best_length == 6 || (best_length == 5 && words[5] == 0xffff)) {
            out.push_str(&format!("{}.{}.{}.{}", raw[12], raw[13], raw[14], raw[15]));
            break;
        }
        out.push_str(&format!("{:x}", words[index]));
    }
    if best >= 0 && best as usize + best_length == 8 {
        out.push(':');
    }
    out
}


#[cfg(test)]
mod tests {
    fn shown(text: &str) -> String {
        super::format(&text.parse::<std::net::Ipv6Addr>().unwrap().octets())
    }

    /// Dotted quads end only `::a.b.c.d` and `::ffff:a.b.c.d`; a run of
    /// seven zeros prints as hex (#1011).
    #[test]
    fn embedded_ipv4_forms() {
        assert_eq!(shown("::1.2.3.4"), "::1.2.3.4");
        assert_eq!(shown("::ffff:1.2.3.4"), "::ffff:1.2.3.4");
        assert_eq!(shown("::0.0.0.2"), "::2");
        assert_eq!(shown("::1"), "::1");
        assert_eq!(shown("::"), "::");
        assert_eq!(shown("1::"), "1::");
        assert_eq!(shown("2001:db8::1"), "2001:db8::1");
    }
}
