//! The root certificates macOS trusts, from its Security framework (#1713). `/etc/ssl/cert.pem` is a copy for command
//! line tools and lags behind them.
#![allow(unsafe_code)]

use core::ffi::{CStr, c_char, c_int, c_long, c_void};

type Ref = *const c_void;

unsafe extern "C" {
    fn dlopen(path: *const c_char, mode: c_int) -> *mut c_void;
    fn dlsym(library: *mut c_void, name: *const c_char) -> *mut c_void;
}

/// The functions of the two frameworks. They are loaded when the roots are asked for: linked to the program, they made
/// every start of it a quarter longer (#1914).
struct System {
    count: unsafe extern "C" fn(Ref) -> c_long,
    at: unsafe extern "C" fn(Ref, c_long) -> Ref,
    length: unsafe extern "C" fn(Ref) -> c_long,
    bytes: unsafe extern "C" fn(Ref) -> *const u8,
    release: unsafe extern "C" fn(Ref),
    anchors: unsafe extern "C" fn(*mut Ref) -> i32,
    certificate: unsafe extern "C" fn(Ref) -> Ref,
}

impl System {
    /// `None` when the system has no such library or function.
    fn load() -> Option<System> {
        let open = |path: &CStr| {
            // SAFETY: a path that ends in NUL; 1 is RTLD_LAZY. A framework of the system stays loaded.
            let library = unsafe { dlopen(path.as_ptr(), 1) };
            (!library.is_null()).then_some(library)
        };
        let core = open(c"/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")?;
        let security = open(c"/System/Library/Frameworks/Security.framework/Security")?;
        let find = |library: *mut c_void, name: &CStr| {
            // SAFETY: a library that is open and a name that ends in NUL.
            let found = unsafe { dlsym(library, name.as_ptr()) };
            (!found.is_null()).then_some(found)
        };
        // SAFETY: the prototypes are those of CFArray.h, CFData.h, CFBase.h, SecTrust.h and SecCertificate.h.
        unsafe {
            Some(System {
                count: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref) -> c_long>(find(core, c"CFArrayGetCount")?),
                at: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref, c_long) -> Ref>(find(core, c"CFArrayGetValueAtIndex")?),
                length: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref) -> c_long>(find(core, c"CFDataGetLength")?),
                bytes: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref) -> *const u8>(find(core, c"CFDataGetBytePtr")?),
                release: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref)>(find(core, c"CFRelease")?),
                anchors: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Ref) -> i32>(find(security, c"SecTrustCopyAnchorCertificates")?),
                certificate: core::mem::transmute::<*mut c_void, unsafe extern "C" fn(Ref) -> Ref>(find(security, c"SecCertificateCopyData")?),
            })
        }
    }
}

/// An object of Core Foundation that is ours to release.
struct Owned<'a>(Ref, &'a System);

impl Drop for Owned<'_> {
    fn drop(&mut self) {
        // SAFETY: made only from a non-null result of a `Copy` function, which gives one reference to its caller.
        unsafe { (self.1.release)(self.0) }
    }
}

/// The DER of every root the system trusts; `None` when it does not say. It asks a service of the system, which takes
/// tens of milliseconds: keep the answer.
pub fn system_roots() -> Option<Vec<Vec<u8>>> {
    let system = System::load()?;
    let mut anchors: Ref = core::ptr::null();
    // SAFETY: the argument is a place for one reference, written before a zero status.
    let status = unsafe { (system.anchors)(&mut anchors) };
    if status != 0 || anchors.is_null() {
        return None;
    }
    let anchors = Owned(anchors, &system);
    // SAFETY: `anchors` is a live CFArray of SecCertificate; the index is below its count, and an item lives as long as
    // the array.
    let count = unsafe { (system.count)(anchors.0) };
    let roots = (0..count)
        .filter_map(|index| {
            let data = unsafe { (system.certificate)((system.at)(anchors.0, index)) };
            if data.is_null() {
                return None;
            }
            let data = Owned(data, &system);
            // SAFETY: `data` is a live CFData; its bytes are read before it is released.
            unsafe {
                let length = usize::try_from((system.length)(data.0)).ok().filter(|length| *length > 0)?;
                Some(core::slice::from_raw_parts((system.bytes)(data.0), length).to_vec())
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
