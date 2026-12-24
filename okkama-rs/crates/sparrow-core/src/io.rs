//! External waits: native I/O requests (Rust futures of the providers) and
//! timers. A driver polls its request with a waker that names its frame; the
//! waker may fire on any thread (SQLite workers reply through channels). When
//! no frame is ready the scheduler waits until a waker fires or the earliest
//! timer is due, then wakes those frames.
//!
//! The queue of woken frames, the requests, the wakers and the firing of due
//! timers are the same in every build; only the wait differs (#1124): with the
//! host it blocks in Tokio, turning the reactor (`wait_tokio`); natively without
//! the host it sleeps on a condition variable until a waker or the earliest
//! timer (`wait_sleeping`); on wasm32, which must not block, it moves the
//! clock to the earliest timer (`skipping` with `clock::skip_to`).
use crate::clock::Instant;
use crate::runtime::Runtime;
use crate::word::Word;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Wake, Waker};

/// How long a spin lasts at most before its thread sleeps.
#[cfg(feature = "host")]
const SPIN: std::time::Duration = std::time::Duration::from_micros(50);

/// Whether a thread waiting for another one's answer spins before it sleeps (#1666): the scheduler for a native reply
/// (`wait_tokio`), a SQLite worker for its next job (`host/native_sqlite.rs`). A spin saves the sleep and the wake-up
/// only where the other thread runs meanwhile: with one CPU it holds the core the answer needs, so every hand-off
/// would last the whole spin. `available_parallelism` counts the CPUs the process may use (its affinity and, on
/// Linux, its cgroup quota); a count it cannot tell keeps the spin. Read once per process; `SPARROW_CORE_SPIN`
/// overrides it for measurements and tests.
#[cfg(feature = "host")]
pub(crate) fn spins() -> bool {
    static SPINS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SPINS.get_or_init(|| {
        let several = std::thread::available_parallelism().map_or(true, |cores| cores.get() > 1);
        crate::env_switch::enabled_or("SPARROW_CORE_SPIN", several)
    })
}

/// One spin of a thread that waits for another one's answer (`spins`). Every 64 turns it offers its CPU to whoever
/// waits for one (#1669): alone on its CPU it goes on at once, and on a busy machine the thread that has work, of this
/// process or of another, takes over instead of standing behind up to `SPIN` of nothing.
#[cfg(feature = "host")]
pub(crate) struct Spin {
    started: Instant,
    turns: u32,
}

/// What a turn of a [`Spin`] came to.
#[cfg(feature = "host")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Look for the answer again.
    Again,
    /// The same, after the CPU was offered: the time for whatever is done now and then.
    Offered,
    /// `SPIN` has passed: sleep.
    Over,
}

#[cfg(feature = "host")]
impl Spin {
    pub(crate) fn new() -> Self {
        Self { started: Instant::now(), turns: 0 }
    }

    pub(crate) fn turn(&mut self) -> Turn {
        std::hint::spin_loop();
        self.turns += 1;
        // Offering the CPU and reading the clock cost more than a turn.
        if !self.turns.is_multiple_of(64) {
            return Turn::Again;
        }
        std::thread::yield_now();
        if self.started.elapsed() >= SPIN { Turn::Over } else { Turn::Offered }
    }
}

/// The longest a spinning scheduler goes without turning the reactor when
/// every waiting request is answered by a provider thread (#943): local
/// tasks (process reapers, capture pipes) still progress. Also the longest a
/// scheduler with ready frames leaves sockets and timers alone (#1667).
const REACTOR_AT_LEAST: std::time::Duration = std::time::Duration::from_millis(1);
/// How often a waiting scheduler looks at the interrupt flag.
#[cfg(not(target_family = "wasm"))]
const INTERRUPT_LOOK: std::time::Duration = std::time::Duration::from_millis(20);

#[derive(Debug, Default)]
struct Shared {
    woken: Mutex<Vec<Word>>,
    pending: AtomicBool,
    notify: Notify,
}

/// What a waker signals to a waiting scheduler: Tokio's notification with the host.
#[cfg(feature = "host")]
type Notify = tokio::sync::Notify;

/// Natively without the host: a condition variable the scheduler sleeps on. The waker notifies holding the
/// lock, and the scheduler reads `pending` holding it, so no wake is lost between the look and the sleep.
#[cfg(all(not(feature = "host"), not(target_family = "wasm")))]
#[derive(Debug, Default)]
struct Notify {
    lock: Mutex<()>,
    condition: std::sync::Condvar,
}

#[cfg(all(not(feature = "host"), not(target_family = "wasm")))]
impl Notify {
    fn notify_one(&self) {
        let _held = self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.condition.notify_one();
    }
}

/// wasm32 has no other thread to wake the scheduler: a waker only marks its frame.
#[cfg(target_family = "wasm")]
#[derive(Debug, Default)]
struct Notify;

#[cfg(target_family = "wasm")]
impl Notify {
    fn notify_one(&self) {}
}

#[derive(Debug)]
struct FrameWaker {
    frame: Word,
    shared: Arc<Shared>,
}
impl Wake for FrameWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }
    fn wake_by_ref(self: &Arc<Self>) {
        self.shared.woken.lock().expect("woken frames").push(self.frame);
        self.shared.pending.store(true, Ordering::Release);
        self.shared.notify.notify_one();
    }
}

#[derive(Debug, Default)]
pub struct Io {
    /// The reactor and the local tasks of providers (`spawn_local`: process
    /// reapers and capture pipes); both progress while the scheduler waits.
    #[cfg(feature = "host")]
    tokio: Option<(tokio::runtime::Runtime, tokio::task::LocalSet)>,
    shared: Arc<Shared>,
    /// Native request of each waiting driver frame (frames are roots).
    pub requests: HashMap<Word, u64>,
    /// The waiting frames of `requests` that only a provider thread wakes
    /// (`Request::off_reactor`); a subset of `requests`.
    pub off_reactor: HashSet<Word>,
    /// When the scheduler last turned the reactor; without the host, when a
    /// busy one last fired timers.
    last_turn: Option<Instant>,
    /// The buffer the last poll emptied, kept for the next one (#442), so a
    /// busy server does not allocate a vector of woken frames per poll.
    spare: Vec<Word>,
}

/// When a scheduler with ready frames next looks at the clock (#1667): after `every` of them. A look costs more than
/// a short frame, so `every` grows while frames are short, and shrinks to one while they are long: `REACTOR_AT_LEAST`
/// then holds up to one frame, which nothing interrupts.
#[derive(Debug)]
pub(crate) struct Looks {
    every: u32,
    left: u32,
    /// The last look; none after a wait, whose time is no frame's.
    seen: Option<Instant>,
}

impl Looks {
    const MOST: u32 = 64;

    pub(crate) fn new() -> Self {
        Self { every: 1, left: 1, seen: None }
    }

    /// Counts a frame about to run; whether to look first.
    #[inline]
    pub(crate) fn due(&mut self) -> bool {
        self.left -= 1;
        self.left == 0
    }

    pub(crate) fn waited(&mut self) {
        self.seen = None;
    }

    fn looked(&mut self, now: Instant) {
        if let Some(seen) = self.seen.replace(now) {
            let took = now.duration_since(seen);
            if took > REACTOR_AT_LEAST / 2 {
                self.every = (self.every / 2).max(1);
            } else if took < REACTOR_AT_LEAST / 4 {
                self.every = (self.every * 2).min(Self::MOST);
            }
        }
        self.left = self.every;
    }
}

#[cfg(feature = "host")]
impl Io {
    fn reactor(&mut self) -> &(tokio::runtime::Runtime, tokio::task::LocalSet) {
        self.tokio.get_or_insert_with(|| {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("Tokio runtime");
            (runtime, tokio::task::LocalSet::new())
        })
    }

    pub fn tokio(&mut self) -> &tokio::runtime::Runtime {
        &self.reactor().0
    }

    /// The set `spawn_local` of providers puts its tasks into (see `enter`).
    pub fn local(&mut self) -> &tokio::task::LocalSet {
        &self.reactor().1
    }

    /// Turn the reactor and run local tasks until `future` completes.
    pub fn block_on<F: std::future::Future>(&mut self, future: F) -> F::Output {
        let (runtime, local) = self.reactor();
        runtime.block_on(local.run_until(future))
    }

    /// Whether a spin starting at `now` turns the reactor: some waiting
    /// request needs it, or it has not turned for REACTOR_AT_LEAST.
    fn spin_turns_reactor(&self, now: Instant) -> bool {
        self.requests.len() > self.off_reactor.len()
            || self.last_turn.is_none_or(|last| now.duration_since(last) >= REACTOR_AT_LEAST)
    }
}

impl Io {
    pub fn waker(&self, frame: Word) -> Waker {
        let _audit = crate::sqlite_audit::enter(12);
        Waker::from(Arc::new(FrameWaker { frame, shared: self.shared.clone() }))
    }

    /// The frames woken since the last poll, in the order their wakers
    /// fired and each once (#442): a socket can fire its waker several times
    /// before the scheduler looks. The vectors swap, so neither side
    /// allocates on a busy loop.
    fn take_woken(&mut self) -> Vec<Word> {
        let mut woken = std::mem::take(&mut self.spare);
        if self.shared.pending.swap(false, Ordering::Acquire) {
            std::mem::swap(&mut *self.shared.woken.lock().expect("woken frames"), &mut woken);
            dedupe_in_order(&mut woken);
        }
        woken
    }

    /// Keep an emptied buffer for the next poll.
    fn recycle(&mut self, mut buffer: Vec<Word>) {
        buffer.clear();
        self.spare = buffer;
    }
}

impl Runtime {
    /// Wake frames whose wakers fired, without blocking.
    pub fn poll_io(&mut self) {
        let woken = self.io.take_woken();
        for &frame in &woken {
            self.wake(frame);
        }
        self.io.recycle(woken);
    }

    /// Wait until a native request or a timer can make progress, then wake
    /// those frames; false when nothing external is pending (or, on wasm32,
    /// when nothing pending can progress: only requests, none answered).
    pub fn wait_external(&mut self) -> bool {
        let earliest = self.timers.iter().map(|&(deadline, _)| deadline).min();
        if self.io.requests.is_empty() && earliest.is_none() {
            return false;
        }
        #[cfg(feature = "host")]
        self.wait_tokio(earliest);
        #[cfg(all(not(feature = "host"), not(target_family = "wasm")))]
        self.wait_sleeping(earliest);
        #[cfg(target_family = "wasm")]
        if !skipping(self.io.shared.pending.load(Ordering::Acquire), earliest, crate::clock::skip_to) {
            return false;
        }
        self.poll_io();
        self.fire_timers(Instant::now());
        true
    }

    /// Between frames of a busy scheduler (#1667): when neither has happened for `REACTOR_AT_LEAST`, turn the reactor
    /// without blocking and fire the due timers. Ready frames alone would keep `wait_external` from being called, and
    /// sockets and timers waiting, for as long as they make each other ready.
    #[cold]
    #[inline(never)]
    pub(crate) fn look(&mut self, looks: &mut Looks) {
        let now = Instant::now();
        looks.looked(now);
        if (self.io.requests.is_empty() && self.timers.is_empty())
            || self.io.last_turn.is_some_and(|last| now.duration_since(last) < REACTOR_AT_LEAST)
        {
            return;
        }
        self.count(|_| "scheduler look while busy".into());
        // Timers are the scheduler's own: they need no turn of the reactor.
        #[cfg(feature = "host")]
        if !self.io.requests.is_empty() {
            self.io.block_on(tokio::task::yield_now());
        }
        self.io.last_turn = Some(now);
        self.poll_io();
        self.fire_timers(now);
    }

    /// Wake the frames whose timers are due at `now`, the earliest first.
    fn fire_timers(&mut self, now: Instant) {
        let mut due = Vec::new();
        self.timers.retain(|&(deadline, frame)| {
            let fired = deadline <= now;
            if fired {
                due.push((deadline, frame));
            }
            !fired
        });
        due.sort_by_key(|&(deadline, _)| deadline);
        okkama_devtrace::event!("async", "timers due", count = due.len(),
            late_us = due.iter().map(|&(deadline, _)| now.duration_since(deadline).as_micros().to_string())
                .collect::<Vec<_>>().join(" "),
            frames = due.iter().map(|&(_, frame)| format!("{frame:#x}")).collect::<Vec<_>>().join(" "));
        for (_, frame) in due {
            self.wake(frame);
        }
    }

    /// The earliest moment a waiting scheduler wakes: the earliest timer, and,
    /// in an interruptible run, `INTERRUPT_LOOK` from now to look at its flag.
    #[cfg(not(target_family = "wasm"))]
    fn wake_by(&self, earliest: Option<Instant>) -> Option<Instant> {
        match self.limits.interrupt {
            Some(_) => {
                let look = Instant::now() + INTERRUPT_LOOK;
                Some(earliest.map_or(look, |deadline| deadline.min(look)))
            }
            None => earliest,
        }
    }

    /// The host's wait: block in Tokio until a waker fires or `earliest`.
    #[cfg(feature = "host")]
    fn wait_tokio(&mut self, earliest: Option<Instant>) {
        // Native replies (SQLite workers) usually arrive within microseconds:
        // spin briefly before paying for a sleep and a wake-up. Sockets make
        // progress only when this thread turns the reactor, so every 64 turns
        // the spin also polls it without blocking. A turn costs a kevent
        // (about 12 microseconds on macOS, #943), so a spin for requests that
        // only provider threads wake turns it only when it has not turned
        // for REACTOR_AT_LEAST. With one CPU nothing answers during a spin (`spins`).
        if !self.io.requests.is_empty() && spins() {
            self.count(|_| "scheduler spin".into());
            let mut spin = Spin::new();
            let turns_reactor = self.io.spin_turns_reactor(spin.started);
            while !self.io.shared.pending.load(Ordering::Acquire) {
                match spin.turn() {
                    Turn::Again => {}
                    Turn::Offered if turns_reactor => {
                        self.io.block_on(tokio::task::yield_now());
                        self.io.last_turn = Some(Instant::now());
                    }
                    Turn::Offered => {}
                    // The wait below turns the reactor.
                    Turn::Over => break,
                }
            }
        }
        if !self.io.shared.pending.load(Ordering::Acquire) {
            self.count(|_| "scheduler idle wait".into());
            let started = Instant::now();
            let shared = self.io.shared.clone();
            // An interruptible run wakes to look at its interrupt flag.
            let earliest = self.wake_by(earliest);
            self.io.block_on(async move {
                match earliest {
                    Some(deadline) => {
                        tokio::select! {
                            _ = shared.notify.notified() => {}
                            _ = tokio::time::sleep_until(deadline.into()) => {}
                        }
                    }
                    None => shared.notify.notified().await,
                }
            });
            self.io.last_turn = Some(Instant::now());
            if let Some(stats) = &mut self.stats {
                *stats.entry("scheduler idle wait, microseconds".into()).or_default() += started.elapsed().as_micros() as u64;
            }
        }
    }

    /// Natively without the host: sleep until a waker fires or `earliest`.
    #[cfg(all(not(feature = "host"), not(target_family = "wasm")))]
    fn wait_sleeping(&mut self, earliest: Option<Instant>) {
        if self.io.shared.pending.load(Ordering::Acquire) {
            return;
        }
        self.count(|_| "scheduler idle wait".into());
        let started = Instant::now();
        let earliest = self.wake_by(earliest);
        let notify = &self.io.shared.notify;
        let mut held = notify.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        while !self.io.shared.pending.load(Ordering::Acquire) {
            held = match earliest {
                Some(deadline) => {
                    let now = Instant::now();
                    if now >= deadline {
                        break;
                    }
                    notify.condition.wait_timeout(held, deadline - now).unwrap_or_else(std::sync::PoisonError::into_inner).0
                }
                None => notify.condition.wait(held).unwrap_or_else(std::sync::PoisonError::into_inner),
            };
        }
        drop(held);
        if let Some(stats) = &mut self.stats {
            *stats.entry("scheduler idle wait, microseconds".into()).or_default() += started.elapsed().as_micros() as u64;
        }
    }
}

/// The wait of a build that must not block (wasm32): a fired waker needs no
/// wait; otherwise time skips to the earliest timer. With neither nothing can
/// progress (no thread answers a request there): false.
#[cfg_attr(not(target_family = "wasm"), allow(dead_code))]
fn skipping<T>(woken: bool, earliest: Option<T>, skip_to: impl FnOnce(T)) -> bool {
    if woken {
        return true;
    }
    match earliest {
        Some(deadline) => {
            skip_to(deadline);
            true
        }
        None => false,
    }
}

/// Drop repeated frames, keeping the first of each in place. A poll usually
/// sees one to a few frames, so a short list is checked pairwise.
fn dedupe_in_order(frames: &mut Vec<Word>) {
    if frames.len() < 2 {
        return;
    }
    if frames.len() <= 16 {
        let mut kept = 0;
        for index in 0..frames.len() {
            let frame = frames[index];
            if !frames[..kept].contains(&frame) {
                frames[kept] = frame;
                kept += 1;
            }
        }
        frames.truncate(kept);
    } else {
        let mut seen = std::collections::HashSet::with_capacity(frames.len());
        frames.retain(|frame| seen.insert(*frame));
    }
}

#[cfg(test)]
mod woken_tests {
    use super::{Io, dedupe_in_order, skipping};

    #[cfg(feature = "host")]
    #[test]
    fn a_spin_offers_its_cpu_every_64_turns_and_ends() {
        use super::{SPIN, Spin, Turn};
        let mut spin = Spin::new();
        let first: Vec<_> = (0..64).map(|_| spin.turn()).collect();
        assert!(first[..63].iter().all(|&turn| turn == Turn::Again));
        assert_ne!(first[63], Turn::Again);
        while spin.turn() != Turn::Over {}
        assert!(spin.started.elapsed() >= SPIN);
    }

    #[cfg(feature = "host")]
    #[test]
    fn spin_turns_the_reactor_only_when_needed() {
        use super::REACTOR_AT_LEAST;
        use std::time::{Duration, Instant};
        let now = Instant::now();
        let mut io = Io::default();
        io.requests.insert(1, 10);
        io.off_reactor.insert(1);
        assert!(io.spin_turns_reactor(now), "never turned yet");
        io.last_turn = Some(now);
        assert!(!io.spin_turns_reactor(now + Duration::from_micros(10)), "only a worker can wake frame 1");
        assert!(io.spin_turns_reactor(now + REACTOR_AT_LEAST), "local tasks still progress");
        io.requests.insert(2, 11);
        assert!(io.spin_turns_reactor(now + Duration::from_micros(10)), "frame 2 waits on the reactor");
        io.off_reactor.insert(2);
        assert!(!io.spin_turns_reactor(now + Duration::from_micros(10)));
    }

    /// #1667: short frames are looked past in dozens, long ones one at a time.
    #[test]
    fn a_busy_scheduler_looks_as_often_as_its_frames_are_long() {
        use super::Looks;
        let mut looks = Looks::new();
        let mut now = std::time::Instant::now();
        let mut run = |looks: &mut Looks, frame: std::time::Duration, looked: usize| {
            let mut frames = 0;
            for _ in 0..looked {
                while !looks.due() {
                    frames += 1;
                    now += frame;
                }
                frames += 1;
                now += frame;
                looks.looked(now);
            }
            frames
        };
        run(&mut looks, std::time::Duration::from_nanos(200), 10);
        assert_eq!(run(&mut looks, std::time::Duration::from_nanos(200), 1), 64);
        run(&mut looks, std::time::Duration::from_millis(5), 10);
        assert_eq!(run(&mut looks, std::time::Duration::from_millis(5), 1), 1);
        // The time of a wait says nothing about the frames.
        run(&mut looks, std::time::Duration::from_nanos(200), 10);
        looks.waited();
        looks.looked(now + std::time::Duration::from_secs(1));
        assert_eq!(looks.every, 64);
    }

    #[test]
    fn repeated_wakes_collapse_in_first_order() {
        let mut short = vec![5, 3, 5, 9, 3, 3];
        dedupe_in_order(&mut short);
        assert_eq!(short, vec![5, 3, 9]);
        let mut long: Vec<u64> = (0..40).chain(0..40).chain([7, 99]).collect();
        dedupe_in_order(&mut long);
        let expected: Vec<u64> = (0..40).chain([99]).collect();
        assert_eq!(long, expected);
        let mut one = vec![4];
        dedupe_in_order(&mut one);
        assert_eq!(one, vec![4]);
    }

    /// #1124, the wasm32 wait: a fired waker is progress without a skip; else the timeline skips to the earliest
    /// timer; with neither (requests no thread can answer) the scheduler is told nothing can progress.
    #[test]
    fn a_wait_that_cannot_block_skips_to_the_earliest_timer() {
        let mut skipped = Vec::new();
        assert!(skipping(true, Some(7u64), |deadline| skipped.push(deadline)));
        assert!(skipped.is_empty(), "a woken frame runs first");
        assert!(skipping(false, Some(7u64), |deadline| skipped.push(deadline)));
        assert_eq!(skipped, [7]);
        assert!(!skipping(false, None::<u64>, |deadline| skipped.push(deadline)));
        assert!(skipping(true, None::<u64>, |deadline| skipped.push(deadline)));
        assert_eq!(skipped, [7]);
    }

    /// #1124, the native wait without the host: a waker on another thread ends the sleep before its timer.
    #[cfg(all(not(feature = "host"), not(target_family = "wasm")))]
    #[test]
    fn a_sleeping_wait_ends_when_a_waker_fires() {
        let io = Io::default();
        let waker = io.waker(42);
        let started = std::time::Instant::now();
        let waking = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            waker.wake();
        });
        let shared = io.shared.clone();
        let mut held = shared.notify.lock.lock().unwrap();
        while !shared.pending.load(std::sync::atomic::Ordering::Acquire) {
            held = shared.notify.condition.wait_timeout(held, std::time::Duration::from_secs(10)).unwrap().0;
        }
        drop(held);
        waking.join().unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(5), "woken, not timed out");
        let mut io = io;
        assert_eq!(io.take_woken(), [42]);
    }
}
