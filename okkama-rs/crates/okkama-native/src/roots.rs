//! The root certificates macOS trusts, from its Security framework (#1713). `/etc/ssl/cert.pem` is a copy for command
//! line tools and lags behind them.
#![allow(unsafe_code)]

use core::ffi::{c_long, c_void};

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFArrayGetCount(array: Ref) -> c_long;
    fn CFArrayGetValueAtIndex(array: Ref, index: c_long) -> Ref;
    fn CFDataGetLength(data: Ref) -> c_long;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFRelease(object: Ref);
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecTrustCopyAnchorCertificates(anchors: *mut Ref) -> i32;
    fn SecCertificateCopyData(certificate: Ref) -> Ref;
}

/// An object of Core Foundation that is ours to release.
struct Owned(Ref);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: made only from a non-null result of a `Copy` function, which gives one reference to its caller.
        unsafe { CFRelease(self.0) }
    }
}

/// The DER of every root the system trusts; `None` when it does not say. It asks a service of the system, which takes
/// tens of milliseconds: keep the answer.
pub fn system_roots() -> Option<Vec<Vec<u8>>> {
    let mut anchors: Ref = core::ptr::null();
    // SAFETY: the argument is a place for one reference, written before a zero status.
    let status = unsafe { SecTrustCopyAnchorCertificates(&mut anchors) };
    if status != 0 || anchors.is_null() {
        return None;
    }
    let anchors = Owned(anchors);
    // SAFETY: `anchors` is a live CFArray of SecCertificate; the index is below its count, and an item lives as long as
    // the array.
    let count = unsafe { CFArrayGetCount(anchors.0) };
    let roots = (0..count)
        .filter_map(|index| {
            let data = unsafe { SecCertificateCopyData(CFArrayGetValueAtIndex(anchors.0, index)) };
            if data.is_null() {
                return None;
            }
            let data = Owned(data);
            // SAFETY: `data` is a live CFData; its bytes are read before it is released.
            unsafe {
                let length = usize::try_from(CFDataGetLength(data.0)).ok().filter(|length| *length > 0)?;
                Some(core::slice::from_raw_parts(CFDataGetBytePtr(data.0), length).to_vec())
            }
        })
        .collect::<Vec<_>>();
    if roots.is_empty() { None } else { Some(roots) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_system_has_roots_and_each_is_a_der_sequence() {
        let roots = super::system_roots().expect("the roots of the system");
        assert!(roots.len() > 50, "{}", roots.len());
        assert!(roots.iter().all(|der| der[0] == 0x30));
    }
}
