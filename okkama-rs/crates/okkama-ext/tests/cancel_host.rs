// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1289: on a host that offers the extras' `cancel_watch` (revision 1), `Cancel`'s `on_cancel`, `fd` and `wait` are
//! told by the host and the extension starts no watcher thread; when the host cannot notify a call
//! (`OKK_UNSUPPORTED`), the SDK falls back to its watcher. A stand-in host plays the table: it keeps each call's
//! registration and tells it under its own lock, as the real host does. Its own process, so its own attach state.
use okkama_ext::{__private, extension, Cancel};
use okkama_ext_abi::{okk_cancel, okk_extras, okk_notify, OKK_EXTRAS_REVISION, OKK_OK, OKK_UNSUPPORTED};
use std::{collections::BTreeMap, ffi::c_void, future::Future, pin::pin, sync::{atomic::{AtomicBool, AtomicU32, AtomicUsize,
    Ordering}, mpsc, Arc, Mutex}, task::{Context, Poll, Wake, Waker}, thread, time::{Duration, Instant}};

extension!("cancel/host", [], states: []);

#[repr(C)]
struct Flag { header: okk_cancel, set: AtomicU32 }
unsafe extern "C" fn flag(raw: *const okk_cancel) -> u32 { unsafe { &*raw.cast::<Flag>() }.set.load(Ordering::SeqCst) }
impl Flag {
    fn new() -> Self { Self { header: okk_cancel { cancelled: flag }, set: AtomicU32::new(0) } }
    fn cancel(&self) -> Cancel { unsafe { __private::cancel(&self.header) } }
    /// The host's side of a request: the flag, then the registration told under the host's lock.
    fn request(&self) {
        self.set.store(1, Ordering::SeqCst);
        let mut host = HOST.lock().unwrap();
        if let Some((notify, data)) = host.remove(&(&self.header as *const okk_cancel as usize)) {
            unsafe { notify(data as *mut c_void) };
        }
    }
    fn watched(&self) -> bool { HOST.lock().unwrap().contains_key(&(&self.header as *const okk_cancel as usize)) }
}

/// Registrations by call: (notify, data).
static HOST: Mutex<BTreeMap<usize, (okk_notify, usize)>> = Mutex::new(BTreeMap::new());
static UNSUPPORTED: AtomicBool = AtomicBool::new(false);
static WATCHES: AtomicUsize = AtomicUsize::new(0);
static UNWATCHES: AtomicUsize = AtomicUsize::new(0);
unsafe extern "C" fn watch(raw: *const okk_cancel, notify: Option<okk_notify>, data: *mut c_void) -> u32 {
    if UNSUPPORTED.load(Ordering::SeqCst) { return OKK_UNSUPPORTED; }
    WATCHES.fetch_add(1, Ordering::SeqCst);
    let mut host = HOST.lock().unwrap();
    if unsafe { ((*raw).cancelled)(raw) } != 0 { unsafe { notify.unwrap()(data) }; return OKK_OK; }
    host.insert(raw as usize, (notify.unwrap(), data as usize));
    OKK_OK
}
unsafe extern "C" fn unwatch(raw: *const okk_cancel) {
    UNWATCHES.fetch_add(1, Ordering::SeqCst);
    HOST.lock().unwrap().remove(&(raw as usize));
}
static TABLE: okk_extras = okk_extras {
    size: size_of::<okk_extras>() as u32, revision: OKK_EXTRAS_REVISION, cancel_watch: Some(watch), cancel_unwatch: Some(unwatch),
    // Later entries: null, not offered.
    ..unsafe { std::mem::zeroed() }
};

struct Unpark(thread::Thread, AtomicBool);
impl Wake for Unpark { fn wake(self: Arc<Self>) { self.1.store(true, Ordering::SeqCst); self.0.unpark(); } }
fn block_on<F: Future>(future: F, limit: Duration) -> Option<F::Output> {
    let waker = Waker::from(Arc::new(Unpark(thread::current(), AtomicBool::new(false))));
    let mut future = pin!(future);
    let end = Instant::now() + limit;
    loop {
        if let Poll::Ready(v) = future.as_mut().poll(&mut Context::from_waker(&waker)) { return Some(v); }
        if Instant::now() >= end { return None; }
        thread::park_timeout(end - Instant::now());
    }
}

/// One test, in order: the attach state and the counters are the process's.
#[test]
fn a_host_with_cancel_watch_tells_the_call_and_no_watcher_thread_starts() {
    assert_eq!(unsafe { okkama_extension_attach(&TABLE) }, OKK_OK);

    // on_cancel: told by the host, on the requesting thread, at once; the guard unwatches.
    let flag = Flag::new();
    let cancel = flag.cancel();
    let (sender, receiver) = mpsc::channel();
    let guard = cancel.on_cancel(move || sender.send(thread::current().id()).unwrap());
    assert!(flag.watched());
    let requester = thread::scope(|s| s.spawn(|| { flag.request(); thread::current().id() }).join().unwrap());
    assert_eq!(receiver.try_recv(), Ok(requester), "told inside the request");
    drop(guard);
    drop(cancel);
    // Dropped before the request: unwatched, never told.
    let flag = Flag::new();
    let cancel = flag.cancel();
    let runs = Arc::new(AtomicUsize::new(0));
    let counter = runs.clone();
    drop(cancel.on_cancel(move || { counter.fetch_add(1, Ordering::SeqCst); }));
    assert!(!flag.watched());
    flag.request();
    assert_eq!(runs.load(Ordering::SeqCst), 0);
    drop(cancel);
    // A leaked guard: the call's end unwatches before execute would return.
    let flag = Flag::new();
    let cancel = flag.cancel();
    std::mem::forget(cancel.on_cancel(|| {}));
    assert!(flag.watched());
    drop(cancel);
    assert!(!flag.watched());

    // The descriptor and the future, told by the host.
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        #[repr(C)]
        struct PollFd { fd: i32, events: i16, revents: i16 }
        unsafe extern "C" { fn poll(fds: *mut PollFd, count: u64, timeout_ms: i32) -> i32; }
        let flag = Flag::new();
        let cancel = flag.cancel();
        let fd = cancel.fd().unwrap();
        let mut entry = PollFd { fd: fd.as_raw_fd(), events: 1, revents: 0 };
        assert_eq!(unsafe { poll(&mut entry, 1, 0) }, 0);
        flag.request();
        assert_eq!(unsafe { poll(&mut entry, 1, 0) }, 1, "readable as the request returns");
    }
    let flag = Flag::new();
    let cancel = flag.cancel();
    thread::scope(|s| {
        s.spawn(|| { while !flag.watched() { thread::yield_now(); } flag.request(); });
        assert_eq!(block_on(cancel.wait(), Duration::from_secs(5)), Some(()));
    });
    drop(cancel);

    // Many calls at once, and none started a thread or polled.
    let flags: Vec<Flag> = (0..64).map(|_| Flag::new()).collect();
    let told = Arc::new(AtomicUsize::new(0));
    let cancels: Vec<Cancel> = flags.iter().map(Flag::cancel).collect();
    let guards: Vec<_> = cancels.iter().map(|c| {
        let told = told.clone();
        c.on_cancel(move || { told.fetch_add(1, Ordering::SeqCst); })
    }).collect();
    thread::scope(|s| for chunk in flags.chunks(16) { s.spawn(move || for flag in chunk { flag.request(); }); });
    drop(guards);
    drop(cancels);
    assert_eq!(told.load(Ordering::SeqCst), 64);
    assert_eq!((__private::watcher_threads(), __private::watcher_ticks(), __private::watcher_registered()), (0, 0, 0),
        "no watcher thread on a host that notifies");
    assert_eq!(UNWATCHES.load(Ordering::SeqCst), WATCHES.load(Ordering::SeqCst), "every registration ended");
    assert!(__private::host_watches() >= 68);

    // The host cannot notify this call: the SDK's watcher takes over.
    UNSUPPORTED.store(true, Ordering::SeqCst);
    let flag = Flag::new();
    let cancel = flag.cancel();
    let (sender, receiver) = mpsc::channel();
    let _guard = cancel.on_cancel(move || sender.send(()).unwrap());
    assert_eq!(__private::watcher_threads(), 1);
    flag.set.store(1, Ordering::SeqCst);
    receiver.recv_timeout(Duration::from_secs(5)).expect("told by the watcher");
}
