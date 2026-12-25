//! The short spin of a thread that waits for another one's answer: the scheduler for a native reply (`io.rs`,
//! `wait_tokio`), a SQLite worker for its next job (`host/native_sqlite.rs`). It saves the sleep and the wake-up,
//! which cost more than a short query, and pays with CPU time. Where that time is not free it must not spin:
//!
//! - with one CPU the thread that would answer needs the core the spin holds (#1666);
//! - on a busy machine a spin offers its CPU as it goes (#1669);
//! - under a CPU quota (cgroup `cpu.max`: `docker --cpus`, a Kubernetes limit) every spin is taken from the time the
//!   program may run at all, and a program over its quota is stopped for the rest of the period. There the spins
//!   get what the work leaves of the quota ([`Quota`], #1672).
use crate::clock::Instant;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

/// How long a spin lasts at most before its thread sleeps.
const SPIN: Duration = Duration::from_micros(50);

/// How this process spins. Decided once, by the CPUs its threads may run on at the same time (its affinity) and by
/// `available_parallelism`, which on Linux also counts its cgroup quota; what neither tells leaves the spin free.
/// `SPARROW_CORE_SPIN` overrides it for measurements and tests: `1` spins freely, `0` never.
enum Mode {
    Never,
    Free,
    Within(Quota),
}

fn mode() -> &'static Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    MODE.get_or_init(|| {
        const SWITCH: &str = "SPARROW_CORE_SPIN";
        // Told: the default of the switch makes no difference.
        match (crate::env_switch::enabled_or(SWITCH, false), crate::env_switch::enabled_or(SWITCH, true)) {
            (true, _) => return Mode::Free,
            (_, false) => return Mode::Never,
            _ => {}
        }
        let usable = std::thread::available_parallelism().ok().map(std::num::NonZero::get);
        match (affinity().or(usable), usable) {
            // One CPU: the spin holds the core the answer needs.
            (Some(1), _) => Mode::Never,
            // Fewer than the affinity allows: the rest is the quota's. With a quota of one CPU both threads still run
            // at once, each on a CPU of its own (#1706).
            (Some(cpus), Some(usable)) if usable < cpus => Mode::Within(Quota::new(usable)),
            _ => Mode::Free,
        }
    })
}

/// The CPUs this process may be scheduled on, whatever its quota.
fn affinity() -> Option<usize> {
    #[cfg(target_os = "linux")]
    return rustix::thread::sched_getaffinity(None).ok().map(|cpus| cpus.count() as usize);
    #[cfg(not(target_os = "linux"))]
    None
}

/// The CPU time all threads of this process have used.
#[cfg(unix)]
fn process_time() -> u64 {
    let time = rustix::time::clock_gettime(rustix::time::ClockId::ProcessCPUTime);
    Duration::new(time.tv_sec.cast_unsigned(), time.tv_nsec as u32).as_nanos() as u64
}

#[cfg(not(unix))]
fn process_time() -> u64 {
    0
}

/// The spins of a process under a CPU quota. In each [`Quota::PERIOD`] they may take what the work of the period
/// before left of the process's share: a server with one client at a time spins as it would without a quota, and a
/// busy one sleeps instead. The work is the process's CPU time without its spins.
struct Quota {
    /// The CPUs this process may use at once: the quota, divided by the processes that serve together.
    share: f64,
    since: Instant,
    /// When the period began, from `since`, in nanoseconds; and the process's CPU time then.
    began: AtomicU64,
    used: AtomicU64,
    /// The time the period's spins may still take, and what they took, in nanoseconds.
    left: AtomicI64,
    spent: AtomicU64,
}

impl Quota {
    /// The kernel's own period of a quota, unless a group sets another.
    const PERIOD: Duration = Duration::from_millis(100);
    /// The part of the share that is planned: the work of the next period may be more than the last one's.
    const PLANNED: f64 = 0.9;

    fn new(cpus: usize) -> Self {
        #[cfg(unix)]
        let together = crate::prefork::together();
        #[cfg(not(unix))]
        let together = 1;
        let share = cpus as f64 / together as f64;
        Self {
            share,
            since: Instant::now(),
            began: AtomicU64::new(0),
            used: AtomicU64::new(process_time()),
            left: AtomicI64::new(Self::allowance(share, Self::PERIOD, Duration::ZERO)),
            spent: AtomicU64::new(0),
        }
    }

    /// The time the spins of one period get after `work` of CPU time in `elapsed`, in nanoseconds.
    fn allowance(share: f64, elapsed: Duration, work: Duration) -> i64 {
        let busy = work.as_secs_f64() / elapsed.as_secs_f64();
        ((share * Self::PLANNED - busy).max(0.0) * Self::PERIOD.as_nanos() as f64) as i64
    }

    /// Whether a spin may start at `now`.
    fn allows(&self, now: Instant) -> bool {
        let at = now.duration_since(self.since).as_nanos() as u64;
        let began = self.began.load(Relaxed);
        let elapsed = at.saturating_sub(began);
        // One thread opens the next period; what the others add meanwhile counts for either.
        if elapsed >= Self::PERIOD.as_nanos() as u64 && self.began.compare_exchange(began, at, Relaxed, Relaxed).is_ok() {
            let used = process_time();
            let used = used.saturating_sub(self.used.swap(used, Relaxed));
            let work = used.saturating_sub(self.spent.swap(0, Relaxed));
            let left = Self::allowance(self.share, Duration::from_nanos(elapsed), Duration::from_nanos(work));
            self.left.store(left, Relaxed);
        }
        self.left.load(Relaxed) > 0
    }

    /// A spin took `time`. One that was stopped with its process, or gave its CPU away, used no more than [`SPIN`].
    fn spend(&self, time: Duration) {
        let time = time.min(SPIN).as_nanos() as u64;
        self.spent.fetch_add(time, Relaxed);
        self.left.fetch_sub(time.cast_signed(), Relaxed);
    }
}

/// One spin. Every 64 turns it offers its CPU to whoever waits for one (#1669): alone on its CPU it goes on at once,
/// and on a busy machine the thread that has work, of this process or of another, takes over instead of standing
/// behind up to [`SPIN`] of nothing.
pub(crate) struct Spin {
    pub(crate) started: Instant,
    turns: u32,
    quota: Option<&'static Quota>,
}

/// What a turn of a [`Spin`] came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Look for the answer again.
    Again,
    /// The same, after the CPU was offered: the time for whatever is done now and then.
    Offered,
    /// [`SPIN`] has passed: sleep.
    Over,
}

impl Spin {
    /// A spin, if one is worth its CPU time now; otherwise the thread sleeps at once.
    pub(crate) fn start() -> Option<Self> {
        let quota = match mode() {
            Mode::Never => return None,
            Mode::Free => None,
            Mode::Within(quota) => Some(quota),
        };
        let started = Instant::now();
        quota.is_none_or(|quota| quota.allows(started)).then_some(Self { started, turns: 0, quota })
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

impl Drop for Spin {
    fn drop(&mut self) {
        if let Some(quota) = self.quota {
            quota.spend(self.started.elapsed());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spin_offers_its_cpu_every_64_turns_and_ends() {
        let mut spin = Spin { started: Instant::now(), turns: 0, quota: None };
        let first: Vec<_> = (0..64).map(|_| spin.turn()).collect();
        assert!(first[..63].iter().all(|&turn| turn == Turn::Again));
        assert_ne!(first[63], Turn::Again);
        while spin.turn() != Turn::Over {}
        assert!(spin.started.elapsed() >= SPIN);
    }

    /// #1672: the spins get what the work left of nine tenths of the share, whatever the length of the look back.
    #[test]
    fn spins_get_what_the_work_leaves_of_a_quota() {
        let ms = Duration::from_millis;
        let left = |share, elapsed, work| Quota::allowance(share, ms(elapsed), ms(work)) / 1_000_000;
        assert_eq!(left(2.0, 100, 0), 180);
        assert_eq!(left(2.0, 100, 80), 100);
        assert_eq!(left(2.0, 1000, 800), 100);
        assert_eq!(left(2.0, 100, 180), 0);
        assert_eq!(left(2.0, 100, 200), 0);
        assert_eq!(left(0.5, 100, 30), 15);
    }

    /// #1672: a spin is counted up to its longest, and when the allowance is gone no other starts in the period.
    #[test]
    fn a_period_ends_its_spins_when_their_time_is_spent() {
        let quota = Quota::new(2);
        let now = quota.since + Duration::from_millis(1);
        assert!(quota.allows(now));
        let spins = quota.left.load(Relaxed) / SPIN.as_nanos() as i64;
        // Stopped with its process for a second: still one spin.
        quota.spend(Duration::from_secs(1));
        assert!(quota.allows(now));
        for _ in 1..spins {
            quota.spend(SPIN);
        }
        assert!(!quota.allows(now));
        assert_eq!(quota.spent.load(Relaxed), quota.spent.load(Relaxed) / 50_000 * 50_000);
        // The next period begins anew: those spins were not work.
        assert!(quota.allows(now + Quota::PERIOD));
        assert_eq!(quota.spent.load(Relaxed), 0);
    }
}
