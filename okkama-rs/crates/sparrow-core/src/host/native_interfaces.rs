//! `runtime/network::network_interfaces`: the network interfaces of the machine
//! with their addresses, one line each: the index, 1 or 0 for up, 1 or 0 for
//! loopback, the name, then `address/prefix` for every address, all divided by
//! tabs.
use std::fmt::Write;
#[cfg(unix)]
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

struct Interface {
    name: String,
    index: u32,
    flags: libc::c_int,
    addresses: Vec<String>,
}

pub(crate) fn text() -> std::io::Result<String> {
    let mut out = String::new();
    for interface in read()? {
        let _ = write!(
            out,
            "{}{}\t{}\t{}\t{}",
            if out.is_empty() { "" } else { "\n" },
            interface.index,
            u8::from(interface.flags & libc::IFF_UP as libc::c_int != 0),
            u8::from(interface.flags & libc::IFF_LOOPBACK as libc::c_int != 0),
            interface.name,
        );
        for address in &interface.addresses {
            let _ = write!(out, "\t{address}");
        }
    }
    Ok(out)
}

#[cfg(unix)]
fn read() -> std::io::Result<Vec<Interface>> {
    let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
    // SAFETY: `head` is a live local; on success it owns a list that is freed below.
    if unsafe { libc::getifaddrs(&mut head) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut found: Vec<Interface> = Vec::new();
    let mut at = head;
    while !at.is_null() {
        // SAFETY: `at` is an entry of the list, which is freed only after the loop.
        let entry = unsafe { &*at };
        at = entry.ifa_next;
        // SAFETY: every entry names its interface with a NUL-terminated text.
        let raw = unsafe { std::ffi::CStr::from_ptr(entry.ifa_name) };
        let name = raw.to_string_lossy();
        let place = match found.iter().position(|known| known.name == name) {
            Some(place) => place,
            None => {
                // SAFETY: a NUL-terminated name; the call only reads it.
                let index = unsafe { libc::if_nametoindex(raw.as_ptr()) };
                // An interface that has gone since the list was made.
                if index == 0 {
                    continue;
                }
                found.push(Interface {
                    name: name.into_owned(),
                    index,
                    flags: entry.ifa_flags as libc::c_int,
                    addresses: Vec::new(),
                });
                found.len() - 1
            }
        };
        // SAFETY: both are null or point at socket addresses of the entry.
        let (address, mask) = unsafe { (address(entry.ifa_addr), address(entry.ifa_netmask)) };
        if let Some(address) = address {
            let prefix = match mask {
                Some(IpAddr::V4(mask)) => mask.to_bits().leading_ones(),
                Some(IpAddr::V6(mask)) => mask.to_bits().leading_ones(),
                None if address.is_ipv4() => 32,
                None => 128,
            };
            found[place].addresses.push(format!("{}/{prefix}", unscoped(address)));
        }
    }
    // SAFETY: `head` came from getifaddrs and nothing refers to the list any more.
    unsafe { libc::freeifaddrs(head) };
    found.sort_by_key(|interface| interface.index);
    Ok(found)
}

#[cfg(not(unix))]
fn read() -> std::io::Result<Vec<Interface>> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// The IP address in a socket address of the system, `None` for another family.
///
/// # Safety
/// `origin` is null or points at a socket address of the size of its family.
#[cfg(unix)]
unsafe fn address(origin: *const libc::sockaddr) -> Option<IpAddr> {
    if origin.is_null() {
        return None;
    }
    // SAFETY: not null, and every socket address begins with its family.
    match i32::from(unsafe { (*origin).sa_family }) {
        libc::AF_INET => {
            // SAFETY: the family says which structure it is.
            let value = unsafe { origin.cast::<libc::sockaddr_in>().read_unaligned() };
            Some(Ipv4Addr::from(u32::from_be(value.sin_addr.s_addr)).into())
        }
        libc::AF_INET6 => {
            // SAFETY: as above.
            let value = unsafe { origin.cast::<libc::sockaddr_in6>().read_unaligned() };
            Some(Ipv6Addr::from(value.sin6_addr.s6_addr).into())
        }
        _ => None,
    }
}

/// BSD systems keep the number of the interface inside a link-local address,
/// in bytes that are zero on the wire.
#[cfg(unix)]
fn unscoped(address: IpAddr) -> IpAddr {
    match address {
        IpAddr::V6(six) if six.is_unicast_link_local() => {
            let mut bytes = six.octets();
            bytes[2] = 0;
            bytes[3] = 0;
            Ipv6Addr::from(bytes).into()
        }
        other => other,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_loopback_is_there_with_its_address() {
        let text = text().unwrap();
        let line = text
            .lines()
            .map(|line| line.split('\t').collect::<Vec<_>>())
            .find(|line| line[2] == "1")
            .expect("a loopback interface");
        assert!(line[0].parse::<u32>().unwrap() > 0);
        assert!(line[3].starts_with("lo"), "{line:?}");
        assert!(line[4..].contains(&"127.0.0.1/8"), "{line:?}");
    }

    #[test]
    fn a_link_local_address_loses_the_number_of_its_interface() {
        let kept: IpAddr = "fe80::1".parse().unwrap();
        assert_eq!(unscoped("fe80:4::1".parse().unwrap()), kept);
        assert_eq!(unscoped(kept), kept);
        let global: IpAddr = "2001:db8::1".parse().unwrap();
        assert_eq!(unscoped(global), global);
    }
}
