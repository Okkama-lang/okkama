//! State of the async primitives (Atomic, Event and Cancellation, Lock and
//! Semaphore, Barrier, Channel, FutureGroup), kept by the address of the
//! language object that owns it. The object is watched by the heap, so its
//! state goes when the object dies. While the state lives, the frames waiting
//! in it and the values it holds are roots.
//!
//! Waiting frames are parked drivers (`tasks`). A completer records the
//! outcome in the waiter's resume word (and its result word) and wakes it; a
//! waiter that is no longer parked is being cancelled and is skipped.
use crate::runtime::Runtime;
use crate::tasks::{self, DELIVER_NOW, FLAGS, RESULT, RESUME};
use crate::word::{Repr, UNBOUND, Word};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// Resume codes of a waiting driver.
pub const WAITING: u64 = 1;
pub const COMPLETED: u64 = 2;
/// Completed with the primitive's own failure (closed channel, broken barrier).
pub const REFUSED: u64 = 3;

#[derive(Debug)]
pub enum State {
    /// Event, and Cancellation with its tokens.
    Event(Rc<RefCell<Event>>),
    /// Lock (one permit) and Semaphore.
    Pool(Rc<RefCell<Pool>>),
    Grant { pool: Rc<RefCell<Pool>>, closed: bool },
    Barrier(Rc<RefCell<Barrier>>),
    Snapshot([i64; 4]),
    /// A channel and both of its endpoints.
    Channel(Rc<RefCell<Channel>>),
    Selection(Selection),
    Group(Group),
    Stream(Box<Stream>),
    /// A bound action (`worker.bind`): its worker entry and receiver fields; a spawn of it reconstructs the
    /// receiver from them (in a process, or emulated without the host, #1127).
    WorkerBinding { entry: Word, fields: Vec<(Word, Repr)>, pool: Option<WorkerPoolRef> },
    #[cfg(feature = "host")]
    WorkerPool(Rc<crate::worker_process::Pool>),
}

/// The process pool a bound action reuses (#1127: none without the host, where workers are emulated).
#[cfg(feature = "host")]
pub type WorkerPoolRef = Rc<crate::worker_process::Pool>;
#[cfg(not(feature = "host"))]
pub type WorkerPoolRef = std::convert::Infallible;

/// `FutureCompletions`: settled inputs handed to `completion()` requests in
/// settlement order (inputs already settled at the start: in input order).
#[derive(Debug, Default)]
pub struct Stream {
    pub entries: Vec<Word>,
    pub emitted: Vec<bool>,
    pub cancelled: Vec<bool>,
    pub queue: VecDeque<usize>,
    /// Inputs that settled since the last poll, in settlement order: the
    /// stream listens once to each unsettled input (#444).
    pub inbox: Vec<Word>,
    /// (input, position), sorted: the positions of a settled input.
    pub positions: Vec<(Word, usize)>,
    /// Pending `completion()` frames, FIFO.
    pub waiters: VecDeque<Word>,
    pub reserved: usize,
    pub delivered: usize,
    pub started: bool,
    pub aborting: bool,
    pub aborted: Option<Word>,
    pub abort_done: bool,
}

/// An Event object (a cell: `[initial, set, waiters]`) or the shared event of
/// a Cancellation and its tokens.
#[derive(Debug)]
pub enum EventRef {
    Cell(Word),
    Shared(Rc<RefCell<Event>>),
}

#[derive(Debug, Default)]
pub struct Event {
    pub set: bool,
    pub waiters: VecDeque<Word>,
}

/// The frames waiting for an Event object, oldest first.
#[derive(Debug, Default)]
struct EventWaiters(VecDeque<Word>);

impl crate::heap::Payload for EventWaiters {
    fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        self.0.iter().for_each(|&waiter| visit(waiter, Repr::Ref));
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[derive(Debug, Default)]
pub struct Pool {
    pub remaining: i64,
    pub queue: VecDeque<Word>,
}

#[derive(Debug, Default)]
pub struct Barrier {
    pub parties: i64,
    pub generation: i64,
    pub broken: bool,
    pub waiting: Vec<Word>,
}

#[derive(Debug)]
pub struct Channel {
    pub capacity: usize,
    pub closed: bool,
    /// Representation of its messages, fixed by the first endpoint that sends
    /// or receives; endpoints of another representation are refused.
    pub repr: Option<Repr>,
    pub messages: VecDeque<Word>,
    /// Blocked `send` frames; the payload stays in the frame, owned by its INPUTS until accepted.
    pub senders: VecDeque<Word>,
    pub receivers: VecDeque<Word>,
    /// #587 (OIR-2 §7.3): the region owning the fresh messages accepted and not yet delivered (UNBOUND: none
    /// yet). A genuine owner: it closes with the channel's last capability, not when the collector frees it.
    pub packet: Word,
    /// Live capabilities (the channel and its endpoints) with an ownership identity outside `packet`; the last one
    /// to die closes `packet`. #1312: a capability an unread message holds in the packet does not count
    /// (`Runtime::capability_moved` adjusts it as one enters or leaves); it dies only with the packet, when this is
    /// already 0.
    pub holders: usize,
    /// #1347: of `holders`, the capabilities another channel's packet owns (an unread message there holds them). When
    /// all of `holders` are such, the channel may be one of a set whose unread messages only hold each other's
    /// capabilities (`Runtime::closed_channels`).
    pub in_packets: usize,
    /// #1363: of `holders`, the capabilities hidden in a Future that a channel's live packet owns (in its inputs or its
    /// cache, as `Worker().holds(pongs.sending())` in an unread message): a hint, kept as such a Future enters or
    /// leaves a packet. `closed_channels` finds them itself; this only tells it a channel may be closed with them.
    pub hidden: usize,
}

impl Channel {
    /// #1347, #1363: every capability counted in `holders` may sit in packets (another channel's, or hidden in a Future
    /// there): the channel may be one of a set whose unread messages hold only each other, which `closed_channels`
    /// decides by walking them.
    pub fn may_be_inside(&self) -> bool {
        self.holders <= self.in_packets + self.hidden
    }
}

/// Persistent configuration and one active request. Endpoints are ordinary
/// fields of the selector, so GC and resource walks see their ownership.
#[derive(Debug, Default)]
pub struct Selection {
    pub channels: Rc<[Rc<RefCell<Channel>>]>,
    pub next: usize,
    pub pending: Option<Word>,
}

#[derive(Debug, Default)]
pub struct Group {
    /// Private ownership packet of registered Futures and their fresh inputs.
    pub resources: Option<Word>,
    pub sealed: bool,
    pub cancelled: bool,
    pub entries: Vec<Word>,
    /// The entries again, once there are too many of them to look through at every `start()` (`lists`).
    pub(crate) index: std::collections::HashSet<Word, crate::word::FastBuild>,
    /// Cancelled by the group itself (its Cancelled failure is not reported).
    pub owned: Vec<bool>,
    pub result: Option<Result<Word, Word>>,
    /// #1291 (`DiscardingFutureGroup`): a member that settles with no waiter is let go between turns (unlisted, and
    /// closed when the group's packet owns it) instead of staying listed until the group closes.
    pub discarding: bool,
}

/// A frame, listed at most once, leaves a queue. Those that leave are mostly the oldest (their time ran out) or the
/// newest, so both ends are looked at first: cancelling a long queue is not quadratic.
pub(crate) fn leave(queue: &mut VecDeque<Word>, frame: Word) {
    if queue.front() == Some(&frame) {
        queue.pop_front();
    } else if queue.back() == Some(&frame) {
        queue.pop_back();
    } else if let Some(at) = queue.iter().position(|&waiter| waiter == frame) {
        queue.remove(at);
    }
}

/// Up to this many entries, looking through the list costs less than a hash.
const LISTED: usize = 32;

impl Group {
    /// Does the group list `future`?
    pub fn lists(&self, future: Word) -> bool {
        if self.index.is_empty() { self.entries.contains(&future) } else { self.index.contains(&future) }
    }

    /// Lists a future it does not list yet.
    pub fn list(&mut self, future: Word) {
        self.entries.push(future);
        self.owned.push(false);
        if !self.index.is_empty() {
            self.index.insert(future);
        } else if self.entries.len() > LISTED {
            self.index.extend(&self.entries);
        }
    }

    /// Takes a future off the list; the order of the others stays.
    pub fn unlist(&mut self, future: Word) {
        if !self.lists(future) { return; }
        if let Some(at) = self.entries.iter().position(|&entry| entry == future) {
            self.entries.remove(at);
            self.owned.remove(at);
            self.index.remove(&future);
        }
    }
}

impl State {
    pub fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        match self {
            Self::Event(event) => event.borrow().waiters.iter().for_each(|&w| visit(w, Repr::Ref)),
            Self::Pool(pool) | Self::Grant { pool, .. } => {
                pool.borrow().queue.iter().for_each(|&w| visit(w, Repr::Ref))
            }
            Self::Barrier(barrier) => barrier.borrow().waiting.iter().for_each(|&w| visit(w, Repr::Ref)),
            Self::Channel(channel) => {
                let channel = channel.borrow();
                channel.messages.iter().for_each(|&w| visit(w, channel.repr.unwrap_or(Repr::Raw)));
                if channel.packet != UNBOUND {
                    visit(channel.packet, Repr::Ref);
                }
                channel.senders.iter().chain(&channel.receivers).for_each(|&w| visit(w, Repr::Ref));
            }
            Self::Selection(selection) => {
                selection.pending.iter().for_each(|&w| visit(w, Repr::Ref));
            }
            Self::WorkerBinding { entry, fields, .. } => {
                visit(*entry, Repr::Ref);
                fields.iter().for_each(|&(w, repr)| visit(w, repr));
            }
            Self::Stream(stream) => {
                stream.entries.iter().chain(&stream.waiters).chain(&stream.aborted).for_each(|&w| visit(w, Repr::Ref))
            }
            Self::Group(group) => {
                if let Some(resources) = group.resources { visit(resources, Repr::Ref); }
                group.entries.iter().for_each(|&w| visit(w, Repr::Ref));
                if let Some(Ok(w) | Err(w)) = group.result {
                    visit(w, Repr::Ref);
                }
            }
            _ => {}
        }
    }
}

impl Runtime {
    /// Attach `state` to the language object `object`.
    pub fn state_new(&mut self, object: Word, state: State) {
        self.heap.watch(object);
        self.states.insert(object, state);
    }

    /// Record the outcome of a parked waiter and wake it; false when it is
    /// no longer parked (being cancelled).
    pub fn complete_wait(&mut self, frame: Word, code: u64, result: Option<Word>) -> bool {
        if !Runtime::parked(frame) {
            return false;
        }
        tasks::set(frame, RESUME, code | (tasks::get(frame, RESUME) & !0xff));
        if let Some(result) = result {
            tasks::set(frame, RESULT, result);
        }
        self.wake(frame);
        true
    }

    /// The event behind an Event, Cancellation or token object.
    pub fn event_of(&self, object: Word) -> Option<EventRef> {
        let header = self.heap.header_of(object);
        if crate::heap::kind(header) == crate::heap::OBJECT
            && self.loaded.is_event(crate::heap::payload(header) as usize)
        {
            return Some(EventRef::Cell(object));
        }
        match self.states.get(&object) {
            Some(State::Event(event)) => Some(EventRef::Shared(event.clone())),
            _ => None,
        }
    }

    pub fn event_ready(&self, event: &EventRef) -> bool {
        match event {
            EventRef::Cell(object) => self.heap.field(*object, 1) != 0,
            EventRef::Shared(event) => event.borrow().set,
        }
    }

    /// Lists a frame that is not listed yet.
    pub fn event_wait(&mut self, event: &EventRef, frame: Word) {
        match event {
            EventRef::Cell(object) => {
                let list = match self.heap.field(*object, 2) {
                    UNBOUND => {
                        let list = self.heap.allocate_payload(Box::new(EventWaiters::default()));
                        self.heap.set_field(*object, 2, list);
                        list
                    }
                    list => list,
                };
                self.heap.payload_mut::<EventWaiters>(list).expect("waiters").0.push_back(frame);
            }
            EventRef::Shared(event) => event.borrow_mut().waiters.push_back(frame),
        }
    }

    pub fn event_unwait(&mut self, event: &EventRef, frame: Word) {
        match event {
            EventRef::Cell(object) => {
                let list = self.heap.field(*object, 2);
                if list != UNBOUND {
                    leave(&mut self.heap.payload_mut::<EventWaiters>(list).expect("waiters").0, frame);
                }
            }
            EventRef::Shared(event) => leave(&mut event.borrow_mut().waiters, frame),
        }
    }

    pub fn event_set(&mut self, event: &EventRef) {
        let waiters = match event {
            EventRef::Cell(object) => {
                if self.heap.field(*object, 1) != 0 {
                    return;
                }
                self.heap.set_field(*object, 1, 1);
                match self.heap.field(*object, 2) {
                    UNBOUND => VecDeque::new(),
                    list => std::mem::take(&mut self.heap.payload_mut::<EventWaiters>(list).expect("waiters").0),
                }
            }
            EventRef::Shared(event) => {
                let mut event = event.borrow_mut();
                if event.set {
                    return;
                }
                event.set = true;
                std::mem::take(&mut event.waiters)
            }
        };
        for waiter in waiters {
            self.complete_wait(waiter, COMPLETED, None);
        }
    }

    /// The pool of a Lock or Semaphore; a Semaphore gets its pool on first use
    /// from its `amount` field.
    pub fn pool_of(&mut self, object: Word, semaphore: bool) -> Option<Rc<RefCell<Pool>>> {
        match self.states.get(&object) {
            Some(State::Pool(pool)) => return Some(pool.clone()),
            Some(_) => return None,
            None if !semaphore => return None,
            None => {}
        }
        let remaining = self.small_or_big(self.heap.field(object, 0))?;
        let pool = Rc::new(RefCell::new(Pool { remaining, queue: VecDeque::new() }));
        self.state_new(object, State::Pool(pool.clone()));
        Some(pool)
    }

    /// Return one permit and hand free permits to queued waiters in order.
    pub fn pool_release(&mut self, pool: &Rc<RefCell<Pool>>) {
        pool.borrow_mut().remaining += 1;
        loop {
            let next = {
                let mut pool = pool.borrow_mut();
                if pool.remaining <= 0 {
                    return;
                }
                match pool.queue.pop_front() {
                    Some(frame) => frame,
                    None => return,
                }
            };
            if self.complete_wait(next, COMPLETED, None) {
                pool.borrow_mut().remaining -= 1;
            }
        }
    }

    /// Permits a new request could take now.
    pub fn pool_available(pool: &Pool) -> i64 {
        let queued = pool.queue.iter().filter(|&&f| Runtime::parked(f)).count() as i64;
        pool.remaining.saturating_sub(queued).max(0)
    }

    pub fn barrier_of(&mut self, object: Word) -> Option<Rc<RefCell<Barrier>>> {
        match self.states.get(&object) {
            Some(State::Barrier(barrier)) => return Some(barrier.clone()),
            Some(_) => return None,
            None => {}
        }
        let parties = self.small_or_big(self.heap.field(object, 0))?;
        let barrier = Rc::new(RefCell::new(Barrier { parties, ..Barrier::default() }));
        self.state_new(object, State::Barrier(barrier.clone()));
        Some(barrier)
    }

    /// Break the current generation: its waiters fail with BrokenBarrier.
    pub fn barrier_break(&mut self, barrier: &Rc<RefCell<Barrier>>) {
        let waiting = {
            let mut barrier = barrier.borrow_mut();
            barrier.broken = true;
            std::mem::take(&mut barrier.waiting)
        };
        for waiter in waiting {
            self.complete_wait(waiter, REFUSED, None);
        }
    }

    pub fn channel_of(&self, object: Word) -> Option<Rc<RefCell<Channel>>> {
        match self.states.get(&object) {
            Some(State::Channel(channel)) => Some(channel.clone()),
            _ => None,
        }
    }

    pub fn channel_close(&mut self, channel: &Rc<RefCell<Channel>>) {
        let blocked: Vec<Word> = {
            let mut channel = channel.borrow_mut();
            if std::mem::replace(&mut channel.closed, true) {
                return;
            }
            let senders = std::mem::take(&mut channel.senders);
            let receivers = std::mem::take(&mut channel.receivers);
            senders.into_iter().chain(receivers).collect()
        };
        for frame in blocked {
            if tasks::get(frame, FLAGS) & tasks::SELECTING != 0 {
                if Runtime::parked(frame) {
                    self.selection_closed(frame);
                }
            } else {
                self.complete_wait(frame, REFUSED, None);
            }
        }
    }

    pub(crate) fn selection_mut(&mut self, object: Word) -> Option<&mut Selection> {
        match self.states.get_mut(&object) {
            Some(State::Selection(selection)) => Some(selection),
            _ => None,
        }
    }

    /// The first parked frame of a queue (cancelled ones are dropped).
    pub fn pop_parked(queue: &mut VecDeque<Word>) -> Option<Word> {
        while let Some(frame) = queue.pop_front() {
            if Runtime::parked(frame) {
                return Some(frame);
            }
        }
        None
    }

    pub fn group_mut(&mut self, object: Word) -> Option<&mut Group> {
        match self.states.get_mut(&object) {
            Some(State::Group(group)) => Some(group),
            _ => None,
        }
    }

    /// Cancel a group: seal it and cancel every unfinished member.
    pub fn group_cancel(&mut self, ctx: *mut crate::runtime::Ctx, object: Word) {
        let Some(group) = self.group_mut(object) else {
            return;
        };
        group.sealed = true;
        if std::mem::replace(&mut group.cancelled, true) {
            return;
        }
        let discarding = group.discarding;
        let entries = group.entries.clone();
        for (index, &entry) in entries.iter().enumerate() {
            let owned = match tasks::get(entry, tasks::STATE) {
                tasks::DONE => false,
                tasks::FAILURE_STATE => self.is_cancelled(tasks::get(entry, tasks::FAILURE)),
                _ => true,
            };
            self.group_mut(object).expect("group").owned[index] = owned;
            if owned {
                self.cancel(ctx, entry);
            }
        }
        if discarding {
            self.linger_after_close(object, &entries);
        }
    }

    pub fn stream_mut(&mut self, object: Word) -> Option<&mut Stream> {
        match self.states.get_mut(&object) {
            Some(State::Stream(stream)) => Some(stream),
            _ => None,
        }
    }

    /// Queue the inputs settled since the last poll and pair queued inputs
    /// with requests in order; `current` (the running request, not parked)
    /// is served too. Called by requests and, when an input settles, from
    /// `settle` (#444).
    pub fn stream_poll(&mut self, object: Word, current: Word) {
        let completions = {
            let Some(stream) = self.stream_mut(object) else {
                return;
            };
            if !stream.started || stream.aborting {
                return;
            }
            let mut inbox = std::mem::take(&mut stream.inbox);
            for &future in &inbox {
                let first = stream.positions.partition_point(|&(entry, _)| entry < future);
                for &(entry, index) in &stream.positions[first..] {
                    if entry != future {
                        break;
                    }
                    if !std::mem::replace(&mut stream.emitted[index], true) {
                        stream.queue.push_back(index);
                    }
                }
            }
            inbox.clear();
            stream.inbox = inbox;
            let mut completions = Vec::new();
            while !stream.queue.is_empty() {
                let Some(waiter) = stream.waiters.pop_front() else {
                    break;
                };
                // A request being cancelled leaves; its own run cleans up.
                if waiter != current && !Runtime::parked(waiter) && tasks::get(waiter, FLAGS) & DELIVER_NOW != 0 {
                    continue;
                }
                let index = stream.queue.pop_front().expect("queued completion");
                stream.delivered += 1;
                completions.push((waiter, stream.entries[index]));
            }
            completions
        };
        for (waiter, entry) in completions {
            if Runtime::parked(waiter) {
                self.complete_wait(waiter, COMPLETED, Some(entry));
            } else {
                // Running or already queued: it reads the outcome when it runs.
                tasks::set(waiter, RESUME, COMPLETED | (tasks::get(waiter, RESUME) & !0xff));
                tasks::set(waiter, RESULT, entry);
            }
        }
    }

    pub fn is_cancelled(&self, failure: Word) -> bool {
        matches!(self.failure(failure).map(|f| &f.kind), Some(crate::runtime::FailureKind::Cancelled))
    }
}

#[cfg(test)]
mod group_tests {
    use super::{Group, LISTED};

    #[test]
    fn a_frame_leaves_a_queue_from_anywhere() {
        let mut queue: std::collections::VecDeque<u64> = (1..=6).collect();
        for (frame, left) in [(1, vec![2, 3, 4, 5, 6]), (6, vec![2, 3, 4, 5]), (4, vec![2, 3, 5]), (9, vec![2, 3, 5])] {
            super::leave(&mut queue, frame);
            assert_eq!(queue, left);
        }
    }

    #[test]
    fn a_group_lists_each_future_once_in_order_at_any_size() {
        let mut group = Group::default();
        let count = LISTED as u64 * 3;
        for future in 1..=count {
            assert!(!group.lists(future * 8));
            group.list(future * 8);
            assert!(group.lists(future * 8) && group.lists(8) && !group.lists(future * 8 + 1));
        }
        for future in (1..=count).filter(|future| future % 2 == 0) {
            group.unlist(future * 8);
            group.unlist(future * 8);
            assert!(!group.lists(future * 8));
        }
        assert_eq!(group.entries, (1..=count).filter(|future| future % 2 == 1).map(|future| future * 8).collect::<Vec<_>>());
        assert_eq!(group.owned.len(), group.entries.len());
        for future in group.entries.clone() {
            group.unlist(future);
        }
        group.list(16);
        assert!(group.lists(16) && !group.lists(8));
    }
}
