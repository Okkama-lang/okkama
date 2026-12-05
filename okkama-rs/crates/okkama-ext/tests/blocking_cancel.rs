// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1257: a `#[native(blocking)]` function that takes `cancel: &Cancel` last sees the host's `okk_cancel` flag turn
//! true while it runs. A stand-in host flag drives the shims through the descriptor (integer arguments need no host
//! table); the exported signature leaves the parameter out.
use okkama_ext::{extension, native, Cancel};
use okkama_ext_abi::{okk_call, okk_cancel, okk_export, okk_slot, OKK_INT, OKK_OK};
use std::{ffi::{c_void, CStr}, ptr, sync::atomic::{AtomicU32, Ordering}, thread, time::{Duration, Instant}};

/// Polls until the host asks it to stop or `limit_ms` pass: 1 when asked, 0 at the limit.
#[native(blocking)]
fn wait_for_cancel(limit_ms: i64, cancel: &Cancel) -> i64 {
    let end = Instant::now() + Duration::from_millis(limit_ms as u64);
    while Instant::now() < end {
        if cancel.requested() { return 1; }
        thread::sleep(Duration::from_millis(1));
    }
    0
}

/// `Cancel` is `Sync`: scoped helper threads may poll it, joined before the function returns.
#[native(blocking)]
fn scoped_wait(limit_ms: i64, cancel: &Cancel) -> i64 {
    thread::scope(|scope| scope.spawn(|| wait_for_cancel(limit_ms, cancel)).join().unwrap())
}

extension!("cancel/native", [wait_for_cancel, scoped_wait], states: []);

#[repr(C)]
struct Flag { header: okk_cancel, set: AtomicU32 }
unsafe extern "C" fn flag(raw: *const okk_cancel) -> u32 { unsafe { (*raw.cast::<Flag>()).set.load(Ordering::SeqCst) } }

fn export(name: &str) -> &'static okk_export {
    __OKK_EXPORTS.iter().find(|e| unsafe { CStr::from_ptr(e.symbol) }.to_str().unwrap().contains(&format!("::{name}/"))).unwrap()
}

/// prepare → execute on its own thread (cancelled after `cancel_after` if given) → complete → drop.
fn run(name: &str, limit_ms: i64, cancel_after: Option<Duration>) -> (i64, Duration) {
    let shims = unsafe { &*export(name).r#async };
    let mut call = okk_call { host: ptr::null() };
    let argument = okk_slot { bits: limit_ms as u64, kind: OKK_INT };
    let mut job: *mut c_void = ptr::null_mut();
    assert_eq!(unsafe { (shims.prepare)(&mut call, &argument, &mut job) }, OKK_OK);
    let cancel = Flag { header: okk_cancel { cancelled: flag }, set: AtomicU32::new(0) };
    let started = Instant::now();
    let elapsed = thread::scope(|scope| {
        let (job, cancel_ptr, execute) = (job as usize, &cancel.header as *const okk_cancel as usize, shims.execute);
        let worker = scope.spawn(move || {
            unsafe { execute(job as *mut c_void, cancel_ptr as *const okk_cancel) };
            started.elapsed()
        });
        if let Some(after) = cancel_after {
            thread::sleep(after);
            cancel.set.store(1, Ordering::SeqCst);
        }
        worker.join().unwrap()
    });
    let mut out = okk_slot::default();
    assert_eq!(unsafe { (shims.complete)(&mut call, job, &mut out) }, OKK_OK);
    unsafe { (shims.drop)(job) };
    assert_eq!(out.kind, OKK_INT);
    (out.bits as i64, elapsed)
}

#[test]
fn a_blocking_function_sees_the_flag_turn_true() {
    for name in ["wait_for_cancel", "scoped_wait"] {
        let (seen, elapsed) = run(name, 10_000, Some(Duration::from_millis(30)));
        assert_eq!(seen, 1, "{name}");
        assert!(elapsed < Duration::from_secs(5), "{name} took {elapsed:?}");
        // Unset, the flag stays false for the whole call.
        assert_eq!(run(name, 40, None).0, 0, "{name}");
    }
}

#[test]
fn the_parameter_is_not_part_of_the_okkama_signature() {
    for name in ["wait_for_cancel", "scoped_wait"] {
        let export = export(name);
        assert_eq!(unsafe { CStr::from_ptr(export.signature) }.to_str().unwrap(), "async (int) -> int");
        assert_eq!(unsafe { CStr::from_ptr(export.params) }.to_str().unwrap(), "limit_ms");
        assert!(unsafe { CStr::from_ptr(export.symbol) }.to_str().unwrap().ends_with(&format!("::{name}/1")));
    }
}

#[test]
fn a_missing_flag_reads_as_not_requested() {
    let cancel = unsafe { okkama_ext::__private::cancel(ptr::null()) };
    assert!(!cancel.requested());
    fn sync<T: Sync>(_: &T) {}
    sync(&cancel);
}
