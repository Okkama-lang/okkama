//! Only the owned job and atomic cancellation state cross the pool boundary.
use super::*;
use std::{cell::RefCell, future::Future, rc::Rc, sync::{Arc, Mutex, MutexGuard, atomic::AtomicBool}};

struct Job {
    pointer: *mut c_void,
    callbacks: &'static okk_async,
}
// Registration promises that jobs can move between the VM and pool threads.
unsafe impl Send for Job {}
impl Drop for Job {
    fn drop(&mut self) { unsafe { (self.callbacks.drop)(self.pointer); } }
}
impl Job {
    fn execute(self, cancellation: &Arc<Cancellation>) -> Self {
        unsafe { (self.callbacks.execute)(self.pointer, Arc::as_ptr(cancellation).cast()); }
        // The extension unwatches before execute returns (okkama_ext.h); whatever it left is dropped here, so its
        // `data` is never used after the call.
        cancellation.end();
        self
    }
}

#[repr(C)]
struct Cancellation {
    public: okk_cancel,
    requested: AtomicBool,
    interrupted: Option<Arc<AtomicBool>>,
    symbol: &'static str,
    /// #1289: the call's `cancel_watch` registration. `notify` runs only under this lock, so `cancel_unwatch`, which
    /// takes it, cannot return while it runs.
    listener: Mutex<Listener>,
}
#[derive(Default)]
struct Listener {
    notify: Option<(okk_notify, usize)>,
    /// Told (or requested before any registration): a later `cancel_watch` is told at once.
    fired: bool,
    /// Listed with the interruption ticker.
    ticking: bool,
}
unsafe extern "C" fn cancelled(public: *const okk_cancel) -> u32 {
    let state = unsafe { &*public.cast::<Cancellation>() };
    u32::from(state.is_requested())
}
impl Cancellation {
    fn is_requested(&self) -> bool {
        if self.interrupted.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed)) {
            self.requested.store(true, Ordering::Relaxed);
        }
        self.requested.load(Ordering::Relaxed)
    }
    fn lock(&self) -> MutexGuard<'_, Listener> { self.listener.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Task cancellation, a limit or teardown, on the VM thread: set the flag and tell the listener at once.
    fn request(&self) {
        self.requested.store(true, Ordering::Relaxed);
        self.fire();
    }
    /// Tells the listener once, under the lock.
    fn fire(&self) {
        let mut listener = self.lock();
        if listener.fired { return; }
        listener.fired = true;
        if listener.ticking { listener.ticking = false; ticker::remove(self); }
        if let Some((notify, data)) = listener.notify.take() { self.tell(notify, data); }
    }
    fn tell(&self, notify: okk_notify, data: usize) {
        static TRACE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        let started = TRACE.on().then(std::time::Instant::now);
        let outer = TELLING.replace(true);
        unsafe { notify(data as *mut c_void) };
        TELLING.set(outer);
        if let Some(started) = started {
            let elapsed = started.elapsed();
            if elapsed > std::time::Duration::from_millis(1) {
                okkama_devtrace::event!("runtime", "slow extension callback", symbol = self.symbol, micros = elapsed.as_micros(),
                    callback = "cancel notify");
            }
        }
    }
    /// execute returned: no registration outlives it.
    fn end(&self) {
        let mut listener = self.lock();
        listener.notify = None;
        if listener.ticking { listener.ticking = false; ticker::remove(self); }
    }
}

thread_local! {
    /// This thread runs a `notify`, under a registration's lock: `cancel_watch` and `cancel_unwatch` from it would
    /// hang on that lock (on the VM thread, for a task cancellation). The contract forbids them; the host refuses
    /// them instead of hanging.
    static TELLING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `okk_extras.cancel_watch` (#1289, revision 1).
pub(super) unsafe extern "C" fn cancel_watch(public: *const okk_cancel, notify: Option<okk_notify>, data: *mut c_void) -> u32 {
    let Some(notify) = notify else { return OKK_RANGE };
    if public.is_null() || TELLING.get() { return OKK_RANGE; }
    // The host lent this pointer as `Arc::as_ptr` of the call's cancellation (`Job::execute`), which stays alive while
    // execute runs: a counted reference to it can be made for the ticker.
    let state = unsafe { &*public.cast::<Cancellation>() };
    let mut listener = state.lock();
    if listener.fired || state.is_requested() {
        listener.fired = true;
        listener.notify = None;
        if listener.ticking { listener.ticking = false; ticker::remove(state); }
        state.tell(notify, data as usize);
        return OKK_OK;
    }
    listener.notify = Some((notify, data as usize));
    if state.interrupted.is_some() && !listener.ticking {
        let counted = unsafe { Arc::increment_strong_count(public.cast::<Cancellation>()); Arc::from_raw(public.cast::<Cancellation>()) };
        if !ticker::add(counted) {
            listener.notify = None;
            return OKK_UNSUPPORTED;
        }
        listener.ticking = true;
    }
    OKK_OK
}

/// `okk_extras.cancel_unwatch` (#1289, revision 1).
pub(super) unsafe extern "C" fn cancel_unwatch(public: *const okk_cancel) {
    if public.is_null() || TELLING.get() { return; }
    let state = unsafe { &*public.cast::<Cancellation>() };
    let mut listener = state.lock();
    listener.notify = None;
    if listener.ticking { listener.ticking = false; ticker::remove(state); }
}

/// A run interruption (`--timeout`, an embedding's interrupt flag) has no setter the host could hook: one thread for
/// the process reads the flags of the watched calls every `TICK` and tells them, and only while there are such calls;
/// with none it sleeps on a condition variable (#1289). Lock order: a call's listener, then the ticker; the ticker
/// thread never holds both.
mod ticker {
    use super::Cancellation;
    use std::sync::{Arc, Condvar, Mutex, MutexGuard, atomic::{AtomicU64, Ordering}};

    pub(super) const TICK: std::time::Duration = std::time::Duration::from_millis(2);
    struct State { watched: Vec<Arc<Cancellation>>, running: bool }
    static STATE: Mutex<State> = Mutex::new(State { watched: Vec::new(), running: false });
    static WAKE: Condvar = Condvar::new();
    static THREADS: AtomicU64 = AtomicU64::new(0);
    static TICKS: AtomicU64 = AtomicU64::new(0);

    fn state() -> MutexGuard<'static, State> { STATE.lock().unwrap_or_else(|e| e.into_inner()) }
    /// False when the thread cannot start: the call then polls as before.
    pub(super) fn add(call: Arc<Cancellation>) -> bool {
        let mut state = state();
        if !state.running {
            if std::thread::Builder::new().name("sparrow-ext-cancel".into()).spawn(run).is_err() { return false; }
            state.running = true;
            THREADS.fetch_add(1, Ordering::Relaxed);
            okkama_devtrace::event!("runtime", "extension cancel ticker");
        }
        state.watched.push(call);
        WAKE.notify_one();
        true
    }
    pub(super) fn remove(call: &Cancellation) {
        let removed: Vec<_> = {
            let mut state = state();
            let (gone, kept) = std::mem::take(&mut state.watched).into_iter().partition(|c| std::ptr::eq(&**c, call));
            state.watched = kept;
            gone
        };
        // The last reference may be this one; it drops outside the ticker's lock.
        drop(removed);
    }
    fn run() {
        loop {
            let watched = {
                let mut state = state();
                while state.watched.is_empty() { state = WAKE.wait(state).unwrap_or_else(|e| e.into_inner()); }
                state.watched.clone()
            };
            TICKS.fetch_add(1, Ordering::Relaxed);
            for call in &watched {
                if call.interrupted.as_ref().is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                    call.requested.store(true, Ordering::Relaxed);
                    call.fire();
                }
            }
            drop(watched);
            std::thread::sleep(TICK);
        }
    }
    /// (threads started, rounds of reading, calls watched now), for tests.
    #[cfg(test)]
    pub(crate) fn counts() -> (u64, u64, usize) {
        (THREADS.load(Ordering::Relaxed), TICKS.load(Ordering::Relaxed), state().watched.len())
    }
}

struct Pending {
    task: RefCell<Option<tokio::task::JoinHandle<Job>>>,
    cancellation: Arc<Cancellation>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        // Detaching the join handle leaves the job owned by execute, even at teardown.
        self.cancellation.request();
    }
}
impl Pending {
    async fn finish(&self) -> Result<Option<Job>, NativeFailure> {
        std::future::poll_fn(|cx| {
            let mut task = self.task.borrow_mut();
            let Some(handle) = task.as_mut() else { return std::task::Poll::Ready(Ok(None)); };
            let result = std::pin::Pin::new(handle).poll(cx);
            if result.is_ready() { task.take(); }
            result.map(|result| result.map(Some))
        }).await
            .map_err(|_| NativeFailure { domain: "core.runtime".into(), operation: "extension execute".into(),
                code: "unexpected".into(), message: "Native extension worker failed".into() })
    }
}

struct Completed {
    job: Job,
    binding: Rc<Binding>,
}
impl super::super::native_io::Output for Completed {
    fn publish(self: Box<Self>, host: &mut Heap) -> Result<Slot, Refusal> {
        let (word, _) = invoke(host, &self.binding, &[], true, |c, _, out| unsafe {
            (self.job.callbacks.complete)(c, self.job.pointer, out)
        })?;
        Ok(host.slot(word, &self.binding.result))
    }
}

pub(super) fn start(host: &mut Heap, binding: Rc<Binding>, arguments: &[Word]) -> Result<Slot, Refusal> {
    let Callback::Async(callbacks) = binding.callback else { return Err(fault(&binding, "sync callback used asynchronously")); };
    let mut job = None;
    invoke(host, &binding, arguments, false, |c, args, _| {
        let mut pointer = std::ptr::null_mut();
        let status = unsafe { (callbacks.prepare)(c, args, &mut pointer) };
        // OK transfers ownership even if an ignored host fault later rejects the call.
        if status == OKK_OK { job = Some(Job { pointer, callbacks }); }
        status
    })?;
    let job = job.expect("successful prepare");
    let cancellation = Arc::new(Cancellation {
        public: okk_cancel { cancelled }, requested: AtomicBool::new(false),
        interrupted: unsafe { (*host.rt).limits.interrupt.clone() }, symbol: binding.symbol,
        listener: Mutex::default(),
    });
    let worker_cancel = cancellation.clone();
    let pending = Rc::new(Pending {
        task: RefCell::new(Some(tokio::task::spawn_blocking(move || job.execute(&worker_cancel)))), cancellation,
    });
    let cleanup = pending.clone();
    host.native_io_threaded(async move {
        let job = pending.finish().await?.expect("unpublished extension job");
        Ok(Completed { job, binding })
    }, Some(Box::new(move || {
        cleanup.cancellation.request();
        Box::pin(async move { drop(cleanup.finish().await?); Ok(()) })
    }))).map_err(Into::into)
}

/// The ticker is the process's: tests that count it or use it run one at a time.
#[cfg(test)]
pub(crate) static TICKER_SERIAL: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod watch_tests {
    //! #1289: the cancellation entries on a call's state, without a runtime.
    use super::*;
    use std::{sync::atomic::AtomicUsize, thread::{self, ThreadId}, time::{Duration, Instant}};

    use super::TICKER_SERIAL as SERIAL;
    fn call(interrupted: Option<Arc<AtomicBool>>) -> Arc<Cancellation> {
        Arc::new(Cancellation { public: okk_cancel { cancelled }, requested: AtomicBool::new(false), interrupted,
            symbol: "watch@0::test/0", listener: Mutex::default() })
    }
    fn raw(call: &Arc<Cancellation>) -> *const okk_cancel { Arc::as_ptr(call).cast() }
    #[derive(Default)]
    struct Told { count: AtomicUsize, on: Mutex<Option<ThreadId>>, unwatched: AtomicBool, after_unwatch: AtomicBool, slow: bool }
    unsafe extern "C" fn notify(data: *mut c_void) {
        let told = unsafe { &*data.cast::<Told>() };
        if told.slow { let start = Instant::now(); while start.elapsed() < Duration::from_micros(50) { std::hint::spin_loop(); } }
        if told.unwatched.load(Ordering::SeqCst) { told.after_unwatch.store(true, Ordering::SeqCst); }
        *told.on.lock().unwrap() = Some(thread::current().id());
        told.count.fetch_add(1, Ordering::SeqCst);
    }
    fn watch(call: &Arc<Cancellation>, told: &Told) -> u32 {
        unsafe { cancel_watch(raw(call), Some(notify), std::ptr::from_ref(told).cast_mut().cast()) }
    }
    fn wait(test: impl Fn() -> bool) -> Duration {
        let start = Instant::now();
        while !test() { assert!(start.elapsed() < Duration::from_secs(5), "never told"); thread::yield_now(); }
        start.elapsed()
    }

    #[test]
    fn a_requested_call_is_told_inside_watch() {
        let (requested, told) = (call(None), Told::default());
        requested.request();
        assert_eq!(watch(&requested, &told), OKK_OK);
        assert_eq!(told.count.load(Ordering::SeqCst), 1);
        assert_eq!(*told.on.lock().unwrap(), Some(thread::current().id()));
        // A run interrupted before the registration: the flag is read there too.
        let (flag, told) = (Arc::new(AtomicBool::new(true)), Told::default());
        assert_eq!(watch(&call(Some(flag)), &told), OKK_OK);
        assert_eq!(told.count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_later_request_tells_once_on_the_requesting_thread() {
        let (state, told) = (call(None), Told::default());
        assert_eq!(watch(&state, &told), OKK_OK);
        assert_eq!(told.count.load(Ordering::SeqCst), 0);
        let requester = thread::scope(|s| s.spawn(|| { state.request(); state.request(); thread::current().id() }).join().unwrap());
        assert_eq!(told.count.load(Ordering::SeqCst), 1);
        assert_eq!(*told.on.lock().unwrap(), Some(requester));
        // Once told, a new registration is told at once.
        assert_eq!(watch(&state, &told), OKK_OK);
        assert_eq!(told.count.load(Ordering::SeqCst), 2);
        unsafe { cancel_unwatch(raw(&state)) };
    }

    #[test]
    fn unwatch_end_and_a_second_watch_take_the_registration_back() {
        let (state, first, second) = (call(None), Told::default(), Told::default());
        assert_eq!(watch(&state, &first), OKK_OK);
        assert_eq!(watch(&state, &second), OKK_OK, "a second registration replaces the first");
        unsafe { cancel_unwatch(raw(&state)) };
        state.request();
        assert_eq!((first.count.load(Ordering::SeqCst), second.count.load(Ordering::SeqCst)), (0, 0));
        // execute returned with a registration left: the host drops it.
        let (state, told) = (call(None), Told::default());
        assert_eq!(watch(&state, &told), OKK_OK);
        state.end();
        state.request();
        assert_eq!(told.count.load(Ordering::SeqCst), 0);
        assert_eq!(unsafe { cancel_watch(raw(&state), None, std::ptr::null_mut()) }, OKK_RANGE);
        assert_eq!(unsafe { cancel_watch(std::ptr::null(), Some(notify), std::ptr::null_mut()) }, OKK_RANGE);
    }

    /// A `notify` that calls `cancel_watch` or `cancel_unwatch` (which the contract forbids) is refused instead of
    /// hanging on the registration's lock: `OKK_RANGE`, and nothing. Run on a thread with a deadline, so a hang
    /// fails the test.
    #[test]
    fn notify_calling_watch_or_unwatch_is_refused_not_hung() {
        static INSIDE: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);
        unsafe extern "C" fn reentrant(data: *mut c_void) {
            let state = data.cast_const().cast::<okk_cancel>();
            let status = unsafe { cancel_watch(state, Some(reentrant), data) };
            unsafe { cancel_unwatch(state) };
            *INSIDE.lock().unwrap() = Some(status);
        }
        let (done, finished) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let state = call(None);
            assert_eq!(unsafe { cancel_watch(raw(&state), Some(reentrant), raw(&state).cast_mut().cast()) }, OKK_OK);
            state.request();
            // Already requested: told inside watch, also refused there.
            assert_eq!(unsafe { cancel_watch(raw(&state), Some(reentrant), raw(&state).cast_mut().cast()) }, OKK_OK);
            done.send(()).unwrap();
        });
        finished.recv_timeout(Duration::from_secs(5)).expect("a re-entrant notify hung");
        assert_eq!(*INSIDE.lock().unwrap(), Some(OKK_RANGE));
        // Outside a notify the calls work as before.
        let (state, told) = (call(None), Told::default());
        assert_eq!(watch(&state, &told), OKK_OK);
        unsafe { cancel_unwatch(raw(&state)) };
    }

    /// Fable's stress: register, request and unwatch race from three threads; `notify` never runs after an
    /// unwatch returned. The slow `notify` widens the window a `notify` outside the host's lock would leave.
    #[test]
    fn notify_never_runs_after_unwatch_returns() {
        for _ in 0..2000 {
            let state = call(None);
            let told = Told { slow: true, ..Default::default() };
            assert_eq!(watch(&state, &told), OKK_OK);
            let start = std::sync::Barrier::new(3);
            thread::scope(|s| {
                s.spawn(|| {
                    start.wait();
                    unsafe { cancel_unwatch(raw(&state)) };
                    told.unwatched.store(true, Ordering::SeqCst);
                });
                s.spawn(|| { start.wait(); state.request(); });
                s.spawn(|| { start.wait(); unsafe { cancel_unwatch(raw(&state)) } });
            });
            assert!(!told.after_unwatch.load(Ordering::SeqCst));
            assert!(told.count.load(Ordering::SeqCst) <= 1);
        }
    }

    /// A run interruption has no setter: the ticker tells within its tick, lists only watched calls of runs that
    /// have an interrupt flag, and reads nothing while none is watched.
    #[test]
    fn the_ticker_tells_an_interruption_and_sleeps_when_idle() {
        let _serial = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
        let (_, _, before) = ticker::counts();
        let (plain, told) = (call(None), Told::default());
        assert_eq!(watch(&plain, &told), OKK_OK);
        assert_eq!(ticker::counts().2, before, "a run without an interrupt flag needs no ticker");
        unsafe { cancel_unwatch(raw(&plain)) };
        let flag = Arc::new(AtomicBool::new(false));
        let (state, told) = (call(Some(flag.clone())), Told::default());
        assert_eq!(watch(&state, &told), OKK_OK);
        assert_eq!(ticker::counts().2, before + 1);
        thread::sleep(ticker::TICK * 3);
        assert_eq!(told.count.load(Ordering::SeqCst), 0);
        flag.store(true, Ordering::SeqCst);
        let latency = wait(|| told.count.load(Ordering::SeqCst) == 1);
        assert!(latency < Duration::from_millis(500), "{latency:?}");
        assert_ne!(*told.on.lock().unwrap(), Some(thread::current().id()));
        assert_eq!(ticker::counts().2, before, "a told call leaves the ticker");
        unsafe { cancel_unwatch(raw(&state)) };
        // Idle: no rounds (one may be in flight).
        let (threads, ticks, watched) = ticker::counts();
        assert_eq!((threads, watched), (1, 0));
        thread::sleep(ticker::TICK * 10);
        assert!(ticker::counts().1 <= ticks + 1);
        // Unwatched before the interruption: it leaves the ticker and is never told.
        let flag = Arc::new(AtomicBool::new(false));
        let (state, told) = (call(Some(flag.clone())), Told::default());
        assert_eq!(watch(&state, &told), OKK_OK);
        unsafe { cancel_unwatch(raw(&state)) };
        assert_eq!(ticker::counts().2, 0);
        flag.store(true, Ordering::SeqCst);
        thread::sleep(ticker::TICK * 5);
        assert_eq!(told.count.load(Ordering::SeqCst), 0);
        assert_eq!(ticker::counts().0, 1, "one ticker thread for the process");
    }
}
