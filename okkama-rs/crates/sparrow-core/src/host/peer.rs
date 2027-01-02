//! Who is at the other end of a Unix socket (#1877): what the system says of the process that connected, not what it says of itself.
#![allow(unsafe_code)]

use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::net::UnixStream;

/// The user this process acts as.
pub fn user() -> u32 {
    // SAFETY: it has no arguments and cannot fail.
    unsafe { libc::geteuid() }
}

/// The user of the process at the other end of `stream`, when it connected or began to listen.
#[cfg(any(target_os = "linux", target_os = "android"))]
pub fn peer_user(stream: &UnixStream) -> io::Result<u32> {
    let mut peer = libc::ucred { pid: 0, uid: 0, gid: 0 };
    let mut size = std::mem::size_of_val(&peer) as libc::socklen_t;
    // SAFETY: the descriptor is open, and the system writes at most `size` bytes into `peer`.
    let done = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut peer).cast(), &mut size) };
    if done != 0 {
        return Err(io::Error::last_os_error());
    }
    if size as usize != std::mem::size_of_val(&peer) {
        return Err(io::Error::other("the system does not say who has connected"));
    }
    Ok(peer.uid)
}

/// The user of the process at the other end of `stream`, when it connected or began to listen.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub fn peer_user(stream: &UnixStream) -> io::Result<u32> {
    let (mut user, mut group) = (0, 0);
    // SAFETY: the descriptor is open, and both places are there for the whole call.
    if unsafe { libc::getpeereid(stream.as_raw_fd(), &mut user, &mut group) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(user)
}

#[cfg(test)]
mod tests {
    use super::{peer_user, user};
    use std::os::unix::net::UnixStream;

    #[test]
    fn both_ends_of_a_pair_are_of_this_user() {
        let (one, other) = UnixStream::pair().unwrap();
        assert_eq!((peer_user(&one).unwrap(), peer_user(&other).unwrap()), (user(), user()));
    }
}
