//! Stackless async: the heap frame of an async call is also its Future.
//!
//! Frame words after the header: state, result, failure, waiter, awaiting,
//! resume point, flags, then every register of the function and an optional
//! driver slot; in programs with resources, then the outcome and input
//! ownership regions (OWNED, INPUTS), retained copies of the arguments
//! (registers can be reused) and the two words of the inline identity. An async body is
//! compiled as `(ctx, frame) -> 0 | 1` (completed or pending): it starts at
//! resume point 0 with its parameters in the frame, and a suspended `await` at
//! `pc` re-enters at `pc + 1` with every register reloaded. Whoever runs a body
//! (an `await` of a cold Future, `spawn`, the scheduler) turns a failure that
//! escaped it into the Future's failure. Semantics follow the previous engine
//! (`future.rs`, `await_future`, `take_cancellation`, `shutdown_tasks`).
//!
//! Async natives and intrinsics are frames too, run by a Rust driver
//! (`drivers`) instead of machine code. A driver that waits is PARKED: on a
//! resource (event, lock, timer…) or on other Futures; whatever completes the
//! wait wakes it through [`Runtime::wake`]. A cancellation reaching a parked
//! driver resumes it with DELIVER_NOW, and the driver withdraws its request.
#![allow(unsafe_code)]

use crate::heap::{self, Payload};
use crate::runtime::{Ctx, FAILED, FailureKind, OK, Runtime};
use crate::word::{self, FastMap, FastSet, Repr, UNBOUND, Word};

pub const COLD: u64 = 0;
pub const RUNNING: u64 = 1;
pub const DONE: u64 = 2;
pub const FAILURE_STATE: u64 = 3;
/// A unique await has consumed the cache; it cannot publish another view.
pub const CONSUMED: u64 = 4;

pub const STATE: u64 = 8;
pub const RESULT: u64 = 16;
pub const FAILURE: u64 = 24;
pub const WAITER: u64 = 32;
pub const AWAITING: u64 = 40;
pub const RESUME: u64 = 48;
pub const FLAGS: u64 = 56;
pub const REGISTERS: u64 = 64;
pub const FIXED_WORDS: usize = 7;

/// The ownership regions of a Future, behind its registers (and driver slot) in programs with resources only
/// (#932); a program without resources has neither and reads them as unbound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The Future's outcome cache (#581).
    Owned,
    /// #587 (OIR-2 §10.1): the region of the fresh call inputs the Future owns. An async body releases what its
    /// outcome does not retain when the action completes; a driver keeps it until the Future itself closes.
    Inputs,
}

/// #1320: the tasks whose failure one record is (`Runtime::failed_tasks`): nearly always one, kept inline, so a
/// failing spawned task allocates nothing for it (a `Vec` per failure cost the `cancel` cell ~10%, 0.7.3).
#[derive(Debug, Default)]
pub(crate) struct FailedTasks {
    first: Option<Word>,
    more: Vec<Word>,
}

impl FailedTasks {
    pub(crate) fn push(&mut self, task: Word) {
        match self.first {
            None => self.first = Some(task),
            Some(_) => self.more.push(task),
        }
    }

    pub(crate) fn contains(&self, task: Word) -> bool {
        self.first == Some(task) || self.more.contains(&task)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.first.is_none()
    }

    /// Keep the tasks `keep` accepts, in order, in place (`prune_spawned` runs it on every collection).
    pub(crate) fn retain(&mut self, mut keep: impl FnMut(Word) -> bool) {
        let drop_first = self.first.is_some_and(|task| !keep(task));
        self.more.retain(|&task| keep(task));
        if drop_first {
            self.first = (!self.more.is_empty()).then(|| self.more.remove(0));
        }
    }
}

impl IntoIterator for FailedTasks {
    type Item = Word;
    type IntoIter = std::iter::Chain<std::option::IntoIter<Word>, std::vec::IntoIter<Word>>;
    fn into_iter(self) -> Self::IntoIter {
        self.first.into_iter().chain(self.more)
    }
}

/// #1320: a short list of failure records for `deliver_records`, on the stack up to eight, then on the heap.
#[derive(Default)]
struct Records {
    inline: [Word; 8],
    len: usize,
    spill: Vec<Word>,
}

impl Records {
    fn push(&mut self, record: Word) {
        if self.len < self.inline.len() {
            self.inline[self.len] = record;
            self.len += 1;
        } else {
            self.spill.push(record);
        }
    }

    fn pop(&mut self) -> Option<Word> {
        self.spill.pop().or_else(|| {
            (self.len > 0).then(|| {
                self.len -= 1;
                self.inline[self.len]
            })
        })
    }

    fn contains(&self, record: Word) -> bool {
        self.inline[..self.len].contains(&record) || self.spill.contains(&record)
    }
}

pub(crate) const SPAWNED: u64 = 1;
/// #1320: the Future's failure was delivered (an `await` returned it, or a collector consumed it by design): shutdown
/// and the let-go report skip it. Set on delivery, never when waiting starts: a waiter cancelled before delivery
/// leaves the failure to report.
const OBSERVED: u64 = 2;
pub(crate) const CANCEL_REQUESTED: u64 = 4;
const CANCEL_DELIVERED: u64 = 8;
/// Resumed to receive its task's cancellation at the pending `await`.
pub const DELIVER_NOW: u64 = 16;
/// A driver waiting for a wake (see the module comment).
pub const PARKED: u64 = 32;
/// An async destroy awaited by a region close (#154): a cancellation neither
/// reaches it nor resumes its awaiter; it stays requested for the next await.
const SHIELDED: u64 = 64;
/// A driver told which of the Futures it listens to settled, in settlement
/// order: a collection (#443) or a stream's listening request (#444).
pub const INBOX: u64 = 128;
/// Suspended at an `await` of machine code with no cancellation requested
/// (#663). Cleared when the awaited Future settles after a request: then the
/// re-entered `await` raises the pending cancellation, as before. A request
/// that comes after the settlement stays pending for the next `await`.
const AWAIT_SUSPENDED: u64 = 256;
/// #587: the action of an async body has returned or failed; its outcome is reserved (in RESULT or FAILURE,
/// owned by OWNED) and the Future settles once its unretained inputs are released. A re-entry only resumes that
/// release, which may wait for async destroys.
pub(crate) const COMPLETING: u64 = 512;
/// With COMPLETING: the action returned a result (RESULT), not a failure.
const RESERVED: u64 = 1024;
/// One atomic channel-selection request, possibly in several receiver queues.
pub const SELECTING: u64 = 2048;
/// A driver that declined a delivered cancellation because it holds a committed taking outcome (#1304): the await
/// of it takes that outcome, and the request was re-armed for the next await (`decline_cancel`).
const KEPT: u64 = 4096;
/// #1309: a member its discarding group cancelled (the group's own `cancel()`), still running when the group closed:
/// the root keeps it only until it ends quietly (`Runtime::let_go`), not until the program ends. Set at the group's
/// close (`region_close_until`), or by a `cancel()` that comes after the close, as an owner's destroy does
/// (`linger_after_close`, for members already at the root); read at the detach and at the let-go, never by looking
/// the group up later (the collector may reclaim it).
pub(crate) const LINGERING: u64 = 8192;
/// #1291: a member of a `DiscardingFutureGroup` that has not been let go: settling with no waiter queues it for the
/// scheduler's drain between turns (`Runtime::drain_discarded`), never handled inside `publish`.
pub(crate) const DISCARDING_MEMBER: u64 = 16384;
/// #1291: let go by its discarding group (unlisted; closed when the group's packet owned it). A running group wait
/// treats it as settled.
pub(crate) const DISCARDED: u64 = 32768;

/// #1367 (Fable's review of the first rule): a frame the end of the program gave up, never resumed again: a task
/// still listed as running when the end began or that the root's own synchronous close spawned, a Future the root
/// closer closed while it ran, a destroy of the end that could not complete, a task of the end that could not settle.
/// Read only by the end's scheduler and its drain.
pub(crate) const ABANDONED: u64 = 65536;

/// #1367: the program's end. `from`: the identity serial when it began. `awaited`: it has awaited a destroy (from
/// then on `spawned` lists only the end's own tasks).
#[derive(Debug, Default)]
pub(crate) struct End {
    pub(crate) from: u64,
    pub(crate) awaited: bool,
}

/// No end: `schedule` and `shutdown` never read it.
const NO_END: End = End { from: 0, awaited: false };

/// The `SPARROW_CORE_STATS` line of the frames the end's walks examined (#1396: linear in the depth of an await chain
/// the end unwinds, not quadratic).
pub const END_WALK_STEPS_STAT: &str = "end walk steps";

/// #1396 (Fable's design, 0.7.10 §13d): the frames `of_the_end` proved to be the end's, valid for one epoch
/// (`Runtime::end_epoch`). A verdict depends only on what is above a frame: its running waiters, theirs, and the two
/// facts at the top (`SPAWNED`, a serial newer than the end's `from`). A true verdict turns false only when a frame on
/// its path is given up (`ABANDONED`), when a waiter leaves a child that still runs (`remove_waiter`), when a frame
/// still listed as a waiter settles (only listeners that do not await: the `INBOX` drivers), or when a frame's cell is
/// reused (after a collection). Each of these bumps the epoch (`Runtime::end_changed`); settling a frame changes
/// nothing above it, so `publish`, `listen` and `settle` are not touched. A false verdict is never remembered: a frame
/// the end skips may become its own later (#1411). Cold: only the end of the program reads it.
#[derive(Debug)]
pub(crate) struct EndMemo {
    /// `SPARROW_CORE_END_MEMO=0`: every question walks, as before #1396 (the single-binary A/B).
    pub(crate) on: bool,
    /// Every memo hit is checked by the full walk, which must agree, or the runtime panics: debug builds, and any
    /// build with `SPARROW_CORE_CHECK_END=1` (`=0` turns it off in a debug build).
    pub(crate) check: bool,
    proven: std::cell::RefCell<Proven>,
    /// Frames the end's walks examined (`END_WALK_STEPS_STAT`), the cross-check's not counted.
    pub(crate) steps: std::cell::Cell<u64>,
}

#[derive(Debug, Default)]
struct Proven {
    /// The epoch and the end's `from` the set belongs to.
    epoch: u64,
    from: u64,
    frames: FastSet<Word>,
    /// The frames of the walk under way (scratch).
    path: Vec<Word>,
}

impl EndMemo {
    pub(crate) fn new() -> Self {
        Self {
            on: crate::env_switch::enabled_or("SPARROW_CORE_END_MEMO", true),
            check: crate::env_switch::enabled_or("SPARROW_CORE_CHECK_END", cfg!(debug_assertions)),
            proven: Default::default(),
            steps: Default::default(),
        }
    }
}

/// Several frames awaiting one Future.
#[derive(Debug, Default)]
pub struct Waiters(pub Vec<Word>);
impl Payload for Waiters {
    fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        for &waiter in &self.0 {
            visit(waiter, Repr::Ref);
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[inline]
pub(crate) fn get(frame: Word, offset: u64) -> u64 {
    // SAFETY: `frame` is a live async frame; offsets are within its fixed words.
    unsafe { *((frame + offset) as *const u64) }
}
#[inline]
pub(crate) fn set(frame: Word, offset: u64, value: u64) {
    // SAFETY: as in `get`.
    unsafe { *((frame + offset) as *mut u64) = value }
}

impl Runtime {
    #[inline]
    fn held_at(&self, frame: Word, held: Held) -> Option<u64> {
        // Programs without resources have no regions: no lookup of the frame's function.
        if !self.resources.enabled {
            return None;
        }
        let at = self.loaded.functions[self.function_of(frame)].held_at?;
        Some(at + if held == Held::Inputs { 8 } else { 0 })
    }

    /// A Future's ownership region (`UNBOUND`: none, or a program without resources).
    #[inline]
    pub(crate) fn held(&self, frame: Word, held: Held) -> Word {
        self.held_at(frame, held).map_or(UNBOUND, |at| get(frame, at))
    }

    /// Set a Future's ownership region; only a program with resources has one.
    pub(crate) fn set_held(&self, frame: Word, held: Held, region: Word) {
        let Some(at) = self.held_at(frame, held) else {
            debug_assert_eq!(region, UNBOUND, "an ownership region in a program without resources");
            return;
        };
        set(frame, at, region);
    }

    /// The header of a frame names its function (its layout in `Layouts::frames`).
    pub(crate) fn function_of(&self, frame: Word) -> usize {
        heap::payload(self.heap.header_of(frame)) as usize
    }

    pub(crate) fn is_driver(&self, frame: Word) -> bool {
        self.loaded.functions[self.function_of(frame)].driver
    }

    /// The registers of an async body's frame, which nothing of the program writes while a debugger looks at them (#1876).
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn registers_of(&self, frame: Word) -> &[Word] {
        let count = self.loaded.program.functions[self.function_of(frame)].registers.len();
        // SAFETY: a live frame has the registers of its function behind its fixed words.
        unsafe { std::slice::from_raw_parts((frame + REGISTERS) as *const Word, count) }
    }

    /// Offset of the state word of a driver frame (after its registers).
    pub(crate) fn driver_slot(&self, frame: Word) -> u64 {
        REGISTERS + self.loaded.functions[self.function_of(frame)].kinds.len() as u64 * 8
    }

    /// Queue a frame whose wait is over. A driver is queued once per park.
    pub(crate) fn wake(&mut self, frame: Word) {
        if self.is_driver(frame) {
            let flags = get(frame, FLAGS);
            if flags & PARKED == 0 {
                return;
            }
            set(frame, FLAGS, flags & !PARKED);
        }
        self.ready.push_back(frame);
    }

    /// True while `frame` is a parked driver (not woken, not being cancelled).
    pub(crate) fn parked(frame: Word) -> bool {
        get(frame, FLAGS) & PARKED != 0
    }

    /// A cold Future of async `function` with its parameters.
    pub fn future_new(&mut self, function: usize, arguments: &[Word]) -> Word {
        #[cfg(feature = "sqlite-audit")]
        let _audit = self.loaded.functions[function].driver.then(|| crate::sqlite_audit::enter(12));
        let _cost = okkama_devtrace::span!("cleanup-time", "future_new");
        okkama_devtrace::count!("cleanup-count", "future_new");
        self.count(|r| format!("future {}", r.loaded.program.functions[function].symbol));
        let source = &self.loaded.program.functions[function];
        let registers = source.registers.len();
        // Programs with resources add the ownership regions (#932), the retained arguments (#578) and the inline
        // identity's two words (#931).
        let resources = self.loaded.functions[function].identity_at.is_some();
        let retained = FIXED_WORDS + registers + usize::from(self.loaded.functions[function].driver) + 2;
        let words = if resources { 1 + retained + source.params.len() + 2 } else { 1 + retained - 2 };
        self.heap.counted("async frame", 0, words);
        let frame = self.heap.allocate(words);
        // SAFETY: fresh storage of `words` words.
        unsafe {
            *(frame as *mut u64) = heap::header(heap::FRAME, Repr::Raw, function as u32);
            std::ptr::write_bytes((frame + 8) as *mut u64, 0, words - 1);
        }
        let kinds = &self.loaded.functions[function].kinds;
        for (register, kind) in kinds.iter().enumerate() {
            if matches!(kind, crate::program::Kind::Float | crate::program::Kind::Raw | crate::program::Kind::Byte) {
                set(frame, REGISTERS + register as u64 * 8, word::UNBOUND_RAW);
            }
        }
        for (index, (param, &argument)) in source.params.iter().zip(arguments).enumerate() {
            set(frame, REGISTERS + u64::from(param.0) * 8, argument);
            if resources {
                set(frame, (1 + retained + index) as u64 * 8, argument);
            }
        }
        self.future_created(frame);
        self.own_inputs(frame, arguments);
        frame
    }

    fn add_waiter(&mut self, future: Word, waiter: Word) {
        self.listen(future, waiter);
        set(waiter, AWAITING, future);
    }

    /// Add `waiter` to the frames woken when `future` settles.
    pub(crate) fn listen(&mut self, future: Word, waiter: Word) {
        let current = get(future, WAITER);
        if current == UNBOUND {
            set(future, WAITER, waiter);
        } else if heap::kind(self.heap.header_of(current)) == heap::FRAME {
            let list = self.heap.allocate_payload(Box::new(Waiters(vec![current, waiter])));
            set(future, WAITER, list);
        } else {
            self.heap.payload_mut::<Waiters>(current).expect("waiters").0.push(waiter);
        }
    }

    /// `waiter` leaves `future`, which may still run (a cancellation, `Within`, a scope's body): what the end proved
    /// through that wait may no longer hold (#1396).
    pub(crate) fn remove_waiter(&mut self, future: Word, waiter: Word) {
        self.end_changed();
        let current = get(future, WAITER);
        if current == waiter {
            set(future, WAITER, UNBOUND);
        } else if current != UNBOUND && heap::kind(self.heap.header_of(current)) == heap::PAYLOAD {
            self.heap.payload_mut::<Waiters>(current).expect("waiters").0.retain(|&w| w != waiter);
        }
    }

    /// Settle a Future and queue the frames awaiting it.
    pub(crate) fn settle(&mut self, frame: Word, state: u64, value: Word) {
        self.own_outcome(frame, state == DONE, value);
        self.publish(frame, state, value);
    }

    /// #1320: `frame`, a spawned task, failed with `failure`: findable by its record until delivered. Out of line, so
    /// `publish` stays small on the paths that settle a Future without failing.
    #[inline(never)]
    fn note_failed_task(&mut self, frame: Word, failure: Word) {
        self.failed_tasks.entry(failure).or_default().push(frame);
    }

    /// Settle a Future whose outcome is already owned: its waiters see it now.
    fn publish(&mut self, frame: Word, state: u64, value: Word) {
        // #1252: a child that has ended reads nothing it borrowed any more.
        let mut lent_to = None;
        if !self.resources.lent_holders.is_empty() {
            lent_to = self.lent_keeper_to_end(frame);
            self.release_lent_ended(frame);
        }
        set(frame, STATE, state);
        if state == DONE {
            set(frame, RESULT, value);
            // #1346: a lent child's result keeps what it borrows until the child closes, as its pins no longer do.
            if let Some(keeper) = lent_to {
                self.pin_result_borrows(frame, keeper);
            }
        } else {
            set(frame, FAILURE, value);
            // #1320: a spawned task's failure, findable by its record until delivered.
            if get(frame, FLAGS) & SPAWNED != 0 {
                self.note_failed_task(frame, value);
            }
        }
        let waiters = get(frame, WAITER);
        set(frame, WAITER, UNBOUND);
        if waiters == UNBOUND {
            // #1291: a discarding group's member nobody awaits is let go between turns, not here.
            if get(frame, FLAGS) & DISCARDING_MEMBER != 0 {
                self.resources.discarded.push(frame);
            }
            return;
        }
        // #1291: a group's wait reads no result, so a member only group waits await is let go too.
        if get(frame, FLAGS) & DISCARDING_MEMBER != 0 && self.only_group_waits(frame, waiters) {
            self.resources.discarded.push(frame);
        }
        // One waiter, the common `await`, is the frame itself: woken without
        // a vector (#440). Several are a `Waiters` list.
        if heap::kind(self.heap.header_of(waiters)) == heap::FRAME {
            self.wake_waiter(frame, waiters);
            return;
        }
        let list = std::mem::take(&mut self.heap.payload_mut::<Waiters>(waiters).expect("waiters").0);
        for waiter in list {
            self.wake_waiter(frame, waiter);
        }
    }

    /// #1291: are `waiters` (one frame or a `Waiters` list) all group waits of `frame` (`FutureGroup.wait`, a
    /// scope's while it waits for its members), which never read a member's result? A scope does read its body's
    /// result (`drivers::group_wait_reads`): that wait keeps the member. No program reaches that today (a scope's body
    /// is made inside the scope's driver, out of reach of a discarding group's `start`); the guard keeps the rule
    /// exact if one ever does.
    fn only_group_waits(&self, frame: Word, waiters: Word) -> bool {
        let group_wait = |waiter: Word| match self.intrinsics[self.function_of(waiter)] {
            Some(crate::intrinsics::Intrinsic::GroupWait) => true,
            Some(crate::intrinsics::Intrinsic::ScopeResult) => !crate::drivers::group_wait_reads(self, waiter, frame),
            _ => false,
        };
        if heap::kind(self.heap.header_of(waiters)) == heap::FRAME {
            return group_wait(waiters);
        }
        self.heap.payload::<Waiters>(waiters).is_some_and(|list| list.0.iter().all(|&waiter| group_wait(waiter)))
    }

    /// Wake `waiter`, which waited for the settled `frame`.
    fn wake_waiter(&mut self, frame: Word, waiter: Word) {
        if get(waiter, AWAITING) == frame {
            set(waiter, AWAITING, UNBOUND);
            let flags = get(waiter, FLAGS);
            if flags & CANCEL_REQUESTED != 0 && get(frame, FLAGS) & KEPT == 0 {
                set(waiter, FLAGS, flags & !AWAIT_SUSPENDED);
            }
        } else if get(waiter, FLAGS) & INBOX != 0 && !crate::drivers::settled(self, waiter, frame) {
            // A collection or a stream only listens, so a plain `await`
            // skips this; a stream serves its requests itself.
            return;
        }
        self.wake(waiter);
    }

    /// A Future that is already settled (for drivers' internal races).
    pub(crate) fn settled_new(&mut self, function: usize, state: u64, value: Word) -> Word {
        let future = self.future_new(function, &[]);
        self.settle(future, state, value);
        future
    }

    pub(crate) fn cancelled_failure(&mut self) -> Word {
        self.failure_new(FailureKind::Cancelled)
    }

    /// Run (start or resume) the body of a RUNNING frame on this stack.
    /// Returns false while it is pending; a failure that escaped the body
    /// settles the Future. A fatal engine stop is left in the context.
    pub fn run_body(&mut self, ctx: *mut Ctx, frame: Word) -> bool {
        let _cost = okkama_devtrace::span!("cleanup-time", "run_body");
        okkama_devtrace::count!("cleanup-count", "run_body");
        let function = self.function_of(frame);
        if self.loaded.functions[function].driver {
            self.running.push(frame);
            let pending = crate::drivers::drive(self, ctx, frame);
            self.running.pop();
            return !pending;
        }
        // #1332: `resume` leaves its loan open (`Runtime::lend_open`): what `ctx` held before it goes back here, on
        // every way out of the step, not right after the body returns. (A driver's frame, above, may come without a
        // context in the tests; a frame with a body always has one.)
        // SAFETY: `ctx` is the live context of this run.
        let lent = unsafe { (*ctx).runtime };
        let over = self.body_step(ctx, function, frame);
        // The store below stays after the step's last one (`running.pop`): right before it, it is the store that
        // cost 2-3 ns per resumption (#1332; swapping the two in the binary moves the cost both ways). The fence is
        // no instruction; it only keeps the optimiser from reordering the stores.
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        // SAFETY: as above.
        unsafe { (*ctx).runtime = lent };
        over
    }

    /// One step of the body of `frame`, which is not a driver's (see `run_body`). `resume` leaves `ctx.runtime`
    /// lent: `run_body` puts back what it held.
    #[inline(always)]
    fn body_step(&mut self, ctx: *mut Ctx, function: usize, frame: Word) -> bool {
        self.running.push(frame);
        if get(frame, FLAGS) & COMPLETING == 0 {
            // A compiled body's address is in the invocation table: `compile`'s frame is not worth a call (#932);
            // the seam reads it first and takes its cold branch only without code (#1120).
            let pending = match self.resume(ctx, function, frame) {
                Ok(pending) => pending,
                Err(error) => {
                    self.running.pop();
                    crate::runtime::fatal(unsafe { &mut *ctx }, self, error.0);
                    return true;
                }
            };
            let status = unsafe { (*ctx).status };
            if status == FAILED {
                let failure = unsafe {
                    (*ctx).status = OK;
                    std::mem::replace(&mut (*ctx).failure, UNBOUND)
                };
                self.complete_action(frame, FAILURE_STATE, failure);
            } else if status != OK || pending {
                self.running.pop();
                return status != OK;
            }
        }
        // The action is over: release its unretained inputs, then publish (#587). Without inputs it is
        // published already.
        if get(frame, STATE) != RUNNING {
            self.running.pop();
            return true;
        }
        self.finish_inputs(ctx, frame);
        self.running.pop();
        (unsafe { (*ctx).status } != OK) || get(frame, STATE) != RUNNING
    }

    /// #587: the action of an async body is over with `value` (a result or a failure). Its outcome is owned now,
    /// with the inputs it retains; the Future publishes it after `finish_inputs`.
    pub(crate) fn complete_action(&mut self, frame: Word, state: u64, value: Word) {
        // No inputs to release: "publish after the unretained inputs are released" holds at once (#932).
        if self.held(frame, Held::Inputs) == UNBOUND {
            self.settle(frame, state, value);
            return;
        }
        set(frame, if state == DONE { RESULT } else { FAILURE }, value);
        set(frame, FLAGS, get(frame, FLAGS) | COMPLETING | if state == DONE { RESERVED } else { 0 });
        self.own_outcome(frame, state == DONE, value);
    }

    /// #587: release the inputs a completed action does not retain, in reverse creation order, then publish. An
    /// async destroy suspends the frame; its re-entry resumes here. A destroy failure aborts a reserved result:
    /// that result's own resources are released too and the failure is published (a failed action keeps its
    /// failure, with the destroy failures as secondaries).
    fn finish_inputs(&mut self, ctx: *mut Ctx, frame: Word) {
        let status = |ctx: *mut Ctx| unsafe { (*ctx).status };
        let inputs = self.held(frame, Held::Inputs);
        if inputs != UNBOUND {
            let failure = get(frame, FAILURE);
            if self.lend_to_ctx(ctx, |ctx| rt_region_settle(ctx, frame, inputs, UNBOUND, failure)) == AWAIT_PENDING {
                return;
            }
            match status(ctx) {
                OK if failure != UNBOUND => set(frame, FAILURE, unsafe { (*ctx).scratch }),
                OK => {}
                FAILED => {
                    let cleanup = unsafe {
                        (*ctx).status = OK;
                        std::mem::replace(&mut (*ctx).failure, UNBOUND)
                    };
                    set(frame, FAILURE, cleanup);
                }
                _ => return,
            }
            self.set_held(frame, Held::Inputs, UNBOUND);
        }
        let failure = get(frame, FAILURE);
        let reserved = get(frame, FLAGS) & RESERVED != 0;
        if failure == UNBOUND {
            set(frame, FLAGS, get(frame, FLAGS) & !(COMPLETING | RESERVED));
            self.publish(frame, DONE, get(frame, RESULT));
            return;
        }
        if reserved {
            // A reserved result that a destroy failure aborted: its resources go first.
            let owned = self.held(frame, Held::Owned);
            if owned != UNBOUND {
                if self.lend_to_ctx(ctx, |ctx| rt_region_settle(ctx, frame, owned, UNBOUND, failure)) == AWAIT_PENDING {
                    return;
                }
                if status(ctx) != OK {
                    return;
                }
                set(frame, FAILURE, unsafe { (*ctx).scratch });
                self.set_held(frame, Held::Owned, UNBOUND);
            }
            set(frame, RESULT, UNBOUND);
            set(frame, FLAGS, get(frame, FLAGS) & !RESERVED);
            let failure = get(frame, FAILURE);
            self.own_outcome(frame, false, failure);
        }
        set(frame, FLAGS, get(frame, FLAGS) & !COMPLETING);
        let failure = get(frame, FAILURE);
        self.publish(frame, FAILURE_STATE, failure);
    }

    /// Mark a cancellation of a running task delivered and return its failure.
    fn deliverable_cancel(&mut self) -> Option<Word> {
        // The frames running on this stack, innermost first, up to the task.
        for index in (0..self.running.len()).rev() {
            let frame = self.running[index];
            let flags = get(frame, FLAGS);
            if flags & DELIVER_NOW != 0 {
                set(frame, FLAGS, flags & !DELIVER_NOW);
                return Some(self.cancelled_failure());
            }
            if flags & CANCEL_REQUESTED != 0 && flags & CANCEL_DELIVERED == 0 {
                set(frame, FLAGS, flags | CANCEL_DELIVERED);
                return Some(self.cancelled_failure());
            }
            if flags & (SPAWNED | SHIELDED) != 0 {
                return None;
            }
        }
        // The stack starts at a nested frame the scheduler resumed (#670):
        // its task is suspended above it, awaiting it, and a cancellation
        // requested there is delivered here.
        let &outermost = self.running.first()?;
        let task = self.requested_above(outermost)?;
        set(task, FLAGS, get(task, FLAGS) | CANCEL_DELIVERED);
        Some(self.cancelled_failure())
    }

    /// The frame with an undelivered cancellation request among the frames
    /// awaiting `frame`, and the frames awaiting those, up to their task
    /// (#670). Frames that only listen to `frame` do not count. The walk is
    /// depth first in waiter order with an explicit stack, so a deep chain of
    /// nested frames never grows the process stack.
    fn requested_above(&self, frame: Word) -> Option<Word> {
        let mut pending = Vec::new();
        self.push_waiters(frame, &mut pending);
        while let Some((awaited, waiter)) = pending.pop() {
            // A frame that only listens to `awaited` does not await it.
            if get(waiter, AWAITING) != awaited {
                continue;
            }
            let flags = get(waiter, FLAGS);
            if flags & CANCEL_REQUESTED != 0 && flags & CANCEL_DELIVERED == 0 {
                return Some(waiter);
            }
            if flags & (SPAWNED | SHIELDED) != 0 {
                continue;
            }
            self.push_waiters(waiter, &mut pending);
        }
        None
    }

    /// True when a cancellation that would reach driver `frame` is requested
    /// and not delivered: its own (a task, or an input a collection cancels),
    /// or one of the frames awaiting it up to their task, as `deliver_cancel`
    /// walks them down. A driver woken but not run yet is not parked, so the
    /// request stays here; a driver that has not published its result treats
    /// it as delivered (#1302). The single-waiter chain, the common `await`,
    /// is walked without allocating.
    pub(crate) fn cancel_requested(&self, frame: Word) -> bool {
        let flags = get(frame, FLAGS);
        if flags & CANCEL_REQUESTED != 0 {
            return flags & CANCEL_DELIVERED == 0;
        }
        // Another task's cancellation reaches a task only through
        // `cancel_running`, which sets its own request.
        if flags & (SPAWNED | SHIELDED) != 0 {
            return false;
        }
        let mut awaited = frame;
        loop {
            let waiter = get(awaited, WAITER);
            if waiter == UNBOUND {
                return false;
            }
            if heap::kind(self.heap.header_of(waiter)) != heap::FRAME {
                return self.requested_above(awaited).is_some();
            }
            if get(waiter, AWAITING) != awaited {
                return false;
            }
            let flags = get(waiter, FLAGS);
            if flags & CANCEL_REQUESTED != 0 && flags & CANCEL_DELIVERED == 0 {
                return true;
            }
            if flags & (SPAWNED | SHIELDED) != 0 {
                return false;
            }
            awaited = waiter;
        }
    }

    /// Driver `frame` declines a cancellation delivered to it, because it holds a committed taking outcome that it
    /// will publish (#1304: a Within/Before whose origin committed). That outcome was there before the request, so
    /// the `await` of `frame` takes it (KEPT keeps the waiter's re-entry, #663), and the request, which stays, is
    /// re-armed: the frame above whose request reached `frame` is marked undelivered again, and its task's next
    /// `await` raises `Cancelled` (Bible 20.5). A driver cancelled by its own request keeps it: its outcome is its own.
    pub(crate) fn decline_cancel(&mut self, frame: Word) {
        let flags = get(frame, FLAGS);
        set(frame, FLAGS, flags | KEPT);
        if flags & CANCEL_REQUESTED != 0 {
            return;
        }
        let mut pending = Vec::new();
        self.push_waiters(frame, &mut pending);
        while let Some((awaited, waiter)) = pending.pop() {
            if get(waiter, AWAITING) != awaited {
                continue;
            }
            let flags = get(waiter, FLAGS);
            if flags & CANCEL_REQUESTED != 0 && flags & CANCEL_DELIVERED != 0 {
                set(waiter, FLAGS, flags & !CANCEL_DELIVERED);
                return;
            }
            if flags & (SPAWNED | SHIELDED) != 0 {
                continue;
            }
            self.push_waiters(waiter, &mut pending);
        }
    }

    /// Push the waiters of `frame`, each paired with `frame`, so that the
    /// first waiter is popped first.
    fn push_waiters(&self, frame: Word, pending: &mut Vec<(Word, Word)>) {
        let waiters = get(frame, WAITER);
        if waiters == UNBOUND {
            return;
        }
        if heap::kind(self.heap.header_of(waiters)) == heap::FRAME {
            pending.push((frame, waiters));
            return;
        }
        let list = &self.heap.payload::<Waiters>(waiters).expect("waiters").0;
        pending.extend(list.iter().rev().map(|&waiter| (frame, waiter)));
    }

    /// Deliver a cancellation to a suspended task: its innermost waiting
    /// frame resumes and its pending `await` raises Cancelled.
    fn deliver_cancel(&mut self, ctx: *mut Ctx, task: Word) {
        let mut frame = task;
        loop {
            let awaited = get(frame, AWAITING);
            if awaited == UNBOUND {
                break;
            }
            let header = self.heap.header_of(awaited);
            if heap::kind(header) != heap::FRAME || get(awaited, STATE) != RUNNING {
                break;
            }
            if get(awaited, FLAGS) & SHIELDED != 0 {
                return;
            }
            if get(awaited, FLAGS) & SPAWNED == 0 {
                frame = awaited;
                continue;
            }
            // Structured await (#147): a spawned task that no other frame
            // awaits is cancelled with its awaiter, which keeps waiting and
            // raises Cancelled once that task has settled.
            if !self.is_driver(frame) && self.sole_awaiter(awaited, frame) {
                set(task, FLAGS, get(task, FLAGS) | CANCEL_DELIVERED);
                set(frame, FLAGS, get(frame, FLAGS) | DELIVER_NOW);
                // The await receipt (draft 3 §4.1): this waiter stays to see its own child settle.
                self.cancel_running(ctx, awaited);
                return;
            }
            break;
        }
        let awaited = get(frame, AWAITING);
        if awaited != UNBOUND {
            self.remove_waiter(awaited, frame);
            set(frame, AWAITING, UNBOUND);
        } else if !Self::parked(frame) {
            // Not waiting (or its wait already completed): the cancellation
            // stays requested for the next `await`.
            okkama_devtrace::event!("async", "cancel waits for the next await", task = format!("{task:#x}"),
                frame = format!("{frame:#x}"));
            return;
        }
        set(frame, FLAGS, get(frame, FLAGS) & !PARKED);
        set(task, FLAGS, get(task, FLAGS) | CANCEL_DELIVERED);
        set(frame, FLAGS, get(frame, FLAGS) | DELIVER_NOW);
        self.ready.push_back(frame);
    }

    /// True when no frame but `frame` awaits `future` (frames that only
    /// listen to it, such as a group's, do not count).
    fn sole_awaiter(&self, future: Word, frame: Word) -> bool {
        let waiters = get(future, WAITER);
        if waiters == UNBOUND || heap::kind(self.heap.header_of(waiters)) == heap::FRAME {
            return true;
        }
        self.heap
            .payload::<Waiters>(waiters)
            .expect("waiters")
            .0
            .iter()
            .all(|&waiter| waiter == frame || get(waiter, AWAITING) != future)
    }

    /// Resume ready frames until `root` settles (or nothing can run).
    pub fn schedule(&mut self, ctx: *mut Ctx, root: Word) {
        self.schedule_until::<false>(ctx, root, &NO_END);
    }

    /// #1367: may the program's end resume `frame`? The rule is by state, not by birth. Never a frame it gave up
    /// (`ABANDONED`). A frame that running frames await is the end's when one of them is: a Future made long before
    /// and cold until a destroy of the end awaits it runs to its end, and what only a given-up frame awaits stays
    /// with it. A frame nobody awaits is the end's when the end started it as a task (`SPAWNED`: every other running
    /// task was given up when the end began or when the root's synchronous close returned) or made it.
    ///
    /// #1394: so `frame` is the end's when a path of running waiters leads from it, through frames not given up, to
    /// a frame nobody awaits that the end started or made. Any depth of a legitimate await chain counts (before, a
    /// bound of 64 on a recursive walk made a deeper chain in a destroy of the end a false stall), and an await cycle
    /// with no such exit is never the end's. The walk is iterative and linear in the frames and waits it walks: an
    /// await chain (one running waiter per frame) is followed with no allocation, a cycle in it found by Brent's
    /// method; from a frame with several running waiters (a group's listeners) the rest is walked once per frame,
    /// with a set of the frames seen.
    ///
    /// #1396: the end asks for every frame it takes from the ready queue, so unwinding a recursion `d` deep walked
    /// O(d²) frames. The frames a true verdict walked are remembered (`EndMemo`) until the epoch changes, and a walk
    /// stops at the first of them: one walk of `d`, then one lookup per frame.
    #[cold]
    #[inline(never)]
    pub(crate) fn of_the_end(&self, frame: Word, end: &End) -> bool {
        let memo = &self.end_memo;
        let mut steps = 0;
        if !memo.on {
            let (verdict, _) = self.end_walk(frame, end, None, &mut steps);
            self.end_steps(steps);
            return verdict;
        }
        let mut proven = memo.proven.borrow_mut();
        if proven.epoch != self.end_epoch || proven.from != end.from {
            proven.frames.clear();
            (proven.epoch, proven.from) = (self.end_epoch, end.from);
        }
        let (verdict, hit) = self.end_walk(frame, end, Some(&mut proven), &mut steps);
        drop(proven);
        self.end_steps(steps);
        if hit && memo.check {
            self.end_check(frame, end);
        }
        verdict
    }

    /// #1396: the walk of `of_the_end`, stopping at a frame `memo` holds (then the second value is true: a memo hit).
    /// On a true verdict the frames of the path found join `memo`.
    fn end_walk(&self, frame: Word, end: &End, mut memo: Option<&mut Proven>, steps: &mut u64) -> (bool, bool) {
        if let Some(memo) = memo.as_deref_mut() {
            memo.path.clear();
        }
        // The chain: `tortoise` is where the cycle check stands, moved to `current` at each power of two.
        let (mut current, mut tortoise, mut power, mut lap) = (frame, frame, 1u64, 0u64);
        let found = loop {
            *steps += 1;
            if let Some(memo) = memo.as_deref_mut() {
                if memo.frames.contains(&current) {
                    break (true, true);
                }
                memo.path.push(current);
            }
            let flags = get(current, FLAGS);
            if flags & ABANDONED != 0 {
                break (false, false);
            }
            match self.running_waiters(current) {
                (0, _) => break (flags & SPAWNED != 0 || self.serial_of(current) > end.from, false),
                (1, waiter) => {
                    current = waiter;
                    if current == tortoise {
                        break (false, false);
                    }
                    lap += 1;
                    if lap == power {
                        (tortoise, power, lap) = (current, power * 2, 0);
                    }
                }
                _ => break self.of_the_end_branching(current, end, memo.as_deref_mut(), steps),
            }
        };
        if found.0 && let Some(memo) = memo {
            let Proven { frames, path, .. } = memo;
            frames.extend(path.drain(..));
        }
        found
    }

    /// `of_the_end` from a frame with several running waiters: each frame walked once. With `memo`, a frame it holds
    /// ends the walk as the end's, and the path found (after `frame`, which the caller has) goes to `memo.path`.
    #[cold]
    #[inline(never)]
    fn of_the_end_branching(&self, frame: Word, end: &End, memo: Option<&mut Proven>, steps: &mut u64)
        -> (bool, bool) {
        let mut pending = vec![frame];
        // Each frame seen, with the frame it was reached from.
        let mut parent: FastMap<Word, Word> = FastMap::default();
        parent.insert(frame, UNBOUND);
        let mut found = None;
        while let Some(current) = pending.pop() {
            if current != frame {
                *steps += 1;
                if memo.as_ref().is_some_and(|memo| memo.frames.contains(&current)) {
                    found = Some((current, true));
                    break;
                }
            }
            let flags = get(current, FLAGS);
            if flags & ABANDONED != 0 {
                continue;
            }
            let (count, _) = self.running_waiters(current);
            if count == 0 {
                if flags & SPAWNED != 0 || self.serial_of(current) > end.from {
                    found = Some((current, false));
                    break;
                }
                continue;
            }
            for &waiter in self.waiters_of(current) {
                if get(waiter, STATE) == RUNNING && !parent.contains_key(&waiter) {
                    parent.insert(waiter, current);
                    pending.push(waiter);
                }
            }
        }
        let Some((top, hit)) = found else { return (false, false) };
        if let Some(memo) = memo {
            let start = memo.path.len();
            let mut at = top;
            while at != frame {
                memo.path.push(at);
                at = parent[&at];
            }
            memo.path[start..].reverse();
        }
        (true, hit)
    }

    /// #1396: count the frames a walk of the end examined (`END_WALK_STEPS_STAT`).
    fn end_steps(&self, steps: u64) {
        self.end_memo.steps.set(self.end_memo.steps.get() + steps);
        okkama_devtrace::count!("runtime", "end walk steps", steps);
    }

    /// #1396: a memo hit said `frame` is the end's; the full walk must say so too, or a place that changes the
    /// verdict does not bump the epoch (`end_changed`).
    #[cold]
    #[inline(never)]
    fn end_check(&self, frame: Word, end: &End) {
        let (walked, _) = self.end_walk(frame, end, None, &mut 0);
        assert!(walked, "#1396: the end's memo holds frame {frame:#x} as the end's, its walk says not (epoch {}, from {})",
            self.end_epoch, end.from);
    }

    /// #1396: something that may turn a frame proven to be the end's into one that is not happened: the end's memo is
    /// stale. Called where a frame is given up (`abandon`), where a waiter leaves a running child (`remove_waiter`),
    /// where a listener that does not await settles (an `INBOX` driver), at every collection and when an end begins.
    #[inline]
    pub(crate) fn end_changed(&mut self) {
        self.end_epoch = self.end_epoch.wrapping_add(1);
    }

    /// #1367: the end gives `frame` up (`ABANDONED`): never resumed again (#1396: the memo of the end is stale).
    pub(crate) fn abandon(&mut self, frame: Word) {
        set(frame, FLAGS, get(frame, FLAGS) | ABANDONED);
        self.end_changed();
    }

    /// #1367, #1396: a program's end begins (its memo starts empty).
    pub(crate) fn end_new(&mut self) -> End {
        self.end_changed();
        End { from: self.serial_now(), awaited: false }
    }

    /// The frames listed as `frame`'s waiters (running or not).
    pub(crate) fn waiters_of(&self, frame: Word) -> &[Word] {
        let waiters = get(frame, WAITER);
        if waiters == UNBOUND {
            &[]
        } else if heap::kind(self.heap.header_of(waiters)) == heap::FRAME {
            // SAFETY: as in `get`: the waiter word of a live frame, read while nothing runs.
            std::slice::from_ref(unsafe { &*((frame + WAITER) as *const Word) })
        } else {
            &self.heap.payload::<Waiters>(waiters).expect("waiters").0
        }
    }

    /// How many of `frame`'s waiters are running, and the first of them (UNBOUND when none).
    fn running_waiters(&self, frame: Word) -> (usize, Word) {
        let mut found = (0, UNBOUND);
        for &waiter in self.waiters_of(frame) {
            if get(waiter, STATE) == RUNNING {
                if found.0 == 0 {
                    found.1 = waiter;
                }
                found.0 += 1;
            }
        }
        found
    }

    /// #1391 (N1 of Fable's review of #1367): may a timer or a native request wake the end's work? Only one whose
    /// frame the end would resume (`of_the_end`): a frame the end gave up, or one only such a frame awaits, is never
    /// resumed, so its timer or its I/O cannot make the end progress. When none can, the end's scheduler reports the
    /// stall at once instead of waiting for them (a given-up task's long sleep, or I/O that never comes). No timeout
    /// and no cancellation: what the end gave up stays where it was.
    #[cold]
    #[inline(never)]
    pub(crate) fn end_may_be_woken(&self, end: &End) -> bool {
        let mut waits = self.timers.iter().map(|&(_, frame)| frame).chain(self.io.requests.keys().copied());
        let woken = waits.any(|frame| get(frame, STATE) == RUNNING && self.of_the_end(frame, end));
        if !woken && (!self.timers.is_empty() || !self.io.requests.is_empty()) {
            okkama_devtrace::count!("runtime", "end: no wait for timers and I/O of frames it gave up");
        }
        woken
    }

    /// #1411: the frames the end skipped (`schedule_until`) that are its own now are queued again, in the order they were
    /// skipped; one that has settled or that the end gave up is forgotten. True when one was queued.
    #[cold]
    #[inline(never)]
    fn requeue_skipped(&mut self, skipped: &mut Vec<Word>, end: &End) -> bool {
        let mut queued = false;
        let mut at = 0;
        while at < skipped.len() {
            let frame = skipped[at];
            if get(frame, STATE) != RUNNING || get(frame, FLAGS) & ABANDONED != 0 {
                skipped.remove(at);
            } else if self.of_the_end(frame, end) {
                okkama_devtrace::count!("runtime", "end: a frame it skipped is its own now, queued again (#1411)");
                skipped.remove(at);
                self.ready.push_back(frame);
                queued = true;
            } else {
                at += 1;
            }
        }
        queued
    }

    /// #1395: a run's end is over and gave something up. What it gave up is never resumed, but the runtime may run again
    /// (the REPL's next cell, an embedding): a frame that only given-up frames await (a given-up task's timer, its
    /// native request, a wake still queued) is given up too, and its timer, its request and its place in the ready
    /// queue go, so that the next run neither resumes it nor waits for it. A driver forgotten so is no longer parked:
    /// a late wake of a request already sent finds it so and is dropped (`wake`). Nothing on the scheduler's path.
    #[cold]
    #[inline(never)]
    pub(crate) fn forget_abandoned(&mut self) {
        let mut waits: Vec<Word> = self.timers.iter().map(|&(_, frame)| frame).collect();
        waits.extend(self.io.requests.keys().copied());
        waits.extend(self.ready.iter().copied());
        let mut forgotten = 0u64;
        for frame in waits {
            if get(frame, FLAGS) & ABANDONED == 0 && get(frame, STATE) == RUNNING && self.only_given_up_await(frame) {
                self.abandon(frame);
                forgotten += 1;
            }
            if get(frame, FLAGS) & ABANDONED != 0 && self.is_driver(frame) {
                set(frame, FLAGS, get(frame, FLAGS) & !PARKED);
            }
        }
        let given_up = |frame: Word| get(frame, FLAGS) & ABANDONED != 0;
        self.timers.retain(|&(_, frame)| !given_up(frame));
        self.io.requests.retain(|&frame, _| !given_up(frame));
        self.io.off_reactor.retain(|&frame| !given_up(frame));
        self.ready.retain(|&frame| !given_up(frame));
        okkama_devtrace::count!("runtime", "end over: frames only given-up frames await, given up (#1395)", forgotten);
    }

    /// #1395: every path of running waiters from `frame` ends at a frame given up (`ABANDONED`), or in a cycle: no work
    /// that is not given up awaits it, now or later through them.
    fn only_given_up_await(&self, frame: Word) -> bool {
        let mut pending = vec![frame];
        let mut seen = std::collections::HashSet::from([frame]);
        while let Some(current) = pending.pop() {
            if get(current, FLAGS) & ABANDONED != 0 {
                continue;
            }
            if self.running_waiters(current).0 == 0 {
                return false;
            }
            for &waiter in self.waiters_of(current) {
                if get(waiter, STATE) == RUNNING && seen.insert(waiter) {
                    pending.push(waiter);
                }
            }
        }
        true
    }

    /// #1367: the tasks listed from `mark` on are not the end's (they ran when it
    /// began, or the root's synchronous close spawned them): given up and unlisted, as before #1367, when nothing
    /// ran after the root closed and nothing reported them.
    pub(crate) fn abandon_spawned(&mut self, mark: usize) {
        let mark = mark.min(self.spawned.len());
        for task in self.spawned.split_off(mark) {
            if get(task, STATE) == RUNNING {
                self.abandon(task);
            }
        }
        self.forget_failed_tasks();
    }

    /// The scheduler's loop. `CLEANUP` (#1367): the program's end awaits `root`, an async destroy of what the root
    /// kept. Only the end's own work is resumed (`of_the_end`): what the end gave up stays where it was, as when
    /// nothing ran after the root closed (the root closer may have destroyed what it reads). A stall is worded for that
    /// end. `schedule` compiles to the loop it always was.
    ///
    /// #1411: a frame the end does not resume when it is woken may become the end's later (a shared Future only a
    /// given-up task awaited, which a destroy of the end awaits afterwards): its wake, consumed meanwhile, would be
    /// lost. The end keeps such frames (`skipped`, local to it, rooted with the end's other values) and, when nothing
    /// is ready, queues again those that have become its own, before it waits for timers and I/O or reports a stall.
    #[inline(always)]
    fn schedule_until<const CLEANUP: bool>(&mut self, ctx: *mut Ctx, root: Word, end: &End) {
        let before = std::mem::replace(&mut self.main, root);
        self.turns::<CLEANUP>(ctx, root, end);
        self.main = before;
    }

    /// The turns of [`Runtime::schedule_until`].
    #[inline(always)]
    fn turns<const CLEANUP: bool>(&mut self, ctx: *mut Ctx, root: Word, end: &End) {
        let mut skipped: Vec<Word> = Vec::new();
        let mut looks = crate::io::Looks::new();
        while get(root, STATE) == RUNNING || get(root, STATE) == COLD {
            if (self.limits.interrupt.is_some() || self.limits.memory.is_some())
                && let Some(what) = self.over_budget() {
                    self.exhaust(unsafe { &mut *ctx }, what);
                    return;
                }
            self.poll_io();
            // #1943: failures of tasks that nothing awaits.
            if self.lost.has_news() {
                let text = self.next_lost(ctx);
                if unsafe { (*ctx).status } != OK {
                    return;
                }
                crate::lost::write(&text);
                continue;
            }
            // #1291: members discarding groups let go, between turns.
            if !self.resources.discarded.is_empty() {
                self.drain_discarded(ctx);
                if unsafe { (*ctx).status } != OK {
                    return;
                }
            }
            // #1667: sockets and timers get their turn while frames are ready.
            if looks.due() {
                self.look(&mut looks);
            }
            let Some(frame) = self.ready.pop_front() else {
                looks.waited();
                if CLEANUP && !skipped.is_empty() && self.requeue_skipped(&mut skipped, end) {
                    continue;
                }
                // #1391: the end waits only for timers and I/O that can wake its own work.
                if (!CLEANUP || self.end_may_be_woken(end)) && self.wait_external() {
                    // #1867: after the wait, so that a pause of a program about to go on finds it at a place.
                    #[cfg(not(target_family = "wasm"))]
                    if self.ready.is_empty() && self.idles(ctx) {
                        return;
                    }
                    continue;
                }
                // A runtime failure of the run, worded as the IR engine and
                // the shared diagnostic contract requires (#342).
                let ctx = unsafe { &mut *ctx };
                let what = if CLEANUP {
                    "the end of the program cannot complete: no task can make progress"
                } else {
                    "async main cannot complete: no task can make progress"
                };
                ctx.failure = self.failure_new(FailureKind::Program(what.into()));
                ctx.status = FAILED;
                return;
            };
            if get(frame, STATE) != RUNNING {
                continue;
            }
            if CLEANUP {
                if !self.of_the_end(frame, end) {
                    okkama_devtrace::count!("runtime", "end: a frame it gave up is not resumed");
                    if !skipped.contains(&frame) {
                        skipped.push(frame);
                        self.roots.push((frame, Repr::Ref));
                    }
                    continue;
                }
                if !skipped.is_empty() {
                    skipped.retain(|&kept| kept != frame);
                }
            }
            self.run_body(ctx, frame);
            if unsafe { (*ctx).status } != OK {
                return;
            }
        }
    }

    /// #1367: the program's end awaits the async destroy of `object`, an identity the root closer has just closed,
    /// with `primary` the failure so far. The destroy runs as a settling scope runs one (`rt_region_settle`):
    /// a Future of its body, shielded (shutdown's cancellation never reaches it) and observed (its failure is the
    /// close's, never a task's of its own); while it waits, the scheduler runs the frames it needs, its I/O and
    /// its timers. Its failure is linked to the primary as a secondary, or is the primary. `Err` when the engine
    /// stopped the run meanwhile (a fatal stop or an exhausted budget: its report, as before).
    #[cold]
    #[inline(never)]
    pub(crate) fn await_root_destroy(&mut self, ctx: *mut Ctx, object: Word, mut primary: Option<Word>, end: &End)
        -> Result<Option<Word>, Option<Word>> {
        okkama_devtrace::count!("runtime", "root awaits an async destroy");
        let descriptor = heap::payload(self.heap.header_of(object)) as usize;
        let destroy = self.loaded.program.objects[descriptor].destroy.expect("an async destroy").0 as usize;
        let depth = self.roots.len();
        self.roots.push((object, Repr::Ref));
        if let Some(primary) = primary {
            self.roots.push((primary, Repr::Ref));
        }
        let future = self.future_new(destroy, &[object]);
        set(future, FLAGS, get(future, FLAGS) | SHIELDED | OBSERVED);
        set(future, STATE, RUNNING);
        self.roots.push((future, Repr::Ref));
        self.run_body(ctx, future);
        if unsafe { (*ctx).status } == OK && get(future, STATE) == RUNNING {
            okkama_devtrace::count!("runtime", "root async destroy suspended");
            self.schedule_until::<true>(ctx, future, end);
        }
        self.roots.truncate(depth);
        let link = |runtime: &mut Self, primary: Option<Word>, cleanup: Word| Some(match primary {
            Some(primary) => runtime.failure_link(primary, cleanup, true),
            None => cleanup,
        });
        match unsafe { (*ctx).status } {
            OK => {}
            // Nothing could make progress: the destroy never ends; the close goes on with the root's other values.
            FAILED => {
                let stall = unsafe {
                    (*ctx).status = OK;
                    std::mem::replace(&mut (*ctx).failure, UNBOUND)
                };
                // The destroy is given up with what only it awaits: a later destroy that wakes it does not make it
                // run on, after the values it reads were destroyed.
                self.abandon(future);
                return Ok(link(self, primary, stall));
            }
            _ => return Err(primary),
        }
        if get(future, STATE) == FAILURE_STATE {
            primary = link(self, primary, get(future, FAILURE));
        }
        Ok(primary)
    }

    /// #1367: after a root close that awaited an async destroy, what that destroy left (tasks it spawned, members it
    /// let go, values it left to a new root) ends as `main`'s did: shutdown, the let-go drain and fold, the root
    /// closer again. Each new failure follows the primary in that order (#1318); none replaces it. False when the
    /// cleanup left nothing.
    #[cold]
    #[inline(never)]
    pub(crate) fn end_cleanup_round(&mut self, ctx: *mut Ctx, primary: &mut Option<Word>, end: &mut End) -> bool {
        // Fable's review, F4: a stop of the engine during an awaited destroy (fatal, exhausted budget) ends the run
        // there: no task is cancelled or resumed after it, as before #1367 nothing ran after a stop.
        if unsafe { (*ctx).status } != OK {
            return false;
        }
        if self.spawned.is_empty() && self.resources.root.is_none() && self.resources.discarded.is_empty()
            && self.let_go_failures.is_empty()
        {
            return false;
        }
        okkama_devtrace::count!("runtime", "root cleanup left work");
        let depth = self.roots.len();
        if let Some(failure) = *primary {
            self.roots.push((failure, Repr::Ref));
        }
        let mut follow = |runtime: &mut Self, failure: Word| {
            *primary = Some(match *primary {
                Some(primary) => runtime.failure_link(primary, failure, true),
                None => {
                    runtime.roots.push((failure, Repr::Ref));
                    failure
                }
            });
        };
        if let Some(failure) = self.shutdown_with::<true>(ctx, end) {
            follow(self, failure);
        }
        // A task the destroy started that cannot settle stalls the drain: that is the end's failure too, after the
        // primary, never the run's report in its place.
        if unsafe { (*ctx).status } == FAILED {
            let stall = unsafe {
                (*ctx).status = OK;
                std::mem::replace(&mut (*ctx).failure, UNBOUND)
            };
            // Reported once: the tasks that could not settle are given up, not drained again by the next round.
            self.abandon_spawned(0);
            follow(self, stall);
        }
        if unsafe { (*ctx).status } == OK && !self.resources.discarded.is_empty() {
            self.drain_discarded(ctx);
        }
        let ok = unsafe { (*ctx).status } == OK;
        let before = *primary;
        *primary = self.fold_let_go_failures(*primary, ok);
        if before.is_none() && let Some(failure) = *primary {
            self.roots.push((failure, Repr::Ref));
        }
        let mut awaited = false;
        if ok {
            (*primary, awaited) = self.close_root_awaiting(ctx, *primary, end);
        }
        self.roots.truncate(depth);
        awaited && unsafe { (*ctx).status } == OK
    }

    /// Await `future` from driver `frame`: its result, its failure, or None
    /// when `frame` now waits for it (parked; woken when it settles).
    pub(crate) fn driver_await(&mut self, ctx: *mut Ctx, frame: Word, future: Word) -> Option<Result<Word, Word>> {
        if get(future, STATE) == COLD {
            set(future, STATE, RUNNING);
            self.run_body(ctx, future);
            if unsafe { (*ctx).status } != OK {
                return None;
            }
        }
        match get(future, STATE) {
            DONE => Some(Ok(get(future, RESULT))),
            FAILURE_STATE => Some(Err(get(future, FAILURE))),
            _ => {
                self.add_waiter(future, frame);
                None
            }
        }
    }

    /// Start `future` as a spawned task (no effect unless it is cold).
    pub(crate) fn spawn(&mut self, ctx: *mut Ctx, future: Word) {
        if get(future, STATE) == COLD {
            set(future, FLAGS, get(future, FLAGS) | SPAWNED);
            set(future, STATE, RUNNING);
            self.spawned.push(future);
            #[cfg(not(target_family = "wasm"))]
            self.tell_spawned(future);
            self.run_body(ctx, future);
        }
    }

    /// Drop finished spawned tasks that shutdown no longer needs (#503): it
    /// cancels running ones and reports unobserved failures. A long-running
    /// program (a server) otherwise kept every task it ever spawned, with
    /// everything its frame refers to, as a root of every collection.
    pub(crate) fn prune_spawned(&mut self) {
        let mut kept = Vec::with_capacity(self.spawned.len());
        for &task in &self.spawned {
            let state = get(task, STATE);
            let needed = match state {
                COLD | RUNNING => true,
                // A detached driver that failed keeps its record while its INPUTS wait for the root closer.
                FAILURE_STATE => self.undelivered(task),
                // KL-1 (draft 3 §7.2, #699): a detached Future keeps its record while its outcome packet
                // waits for the root closer at shutdown.
                _ => false,
            };
            if needed {
                kept.push(task);
            }
        }
        self.spawned = kept;
        self.forget_failed_tasks();
    }

    /// #1320: drop from `failed_tasks` the tasks neither `spawned` nor `let_go_failures` keeps alive any more.
    pub(crate) fn forget_failed_tasks(&mut self) {
        if self.failed_tasks.is_empty() {
            return;
        }
        let alive: std::collections::HashSet<Word> =
            self.spawned.iter().copied().chain(self.let_go_failures.iter().map(|&(frame, _)| frame)).collect();
        self.failed_tasks.retain(|_, tasks| {
            tasks.retain(|task| alive.contains(&task));
            !tasks.is_empty()
        });
    }

    pub(crate) fn observe(future: Word) {
        set(future, FLAGS, get(future, FLAGS) | OBSERVED);
    }

    /// Was `future`'s failure delivered (it is someone's, not the run's)?
    pub(crate) fn observed(future: Word) -> bool {
        get(future, FLAGS) & OBSERVED != 0
    }

    /// #1320: `failure`, the outcome of `future`, was delivered: an `await` returned it, or a collector consumed it.
    /// `future` is delivered, and so is every spawned or let-go task whose own failure the record carries (it, its
    /// causes and secondaries): what a wrapper (`Within`, a collection, a group's `wait()`) threw or attached. The
    /// walk costs the record's size: the tasks are found in `failed_tasks`, never by scanning `spawned`. A record
    /// with no cause and no secondary (the common case, a plain cancellation) is delivered without allocating.
    #[inline]
    pub(crate) fn delivered(&mut self, future: Word, failure: Word) {
        Self::observe(future);
        if !self.failed_tasks.is_empty() {
            self.deliver_records(failure);
        }
    }

    /// `delivered`'s walk, out of line: the await paths that call `delivered` stay small (0.7.3: inlined into
    /// `await_future`, the walk cost every `await` of the `cancel` cell its frame).
    #[inline(never)]
    fn deliver_records(&mut self, failure: Word) {
        // The common record has no cause and no secondary (a plain cancellation): its own tasks, and nothing to walk.
        self.deliver_tasks_of(failure);
        let mut pending = Records::default();
        match self.failure(failure) {
            Some(record) if record.cause.is_some() || !record.secondary.is_empty() => {
                for &link in record.cause.iter().chain(&record.secondary) {
                    pending.push(link);
                }
            }
            _ => return,
        }
        // `seen` holds every record whose links were followed, so a cycle of causes and secondaries ends; a record
        // without links adds nothing, and meeting it again finds its tasks already taken. Both lists stay on the
        // stack for a record with a few links (a cancellation with its cause): no allocation per delivery.
        let mut seen = Records::default();
        seen.push(failure);
        while let Some(record_word) = pending.pop() {
            if seen.contains(record_word) {
                continue;
            }
            self.deliver_tasks_of(record_word);
            if let Some(record) = self.failure(record_word)
                && (record.cause.is_some() || !record.secondary.is_empty())
            {
                seen.push(record_word);
                for &link in record.cause.iter().chain(&record.secondary) {
                    pending.push(link);
                }
            }
        }
    }

    /// The tasks noted under `record` are delivered: each still failing with it is marked.
    fn deliver_tasks_of(&mut self, record: Word) {
        if let Some(tasks) = self.failed_tasks.remove(&record) {
            for task in tasks {
                // Only while `record` is still the task's failure: a let-go close may have given it a new one, and
                // the old record's address may since belong to another failure.
                if get(task, FAILURE) == record {
                    Self::observe(task);
                }
            }
        }
    }

    /// After the root: cancel running spawned tasks and wait for them; an
    /// unobserved failure of a spawned task (not a cancellation) is reported.
    pub fn shutdown(&mut self, ctx: *mut Ctx) -> Option<Word> {
        self.shutdown_with::<false>(ctx, &NO_END)
    }

    /// `shutdown`; `CLEANUP` (#1367): for tasks an async destroy of the root started, resuming only the end's own work
    /// (`schedule_until`) and never cancelling or waiting for a task the end gave up.
    pub(crate) fn shutdown_with<const CLEANUP: bool>(&mut self, ctx: *mut Ctx, end: &End) -> Option<Word> {
        if !self.shutdown_drain::<CLEANUP>(ctx, end) {
            return None;
        }
        let failure = self.shutdown_report();
        self.spawned.clear();
        self.lost.clear();
        self.forget_failed_tasks();
        failure
    }

    /// #1317: a let-go member's failed result destroy, before or at shutdown, fails the run: the primary when there
    /// is none, else its secondary (linking allocates nothing, so nothing is collected meanwhile). A failure someone
    /// awaited since is theirs (handled or rethrown), as for a spawned task (§20.13). `report` false: the engine
    /// stopped the run, and the list is only emptied.
    pub(crate) fn fold_let_go_failures(&mut self, mut primary: Option<Word>, report: bool) -> Option<Word> {
        self.failed_tasks.clear();
        for (frame, failure) in std::mem::take(&mut self.let_go_failures) {
            if report && !Self::observed(frame) {
                primary = Some(match primary {
                    Some(primary) => self.failure_link(primary, failure, true),
                    None => failure,
                });
            }
        }
        primary
    }

    /// Shutdown's first step: cancel every running spawned task and run the
    /// scheduler until all have settled. False when the run stopped.
    fn shutdown_drain<const CLEANUP: bool>(&mut self, ctx: *mut Ctx, end: &End) -> bool {
        loop {
            let mut pending = None;
            for index in 0..self.spawned.len() {
                let task = self.spawned[index];
                if CLEANUP && get(task, FLAGS) & ABANDONED != 0 {
                    continue;
                }
                self.cancel(ctx, task);
                if pending.is_none() && get(task, STATE) == RUNNING {
                    pending = Some(task);
                }
            }
            match pending {
                Some(task) => {
                    self.schedule_until::<CLEANUP>(ctx, task, end);
                    if unsafe { (*ctx).status } != OK {
                        return false;
                    }
                }
                None => return true,
            }
        }
    }

    /// The first undelivered failure of a spawned task, in spawn order (#1320).
    pub(crate) fn shutdown_report(&self) -> Option<Word> {
        self.spawned.iter().copied().find_map(|task| self.undelivered(task).then(|| get(task, FAILURE)))
    }

    /// #1320: `task` failed and its failure reached no one (no `await` returned it, no collector consumed it), so the
    /// run reports it. A plain cancellation is not reported (the scheduler asked for it); one carrying a secondary
    /// failure (a cleanup that failed while it unwound) is.
    pub(crate) fn undelivered(&self, task: Word) -> bool {
        get(task, STATE) == FAILURE_STATE
            && get(task, FLAGS) & OBSERVED == 0
            && !self.failure(get(task, FAILURE))
                .is_some_and(|f| matches!(f.kind, FailureKind::Cancelled) && f.secondary.is_empty())
    }

    pub(crate) fn cancel(&mut self, ctx: *mut Ctx, future: Word) {
        // A Future settles by its own rows: a cold one with its emergency failure (draft 3 §4.3).
        match get(future, STATE) {
            COLD => {
                let failure = self.cancelled_failure();
                self.settle(future, FAILURE_STATE, failure);
            }
            RUNNING => self.cancel_running(ctx, future),
            _ => {}
        }
    }

    fn cancel_running(&mut self, ctx: *mut Ctx, future: Word) {
        if get(future, FLAGS) & CANCEL_REQUESTED != 0 {
            return;
        }
        // #1304: a committed taking wait (a receive, a selection, a send whose message was taken) is finished at
        // its commit, which came before this request: its driver publishes now, before the request is recorded,
        // so the waiter's `await` takes the outcome and the request waits for its next `await` (#663).
        if let Some(driver) = self.committed_taking_below(future) {
            self.run_body(ctx, driver);
            if get(future, STATE) != RUNNING {
                return;
            }
        }
        set(future, FLAGS, get(future, FLAGS) | CANCEL_REQUESTED);
        if get(future, AWAITING) != UNBOUND || Self::parked(future) {
            self.deliver_cancel(ctx, future);
        }
    }

    /// The innermost frame of `future`'s await chain, walked as `deliver_cancel` walks it, when that frame is a
    /// committed taking driver (#1304). A spawned or shielded frame ends the walk (its own cancellation, if any,
    /// makes its own walk), except a spawned frame that is itself the committed taking driver (a receive started in
    /// a group, then awaited): its wait finished at the commit, whoever started it.
    fn committed_taking_below(&self, future: Word) -> Option<Word> {
        let mut frame = future;
        loop {
            let awaited = get(frame, AWAITING);
            if awaited == UNBOUND
                || heap::kind(self.heap.header_of(awaited)) != heap::FRAME
                || get(awaited, STATE) != RUNNING
            {
                break;
            }
            let flags = get(awaited, FLAGS);
            if flags & SHIELDED != 0 {
                return None;
            }
            if flags & SPAWNED != 0 {
                return crate::drivers::committed_taking(self, awaited).then_some(awaited);
            }
            frame = awaited;
        }
        crate::drivers::committed_taking(self, frame).then_some(frame)
    }
}



// ---- helpers called from machine code ----

unsafe fn parts<'a>(ctx: *mut Ctx) -> (&'a mut Ctx, &'a mut Runtime, crate::runtime::Held) {
    // #1333: through `derive`, which checks and holds the loan in debug builds.
    let (runtime, held) = unsafe { crate::runtime::derive(ctx) };
    (unsafe { &mut *ctx }, runtime, held)
}

/// A cold Future of async `function` with `count` argument words.
#[inline(never)]
pub extern "C" fn rt_future_new(ctx: *mut Ctx, function: u64, arguments: *const Word, count: u64) -> Word {
    okkama_devtrace::count!("runtime", "rt_future_new");
    let frame_pointer = crate::runtime::frame_pointer!();
    let (ctx, runtime, _held) = unsafe { parts(ctx) };
    let arguments = unsafe { std::slice::from_raw_parts(arguments, count as usize) };
    let future = runtime.future_new(function as usize, arguments);
    runtime.safepoint(frame_pointer, ctx, &[(future, Repr::Ref)]);
    future
}

pub const AWAIT_READY: u64 = 0;
pub const AWAIT_PENDING: u64 = 2;

/// `await future` from frame `this`: ready (value in `scratch`), failed
/// (status set), or pending (`this` now waits for it).
#[inline(never)]
pub extern "C" fn rt_await(ctx_ptr: *mut Ctx, this: Word, future: Word) -> u64 {
    okkama_devtrace::count!("runtime", "rt_await");
    await_future(ctx_ptr, this, future, false)
}

/// The await protocol; `take` consumes a delivered result (`rt_await_take`) in the same call (#932).
#[inline(never)]
fn await_future(ctx_ptr: *mut Ctx, this: Word, future: Word, take: bool) -> u64 {
    let (ctx, runtime, _held) = unsafe { parts(ctx_ptr) };
    runtime.count(|_| "await".into());
    // Re-entry after the awaited Future settled first (#663): only a
    // delivered cancellation raises. A cancellation requested after the
    // settlement stays pending for the next `await`; this one takes the
    // settled outcome.
    let flags = get(this, FLAGS);
    let reentry = flags & AWAIT_SUSPENDED != 0;
    let cancel = if reentry {
        set(this, FLAGS, flags & !(AWAIT_SUSPENDED | DELIVER_NOW));
        (flags & DELIVER_NOW != 0).then(|| runtime.cancelled_failure())
    } else {
        runtime.deliverable_cancel()
    };
    if let Some(failure) = cancel {
        ctx.failure = failure;
        ctx.status = FAILED;
        return AWAIT_READY;
    }
    if get(future, STATE) == COLD {
        set(future, STATE, RUNNING);
        runtime.run_body(ctx_ptr, future);
        let ctx = unsafe { &mut *ctx_ptr };
        if ctx.status != OK {
            return AWAIT_READY;
        }
    }
    let ctx = unsafe { &mut *ctx_ptr };
    match get(future, STATE) {
        DONE => {
            ctx.scratch = get(future, RESULT);
            if take {
                runtime.take_outcome(future);
                set(future, RESULT, UNBOUND);
                set(future, FAILURE, UNBOUND);
                set(future, STATE, CONSUMED);
            }
            AWAIT_READY
        }
        CONSUMED => {
            ctx.failure = runtime.failure_new(FailureKind::Panic("await of a consumed Future".into()));
            ctx.status = FAILED;
            AWAIT_READY
        }
        FAILURE_STATE => {
            ctx.failure = get(future, FAILURE);
            ctx.status = FAILED;
            // #1320: delivered here, not when the wait started.
            runtime.delivered(future, ctx.failure);
            AWAIT_READY
        }
        _ => {
            runtime.add_waiter(future, this);
            set(this, FLAGS, get(this, FLAGS) | AWAIT_SUSPENDED);
            AWAIT_PENDING
        }
    }
}

/// Same suspension/cancellation protocol as borrow-await. Consume only after
/// settlement was actually delivered; cancellation before delivery leaves the
/// cache for the Future's normal cleanup. Scratch carries the delivered value
/// until the JIT stores it; no safepoint intervenes after extraction. Failed
/// awaits leave their carrier in the cache for normal unwind cleanup.
#[inline(never)]
pub extern "C" fn rt_await_take(ctx_ptr: *mut Ctx, this: Word, future: Word) -> u64 {
    okkama_devtrace::count!("runtime", "rt_await_take");
    await_future(ctx_ptr, this, future, true)
}

/// `region.settle` / `region.settle_unwind` from frame `this` (#154): close
/// the region from its last identity, awaiting each async destroy shielded
/// from cancellation. Ready (the unwind failure in `scratch`; a leave's
/// destroy failure raised) or pending: `this` waits for the destroy, keeps it
/// in the region, and re-enters here when it settles.
#[inline(never)]
pub extern "C" fn rt_region_settle(ctx_ptr: *mut Ctx, this: Word, region: Word, keep: Word, failure: Word) -> u64 {
    let _cost = okkama_devtrace::span!("cleanup-time", "rt_region_settle");
    okkama_devtrace::count!("cleanup-count", "rt_region_settle");
    okkama_devtrace::count!("runtime", "rt_region_settle");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    let unwind = failure != UNBOUND;
    // #530: a region machine code never made holds nothing to settle.
    if region == UNBOUND {
        if unwind {
            unsafe { (*ctx_ptr).scratch = failure };
        }
        return AWAIT_READY;
    }
    let link = |runtime: &mut Runtime, primary: Option<Word>, cleanup: Word| match primary {
        Some(primary) => runtime.failure_link(primary, cleanup, true),
        None => cleanup,
    };
    let (settling, settled) = runtime.region_settling(region);
    let mut primary = settled.or(unwind.then_some(failure));
    if let Some(future) = settling {
        match get(future, STATE) {
            DONE => {}
            FAILURE_STATE => primary = Some(link(runtime, primary, get(future, FAILURE))),
            _ => {
                runtime.add_waiter(future, this);
                return AWAIT_PENDING;
            }
        }
        runtime.set_region_settling(region, None, primary);
    }
    // Normal exits keep at most one value: borrow its stack slot instead of allocating a Vec (#329).
    let payloads;
    let kept = if unwind {
        payloads = runtime.failure_payloads(failure);
        payloads.as_slice()
    } else if keep == UNBOUND {
        &[]
    } else {
        std::slice::from_ref(&keep)
    };
    loop {
        let (object, so_far) = match runtime.region_close_until(ctx_ptr, region, kept, primary, true) {
            crate::failures::Closed::Done(done) => {
                primary = done;
                break;
            }
            crate::failures::Closed::Async(object, so_far) => (object, so_far),
        };
        primary = so_far;
        let descriptor = heap::payload(runtime.heap.header_of(object)) as usize;
        let destroy = runtime.loaded.program.objects[descriptor].destroy.expect("an async destroy").0 as usize;
        let rooted = [Some(region), Some(this), primary, (keep != UNBOUND).then_some(keep), unwind.then_some(failure)];
        okkama_devtrace::count!("cleanup-count", "destroy root pushes", rooted.iter().flatten().count() + 1);
        let depth = runtime.roots.len();
        runtime.roots.extend(rooted.iter().flatten().map(|&word| (word, Repr::Ref)));
        let future = runtime.future_new(destroy, &[object]);
        set(future, FLAGS, get(future, FLAGS) | SHIELDED | OBSERVED);
        set(future, STATE, RUNNING);
        runtime.roots.push((future, Repr::Ref));
        runtime.run_body(ctx_ptr, future);
        runtime.roots.truncate(depth);
        if unsafe { (*ctx_ptr).status } != OK {
            return AWAIT_READY;
        }
        match get(future, STATE) {
            DONE => { okkama_devtrace::count!("cleanup-count", "destroy completed inline"); }
            FAILURE_STATE => primary = Some(link(runtime, primary, get(future, FAILURE))),
            _ => {
                okkama_devtrace::count!("cleanup-count", "destroy suspended");
                runtime.set_region_settling(region, Some(future), primary);
                runtime.add_waiter(future, this);
                return AWAIT_PENDING;
            }
        }
    }
    runtime.set_region_settling(region, None, None);
    let ctx = unsafe { &mut *ctx_ptr };
    if unwind {
        ctx.scratch = primary.unwrap_or(failure);
    } else if let Some(primary) = primary {
        ctx.failure = primary;
        ctx.status = FAILED;
    }
    AWAIT_READY
}

/// #329 `resource.settle` / `resource.settle_unwind`: a static resource with an async destroy leaves its scope
/// in the async frame `this`. The destroy runs shielded and observed, as in [`rt_region_settle`]; the frame
/// suspends while it runs and re-enters this call when it settles. On the failure path (`failure` bound) the
/// result failure is left in `scratch`; on the normal path a destroy failure fails the instruction.
#[inline(never)]
pub extern "C" fn rt_resource_settle(ctx_ptr: *mut Ctx, this: Word, object: Word, failure: Word) -> u64 {
    okkama_devtrace::count!("runtime", "rt_resource_settle");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    let unwind = failure != UNBOUND;
    let link = |runtime: &mut Runtime, primary: Option<Word>, cleanup: Word| match primary {
        Some(primary) => runtime.failure_link(primary, cleanup, true),
        None => cleanup,
    };
    let primary = match runtime.static_settling_take(this) {
        // Re-entered: the destroy this frame awaited has settled (or a wake came early).
        Some((future, primary)) => match get(future, STATE) {
            DONE => primary,
            FAILURE_STATE => Some(link(runtime, primary, get(future, FAILURE))),
            _ => {
                runtime.static_settling_put(this, future, primary);
                runtime.add_waiter(future, this);
                return AWAIT_PENDING;
            }
        },
        None => match runtime.resource_settle_start(ctx_ptr, object, unwind.then_some(failure)) {
            Err(primary) => primary,
            Ok((destroy, primary)) => {
                let depth = runtime.roots.len();
                let rooted = [Some(this), Some(object), primary, unwind.then_some(failure)];
                runtime.roots.extend(rooted.iter().flatten().map(|&word| (word, Repr::Ref)));
                let future = runtime.future_new(destroy, &[object]);
                set(future, FLAGS, get(future, FLAGS) | SHIELDED | OBSERVED);
                set(future, STATE, RUNNING);
                runtime.roots.push((future, Repr::Ref));
                runtime.run_body(ctx_ptr, future);
                runtime.roots.truncate(depth);
                if unsafe { (*ctx_ptr).status } != OK {
                    return AWAIT_READY;
                }
                match get(future, STATE) {
                    DONE => primary,
                    FAILURE_STATE => Some(link(runtime, primary, get(future, FAILURE))),
                    _ => {
                        runtime.static_settling_put(this, future, primary);
                        runtime.add_waiter(future, this);
                        return AWAIT_PENDING;
                    }
                }
            }
        },
    };
    let ctx = unsafe { &mut *ctx_ptr };
    if unwind {
        ctx.scratch = primary.unwrap_or(failure);
    } else if let Some(primary) = primary {
        ctx.failure = primary;
        ctx.status = FAILED;
    }
    AWAIT_READY
}

/// `return value` of an async body: its outcome is reserved; `run_body` settles the Future after the inputs
/// it does not retain are released (#587).
#[inline(never)]
pub extern "C" fn rt_complete(ctx: *mut Ctx, frame: Word, value: Word) {
    okkama_devtrace::count!("runtime", "rt_complete");
    let (_, runtime, _held) = unsafe { parts(ctx) };
    runtime.complete_action(frame, DONE, value);
}

/// `spawn future`: start a cold Future now, on this stack.
#[inline(never)]
pub extern "C" fn rt_spawn(ctx_ptr: *mut Ctx, future: Word) -> Word {
    okkama_devtrace::count!("runtime", "rt_spawn");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    runtime.spawn(ctx_ptr, future);
    future
}

/// `fut` operations: done, cancelled (flags) and cancel.
#[inline(never)]
pub extern "C" fn rt_fut(ctx_ptr: *mut Ctx, op: u64, future: Word) -> Word {
    okkama_devtrace::count!("runtime", "rt_fut");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    let state = get(future, STATE);
    match op {
        0 => {
            runtime.cancel(ctx_ptr, future);
            UNBOUND
        }
        1 => Word::from(state == DONE || state == FAILURE_STATE),
        _ => Word::from(
            state == FAILURE_STATE
                && matches!(runtime.failure(get(future, FAILURE)).map(|f| &f.kind), Some(FailureKind::Cancelled)),
        ),
    }
}

#[cfg(test)]
#[path = "tasks_tests.rs"]
mod tests;
