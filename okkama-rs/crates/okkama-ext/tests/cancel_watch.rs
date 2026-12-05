// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1289: the extension's one watcher thread turns the host's poll-only flag into a callback, a readable descriptor
//! and a future. A stand-in host flag counts its reads, so the tests also see when the watcher stops reading it.
use okkama_ext::{__private, extension, native, Cancel, CANCEL_TICK};
use okkama_ext_abi::{okk_call, okk_cancel, okk_export, okk_slot, OKK_INT, OKK_OK};
use std::{ffi::{c_void, CStr}, future::Future, pin::pin, ptr, sync::{atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering},
    mpsc, Arc, Barrier, Mutex}, task::{Context, Poll, Wake, Waker}, thread, time::{Duration, Instant}};

/// One test at a time: they share the watcher and assert on its counters.
static SERIAL: Mutex<()> = Mutex::new(());
fn serial() -> std::sync::MutexGuard<'static, ()> { SERIAL.lock().unwrap_or_else(|e| e.into_inner()) }

#[repr(C)]
struct Flag { header: okk_cancel, set: AtomicU32, reads: AtomicUsize }
unsafe extern "C" fn flag(raw: *const okk_cancel) -> u32 {
    let flag = unsafe { &*raw.cast::<Flag>() };
    flag.reads.fetch_add(1, Ordering::SeqCst);
    flag.set.load(Ordering::SeqCst)
}
impl Flag {
    fn new() -> Self { Self { header: okk_cancel { cancelled: flag }, set: AtomicU32::new(0), reads: AtomicUsize::new(0) } }
    /// The `Cancel` the shim would lend for one call over this flag.
    fn cancel(&self) -> Cancel { unsafe { __private::cancel(&self.header) } }
    fn request(&self) { self.set.store(1, Ordering::SeqCst); }
}
fn ticks(n: u32) -> Duration { CANCEL_TICK * n }

#[test]
fn a_callback_runs_once_after_the_request_and_never_after_its_guard() {
    let _serial = serial();
    let (flag, runs) = (Flag::new(), Arc::new(AtomicUsize::new(0)));
    let cancel = flag.cancel();
    let counter = runs.clone();
    let guard = cancel.on_cancel(move || { counter.fetch_add(1, Ordering::SeqCst); });
    thread::sleep(ticks(5));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    flag.request();
    let start = Instant::now();
    while runs.load(Ordering::SeqCst) == 0 { assert!(start.elapsed() < Duration::from_secs(2)); thread::yield_now(); }
    thread::sleep(ticks(5));
    assert_eq!(runs.load(Ordering::SeqCst), 1);
    drop(guard);
    // Dropped before the request: it never runs.
    let (flag, runs) = (Flag::new(), Arc::new(AtomicUsize::new(0)));
    let cancel = flag.cancel();
    let counter = runs.clone();
    drop(cancel.on_cancel(move || { counter.fetch_add(1, Ordering::SeqCst); }));
    flag.request();
    thread::sleep(ticks(5));
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    // Already requested: it runs at registration, on this thread.
    let here = thread::current().id();
    let (sender, receiver) = mpsc::channel();
    let _guard = cancel.on_cancel(move || sender.send(thread::current().id()).unwrap());
    assert_eq!(receiver.try_recv(), Ok(here));
}

#[test]
fn many_concurrent_calls_share_one_watcher_thread_that_sleeps_when_idle() {
    let _serial = serial();
    const CALLS: usize = 64;
    let flags: Vec<Flag> = (0..CALLS).map(|_| Flag::new()).collect();
    let fired = AtomicUsize::new(0);
    let registered = Barrier::new(CALLS + 1);
    thread::scope(|scope| {
        for flag in &flags {
            let (fired, registered) = (&fired, &registered);
            scope.spawn(move || {
                let cancel = flag.cancel();
                let (sender, receiver) = mpsc::channel();
                let _guard = cancel.on_cancel(move || sender.send(()).unwrap());
                registered.wait();
                receiver.recv_timeout(Duration::from_secs(5)).expect("notified");
                fired.fetch_add(1, Ordering::SeqCst);
            });
        }
        registered.wait();
        assert_eq!(__private::watcher_registered(), CALLS);
        for flag in &flags { flag.request(); }
    });
    assert_eq!(fired.load(Ordering::SeqCst), CALLS);
    assert_eq!(__private::watcher_threads(), 1);
    assert_eq!(__private::watcher_registered(), 0);
    // Nothing registered: no more polling.
    let before = __private::watcher_ticks();
    thread::sleep(ticks(10));
    assert!(__private::watcher_ticks() <= before + 1, "{} → {}", before, __private::watcher_ticks());
}

/// Leaks its guard on purpose: the call's end still deregisters it.
#[native(blocking)]
fn leaky(millis: i64, cancel: &Cancel) -> i64 {
    std::mem::forget(cancel.on_cancel(|| {}));
    thread::sleep(Duration::from_millis(millis as u64));
    __private::watcher_registered() as i64
}
extension!("cancel/watch", [leaky], states: []);

#[test]
fn the_watcher_stops_reading_a_flag_before_execute_returns() {
    let _serial = serial();
    let export: &okk_export = &__OKK_EXPORTS[0];
    assert_eq!(unsafe { CStr::from_ptr(export.signature) }.to_str().unwrap(), "async (int) -> int");
    let shims = unsafe { &*export.r#async };
    let mut call = okk_call { host: ptr::null() };
    let mut job: *mut c_void = ptr::null_mut();
    assert_eq!(unsafe { (shims.prepare)(&mut call, &okk_slot { bits: 20, kind: OKK_INT }, &mut job) }, OKK_OK);
    let flag = Flag::new();
    unsafe { (shims.execute)(job, &flag.header) };
    // While it ran the watcher polled the flag; it reads it no more once execute returned.
    let reads = flag.reads.load(Ordering::SeqCst);
    assert!(reads >= 2, "{reads}");
    assert_eq!(__private::watcher_registered(), 0);
    thread::sleep(ticks(10));
    assert_eq!(flag.reads.load(Ordering::SeqCst), reads);
    let mut out = okk_slot::default();
    assert_eq!(unsafe { (shims.complete)(&mut call, job, &mut out) }, OKK_OK);
    unsafe { (shims.drop)(job) };
    assert_eq!(out.bits, 1, "registered during the call");
}

#[cfg(unix)]
#[test]
fn the_descriptor_becomes_readable_on_the_request() {
    use std::os::fd::AsRawFd;
    #[repr(C)]
    struct PollFd { fd: i32, events: i16, revents: i16 }
    unsafe extern "C" { fn poll(fds: *mut PollFd, count: u64, timeout_ms: i32) -> i32; }
    let readable = |fd: i32, timeout_ms: i32| {
        let mut entry = PollFd { fd, events: 1, revents: 0 };
        unsafe { poll(&mut entry, 1, timeout_ms) == 1 && entry.revents & 1 != 0 }
    };
    let _serial = serial();
    let flag = Flag::new();
    let cancel = flag.cancel();
    let fd = cancel.fd().unwrap();
    assert!(!readable(fd.as_raw_fd(), 20));
    flag.request();
    let start = Instant::now();
    assert!(readable(fd.as_raw_fd(), 2000));
    assert!(start.elapsed() < Duration::from_secs(1));
    drop(fd);
    assert_eq!(__private::watcher_registered(), 0);
}

struct Unpark(thread::Thread, AtomicBool);
impl Wake for Unpark { fn wake(self: Arc<Self>) { self.1.store(true, Ordering::SeqCst); self.0.unpark(); } }
/// A minimal executor: the future needs no particular runtime.
fn block_on<F: Future>(future: F, limit: Duration) -> Option<F::Output> {
    let unpark = Arc::new(Unpark(thread::current(), AtomicBool::new(false)));
    let waker = Waker::from(unpark.clone());
    let mut future = pin!(future);
    let end = Instant::now() + limit;
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut Context::from_waker(&waker)) { return Some(v); }
        if Instant::now() >= end { return None; }
        thread::park_timeout(end - Instant::now());
    }
}

#[test]
fn the_future_resolves_on_the_request_and_is_woken_by_the_watcher() {
    let _serial = serial();
    let flag = Flag::new();
    let cancel = flag.cancel();
    assert_eq!(block_on(cancel.wait(), ticks(5)), None);
    assert_eq!(__private::watcher_registered(), 0, "a dropped wait deregisters");
    thread::scope(|scope| {
        scope.spawn(|| { thread::sleep(ticks(5)); flag.request(); });
        let start = Instant::now();
        assert_eq!(block_on(cancel.wait(), Duration::from_secs(2)), Some(()));
        assert!(start.elapsed() >= ticks(4));
    });
    // Racing the call's own work: whichever finishes first.
    let work = async { 7 };
    let either = async { let mut w = pin!(cancel.wait()); let mut v = pin!(work);
        std::future::poll_fn(move |cx| match v.as_mut().poll(cx) { Poll::Ready(v) => Poll::Ready(Some(v)),
            Poll::Pending => w.as_mut().poll(cx).map(|()| None) }).await };
    assert_eq!(block_on(either, Duration::from_secs(1)), Some(Some(7)));
}

/// Measurements for the report: notification latency and the cost of a registration. Run with `--ignored`.
#[test]
#[ignore]
fn measure_latency_and_registration_cost() {
    let _serial = serial();
    let mut latencies = Vec::new();
    for _ in 0..50 {
        let flag = Flag::new();
        let cancel = flag.cancel();
        let (sender, receiver) = mpsc::channel();
        let _guard = cancel.on_cancel(move || sender.send(Instant::now()).unwrap());
        thread::sleep(Duration::from_micros(500 + (latencies.len() as u64 * 37) % 1500));
        let set = Instant::now();
        flag.request();
        latencies.push(receiver.recv().unwrap() - set);
    }
    latencies.sort();
    let (n, flag) = (100_000u32, Flag::new());
    let start = Instant::now();
    for _ in 0..n { let cancel = flag.cancel(); drop(cancel.on_cancel(|| {})); }
    let guard_cost = start.elapsed() / n;
    let start = Instant::now();
    for _ in 0..n { let cancel = flag.cancel(); drop(cancel); }
    let bare_cost = start.elapsed() / n;
    eprintln!("tick {:?}; latency min {:?} median {:?} p95 {:?} max {:?}; per call: register+deregister {:?}, unused Cancel {:?}",
        CANCEL_TICK, latencies[0], latencies[25], latencies[47], latencies[49], guard_cost, bare_cost);
}
