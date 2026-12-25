//! Drivers: the bodies of async natives and intrinsics (see `tasks`).
//!
//! A driver runs on each (re)entry of its frame and returns a [`Step`]. Simple
//! waits keep their progress in the frame's resume word (`primitives`
//! codes); structured ones (groups, collections, timeouts) keep a payload in
//! the driver word after the registers. Semantics follow the previous
//! engine's lowered plans (`group.rs`, `collect.rs`, `timeout.rs`, `channel.rs`,
//! `barrier.rs`, `semaphore.rs`, the `sleep_nanoseconds` native).
#![allow(unsafe_code)]

use std::collections::VecDeque;

use crate::heap::Payload;
use crate::intrinsics::{Intrinsic, call_function, call_role, thrown};
use crate::primitives::{COMPLETED, REFUSED, State, WAITING};
use crate::program::Kind;
use crate::runtime::{Ctx, FAILED, FailureKind, OK, Runtime};
use crate::tasks::{self, DELIVER_NOW, DONE, FAILURE_STATE, FLAGS, PARKED, REGISTERS, RESULT, RESUME};
use crate::word::{FastMap, FastSet, Repr, UNBOUND, Word};

#[derive(Debug)]
pub enum Step {
    Pending,
    Done(Word),
    Failed(Word),
    /// The engine stopped (status FATAL is set).
    Stop,
}
use Step::{Done, Failed, Pending, Stop};

/// Run driver `frame`; true while it is pending.
pub fn drive(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word) -> bool {
    let flags = tasks::get(frame, FLAGS);
    let deliver = flags & DELIVER_NOW != 0;
    tasks::set(frame, FLAGS, flags & !(DELIVER_NOW | PARKED));
    let function = runtime.function_of(frame);
    let source = &runtime.loaded.program.functions[function];
    let step = if source.native.is_some() {
        native(runtime, ctx, frame, function, deliver)
    } else {
        match runtime.intrinsics[function] {
            Some(Intrinsic::Worker) => crate::worker::drive(runtime, frame, deliver),
            Some(Intrinsic::WorkerPoolClose) => {
                let receiver = param(runtime, frame, function, 0);
                crate::worker::pool_close(runtime, frame, receiver)
            }
            Some(intrinsic) => intrinsic_step(runtime, ctx, frame, function, intrinsic, deliver),
            None => {
                let message = format!(
                    "intrinsic {} is not available in sparrow-core yet",
                    source.intrinsic.as_ref().map_or("", |i| i.name.as_str())
                );
                crate::runtime::fatal(unsafe { &mut *ctx }, runtime, message);
                Stop
            }
        }
    };
    match step {
        Pending => {
            tasks::set(frame, FLAGS, tasks::get(frame, FLAGS) | PARKED);
            true
        }
        Done(value) => {
            runtime.settle(frame, DONE, value);
            false
        }
        Failed(failure) => {
            runtime.settle(frame, FAILURE_STATE, failure);
            false
        }
        Stop => false,
    }
}

/// #1396: the only drivers that listen without awaiting (`INBOX`: a collection, a stream's completion) settle with
/// this step: still listed as a waiter of inputs that may run on, so the end's memo is stale. Here, not in `drive`'s
/// loop, so that the other drivers (channels, events, timers) pay nothing.
#[inline]
fn inbox_settles(runtime: &mut Runtime, step: Step) -> Step {
    if matches!(step, Done(_) | Failed(_)) {
        runtime.end_changed();
    }
    step
}

fn param(runtime: &Runtime, frame: Word, function: usize, index: usize) -> Word {
    let register = runtime.loaded.program.functions[function].params[index].0;
    tasks::get(frame, REGISTERS + u64::from(register) * 8)
}

fn resume(frame: Word) -> u64 {
    tasks::get(frame, RESUME) & 0xff
}

fn wait(frame: Word, extra: u64) {
    tasks::set(frame, RESUME, WAITING | (extra << 8));
}

/// A taking wait (#1304, Fable's ruling): its completion hands this waiter something exclusive from a shared
/// source. A channel receive, a selection, and the sender's half of the same hand-off are taking. Event, timer,
/// barrier, group waits and ordinary futures are not, nor lock and semaphore grants (a granted guard or permit
/// that is dropped gives its permit back). A taking wait is finished at its commit, not at its driver's
/// publication: what comes after the commit delivers the committed outcome and never puts it back.
pub(crate) fn taking(runtime: &Runtime, frame: Word) -> bool {
    matches!(
        runtime.intrinsics[runtime.function_of(frame)],
        Some(Intrinsic::Send | Intrinsic::Receive | Intrinsic::SelectionItem)
    )
}

/// A taking driver whose wait the other side has committed (`complete_wait(…, COMPLETED, …)`) and that has not
/// published yet. Its next run only publishes the committed outcome: no user code, safepoint or channel operation.
pub(crate) fn committed_taking(runtime: &Runtime, frame: Word) -> bool {
    taking(runtime, frame) && tasks::get(frame, tasks::STATE) == tasks::RUNNING && resume(frame) == COMPLETED
}

fn fail(runtime: &mut Runtime, kind: FailureKind) -> Step {
    Failed(runtime.failure_new(kind))
}

fn cancelled(runtime: &mut Runtime) -> Step {
    Failed(runtime.cancelled_failure())
}

/// The failure a call left in the context (or a stop).
fn call_failed(ctx: *mut Ctx) -> Result<Word, ()> {
    let ctx = unsafe { &mut *ctx };
    if ctx.status != FAILED {
        return Err(());
    }
    ctx.status = OK;
    Ok(std::mem::replace(&mut ctx.failure, UNBOUND))
}

fn native(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, deliver: bool) -> Step {
    if let Some(binding) = runtime.external[function].clone() {
        if let Err(message) = runtime.limits.permits_external(binding.symbol) {
            return fail(runtime, FailureKind::Program(message));
        }
        return native_io(runtime, ctx, frame, function, crate::host::NativeKey::Extension(binding), deliver);
    }
    let symbol = runtime.loaded.program.functions[function].native.clone().unwrap_or_default();
    let Some(native) = okkama_runtime_abi::Native::resolve(&symbol) else {
        return fail(runtime, FailureKind::Program(crate::natives::unregistered(runtime, &symbol)));
    };
    if let Err(message) = runtime.limits.permits(native) {
        return fail(runtime, FailureKind::Program(message));
    }
    if native != okkama_runtime_abi::Native::TimeSleepNanoseconds {
        if !crate::host::supported(native) {
            let message = format!("native provider {symbol} is not available in sparrow-core yet");
            crate::runtime::fatal(unsafe { &mut *ctx }, runtime, message);
            return Stop;
        }
        return native_io(runtime, ctx, frame, function, native.into(), deliver);
    }
    match resume(frame) {
        0 => {
            let source = runtime.heap.text(param(runtime, frame, function, 0));
            let canonical = source == "0"
                || (!source.is_empty() && !source.starts_with('0') && source.bytes().all(|b| b.is_ascii_digit()));
            let message = if !canonical {
                "Wait duration must be a canonical non-negative integer"
            } else {
                match source.parse::<i64>() {
                    Ok(0) => return Done(1),
                    Ok(nanos) => {
                        let deadline = crate::clock::Instant::now() + std::time::Duration::from_nanos(nanos as u64);
                        runtime.timers.push((deadline, frame));
                        wait(frame, 0);
                        return Pending;
                    }
                    Err(_) => "Wait duration exceeds the runtime timer range",
                }
            };
            // Typed native failures arrive with the provider port (stage 4).
            fail(runtime, FailureKind::Program(message.into()))
        }
        _ if deliver => {
            runtime.timers.retain(|&(_, f)| f != frame);
            cancelled(runtime)
        }
        _ => Done(1),
    }
}

/// An async native provider: start its request, then poll it on each wake.
fn native_io(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, native: crate::host::NativeKey, deliver: bool) -> Step {
    use crate::host::Start;
    let _audit = crate::sqlite_audit::enter(12);
    let started = match runtime.io.requests.get(&frame) {
        Some(&id) => {
            // A cancellation requested before the result is published counts as
            // delivered, though this frame was woken rather than parked when it
            // came (#1302): the result is withdrawn, never published, so the
            // provider takes it back (an extension's job drops without
            // `complete`). Publication happens only in this frame's own turn.
            if deliver || runtime.cancel_requested(frame) {
                // A cleanup may need the reactor whatever woke the body.
                runtime.io.off_reactor.remove(&frame);
                if !crate::host::cancel(runtime, id) {
                    runtime.io.requests.remove(&frame);
                    return cancelled(runtime);
                }
            }
            let waker = runtime.io.waker(frame);
            match crate::host::poll(runtime, native, id, &waker) {
                Some(outcome) => outcome,
                None => return Pending,
            }
        }
        None => {
            // Builtins keep their start-then-cancel order (cleanups may rely on it).
            if deliver && matches!(native, crate::host::NativeKey::Extension(_)) { return cancelled(runtime); }
            let count = runtime.loaded.program.functions[function].params.len();
            let arguments: Vec<Word> = (0..count).map(|i| param(runtime, frame, function, i)).collect();
            match crate::host::start(runtime, native, &arguments) {
                Start::Pending(id) => {
                    // An external request always suspends its caller once, even
                    // if its reply is already there (a fast worker): `spawn`
                    // returns before it, so a cancellation right after `spawn`
                    // is observed, as on the other engines. The frame is woken
                    // at once and polls the request then.
                    runtime.io.requests.insert(frame, id);
                    if crate::host::off_reactor(runtime, id) {
                        runtime.io.off_reactor.insert(frame);
                    }
                    runtime.io.waker(frame).wake();
                    return Pending;
                }
                outcome => outcome,
            }
        }
    };
    runtime.io.requests.remove(&frame);
    runtime.io.off_reactor.remove(&frame);
    match started {
        Start::Done(value) => Done(value),
        Start::Raise(failure) => Failed(failure),
        Start::Refused(message) => fail(runtime, FailureKind::Program(message)),
        Start::Pending(_) => Pending,
        Start::Stopped(refusal) => match refusal {
            crate::natives::Refusal::Failure(kind) => fail(runtime, kind),
            crate::natives::Refusal::Raise(word) => Failed(word),
            crate::natives::Refusal::Fatal(message) => {
                runtime.poisoned = true;
                crate::runtime::fatal(unsafe { &mut *ctx }, runtime, message);
                Stop
            }
            crate::natives::Refusal::Exhausted(what) => {
                runtime.exhaust(unsafe { &mut *ctx }, what);
                Stop
            }
        },
    }
}

fn intrinsic_step(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, intrinsic: Intrinsic, deliver: bool) -> Step {
    use Intrinsic::*;
    let receiver = param(runtime, frame, function, 0);
    match intrinsic {
        EventWait | TokenWait => {
            let Some(event) = runtime.event_of(receiver) else {
                let message = if intrinsic == EventWait { "Invalid async event" } else { "Invalid cancellation capability" };
                return fail(runtime, FailureKind::Program(message.into()));
            };
            if deliver {
                if resume(frame) != 0 {
                    runtime.event_unwait(&event, frame);
                }
                return cancelled(runtime);
            }
            if runtime.event_ready(&event) {
                return Done(receiver);
            }
            if resume(frame) == 0 {
                runtime.event_wait(&event, frame);
                wait(frame, 0);
            }
            Pending
        }
        LockGuard | SemaphorePermit => {
            let Some(pool) = runtime.pool_of(receiver, intrinsic == SemaphorePermit) else {
                let message = if intrinsic == LockGuard { "Invalid async lock" } else { "Cannot read field amount" };
                return fail(runtime, FailureKind::Program(message.into()));
            };
            let granted = match resume(frame) {
                0 => {
                    let mut p = pool.borrow_mut();
                    if p.remaining > 0 && p.queue.is_empty() {
                        p.remaining -= 1;
                        true
                    } else {
                        p.queue.push_back(frame);
                        false
                    }
                }
                COMPLETED => true,
                _ if deliver => {
                    crate::primitives::leave(&mut pool.borrow_mut().queue, frame);
                    return cancelled(runtime);
                }
                _ => false,
            };
            if !granted {
                wait(frame, 0);
                return Pending;
            }
            let owner = runtime.loaded.program.functions[function].intrinsic.as_ref().expect("intrinsic").objects[0].0;
            let guard = runtime.heap.object_new(owner, &[]);
            runtime.state_new(guard, State::Grant { pool, closed: false });
            // #846: a granted LockGuard or Permit is a resource (its `destroy` closes it): its identity exists before
            // the Future publishes it, so the outcome owns it and its owner's close releases the grant.
            runtime.created(owner as usize, guard);
            Done(guard)
        }
        BarrierWait => {
            let Some(barrier) = runtime.barrier_of(receiver) else {
                return fail(runtime, FailureKind::Program("Cannot read field amount".into()));
            };
            match resume(frame) {
                0 => {
                    let mut b = barrier.borrow_mut();
                    if b.broken {
                        drop(b);
                        return Failed(failure_of(runtime, function, 0));
                    }
                    let index = b.waiting.len() as i64;
                    b.waiting.push(frame);
                    if b.waiting.len() as i64 == b.parties {
                        b.generation += 1;
                        let waiting = std::mem::take(&mut b.waiting);
                        drop(b);
                        for (i, waiter) in waiting.into_iter().enumerate() {
                            if waiter != frame {
                                let arrival = runtime.heap.int(i as i64);
                                runtime.complete_wait(waiter, COMPLETED, Some(arrival));
                            }
                        }
                        return Done(runtime.heap.int(index));
                    }
                    let generation = b.generation as u64;
                    drop(b);
                    tasks::set(frame, RESULT, runtime.heap.int(index));
                    wait(frame, generation);
                    Pending
                }
                COMPLETED => Done(tasks::get(frame, RESULT)),
                REFUSED => Failed(failure_of(runtime, function, 0)),
                _ if deliver => {
                    let generation = (tasks::get(frame, RESUME) >> 8) as i64;
                    barrier.borrow_mut().waiting.retain(|&w| w != frame);
                    if barrier.borrow().generation == generation {
                        runtime.barrier_break(&barrier);
                    }
                    cancelled(runtime)
                }
                _ => Pending,
            }
        }
        Send | Receive => channel(runtime, frame, function, intrinsic == Send, deliver),
        SelectionItem => selection(runtime, frame, function, deliver),
        GroupWait | ScopeResult => group_wait(runtime, ctx, frame, function, intrinsic == ScopeResult, deliver),
        CollectAll | CollectRace | CollectFirst | TimeoutBefore | TimeoutWithin => {
            let step = collect(runtime, ctx, frame, function, intrinsic, deliver);
            inbox_settles(runtime, step)
        }
        StreamCompletion => {
            let step = completion(runtime, ctx, frame, function, deliver);
            inbox_settles(runtime, step)
        }
        _ => {
            crate::runtime::fatal(unsafe { &mut *ctx }, runtime, format!("intrinsic {intrinsic:?} is not async"));
            Stop
        }
    }
}

/// A failure throwing the `index`th related object of `function`.
fn failure_of(runtime: &mut Runtime, function: usize, index: usize) -> Word {
    let kind = thrown(runtime, function, index, &[]);
    runtime.failure_new(kind)
}

fn channel(runtime: &mut Runtime, frame: Word, function: usize, send: bool, deliver: bool) -> Step {
    let endpoint = param(runtime, frame, function, 0);
    let Some(channel) = runtime.channel_of(endpoint) else {
        return fail(runtime, FailureKind::Program("Invalid channel endpoint".into()));
    };
    let send_function = |runtime: &Runtime, sender: Word| {
        let function = runtime.function_of(sender);
        param(runtime, sender, function, 1)
    };
    match resume(frame) {
        0 => {}
        COMPLETED if send => return Done(endpoint),
        COMPLETED => return Done(tasks::get(frame, RESULT)),
        REFUSED => return Failed(failure_of(runtime, function, 0)),
        _ if deliver => {
            let mut c = channel.borrow_mut();
            crate::primitives::leave(if send { &mut c.senders } else { &mut c.receivers }, frame);
            drop(c);
            return cancelled(runtime);
        }
        _ => return Pending,
    }
    // Sending<T> and Receiving<T> of one channel agree on T only by the
    // program's types; the core holds them to one representation.
    let repr = if send {
        param_kind(runtime, function, 1).repr()
    } else {
        runtime.loaded.functions[function].result.map_or(Repr::Raw, Kind::repr)
    };
    if *channel.borrow_mut().repr.get_or_insert(repr) != repr {
        return fail(runtime, FailureKind::Program("Channel endpoints disagree on the message type".into()));
    }
    // #587 (OIR-2 §7.3): a fresh message belongs to its send until accepted, to the channel's packet while
    // buffered, and to the receiving Future from delivery on. A rendezvous hands it straight over.
    if send {
        let value = param(runtime, frame, function, 1);
        let mut c = channel.borrow_mut();
        if c.closed {
            drop(c);
            return Failed(failure_of(runtime, function, 0));
        }
        if let Some(receiver) = Runtime::pop_parked(&mut c.receivers) {
            drop(c);
            runtime.message_deliver(runtime.held(frame, tasks::Held::Inputs), receiver, value, repr);
            if tasks::get(receiver, FLAGS) & tasks::SELECTING != 0 {
                runtime.selection_commit(receiver, &channel, value);
            } else {
                runtime.complete_wait(receiver, COMPLETED, Some(value));
            }
            return Done(endpoint);
        }
        if c.messages.len() < c.capacity {
            c.messages.push_back(value);
            drop(c);
            runtime.message_accept(frame, &channel, value, repr);
            return Done(endpoint);
        }
        c.senders.push_back(frame);
        drop(c);
        wait(frame, 0);
        return Pending;
    }
    let mut c = channel.borrow_mut();
    if let Some(value) = c.messages.pop_front() {
        let packet = c.packet;
        let sender = Runtime::pop_parked(&mut c.senders);
        drop(c);
        runtime.message_deliver(packet, frame, value, repr);
        if let Some(sender) = sender {
            let payload = send_function(runtime, sender);
            channel.borrow_mut().messages.push_back(payload);
            runtime.message_accept(sender, &channel, payload, repr);
            runtime.complete_wait(sender, COMPLETED, None);
        }
        return Done(value);
    }
    if let Some(sender) = Runtime::pop_parked(&mut c.senders) {
        drop(c);
        let value = send_function(runtime, sender);
        runtime.message_deliver(runtime.held(sender, tasks::Held::Inputs), frame, value, repr);
        runtime.complete_wait(sender, COMPLETED, None);
        return Done(value);
    }
    if c.closed {
        drop(c);
        return Failed(failure_of(runtime, function, 0));
    }
    c.receivers.push_back(frame);
    drop(c);
    wait(frame, 0);
    Pending
}

// ---- Atomic channel selection (#509) ----

impl Runtime {
    /// Remove all alternatives synchronously. No user code or safepoint occurs
    /// between committing the winner, clearing PARKED and this cleanup.
    fn selection_unwait(&mut self, frame: Word) {
        let function = self.function_of(frame);
        let selector = param(self, frame, function, 0);
        let channels = self.selection_mut(selector).expect("selection").channels.clone();
        for channel in channels.iter() {
            crate::primitives::leave(&mut channel.borrow_mut().receivers, frame);
        }
    }

    fn selection_result(&mut self, frame: Word, index: usize, value: Word) -> Word {
        let function = self.function_of(frame);
        let selector = param(self, frame, function, 0);
        let selection = self.selection_mut(selector).expect("selection");
        selection.next = (index + 1) % selection.channels.len();
        let owner = self.loaded.program.functions[function].intrinsic.as_ref().expect("intrinsic").objects[0].0;
        let source = self.heap.int(index as i64);
        let item = self.heap.object_new(owner, &[source, value]);
        self.created(owner as usize, item);
        item
    }

    /// Called only for a still-parked receiver popped by a sender. The sender
    /// has transferred ownership; completion irrevocably claims this frame.
    fn selection_commit(&mut self, frame: Word, channel: &std::rc::Rc<std::cell::RefCell<crate::primitives::Channel>>, value: Word) {
        let function = self.function_of(frame);
        let selector = param(self, frame, function, 0);
        let index = self.selection_mut(selector).expect("selection").channels.iter()
            .position(|c| std::rc::Rc::ptr_eq(c, channel)).expect("registered channel");
        let item = self.selection_result(frame, index, value);
        let committed = self.complete_wait(frame, COMPLETED, Some(item));
        debug_assert!(committed);
        self.selection_unwait(frame);
    }

    /// One close cannot refuse a selector with another usable source. A
    /// suspended selection has no buffered messages; still test exhaustion
    /// explicitly so the rule remains the same as a ready scan's.
    pub(crate) fn selection_closed(&mut self, frame: Word) {
        let function = self.function_of(frame);
        let selector = param(self, frame, function, 0);
        let channels = self.selection_mut(selector).expect("selection").channels.clone();
        if channels.iter().all(|c| { let c = c.borrow(); c.closed && c.messages.is_empty() }) {
            self.complete_wait(frame, REFUSED, None);
            self.selection_unwait(frame);
        }
    }
}

fn selection(runtime: &mut Runtime, frame: Word, function: usize, deliver: bool) -> Step {
    let selector = param(runtime, frame, function, 0);
    let Some(s) = runtime.selection_mut(selector) else {
        return fail(runtime, FailureKind::Program("Invalid channel selector".into()));
    };
    match resume(frame) {
        COMPLETED | REFUSED => {
            s.pending = None;
            tasks::set(frame, FLAGS, tasks::get(frame, FLAGS) & !tasks::SELECTING);
            return if resume(frame) == COMPLETED { Done(tasks::get(frame, RESULT)) }
                else { Failed(failure_of(runtime, function, 1)) };
        }
        _ if deliver => {
            // A cancelled cold request has never reserved the selector. Never
            // clear another request's reservation (including rejected calls).
            if s.pending == Some(frame) {
                runtime.selection_unwait(frame);
                runtime.selection_mut(selector).expect("selection").pending = None;
            }
            tasks::set(frame, FLAGS, tasks::get(frame, FLAGS) & !tasks::SELECTING);
            return cancelled(runtime);
        }
        WAITING => return Pending,
        _ => {}
    }
    if s.pending.is_some() {
        return Failed(failure_of(runtime, function, 2));
    }
    let channels = s.channels.clone();
    let start = s.next;
    let owner = runtime.loaded.program.functions[function].intrinsic.as_ref().expect("intrinsic").objects[0].0;
    let payload = runtime.loaded.program.objects[owner as usize].fields[1].1;
    let repr = Kind::of(&runtime.loaded.program, payload).repr();
    let mut open = false;
    for offset in 0..channels.len() {
        let index = (start + offset) % channels.len();
        let channel = &channels[index];
        let mut c = channel.borrow_mut();
        if *c.repr.get_or_insert(repr) != repr {
            drop(c);
            return fail(runtime, FailureKind::Program("Channel endpoints disagree on the message type".into()));
        }
        if let Some(value) = c.messages.pop_front() {
            let packet = c.packet;
            let sender = Runtime::pop_parked(&mut c.senders);
            drop(c);
            runtime.message_deliver(packet, frame, value, repr);
            if let Some(sender) = sender {
                let payload = param(runtime, sender, runtime.function_of(sender), 1);
                channel.borrow_mut().messages.push_back(payload);
                runtime.message_accept(sender, channel, payload, repr);
                runtime.complete_wait(sender, COMPLETED, None);
            }
            return Done(runtime.selection_result(frame, index, value));
        }
        if let Some(sender) = Runtime::pop_parked(&mut c.senders) {
            drop(c);
            let value = param(runtime, sender, runtime.function_of(sender), 1);
            runtime.message_deliver(runtime.held(sender, tasks::Held::Inputs), frame, value, repr);
            runtime.complete_wait(sender, COMPLETED, None);
            return Done(runtime.selection_result(frame, index, value));
        }
        open |= !c.closed;
    }
    if !open {
        return Failed(failure_of(runtime, function, 1));
    }
    runtime.selection_mut(selector).expect("selection").pending = Some(frame);
    tasks::set(frame, FLAGS, tasks::get(frame, FLAGS) | tasks::SELECTING);
    for channel in channels.iter() {
        let mut c = channel.borrow_mut();
        if !c.closed { c.receivers.push_back(frame); }
    }
    wait(frame, 0);
    Pending
}

fn param_kind(runtime: &Runtime, function: usize, index: usize) -> Kind {
    let f = &runtime.loaded.program.functions[function];
    runtime.loaded.functions[function].kinds[f.params[index].0 as usize]
}

// ---- structured drivers: state payloads ----

fn state<T: Payload>(runtime: &mut Runtime, frame: Word) -> Option<&mut T> {
    let slot = tasks::get(frame, runtime.driver_slot(frame));
    if slot == UNBOUND {
        return None;
    }
    runtime.heap.payload_mut::<T>(slot)
}

fn set_state(runtime: &mut Runtime, frame: Word, payload: Box<dyn Payload>) {
    let object = runtime.heap.allocate_payload(payload);
    let slot = runtime.driver_slot(frame);
    tasks::set(frame, slot, object);
}

#[derive(Debug)]
struct GroupWait {
    /// 0 start, 1 body pending (scope), 2 members, 3 scope cleanup.
    phase: u8,
    group: Word,
    /// A scope owns its internal group and body Future until all children
    /// settle; the body receives a borrowed supervising capability.
    resources: Word,
    body: Word,
    value: Word,
    value_repr: Repr,
    external: Option<Word>,
    entries: Vec<Word>,
    index: usize,
}
impl Payload for GroupWait {
    fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        visit(self.group, Repr::Ref);
        visit(self.resources, Repr::Ref);
        visit(self.body, Repr::Ref);
        visit(self.value, self.value_repr);
        if let Some(external) = self.external {
            visit(external, Repr::Ref);
        }
        self.entries.iter().for_each(|&e| visit(e, Repr::Ref));
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// #1291: does group wait `waiter` (`GroupWait` or `ScopeResult`) read `child`'s result? Only a scope reads one, its
/// body's (phase 1); a group's members are only observed. A wait without its state yet has not started reading.
pub(crate) fn group_wait_reads(runtime: &Runtime, waiter: Word, child: Word) -> bool {
    let slot = tasks::get(waiter, runtime.driver_slot(waiter));
    slot != UNBOUND && runtime.heap.payload::<GroupWait>(slot).is_some_and(|wait| wait.body == child)
}

/// `FutureGroup.wait` and `FutureScope.outcome`: run the scope body (scope
/// only), then wait for every member; a failure from outside (the body's, a
/// cancellation) cancels the group and is reported after it.
fn group_wait(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, scope: bool, deliver: bool) -> Step {
    let receiver = param(runtime, frame, function, 0);
    if state::<GroupWait>(runtime, frame).is_none() {
        let value_repr = runtime.loaded.functions[function].result.map_or(Repr::Raw, Kind::repr);
        let group = if scope {
            let owner = runtime.loaded.program.functions[function].intrinsic.as_ref().expect("intrinsic").objects[0].0;
            let group = runtime.heap.object_new(owner, &[]);
            runtime.created(owner as usize, group);
            runtime.state_new(group, State::Group(Default::default()));
            group
        } else {
            receiver
        };
        let resources = if scope {
            let resources = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + crate::failures::REGION_SLOTS]);
            runtime.region_add(resources, group, true);
            resources
        } else { UNBOUND };
        let wait = GroupWait {
            phase: if scope { 0 } else { 2 },
            group,
            resources,
            body: UNBOUND,
            value: if value_repr == Repr::Raw { crate::word::UNBOUND_RAW } else { UNBOUND },
            value_repr,
            external: None,
            entries: Vec::new(),
            index: 0,
        };
        set_state(runtime, frame, Box::new(wait));
        if !scope {
            seal(runtime, frame);
        }
    }
    if scope && state::<GroupWait>(runtime, frame).expect("group wait").phase == 3 {
        return scope_cleanup(runtime, ctx, frame, deliver);
    }
    let group = state::<GroupWait>(runtime, frame).expect("group wait").group;
    if state::<GroupWait>(runtime, frame).expect("group wait").phase == 0 {
        let action = runtime.heap.field(receiver, 0);
        let body = runtime.lend_to_ctx(ctx, |ctx| crate::runtime::rt_call_closure(ctx, action, &group, 1));
        let s = state::<GroupWait>(runtime, frame).expect("group wait");
        s.phase = 1;
        match unsafe { (*ctx).status } {
            OK => {
                s.body = body;
                let resources = s.resources;
                runtime.region_add(resources, body, true);
            }
            _ => match call_failed(ctx) {
                Ok(failure) => {
                    s.external = Some(failure);
                    body_done(runtime, ctx, frame, group);
                }
                Err(()) => return Stop,
            },
        }
    }
    if state::<GroupWait>(runtime, frame).expect("group wait").phase == 1 {
        let body = state::<GroupWait>(runtime, frame).expect("group wait").body;
        let outcome = if deliver {
            runtime.remove_waiter(body, frame);
            tasks::set(frame, tasks::AWAITING, UNBOUND);
            Some(Err(runtime.cancelled_failure()))
        } else {
            runtime.driver_await(ctx, frame, body)
        };
        if unsafe { (*ctx).status } != OK {
            return Stop;
        }
        match outcome {
            None => return Pending,
            Some(Ok(value)) => state::<GroupWait>(runtime, frame).expect("group wait").value = value,
            Some(Err(failure)) => state::<GroupWait>(runtime, frame).expect("group wait").external = Some(failure),
        }
        body_done(runtime, ctx, frame, group);
        return group_members(runtime, ctx, frame, scope, false);
    }
    group_members(runtime, ctx, frame, scope, deliver)
}

/// After the scope body: cancel the group when it failed, then wait.
fn body_done(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, group: Word) {
    if state::<GroupWait>(runtime, frame).expect("group wait").external.is_some() {
        runtime.group_cancel(ctx, group);
    }
    seal(runtime, frame);
}

fn seal(runtime: &mut Runtime, frame: Word) {
    let group = state::<GroupWait>(runtime, frame).expect("group wait").group;
    let entries = match runtime.group_mut(group) {
        Some(g) => {
            g.sealed = true;
            g.entries.clone()
        }
        None => Vec::new(),
    };
    let s = state::<GroupWait>(runtime, frame).expect("group wait");
    s.entries = entries;
    s.index = 0;
    s.phase = 2;
}

fn group_members(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, scope: bool, deliver: bool) -> Step {
    let group = state::<GroupWait>(runtime, frame).expect("group wait").group;
    if runtime.group_mut(group).is_none() {
        return fail(runtime, FailureKind::Program("Invalid future group".into()));
    }
    let mut deliver = deliver;
    loop {
        let s = state::<GroupWait>(runtime, frame).expect("group wait");
        let Some(&child) = s.entries.get(s.index) else {
            break;
        };
        // #1291: a child its discarding group let go has settled (and may be closed): nothing to wait for.
        if tasks::get(child, tasks::FLAGS) & tasks::DISCARDED != 0 {
            s.index += 1;
            continue;
        }
        let outcome = if deliver {
            deliver = false;
            runtime.remove_waiter(child, frame);
            tasks::set(frame, tasks::AWAITING, UNBOUND);
            Some(Err(runtime.cancelled_failure()))
        } else {
            runtime.driver_await(ctx, frame, child)
        };
        if unsafe { (*ctx).status } != OK {
            return Stop;
        }
        match outcome {
            None => return Pending,
            Some(Err(failure)) if tasks::get(child, tasks::FAILURE) != failure || tasks::get(child, tasks::STATE) != FAILURE_STATE => {
                // A failure from outside the member: cancel the group, keep waiting.
                runtime.group_cancel(ctx, group);
                let s = state::<GroupWait>(runtime, frame).expect("group wait");
                if !scope || s.external.is_none() {
                    s.external = Some(failure);
                }
            }
            Some(_) => state::<GroupWait>(runtime, frame).expect("group wait").index += 1,
        }
    }
    // Finish: the first unexpected member failure is primary, others attach.
    let cached = runtime.group_mut(group).expect("group").result;
    let result = match cached {
        Some(result) => result,
        None => {
            let (entries, owned) = {
                let g = runtime.group_mut(group).expect("group");
                (g.entries.clone(), g.owned.clone())
            };
            let mut primary: Option<Word> = None;
            for (entry, owned) in entries.into_iter().zip(owned) {
                match tasks::get(entry, tasks::STATE) {
                    DONE => {}
                    // #1291: let go (and closed) by a discarding group that also listed it: settled.
                    _ if tasks::get(entry, tasks::FLAGS) & tasks::DISCARDED != 0 => {}
                    FAILURE_STATE => {
                        let failure = tasks::get(entry, tasks::FAILURE);
                        let quiet = runtime.failure(failure).is_some_and(|f| matches!(f.kind, FailureKind::Cancelled) && f.secondary.is_empty());
                        if owned && quiet {
                            continue;
                        }
                        match primary {
                            Some(first) if first != failure => {
                                runtime.failure_link(first, failure, true);
                            }
                            Some(_) => {}
                            None => primary = Some(failure),
                        }
                    }
                    _ => {
                        crate::runtime::fatal(unsafe { &mut *ctx }, runtime, "group finished with running child".into());
                        return Stop;
                    }
                }
            }
            let result = primary.map_or(Ok(group), Err);
            runtime.group_mut(group).expect("group").result = Some(result);
            result
        }
    };
    let s = state::<GroupWait>(runtime, frame).expect("group wait");
    let external = s.external;
    if scope {
        let primary = match (external, result) {
            (Some(external), Err(failed)) if failed != external => Some(runtime.failure_link(external, failed, true)),
            (Some(external), _) => Some(external),
            (None, Err(failed)) => Some(failed),
            (None, Ok(_)) => None,
        };
        let s = state::<GroupWait>(runtime, frame).expect("group wait");
        s.external = primary;
        s.phase = 3;
        return scope_cleanup(runtime, ctx, frame, false);
    }
    if let Some(external) = external {
        if let Err(failed) = result
            && failed != external {
                runtime.failure_link(external, failed, true);
            }
        return Failed(external);
    }
    match result {
        Err(failure) => Failed(failure),
        Ok(_) => Done(param(runtime, frame, runtime.function_of(frame), 0)),
    }
}

/// Close the scope's internal ownership packet, preserving only the published
/// body result (or failure). Async destroys use the ordinary shielded settle.
fn scope_cleanup(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, deliver: bool) -> Step {
    if deliver && state::<GroupWait>(runtime, frame).expect("group wait").external.is_none() {
        let failure = runtime.cancelled_failure();
        state::<GroupWait>(runtime, frame).expect("group wait").external = Some(failure);
    }
    let s = state::<GroupWait>(runtime, frame).expect("group wait");
    let (resources, value, primary) = (s.resources, s.value, s.external);
    let keep = if s.value_repr == Repr::Ref && primary.is_none() { value } else { UNBOUND };
    match runtime.lend_to_ctx(ctx, |ctx| tasks::rt_region_settle(ctx, frame, resources, keep, primary.unwrap_or(UNBOUND))) {
        tasks::AWAIT_PENDING => Pending,
        _ if unsafe { (*ctx).status } != OK => match call_failed(ctx) {
            Ok(failure) => Failed(failure),
            Err(()) => Stop,
        },
        _ if primary.is_some() => Failed(unsafe { (*ctx).scratch }),
        _ => Done(value),
    }
}

// ---- collections: AllFutures, Raced, FirstSuccessful, Before/Within ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Strategy {
    All,
    Race,
    First,
    Timeout,
}

#[derive(Debug)]
struct Collection {
    strategy: Strategy,
    started: bool,
    entries: Vec<Word>,
    consumed: Vec<bool>,
    cancelled: Vec<bool>,
    /// Inputs not consumed yet.
    remaining: usize,
    /// Settled inputs in the order they are consumed: those settled at the
    /// start by input position, then the rest as they settle (#443).
    ready: VecDeque<usize>,
    /// Inputs that settled since the frame last ran, in settlement order.
    /// The frame listens once to every unsettled input, and `settled` fills
    /// this, so a run costs the settled inputs, not all of them.
    inbox: Vec<Word>,
    /// (input, position), sorted: the positions of a settled input.
    positions: Vec<(Word, usize)>,
    winner: Option<Word>,
    winner_repr: Repr,
    /// Failures in the order observed, each once.
    failures: Vec<Word>,
    /// The failures already in `failures` (#445).
    failed: FastSet<Word>,
    external: Option<Word>,
    finishing: bool,
    /// Within/Before: the timer won and the origin was asked to stop; its `TimedOut` is `failures[0]` (#1335). A bool,
    /// like `independent`, so that the payload stays 256 bytes: 24 more cost `AllFutures` ~1% instructions.
    timed_out: bool,
    /// Within/Before: the origin's cancellation had been requested by somebody else before the timer won.
    independent: bool,
}
impl Payload for Collection {
    fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        self.entries.iter().chain(&self.failures).chain(&self.external).for_each(|&w| visit(w, Repr::Ref));
        if let Some(winner) = self.winner {
            visit(winner, self.winner_repr);
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

fn collection(runtime: &mut Runtime, frame: Word) -> &mut Collection {
    state::<Collection>(runtime, frame).expect("collection")
}

/// `future`, which the INBOX driver `frame` listens to, settled. A
/// collection queues it and is woken (#443). A `completion()` request
/// listens for its stream: the stream queues it and serves its waiting
/// requests now, and the listening frame is not woken (#444).
pub(crate) fn settled(runtime: &mut Runtime, frame: Word, future: Word) -> bool {
    if let Some(c) = state::<Collection>(runtime, frame) {
        c.inbox.push(future);
        return true;
    }
    let function = runtime.function_of(frame);
    if runtime.intrinsics[function] != Some(Intrinsic::StreamCompletion) {
        return true;
    }
    let receiver = param(runtime, frame, function, 0);
    if let Some(stream) = runtime.stream_mut(receiver) {
        stream.inbox.push(future);
        runtime.stream_poll(receiver, UNBOUND);
    }
    false
}

fn collect(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, intrinsic: Intrinsic, deliver: bool) -> Step {
    let receiver = param(runtime, frame, function, 0);
    if state::<Collection>(runtime, frame).is_none() {
        let strategy = match intrinsic {
            Intrinsic::CollectAll => Strategy::All,
            Intrinsic::CollectRace => Strategy::Race,
            Intrinsic::CollectFirst => Strategy::First,
            _ => Strategy::Timeout,
        };
        let winner_repr = runtime.loaded.functions[function].result.map_or(Repr::Raw, Kind::repr);
        let payload = Collection {
            strategy,
            started: false,
            entries: Vec::new(),
            consumed: Vec::new(),
            cancelled: Vec::new(),
            remaining: 0,
            ready: VecDeque::new(),
            inbox: Vec::new(),
            positions: Vec::new(),
            winner: None,
            winner_repr,
            failures: Vec::new(),
            failed: FastSet::default(),
            external: None,
            finishing: false,
            timed_out: false,
            independent: false,
        };
        set_state(runtime, frame, Box::new(payload));
        let step = if strategy == Strategy::Timeout {
            timeout_start(runtime, ctx, frame, function, intrinsic == Intrinsic::TimeoutBefore)
        } else {
            collect_start(runtime, ctx, frame, function, receiver)
        };
        if let Some(step) = step {
            return step;
        }
        let entries = collection(runtime, frame).entries.clone();
        for &entry in &entries {
            runtime.spawn(ctx, entry);
            if unsafe { (*ctx).status } != OK {
                return Stop;
            }
        }
        let c = collection(runtime, frame);
        c.consumed = vec![false; entries.len()];
        c.cancelled = vec![false; entries.len()];
        c.remaining = entries.len();
        c.started = true;
        // Inputs settled by now go first, by input position. The frame then
        // listens once to each unsettled input; `settled` reports them in
        // settlement order, which is the order they are consumed in.
        let mut pending = Vec::new();
        for (index, &entry) in entries.iter().enumerate() {
            if matches!(tasks::get(entry, tasks::STATE), DONE | FAILURE_STATE) {
                c.ready.push_back(index);
            } else {
                pending.push(entry);
            }
        }
        c.positions = entries.iter().enumerate().map(|(index, &entry)| (entry, index)).collect();
        c.positions.sort_unstable();
        pending.sort_unstable();
        pending.dedup();
        tasks::set(frame, FLAGS, tasks::get(frame, FLAGS) | tasks::INBOX);
        for entry in pending {
            runtime.listen(entry, frame);
        }
    }
    if deliver {
        if timeout_committed_taking(runtime, ctx, frame, function) {
            // The committed origin wins; the cancellation waits for the next await (#1304).
            runtime.decline_cancel(frame);
        } else {
            let failure = runtime.cancelled_failure();
            collection(runtime, frame).external = Some(failure);
            cancel_collection(runtime, ctx, frame);
        }
    }
    loop {
        let c = collection(runtime, frame);
        if !c.inbox.is_empty() {
            let mut inbox = std::mem::take(&mut c.inbox);
            for &future in &inbox {
                let first = c.positions.partition_point(|&(entry, _)| entry < future);
                for &(entry, index) in &c.positions[first..] {
                    if entry != future {
                        break;
                    }
                    c.ready.push_back(index);
                }
            }
            inbox.clear();
            c.inbox = inbox;
        }
        match c.ready.pop_front() {
            Some(index) => consume(runtime, ctx, frame, function, index),
            None if c.remaining > 0 => return Pending,
            None => break,
        }
    }
    collect_finish(runtime, ctx, frame, function)
}

/// Read the origins of a collection through their sequence role; None when
/// the entries are ready to start.
fn collect_start(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, receiver: Word) -> Option<Step> {
    // The sequence's own `size` and `item`, called as helpers. Each origin joins the collection at once, so
    // the next call's collection keeps it.
    let program = &runtime.loaded.program;
    let receiver_type = program.functions[function].registers[program.functions[function].params[0].0 as usize];
    let Some(okkama_sparrow::Type::Object(owner)) = program.ty(receiver_type) else {
        return Some(fail(runtime, FailureKind::Program("invalid collection receiver".into())));
    };
    let Some(okkama_sparrow::Type::Role(role)) = program.ty(program.objects[owner.0 as usize].fields[0].1) else {
        return Some(fail(runtime, FailureKind::Program("invalid collection origins".into())));
    };
    let role = role.0;
    let methods = &program.roles[role as usize].methods;
    let size_slot = methods.iter().position(|m| m.name == "size")? as u32;
    let item_slot = methods.iter().position(|m| m.name == "item")? as u32;
    let sequence = runtime.heap.field(receiver, 0);
    let Some(size) = call_role(ctx, runtime, sequence, role, size_slot, &[]) else {
        return Some(call_failed(ctx).map_or(Stop, Failed));
    };
    let size = runtime.small_or_big(size).unwrap_or(0).max(0);
    if size == 0 && collection(runtime, frame).strategy != Strategy::All {
        return Some(Failed(failure_of(runtime, function, 0)));
    }
    for index in 0..size {
        let position = runtime.heap.int(index);
        let Some(item) = call_role(ctx, runtime, sequence, role, item_slot, &[position]) else {
            return Some(call_failed(ctx).map_or(Stop, Failed));
        };
        runtime.driver_input(frame, item);
        collection(runtime, frame).entries.push(item);
    }
    None
}

/// Before/Within: race the origin against a timer future from the clock.
fn timeout_start(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, before: bool) -> Option<Step> {
    let receiver = param(runtime, frame, function, 0);
    let origin = runtime.heap.field(receiver, 0);
    runtime.spawn(ctx, origin);
    if unsafe { (*ctx).status } != OK {
        return Some(Stop);
    }
    match tasks::get(origin, tasks::STATE) {
        DONE => return Some(Done(tasks::get(origin, RESULT))),
        FAILURE_STATE => return Some(Failed(tasks::get(origin, tasks::FAILURE))),
        _ => {}
    }
    collection(runtime, frame).entries.push(origin);
    let helpers: Vec<usize> = runtime.loaded.program.functions[function]
        .intrinsic
        .as_ref()
        .expect("intrinsic")
        .helpers
        .iter()
        .map(|h| h.0 as usize)
        .collect();
    let offset = if before { 2 } else { 0 };
    let clock = runtime.heap.field(receiver, 2);
    let timer = (|| {
        let mut limit = runtime.heap.field(receiver, 1);
        if before {
            let now = helper_call(ctx, runtime, helpers[0], &[clock])?;
            runtime.roots.push((now, Repr::Ref));
            let remaining = helper_call(ctx, runtime, helpers[1], &[limit, now]);
            runtime.roots.pop();
            limit = remaining?;
        }
        runtime.roots.push((limit, Repr::Ref));
        let amount = helper_call(ctx, runtime, helpers[offset], &[limit]);
        let result = amount.and_then(|amount| {
            if runtime.rational(amount).sign() > 0 {
                helper_call(ctx, runtime, helpers[offset + 1], &[clock, limit]).map(Some)
            } else {
                Some(None)
            }
        });
        runtime.roots.pop();
        result
    })();
    let timer = match timer {
        Some(Some(timer)) => timer,
        // Already expired: the timer has won.
        Some(None) => runtime.settled_new(function, DONE, timer_value(runtime, function)),
        None => match call_failed(ctx) {
            Ok(failure) => runtime.settled_new(function, FAILURE_STATE, failure),
            Err(()) => return Some(Stop),
        },
    };
    collection(runtime, frame).entries.push(timer);
    None
}

/// A helper call of a driver: a plain call of `function`.
fn helper_call(ctx: *mut Ctx, runtime: &mut Runtime, function: usize, args: &[Word]) -> Option<Word> {
    call_function(ctx, runtime, function, args)
}

/// An inert result word for a settled timer stand-in of `function`.
fn timer_value(runtime: &Runtime, function: usize) -> Word {
    match runtime.loaded.functions[function].result {
        Some(Kind::Float | Kind::Raw | Kind::Byte) => crate::word::UNBOUND_RAW,
        _ => UNBOUND,
    }
}

fn cancel_collection(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word) {
    let c = collection(runtime, frame);
    c.finishing = true;
    let entries = c.entries.clone();
    let mut seen = std::collections::HashSet::new();
    for (index, entry) in entries.into_iter().enumerate() {
        let settled = matches!(tasks::get(entry, tasks::STATE), DONE | FAILURE_STATE);
        if seen.contains(&entry) || !settled {
            seen.insert(entry);
            collection(runtime, frame).cancelled[index] = true;
            runtime.cancel(ctx, entry);
        }
    }
}

fn consume(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, index: usize) {
    // A timeout's cancellation cannot abandon an irrevocably received value,
    // even if its timer notification was queued before origin publication.
    if index == 1 {
        let c = collection(runtime, frame);
        if c.strategy == Strategy::Timeout && !c.finishing && !c.consumed[0]
            && tasks::get(c.entries[1], tasks::STATE) == DONE
        {
            // Published means delivered (#1302, Bible 20.5): an origin that has
            // settled, with a value or a failure, wins over a timer whose
            // notification was queued first, whatever the origin is.
            let origin = c.entries[0];
            let timer = c.entries[1];
            okkama_devtrace::event!("async", "timeout timer consumed", origin = origin_progress(runtime, origin),
                timer = format!("{timer:#x}"));
            if matches!(tasks::get(origin, tasks::STATE), DONE | FAILURE_STATE) {
                consume(runtime, ctx, frame, function, 0);
                let c = collection(runtime, frame);
                c.ready.retain(|&index| index != 0);
                c.inbox.retain(|&entry| entry != origin);
            } else {
                timeout_committed_taking(runtime, ctx, frame, function);
            }
        }
    }
    let entry = collection(runtime, frame).entries[index];
    let mut result = match tasks::get(entry, tasks::STATE) {
        DONE => Ok(tasks::get(entry, RESULT)),
        _ => Err(tasks::get(entry, tasks::FAILURE)),
    };
    let c = collection(runtime, frame);
    if c.strategy == Strategy::Timeout && timeout_result(runtime, frame, function, index, &mut result) {
        return;
    }
    let ignore = match result {
        Err(failure) => {
            let quiet = runtime.failure(failure).is_some_and(|f| matches!(f.kind, FailureKind::Cancelled) && f.secondary.is_empty());
            let c = collection(runtime, frame);
            (c.cancelled[index] && quiet)
                || (c.finishing && c.external.is_none() && c.strategy != Strategy::All && !c.cancelled[index])
        }
        Ok(_) => false,
    };
    let c = collection(runtime, frame);
    debug_assert!(!c.consumed[index], "input {index} consumed twice");
    c.consumed[index] = true;
    c.remaining -= 1;
    let mut cancel = false;
    // #1320: a failure the collector passes over by design (a race's loser, an entry settling after the winner) is
    // delivered to it; one it throws or attaches is delivered with its result.
    if ignore && let Err(failure) = result {
        runtime.delivered(entry, failure);
    }
    let c = collection(runtime, frame);
    match result {
        Ok(value) if !c.finishing && c.strategy != Strategy::All => {
            if c.strategy == Strategy::First {
                // The failures it passed over before this success are handled: delivered to it.
                c.failures.clear();
                c.failed.clear();
                let entries = c.entries.clone();
                let consumed = c.consumed.clone();
                for (entry, consumed) in entries.into_iter().zip(consumed) {
                    if consumed && tasks::get(entry, tasks::STATE) == FAILURE_STATE {
                        runtime.delivered(entry, tasks::get(entry, tasks::FAILURE));
                    }
                }
            }
            let c = collection(runtime, frame);
            c.winner = Some(value);
            cancel = true;
        }
        Err(failure) if !ignore => {
            if c.failed.insert(failure) {
                c.failures.push(failure);
            }
            if !c.finishing && c.strategy != Strategy::First {
                cancel = true;
            }
        }
        _ => {}
    }
    if cancel {
        cancel_collection(runtime, ctx, frame);
    }
}

/// How far `origin` had got when a timeout looked at it (devtrace `async`): settled, or the innermost frame of its
/// await chain, as `deliver_cancel` walks it: a parked driver (a cancellation reaches it), a driver woken and not
/// run, or a frame whose own `await` has finished (a cancellation waits for its next `await`, Bible 20.5).
fn origin_progress(runtime: &Runtime, origin: Word) -> String {
    match tasks::get(origin, tasks::STATE) {
        DONE => return "settled value".into(),
        FAILURE_STATE => return "settled failure".into(),
        _ => {}
    }
    let mut frame = origin;
    let mut depth = 0;
    loop {
        let awaited = tasks::get(frame, tasks::AWAITING);
        if awaited == UNBOUND
            || crate::heap::kind(runtime.heap.header_of(awaited)) != crate::heap::FRAME
            || tasks::get(awaited, tasks::STATE) != tasks::RUNNING
        {
            break;
        }
        frame = awaited;
        depth += 1;
    }
    let function = runtime.function_of(frame);
    let symbol = &runtime.loaded.program.functions[function].symbol;
    let how = if !runtime.loaded.functions[function].driver {
        if tasks::get(frame, tasks::AWAITING) == UNBOUND { "await finished" } else { "awaiting" }
    } else if Runtime::parked(frame) {
        "driver parked"
    } else {
        "driver woken"
    };
    format!("{how} depth {depth} {symbol} {frame:#x}")
}

/// Within/Before: what an input's outcome means (#1335, owner, 2026-12-05). A timer that settles first wins: its
/// value becomes `TimedOut` and the origin is asked to stop (a cancellation somebody else had requested of the origin
/// before is recorded as its own). The origin's actual outcome then decides: `TimedOut` stands only when the
/// deadline's request stopped it (it ended `Cancelled`, not cancelled independently); a value is returned, and a
/// failure of its own (a `Cancelled` it was given by somebody else included) is the one thrown. A cancellation of
/// the wrapper itself (`external`) stays the outcome. True when the origin was consumed here.
#[inline(never)]
fn timeout_result(runtime: &mut Runtime, frame: Word, function: usize, index: usize, result: &mut Result<Word, Word>)
    -> bool {
    let c = collection(runtime, frame);
    if index == 1 {
        if !c.finishing && result.is_ok() {
            let origin = c.entries[0];
            c.independent = tasks::get(origin, FLAGS) & tasks::CANCEL_REQUESTED != 0;
            c.timed_out = true;
            *result = Err(failure_of(runtime, function, 0));
        }
        return false;
    }
    if !c.finishing {
        return false;
    }
    let cancelled = match *result {
        Ok(_) => false,
        Err(failure) => runtime.failure(failure).is_some_and(|f| matches!(f.kind, FailureKind::Cancelled)),
    };
    let c = collection(runtime, frame);
    okkama_devtrace::event!("async", "timeout origin after the decision",
        outcome = match (*result, cancelled) { (Ok(_), _) => "value", (_, true) => "cancelled", _ => "failure" },
        external = c.external.is_some(), independent = c.independent);
    if !c.timed_out || c.external.is_some() || (cancelled && !c.independent) {
        return false;
    }
    debug_assert!(!c.consumed[0], "origin consumed twice");
    c.consumed[0] = true;
    c.remaining -= 1;
    c.failures.clear();
    c.failed.clear();
    match *result {
        Ok(value) => c.winner = Some(value),
        Err(failure) => {
            c.failed.insert(failure);
            c.failures.push(failure);
        }
    }
    true
}

/// Preserve a timeout's taking origin (a receive or a selection, #940, #1304) before attempting cancellation.
/// This only publishes a hand-off the channel has already committed: it never starts or polls an uncommitted
/// origin, nor changes races of origins that are not taking.
fn timeout_committed_taking(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize) -> bool {
    let c = collection(runtime, frame);
    if c.strategy != Strategy::Timeout {
        return false;
    }
    let origin = c.entries[0];
    if !taking(runtime, origin) {
        return false;
    }
    let c = collection(runtime, frame);
    if c.consumed[0] {
        // The committed value remains irrevocable while the wrapper waits
        // for its cancelled timer to finish cleanup (#940, #1304).
        return c.winner.is_some();
    }
    if c.finishing {
        return false;
    }
    let committed = tasks::get(origin, tasks::STATE) == DONE || committed_taking(runtime, origin);
    if !committed {
        return false;
    }
    if tasks::get(origin, tasks::STATE) != DONE {
        // The taking driver only publishes its committed outcome here;
        // there is no user code, safepoint or further channel operation.
        drive(runtime, ctx, origin);
    }
    consume(runtime, ctx, frame, function, 0);
    let c = collection(runtime, frame);
    c.ready.retain(|&index| index != 0);
    c.inbox.retain(|&entry| entry != origin);
    true
}

fn collect_finish(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize) -> Step {
    let _ = ctx;
    let c = collection(runtime, frame);
    let (strategy, entries, winner, mut failures, external) =
        (c.strategy, c.entries.clone(), c.winner, c.failures.clone(), c.external);
    if external.is_some() && c.timed_out && !failures.is_empty() {
        // #1335: a cancelled wrapper is cancelled; its own `TimedOut` (the first failure: the timer's consumption
        // pushed it, nothing before) is no failure of the cleanup.
        failures.remove(0);
    }
    if let Some(primary) = external.or_else(|| failures.first().copied()) {
        // AllFutures keeps the first observed failure as primary and attaches
        // the others in input order.
        if strategy == Strategy::All && failures.len() > 1 {
            // The first input position of each failure, found in one pass
            // (#445); a failure no input holds sorts first, as before.
            let mut first: FastMap<Word, usize> = FastMap::with_capacity_and_hasher(failures.len(), Default::default());
            for (index, &entry) in entries.iter().enumerate() {
                if tasks::get(entry, tasks::STATE) == FAILURE_STATE {
                    first.entry(tasks::get(entry, tasks::FAILURE)).or_insert(index);
                }
            }
            failures.sort_by_key(|failure| first.get(failure).copied());
        }
        for failure in failures {
            if failure != primary {
                runtime.failure_link(primary, failure, true);
            }
        }
        return Failed(primary);
    }
    if strategy == Strategy::All {
        let values: Vec<Word> = entries.iter().map(|&e| tasks::get(e, RESULT)).collect();
        // The program's `Wrap` helper makes the `Sequencing<T>` result.
        let program = &runtime.loaded.program;
        let owner = program.functions[function].intrinsic.as_ref().expect("intrinsic").objects[0].0;
        let items = program.objects[owner as usize].fields[0].1;
        let Some(okkama_sparrow::Type::Array(element)) = program.ty(items) else {
            return fail(runtime, FailureKind::Program("invalid collection result".into()));
        };
        let kind = Kind::of(program, *element);
        let array = if kind == Kind::Byte {
            let bytes: Vec<u8> = values.iter().map(|&w| w as u8).collect();
            runtime.heap.allocate_bytes(&bytes)
        } else {
            runtime.heap.allocate_array(kind.repr(), &values)
        };
        let result = runtime.heap.object_new(owner, &[array]);
        // Like obj.new, register the wrapper's identity so the awaiter's
        // region can adopt its result graph. An unregistered object stops
        // the ownership walk, leaving its resources free for later callees.
        runtime.created(owner as usize, result);
        return Done(result);
    }
    match winner {
        Some(winner) => Done(winner),
        None => fail(runtime, FailureKind::Program("collection has no winner".into())),
    }
}

// ---- FutureCompletions.completion ----

/// Resume code of a request that cancels the stream and waits for its inputs.
const DRAINING: u64 = 4;

fn completion(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, function: usize, deliver: bool) -> Step {
    let receiver = param(runtime, frame, function, 0);
    match crate::intrinsics::stream_ready(ctx, runtime, function, receiver) {
        Ok(()) => {}
        Err(Some(failure)) => return Failed(failure),
        Err(None) => return Stop,
    }
    match resume(frame) {
        COMPLETED => return Done(tasks::get(frame, RESULT)),
        REFUSED => return Failed(tasks::get(frame, RESULT)),
        DRAINING => return drain(runtime, ctx, frame, receiver),
        0 => {
            let stream = runtime.stream_mut(receiver).expect("stream");
            if let (Some(aborted), true) = (stream.aborted, stream.abort_done) {
                return Failed(aborted);
            }
            if stream.reserved >= stream.entries.len() {
                return Failed(failure_of(runtime, function, 0));
            }
            stream.reserved += 1;
            stream.waiters.push_back(frame);
            if !stream.started && !stream.aborting {
                stream.started = true;
                let entries = stream.entries.clone();
                for &entry in &entries {
                    runtime.spawn(ctx, entry);
                    if unsafe { (*ctx).status } != OK {
                        return Stop;
                    }
                }
                let stream = runtime.stream_mut(receiver).expect("stream");
                // Inputs settled by now are queued by position. This frame
                // then listens once to each unsettled input for the stream:
                // `settled` hands them over in settlement order (#444).
                let mut pending = Vec::new();
                for (index, &entry) in entries.iter().enumerate() {
                    if matches!(tasks::get(entry, tasks::STATE), DONE | FAILURE_STATE) {
                        stream.emitted[index] = true;
                        stream.queue.push_back(index);
                    } else {
                        pending.push(entry);
                    }
                }
                stream.positions = entries.iter().enumerate().map(|(index, &entry)| (entry, index)).collect();
                stream.positions.sort_unstable();
                pending.sort_unstable();
                pending.dedup();
                tasks::set(frame, FLAGS, tasks::get(frame, FLAGS) | tasks::INBOX);
                for entry in pending {
                    runtime.listen(entry, frame);
                }
            }
        }
        _ if deliver => {
            let failure = runtime.cancelled_failure();
            let stream = runtime.stream_mut(receiver).expect("stream");
            stream.waiters.retain(|&w| w != frame);
            if stream.aborting {
                // Another request is cleaning up; its outcome is this one's.
                stream.waiters.push_back(frame);
                wait(frame, 0);
                return Pending;
            }
            stream.aborting = true;
            stream.aborted = Some(failure);
            let entries = stream.entries.clone();
            for (index, &entry) in entries.iter().enumerate() {
                if !matches!(tasks::get(entry, tasks::STATE), DONE | FAILURE_STATE) {
                    runtime.stream_mut(receiver).expect("stream").cancelled[index] = true;
                    runtime.cancel(ctx, entry);
                }
            }
            tasks::set(frame, RESUME, DRAINING);
            return drain(runtime, ctx, frame, receiver);
        }
        _ => {}
    }
    runtime.stream_poll(receiver, frame);
    if resume(frame) == COMPLETED {
        return Done(tasks::get(frame, RESULT));
    }
    wait(frame, 0);
    Pending
}

/// Wait for every input after cancelling the stream, then fail every pending
/// request with the cancellation (cleanup failures attached).
fn drain(runtime: &mut Runtime, ctx: *mut Ctx, frame: Word, receiver: Word) -> Step {
    let entries = runtime.stream_mut(receiver).expect("stream").entries.clone();
    let mut index = (tasks::get(frame, RESUME) >> 8) as usize;
    while let Some(&entry) = entries.get(index) {
        let outcome = runtime.driver_await(ctx, frame, entry);
        if unsafe { (*ctx).status } != OK {
            return Stop;
        }
        if outcome.is_none() {
            tasks::set(frame, RESUME, DRAINING | ((index as u64) << 8));
            return Pending;
        }
        index += 1;
    }
    let stream = runtime.stream_mut(receiver).expect("stream");
    let primary = stream.aborted.expect("stream cancellation");
    let cancelled = stream.cancelled.clone();
    let mut seen = std::collections::HashSet::from([primary]);
    for (entry, owned) in entries.iter().zip(cancelled) {
        if tasks::get(*entry, tasks::STATE) != FAILURE_STATE {
            continue;
        }
        let failure = tasks::get(*entry, tasks::FAILURE);
        let quiet = runtime.failure(failure).is_some_and(|f| matches!(f.kind, FailureKind::Cancelled) && f.secondary.is_empty());
        if owned && quiet {
            continue;
        }
        if seen.insert(failure) {
            runtime.failure_link(primary, failure, true);
        }
    }
    let stream = runtime.stream_mut(receiver).expect("stream");
    stream.queue.clear();
    stream.inbox.clear();
    stream.delivered = stream.entries.len();
    stream.reserved = stream.entries.len();
    stream.abort_done = true;
    let waiters: Vec<Word> = stream.waiters.drain(..).collect();
    for waiter in waiters {
        if waiter != frame {
            runtime.complete_wait(waiter, REFUSED, Some(primary));
        }
    }
    Failed(primary)
}

#[cfg(test)]
#[path = "selection_tests.rs"]
mod selection_tests;

#[cfg(test)]
#[path = "held_tests.rs"]
mod held_tests;

#[cfg(test)]
#[path = "maps_954_tests.rs"]
mod maps_954_tests;
