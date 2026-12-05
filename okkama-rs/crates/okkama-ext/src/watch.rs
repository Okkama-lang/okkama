// SPDX-License-Identifier: MIT OR Apache-2.0
//! #1289: notifications over ABI 1's poll-only `okk_cancel`. One watcher thread per extension (one copy of this
//! crate) polls the flags of the calls that asked to be told, every [`TICK`], and only while there are such calls;
//! with none it sleeps on a condition variable. A call registers on first use and is removed before its `execute`
//! returns: by its guards, and in any case when the shim's `Cancel` is dropped at the end of the call. The watcher
//! reads a call's flag only under that call's lock, after checking that the call is still running.
use super::*;
use std::{future::Future, pin::Pin, sync::{atomic::{AtomicU64, AtomicUsize, Ordering}, Condvar, Mutex, MutexGuard},
    task::{Context, Poll, Waker}, time::Duration};

/// How often the watcher reads the registered flags: the latency of a notification.
pub const TICK: Duration = Duration::from_millis(2);

enum Listener {
    Callback(Option<Box<dyn FnOnce() + Send>>),
    Waker(Option<Waker>),
    #[cfg(unix)]
    Pipe(std::io::PipeWriter),
}
impl Listener {
    fn notify(&mut self) {
        match self {
            // A panicking callback must not end the watcher; there is nobody to report it to.
            Listener::Callback(callback) => if let Some(callback) = callback.take()
                && let Err(payload) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(callback)) {
                std::mem::forget(payload);
            },
            Listener::Waker(waker) => if let Some(waker) = waker.take() { waker.wake(); },
            // One byte in an empty pipe never blocks; the reader only needs it readable.
            #[cfg(unix)]
            Listener::Pipe(pipe) => { let _ = std::io::Write::write_all(pipe, &[1]); }
        }
    }
}

struct State {
    /// The host's flag while the call runs; null once it ended (or when the host passed none).
    raw: *const okk_cancel,
    fired: bool,
    registered: bool,
    next: u64,
    listeners: Vec<(u64, Listener)>,
}
// The flag is read only under the lock and only while `raw` is set, that is, while execute runs (okkama_ext.h).
unsafe impl Send for State {}

/// One call's registration.
pub(crate) struct Entry { state: Mutex<State> }
impl Entry {
    pub(crate) fn new(raw: *const okk_cancel) -> Self {
        Self { state: Mutex::new(State { raw, fired: false, registered: false, next: 0, listeners: Vec::new() }) }
    }
    fn lock(&self) -> MutexGuard<'_, State> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Checks the flag and notifies every listener once it is set. Called with the entry's lock held.
    fn check(state: &mut State) {
        if state.fired || state.raw.is_null() { return; }
        if unsafe { ((*state.raw).cancelled)(state.raw) } == 0 { return; }
        state.fired = true;
        for (_, listener) in &mut state.listeners { listener.notify(); }
    }
    fn listen(self: &Arc<Self>, listener: Listener) -> u64 {
        let mut state = self.lock();
        let id = state.next;
        state.next += 1;
        state.listeners.push((id, listener));
        if state.fired { state.listeners.last_mut().unwrap().1.notify(); return id; }
        // Already requested: no need to wait for a tick.
        Self::check(&mut state);
        if !state.fired && !state.raw.is_null() && !state.registered {
            state.registered = true;
            register(self);
        }
        id
    }
    fn unlisten(self: &Arc<Self>, id: u64) {
        let mut state = self.lock();
        let removed = state.listeners.iter().position(|(i, _)| *i == id).map(|at| state.listeners.remove(at));
        if state.listeners.is_empty() && state.registered {
            state.registered = false;
            deregister(self);
        }
        drop(state);
        drop(removed);
    }
    fn waker(&self, id: u64, waker: &Waker) {
        let mut state = self.lock();
        if let Some((_, Listener::Waker(slot))) = state.listeners.iter_mut().find(|(i, _)| *i == id)
            && !slot.as_ref().is_some_and(|w| w.will_wake(waker)) {
            *slot = Some(waker.clone());
        }
    }
    /// The call ends: the flag is no longer read, and listeners are dropped.
    pub(crate) fn close(self: &Arc<Self>) {
        let mut state = self.lock();
        state.raw = std::ptr::null();
        let listeners = std::mem::take(&mut state.listeners);
        if state.registered { state.registered = false; deregister(self); }
        drop(state);
        drop(listeners);
    }
}

struct Watcher { entries: Vec<Arc<Entry>>, running: bool }
static WATCHER: Mutex<Watcher> = Mutex::new(Watcher { entries: Vec::new(), running: false });
static WAKE: Condvar = Condvar::new();
static THREADS: AtomicUsize = AtomicUsize::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);

fn watcher() -> MutexGuard<'static, Watcher> { WATCHER.lock().unwrap_or_else(|e| e.into_inner()) }
// Lock order: an entry, then the watcher. The watcher thread never holds both.
fn register(entry: &Arc<Entry>) {
    let mut w = watcher();
    if !w.running {
        // Marked running only once the thread exists: after a failed spawn the next call tries again,
        // and the failed call's entry is never listed.
        std::thread::Builder::new().name("okkama-ext-cancel".into()).spawn(run)
            .expect("okkama-ext: cannot start the cancellation watcher");
        w.running = true;
        THREADS.fetch_add(1, Ordering::SeqCst);
    }
    w.entries.push(entry.clone());
    WAKE.notify_one();
}
fn deregister(entry: &Arc<Entry>) { watcher().entries.retain(|e| !Arc::ptr_eq(e, entry)); }
// The thread is never joined: the host keeps an extension loaded for the life of the process
// (`Extension::from_static`), so the thread lives exactly as long as the code it runs.
fn run() {
    loop {
        let entries = {
            let mut w = watcher();
            while w.entries.is_empty() { w = WAKE.wait(w).unwrap_or_else(|e| e.into_inner()); }
            w.entries.clone()
        };
        TICKS.fetch_add(1, Ordering::Relaxed);
        for entry in &entries { Entry::check(&mut entry.lock()); }
        drop(entries);
        std::thread::sleep(TICK);
    }
}
/// Watcher threads started so far (at most one), for tests.
pub fn threads() -> usize { THREADS.load(Ordering::SeqCst) }
/// Rounds of polling so far, for tests: it stays put while no call is registered.
pub fn ticks() -> u64 { TICKS.load(Ordering::SeqCst) }
/// Calls registered now, for tests.
pub fn registered() -> usize { watcher().entries.len() }

impl Cancel {
    fn entry(&self) -> &Arc<Entry> { self.watch.get_or_init(|| Arc::new(Entry::new(self.raw))) }

    /// Calls `on_cancel` once when the host requests cancellation, until the guard is dropped (#1289). It runs on the
    /// extension's watcher thread within [`TICK`] of the request, or right here if cancellation was already
    /// requested. Keep it short and non-blocking (shut down a socket, cancel a request, wake a condition): it holds up
    /// the other calls' notifications, and it must not register on this `Cancel` again. Once the guard is dropped it
    /// has run or never will. The call's end drops the registration even if the guard was leaked.
    pub fn on_cancel(&self, on_cancel: impl FnOnce() + Send + 'static) -> CancelGuard<'_> {
        CancelGuard { cancel: self, id: self.entry().listen(Listener::Callback(Some(Box::new(on_cancel)))) }
    }

    /// A file descriptor that becomes readable when the host requests cancellation (#1289), to `poll(2)` together
    /// with the call's own sockets. Readable means requested; do not read it. Dropping it deregisters.
    #[cfg(unix)]
    pub fn fd(&self) -> std::io::Result<CancelFd<'_>> {
        let (reader, writer) = std::io::pipe()?;
        Ok(CancelFd { cancel: self, id: self.entry().listen(Listener::Pipe(writer)), reader })
    }

    /// A future that resolves when the host requests cancellation (#1289): race it against the call's own work, for
    /// example in `tokio::select!` inside `block_on`. It needs no particular runtime: the watcher wakes its waker.
    pub fn wait(&self) -> CancelWait<'_> { CancelWait { cancel: self, id: None } }
}

/// The registration of [`Cancel::on_cancel`]; dropping it deregisters.
#[must_use = "dropping the guard deregisters the callback at once"]
pub struct CancelGuard<'a> { cancel: &'a Cancel, id: u64 }
impl Drop for CancelGuard<'_> { fn drop(&mut self) { self.cancel.entry().unlisten(self.id); } }
impl std::fmt::Debug for CancelGuard<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("CancelGuard").finish_non_exhaustive() }
}

/// The readable end of [`Cancel::fd`].
#[cfg(unix)]
pub struct CancelFd<'a> { cancel: &'a Cancel, id: u64, reader: std::io::PipeReader }
#[cfg(unix)]
impl std::os::fd::AsFd for CancelFd<'_> { fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> { self.reader.as_fd() } }
#[cfg(unix)]
impl std::os::fd::AsRawFd for CancelFd<'_> { fn as_raw_fd(&self) -> std::os::fd::RawFd { self.reader.as_raw_fd() } }
#[cfg(unix)]
impl Drop for CancelFd<'_> { fn drop(&mut self) { self.cancel.entry().unlisten(self.id); } }
#[cfg(unix)]
impl std::fmt::Debug for CancelFd<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("CancelFd").field("fd", &self.reader).finish() }
}

/// The future of [`Cancel::wait`].
#[must_use = "futures do nothing unless polled"]
pub struct CancelWait<'a> { cancel: &'a Cancel, id: Option<u64> }
impl Future for CancelWait<'_> {
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if self.cancel.requested() { return Poll::Ready(()); }
        match self.id {
            Some(id) => self.cancel.entry().waker(id, cx.waker()),
            // A request between the check above and this registration is seen by `listen`, which wakes the waker.
            None => self.id = Some(self.cancel.entry().listen(Listener::Waker(Some(cx.waker().clone())))),
        }
        Poll::Pending
    }
}
impl Drop for CancelWait<'_> { fn drop(&mut self) { if let Some(id) = self.id { self.cancel.entry().unlisten(id); } } }
impl std::fmt::Debug for CancelWait<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.debug_struct("CancelWait").finish_non_exhaustive() }
}
