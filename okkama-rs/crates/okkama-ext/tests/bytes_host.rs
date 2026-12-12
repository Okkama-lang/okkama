// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1300: on a host that offers the extras' revision 2, a `Bytes` argument is the host's retained view (no copy in
//! `prepare`, released once after its last clone) and a `ByteBuf` result is a host block finished in `complete`
//! (no copy) or discarded when it is dropped unfinished. A stand-in host plays the five entries and counts them;
//! the calls need no host table, since neither path copies. The copy paths (small values, older hosts, checked
//! mode) run against the real host in okkama-cli's tests. Its own process, so its own attach state.
use okkama_ext::{extension, native, ByteBuf, Bytes};
use okkama_ext_abi::{okk_call, okk_extras, okk_slot, OKK_ARRAY, OKK_EXTRAS_REVISION, OKK_OK, OKK_UNSUPPORTED};
use std::{ffi::{c_void, CStr}, io::Write as _, ptr, sync::{atomic::{AtomicUsize, Ordering}, Mutex}};

/// The argument the stand-in host "pins": a large value lives here.
static VALUE: Mutex<Vec<u8>> = Mutex::new(Vec::new());
static RETAINS: AtomicUsize = AtomicUsize::new(0);
static RELEASES: AtomicUsize = AtomicUsize::new(0);
static FINISHED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static DISCARDS: AtomicUsize = AtomicUsize::new(0);
const LARGE: usize = 1 << 16;

unsafe extern "C" fn retain(_: *mut okk_call, _: okk_slot, data: *mut *const u8, len: *mut usize, pin: *mut *mut c_void) -> u32 {
    let value = VALUE.lock().unwrap();
    RETAINS.fetch_add(1, Ordering::SeqCst);
    unsafe { *data = value.as_ptr(); *len = value.len(); *pin = 0x1300 as *mut c_void; }
    OKK_OK
}
unsafe extern "C" fn release(pin: *mut c_void) {
    assert_eq!(pin as usize, 0x1300);
    RELEASES.fetch_add(1, Ordering::SeqCst);
}
unsafe extern "C" fn alloc(len: usize, data: *mut *mut u8, block: *mut *mut c_void) -> u32 {
    if len < LARGE { return OKK_UNSUPPORTED; }
    let mut storage = vec![0u8; len].into_boxed_slice();
    unsafe { *data = storage.as_mut_ptr(); *block = Box::into_raw(Box::new(storage)).cast(); }
    OKK_OK
}
unsafe extern "C" fn finish(_: *mut okk_call, block: *mut c_void, used: usize, out: *mut okk_slot) -> u32 {
    let storage = unsafe { Box::from_raw(block.cast::<Box<[u8]>>()) };
    FINISHED.lock().unwrap().push(storage[..used].to_vec());
    unsafe { *out = okk_slot { bits: 7, kind: OKK_ARRAY } };
    OKK_OK
}
unsafe extern "C" fn discard(block: *mut c_void) {
    drop(unsafe { Box::from_raw(block.cast::<Box<[u8]>>()) });
    DISCARDS.fetch_add(1, Ordering::SeqCst);
}
static TABLE: okk_extras = okk_extras {
    size: size_of::<okk_extras>() as u32, revision: OKK_EXTRAS_REVISION, cancel_watch: None, cancel_unwatch: None,
    bytes_retain: Some(retain), bytes_release: Some(release), bytes_alloc: Some(alloc), bytes_finish: Some(finish),
    bytes_discard: Some(discard),
};

static VIEWED: AtomicUsize = AtomicUsize::new(0);
/// Reads its argument in execute (a view, not a copy) and writes a reversed copy into a host block.
#[native(blocking)]
fn reverse(value: Bytes) -> ByteBuf {
    if value.is_view() { VIEWED.fetch_add(1, Ordering::SeqCst); }
    let mut out = ByteBuf::with_capacity(value.len());
    for &byte in value.iter().rev() { out.push(byte); }
    out
}
extension!("bytes/host", [reverse], states: []);

#[test]
fn bytes_and_byte_buf_use_the_hosts_view_and_block() {
    assert_eq!(unsafe { okkama_extension_attach(&TABLE) }, OKK_OK);
    let data: Vec<u8> = (0..LARGE + 5).map(|i| (i % 251) as u8).collect();
    *VALUE.lock().unwrap() = data.clone();

    // Through the generated shims: prepare retains, execute reads the view and fills a block, complete finishes
    // it, drop releases the view. Nothing here touches the host table (`host` is null).
    let export = &__OKK_EXPORTS[0];
    assert_eq!(unsafe { CStr::from_ptr(export.signature) }.to_str().unwrap(), "async (@byte) -> @byte");
    let shims = unsafe { &*export.r#async };
    let mut call = okk_call { host: ptr::null() };
    let mut job = ptr::null_mut();
    assert_eq!(unsafe { (shims.prepare)(&mut call, &okk_slot { bits: 1, kind: OKK_ARRAY }, &mut job) }, OKK_OK);
    assert_eq!((RETAINS.load(Ordering::SeqCst), RELEASES.load(Ordering::SeqCst)), (1, 0));
    unsafe { (shims.execute)(job, ptr::null()) };
    assert_eq!(RELEASES.load(Ordering::SeqCst), 1, "the view ends with the function");
    let mut out = okk_slot::default();
    assert_eq!(unsafe { (shims.complete)(&mut call, job, &mut out) }, OKK_OK);
    unsafe { (shims.drop)(job) };
    assert_eq!(VIEWED.load(Ordering::SeqCst), 1);
    let finished = FINISHED.lock().unwrap().pop().expect("a finished block");
    assert_eq!(finished, data.iter().rev().copied().collect::<Vec<_>>());
    assert_eq!(DISCARDS.load(Ordering::SeqCst), 0);

    // A cancelled job: complete never runs, and the block is discarded with the job.
    let mut job = ptr::null_mut();
    assert_eq!(unsafe { (shims.prepare)(&mut call, &okk_slot { bits: 1, kind: OKK_ARRAY }, &mut job) }, OKK_OK);
    unsafe { (shims.execute)(job, ptr::null()) };
    unsafe { (shims.drop)(job) };
    assert_eq!((DISCARDS.load(Ordering::SeqCst), RELEASES.load(Ordering::SeqCst)), (1, 2));

    // ByteBuf on its own: a block for a large capacity, a vector for a small one; fixed capacity either way.
    let mut large = ByteBuf::zeroed(LARGE);
    assert!(large.is_host_block() && large.len() == LARGE && large.iter().all(|&b| b == 0));
    large[3] = 9;
    large.truncate(4);
    assert_eq!(&large[..], &[0, 0, 0, 9]);
    assert_eq!(large.write(&[1; 10]).unwrap(), 10);
    drop(large);
    assert_eq!(DISCARDS.load(Ordering::SeqCst), 2);
    let mut small = ByteBuf::with_capacity(3);
    assert!(!small.is_host_block());
    assert_eq!(small.write(b"abcd").unwrap(), 3);
    assert_eq!(small.write(b"e").unwrap_err().kind(), std::io::ErrorKind::WriteZero);
    assert_eq!(&small[..], b"abc");
    assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || small.push(1))).is_err(), "pushing past the capacity panics");
}
