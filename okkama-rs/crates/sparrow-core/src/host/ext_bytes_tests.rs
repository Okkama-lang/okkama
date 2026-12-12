//! #1300: large `@byte` values across an async extension call without a copy on the VM thread: the retained view
//! (`bytes_retain`/`bytes_release`) and the adopted block (`bytes_alloc`/`bytes_finish`/`bytes_discard`).
#![allow(unsafe_code)]
use super::*;
use crate::{budget::Limits, ext::Extension, program::Loaded, runtime::Runtime};
use okkama_runtime_abi::ext::*;
use std::{ffi::c_void, ptr, sync::{Arc, Mutex, atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering}}, task::Waker,
    time::{Duration, Instant}};

#[derive(Default)]
struct Probe {
    /// execute waits for it (or for the teardown's cancellation).
    leave: AtomicBool,
    executing: AtomicBool,
    retained: AtomicU32,
    allocated: AtomicU32,
    /// The bytes execute read, as a checksum; and whether they were the argument's.
    sum: Mutex<Option<u64>>,
    expected: u64,
    /// The pin, while execute runs (for the teardown test).
    pin: AtomicUsize,
    dropped: AtomicUsize,
}
thread_local! { static PROBE: std::cell::RefCell<Arc<Probe>> = std::cell::RefCell::new(Arc::new(Probe::default())); }
fn install(probe: Probe) -> Arc<Probe> {
    let probe = Arc::new(probe);
    PROBE.with(|p| *p.borrow_mut() = probe.clone());
    probe
}
fn wait_for(test: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !test() {
        assert!(Instant::now() < deadline, "no progress");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn sum(bytes: &[u8]) -> u64 { bytes.iter().enumerate().fold(0u64, |s, (i, &b)| s.wrapping_mul(31).wrapping_add(u64::from(b) ^ i as u64)) }
fn pattern(len: usize) -> Vec<u8> { (0..len).map(|i| (i % 251 + 1) as u8).collect() }

struct Job {
    probe: Arc<Probe>,
    data: *const u8,
    len: usize,
    pin: *mut c_void,
    copy: Vec<u8>,
    block: *mut c_void,
}
unsafe extern "C" fn prepare(c: *mut okk_call, a: *const okk_slot, out: *mut *mut c_void) -> u32 {
    let probe = PROBE.with(|p| p.borrow().clone());
    let extras = crate::ext::extras();
    let (mut data, mut len, mut pin) = (ptr::null(), 0, ptr::null_mut());
    let status = unsafe { extras.bytes_retain.unwrap()(c, *a, &mut data, &mut len, &mut pin) };
    probe.retained.store(status, Ordering::SeqCst);
    let mut copy = Vec::new();
    if status != OKK_OK {
        // The ABI 1 path: a view, copied into the job.
        let status = unsafe { ((*(*c).host).bytes)(c, *a, &mut data, &mut len) };
        if status != OKK_OK { return status; }
        copy = unsafe { std::slice::from_raw_parts(data, len) }.to_vec();
        data = copy.as_ptr();
    }
    let job = Box::new(Job { probe, data, len, pin, copy, block: ptr::null_mut() });
    unsafe { *out = Box::into_raw(job).cast() };
    OKK_OK
}
unsafe extern "C" fn execute(p: *mut c_void, cancel: *const okk_cancel) {
    let job = unsafe { &mut *p.cast::<Job>() };
    job.probe.pin.store(job.pin as usize, Ordering::SeqCst);
    job.probe.executing.store(true, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !job.probe.leave.load(Ordering::SeqCst) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(1));
    }
    let _ = cancel;
    // SAFETY: the pin (or the job's copy) keeps the bytes.
    let bytes = unsafe { std::slice::from_raw_parts(job.data, job.len) };
    *job.probe.sum.lock().unwrap() = Some(sum(bytes));
    // The result: a host block written here, off the VM thread, or (small) a copy in complete.
    let extras = crate::ext::extras();
    let (mut data, mut block) = (ptr::null_mut(), ptr::null_mut());
    let status = unsafe { extras.bytes_alloc.unwrap()(job.len, &mut data, &mut block) };
    job.probe.allocated.store(status, Ordering::SeqCst);
    if status == OKK_OK {
        unsafe { ptr::copy_nonoverlapping(job.data, data, job.len) };
        job.block = block;
    }
}
unsafe extern "C" fn complete(c: *mut okk_call, p: *mut c_void, out: *mut okk_slot) -> u32 {
    let job = unsafe { &mut *p.cast::<Job>() };
    if !job.block.is_null() {
        let block = std::mem::replace(&mut job.block, ptr::null_mut());
        return unsafe { crate::ext::extras().bytes_finish.unwrap()(c, block, job.len, out) };
    }
    unsafe { ((*(*c).host).bytes_new)(c, job.data, job.len, out) }
}
unsafe extern "C" fn drop_job(p: *mut c_void) {
    let job = unsafe { Box::from_raw(p.cast::<Job>()) };
    let extras = crate::ext::extras();
    if !job.block.is_null() { unsafe { extras.bytes_discard.unwrap()(job.block) }; }
    if !job.pin.is_null() { unsafe { extras.bytes_release.unwrap()(job.pin) }; }
    job.probe.dropped.fetch_add(1, Ordering::SeqCst);
    drop(job.copy);
}
static CALLBACKS: okk_async = okk_async { prepare, execute, complete, drop: drop_job };

fn runtime() -> Box<Runtime> {
    let p = okkama_sparrow::assemble(r#"sparrow 20
module "bytes_ext" "1"
type t0 byte
type t1 array t0
function f0 "keep" async native "bytes_ext@0::keep/1" {
 registers [t1]
 params [r0]
 result t1
}
"#).unwrap();
    let exports = Box::leak(Box::new([okk_export { symbol: c"bytes_ext@0::keep/1".as_ptr(), signature: c"async (@byte) -> @byte".as_ptr(),
        params: c"value".as_ptr(), sync: None, r#async: &CALLBACKS }]));
    let descriptor = Box::leak(Box::new(okk_extension {
        abi: OKKAMA_EXT_ABI, size: std::mem::size_of::<okk_extension>() as u32, name: c"bytes_ext".as_ptr(),
        exports: exports.as_ptr(), export_count: 1, states: ptr::null(), state_count: 0,
    }));
    let limits = Limits { extensions: vec![unsafe { Extension::from_static(descriptor).unwrap() }], ..Default::default() };
    Box::new(Runtime::with_limits(Loaded::new(p), limits).unwrap())
}
fn start_job(r: &mut Runtime, data: &[u8]) -> (NativeKey, u64) {
    let key = NativeKey::Extension(r.external[0].clone().unwrap());
    let value = r.heap.allocate_bytes(data);
    let Start::Pending(id) = start(r, key.clone(), &[value]) else { panic!("pending job"); };
    (key, id)
}
fn finish(r: &mut Runtime, key: NativeKey, id: u64) -> Start {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = poll(r, key.clone(), id, Waker::noop()) { return result; }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn large() -> usize { (4 << 20) + 5 }

/// A large argument is read in execute through the retained view and the result is a block written there: both
/// cross without a copy, and the result is the argument's bytes. The pin is a root while the job runs (collections
/// meanwhile, with nothing else reaching the argument) and is gone after the job.
#[test]
fn ext_bytes_a_large_argument_and_result_cross_without_a_copy() {
    let data = pattern(large());
    let p = install(Probe { expected: sum(&data), ..Default::default() });
    let mut r = runtime();
    let (key, id) = start_job(&mut r, &data);
    wait_for(|| p.executing.load(Ordering::SeqCst));
    assert_eq!(p.retained.load(Ordering::SeqCst), OKK_OK);
    assert_eq!((r.heap.pins(), r.heap.stats().pinned_bytes), (1, data.len()));
    for _ in 0..3 { r.heap.collect(|_| {}); }
    assert_eq!(r.heap.stats().pinned_bytes, data.len(), "still pinned after collections");
    p.leave.store(true, Ordering::SeqCst);
    let Start::Done(result) = finish(&mut r, key, id) else { panic!("a result"); };
    assert_eq!(*p.sum.lock().unwrap(), Some(p.expected), "execute read the argument's bytes");
    assert_eq!(p.allocated.load(Ordering::SeqCst), OKK_OK);
    assert_eq!(r.heap.bytes(result), &data[..]);
    assert_eq!(p.dropped.load(Ordering::SeqCst), 1);
    r.heap.collect(|_| {});
    assert_eq!((r.heap.pins(), r.heap.stats().pinned_bytes), (0, 0), "released at the job's drop, unrooted at the next collection");
}

/// A small value takes the copy path both ways: the view is copied into the job and the result goes through
/// `bytes_new`.
#[test]
fn ext_bytes_a_small_value_is_copied_as_before() {
    let data = pattern(100);
    let p = install(Probe { leave: AtomicBool::new(true), expected: sum(&data), ..Default::default() });
    let mut r = runtime();
    let (key, id) = start_job(&mut r, &data);
    let Start::Done(result) = finish(&mut r, key, id) else { panic!("a result"); };
    assert_eq!((p.retained.load(Ordering::SeqCst), p.allocated.load(Ordering::SeqCst)), (OKK_UNSUPPORTED, OKK_UNSUPPORTED));
    assert_eq!(r.heap.bytes(result), &data[..]);
    assert_eq!(r.heap.pins(), 0);
}

/// The runtime dropped while execute still reads a pinned argument: the heap hands the array's block to the pin
/// before it goes, execute reads the right bytes after the runtime is gone, and the job's release frees the block.
#[test]
fn ext_bytes_the_runtime_dropped_while_execute_reads_a_pin() {
    let data = pattern(large());
    let p = install(Probe { expected: sum(&data), ..Default::default() });
    let mut r = runtime();
    start_job(&mut r, &data);
    wait_for(|| p.executing.load(Ordering::SeqCst));
    let pin = p.pin.load(Ordering::SeqCst);
    assert_ne!(pin, 0);
    let worker = p.clone();
    let release = std::thread::spawn(move || {
        // SAFETY: the job holds the pin until its drop, which waits for this execute to return.
        let pin = unsafe { &*(pin as *const crate::heap::BytePin) };
        wait_for(|| pin.owns_block());
        worker.leave.store(true, Ordering::SeqCst);
    });
    drop(r);
    release.join().unwrap();
    wait_for(|| p.dropped.load(Ordering::SeqCst) == 1);
    assert_eq!(*p.sum.lock().unwrap(), Some(p.expected), "execute read the bytes after the runtime was dropped");
}
