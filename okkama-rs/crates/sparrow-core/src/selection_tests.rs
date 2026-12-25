//! Direct driver tests for #509: no scheduler-order assumptions.
use super::*;
use crate::primitives::{Channel, Selection};
use std::cell::RefCell;
use std::rc::Rc;

const PROGRAM: &str = r#"sparrow 21
module "selection-509" "1.0.0"
type t0 int
type t1 object obj0
type t2 array t1
type t3 object obj1
type t4 object obj2
type t5 str
object obj0 "Receiving<int>" {}
object obj1 "SelectedReceiving<int>" { field "receivers" t2 }
object obj2 "SelectedItem<int>" { field "index" t0 field "payload" t0 }
object obj3 "ChannelClosed" {}
object obj4 "InvalidState" { field "reason" t5 }
function f0 "select" async intrinsic "okkama.channel.SelectedReceiving.item" [obj2, obj3, obj4] [] {
    registers [t3]
    params [r0]
    result t4
}
function f1 "send" async intrinsic "okkama.channel.Sending.send" [obj3] [] {
    registers [t1, t0]
    params [r0, r1]
    result t1
}
function f2 "receive" async intrinsic "okkama.channel.Receiving.item" [obj3] [] {
    registers [t1]
    params [r0]
    result t0
}
function f3 "task" async {
    registers [t0]
    params []
    result t0
    0: const r0, int 0
    1: ret r0
}
"#;

fn runtime() -> Box<Runtime> {
    let program = okkama_sparrow::assemble(PROGRAM).unwrap();
    Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap())
}

fn endpoint(r: &mut Runtime, capacity: usize) -> (Word, Rc<RefCell<Channel>>) {
    let channel = Rc::new(RefCell::new(Channel {
        capacity, closed: false, repr: None, messages: VecDeque::new(),
        senders: VecDeque::new(), receivers: VecDeque::new(), packet: UNBOUND, holders: 0, in_packets: 0, hidden: 0,
    }));
    let object = r.heap.object_new(0, &[]);
    r.state_new(object, State::Channel(channel.clone()));
    (object, channel)
}

fn selector(r: &mut Runtime, endpoints: &[Word]) -> Word {
    let array = r.heap.allocate_array(Repr::Ref, endpoints);
    let object = r.heap.object_new(1, &[array]);
    let channels: Vec<_> = endpoints.iter().map(|&e| r.channel_of(e).unwrap()).collect();
    r.state_new(object, State::Selection(Selection { channels: channels.into(), ..Default::default() }));
    object
}

fn frame(r: &mut Runtime, function: usize, args: &[Word]) -> Word {
    let frame = r.future_new(function, args);
    tasks::set(frame, tasks::STATE, tasks::RUNNING);
    frame
}

fn run(r: &mut Runtime, f: Word) -> bool {
    r.ready.retain(|&queued| queued != f);
    // As the scheduler: a frame that has settled meanwhile is not run again.
    if tasks::get(f, tasks::STATE) != tasks::RUNNING {
        return false;
    }
    drive(r, std::ptr::null_mut(), f)
}

fn number(r: &Runtime, value: Word) -> i64 { r.small_or_big(value).unwrap() }

fn outcome(r: &Runtime, f: Word) -> (i64, i64) {
    assert_eq!(tasks::get(f, tasks::STATE), DONE);
    let item = tasks::get(f, RESULT);
    (number(r, r.heap.field(item, 0)), number(r, r.heap.field(item, 1)))
}

#[test]
fn selection_buffer_refills_only_winning_channel() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 1);
    let (b, cb) = endpoint(&mut r, 1);
    let one = r.heap.int(1);
    let two = r.heap.int(2);
    ca.borrow_mut().messages.push_back(one);
    cb.borrow_mut().messages.push_back(two);
    let sender = frame(&mut r, 1, &[a, two]);
    assert!(run(&mut r, sender));
    let s = selector(&mut r, &[a, b]);
    let f = frame(&mut r, 0, &[s]);
    assert!(!run(&mut r, f));
    assert_eq!(outcome(&r, f), (0, 1));
    assert_eq!(ca.borrow().messages.iter().copied().collect::<Vec<_>>(), vec![two]);
    assert_eq!(cb.borrow().messages.iter().copied().collect::<Vec<_>>(), vec![two]);
    assert_eq!(resume(sender), COMPLETED);
}

#[test]
fn selection_rendezvous_commits_one_sender_and_removes_losers_eagerly() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a, b]);
    let f = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, f));
    let value = r.heap.int(42);
    let sender = frame(&mut r, 1, &[b, value]);
    assert!(!run(&mut r, sender));
    assert!(!Runtime::parked(f));
    assert!(ca.borrow().receivers.is_empty());
    assert!(cb.borrow().receivers.is_empty());
    r.cancel(std::ptr::null_mut(), f);
    assert!(!run(&mut r, f));
    assert_eq!(outcome(&r, f), (1, 42));
    let losing_sender = frame(&mut r, 1, &[a, value]);
    assert!(run(&mut r, losing_sender));
    assert_eq!(ca.borrow().senders.len(), 1);
    let legitimate = frame(&mut r, 2, &[a]);
    assert!(!run(&mut r, legitimate));
    assert_eq!(resume(losing_sender), COMPLETED);
}

#[test]
fn selection_cancel_before_commit_skips_waiter_and_preserves_sender() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a, b]);
    let f = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, f));
    r.cancel(std::ptr::null_mut(), f);
    r.cancel(std::ptr::null_mut(), f);
    let value = r.heap.int(5);
    let sender = frame(&mut r, 1, &[b, value]);
    assert!(run(&mut r, sender));
    assert!(!run(&mut r, f));
    assert_eq!(tasks::get(f, tasks::STATE), FAILURE_STATE);
    assert!(ca.borrow().receivers.is_empty());
    assert!(cb.borrow().receivers.is_empty());
    assert!(Runtime::parked(sender));
    let again = frame(&mut r, 0, &[s]);
    assert!(!run(&mut r, again));
    assert_eq!(outcome(&r, again), (1, 5));
}

#[test]
fn selection_close_one_keeps_parked_all_closed_refuses_and_cleans() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a, b]);
    let f = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, f));
    r.channel_close(&ca);
    r.channel_close(&ca);
    assert!(Runtime::parked(f));
    assert_eq!(cb.borrow().receivers.len(), 1);
    r.channel_close(&cb);
    assert!(!Runtime::parked(f));
    assert_eq!(resume(f), REFUSED);
    assert!(!run(&mut r, f));
    assert_eq!(tasks::get(f, tasks::STATE), FAILURE_STATE);
    assert!(ca.borrow().receivers.is_empty() && cb.borrow().receivers.is_empty());
}

#[test]
fn selection_overlapping_selectors_respect_channel_fifo() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    let first = selector(&mut r, &[a, b]);
    let second = selector(&mut r, &[b, a]);
    let f = frame(&mut r, 0, &[first]);
    let g = frame(&mut r, 0, &[second]);
    assert!(run(&mut r, f));
    assert!(run(&mut r, g));
    for target in [b, a] {
        let value = r.heap.int(9);
        let sender = frame(&mut r, 1, &[target, value]);
        assert!(!run(&mut r, sender));
    }
    assert!(!run(&mut r, f));
    assert!(!run(&mut r, g));
    assert_eq!(outcome(&r, f), (1, 9));
    assert_eq!(outcome(&r, g), (1, 9));
    assert!(ca.borrow().receivers.is_empty() && cb.borrow().receivers.is_empty());
}

#[test]
fn selection_repeated_interleavings_have_bounded_queues() {
    // LCG seed is fixed and reported in the assertion; orders include cancel,
    // close, send-before-close and close-before-send, on 2..8 alternatives.
    let mut seed = 509_u64;
    for round in 0..512 {
        let mut r = runtime();
        let count = 2 + round % 7;
        let endpoints: Vec<_> = (0..count).map(|_| endpoint(&mut r, 1)).collect();
        let words: Vec<_> = endpoints.iter().map(|e| e.0).collect();
        let s = selector(&mut r, &words);
        let f = frame(&mut r, 0, &[s]);
        assert!(run(&mut r, f));
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let winner = (seed >> 32) as usize % count;
        let cancel_first = seed & 1 == 0;
        if cancel_first { r.cancel(std::ptr::null_mut(), f); }
        let value = r.heap.int(round as i64);
        let sender = frame(&mut r, 1, &[words[winner], value]);
        assert!(!run(&mut r, sender));
        for (_, c) in &endpoints { r.channel_close(c); }
        r.cancel(std::ptr::null_mut(), f);
        assert!(!run(&mut r, f));
        let messages: usize = endpoints.iter().map(|e| e.1.borrow().messages.len()).sum();
        if cancel_first {
            assert_eq!(tasks::get(f, tasks::STATE), FAILURE_STATE, "seed 509 round {round}");
            assert_eq!(messages, 1);
        } else {
            assert_eq!(outcome(&r, f), (winner as i64, round as i64));
            assert_eq!(messages, 0);
        }
        for (_, c) in &endpoints { assert!(c.borrow().receivers.is_empty()); }
    }
}

#[test]
fn selection_contracts_reject_bad_layout_and_mismatched_payload() {
    for source in [
        PROGRAM.replace("field \"index\" t0", "field \"index\" t1"),
        PROGRAM.replace("field \"payload\" t0", "field \"payload\" t1"),
        PROGRAM.replace("field \"receivers\" t2", "field \"receivers\" t1"),
        PROGRAM.replace("[obj2, obj3, obj4]", "[obj2, obj3]"),
    ] {
        let program = okkama_sparrow::assemble(&source).unwrap();
        assert!(Runtime::new(crate::program::Loaded::new(program)).is_err());
    }
    // Positive contract is exercised by every other direct-driver test.
    drop(runtime());
}

fn collect(r: &mut Runtime) {
    let ctx = Ctx { status: OK, stack_limit: 0, failure: UNBOUND,
        runtime: r, entry_frame: 0, scratch: UNBOUND };
    r.heap.set_stress(true);
    r.safepoint(0, &ctx, &[]);
}

#[test]
fn selection_gc_traces_parked_frames_and_reclaims_completed_configuration() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    r.roots.extend([(a, Repr::Ref), (b, Repr::Ref)]);
    let mut retained = 0;
    for round in 0..128 {
        let s = selector(&mut r, &[a, b]);
        let f = frame(&mut r, 0, &[s]);
        assert!(run(&mut r, f));
        // Only the channel registrations root the frame and its selector.
        collect(&mut r);
        assert!(r.states.contains_key(&s));
        assert_eq!(tasks::get(f, tasks::STATE), tasks::RUNNING);
        if round % 2 == 0 {
            r.cancel(std::ptr::null_mut(), f);
            assert!(!run(&mut r, f));
        } else {
            let value = r.heap.int(42);
            let sender = frame(&mut r, 1, &[b, value]);
            assert!(!run(&mut r, sender));
            r.roots.push((f, Repr::Ref));
            collect(&mut r);
            assert!(!run(&mut r, f));
            assert_eq!(outcome(&r, f), (1, 42));
            r.roots.pop();
        }
        assert!(ca.borrow().receivers.is_empty() && cb.borrow().receivers.is_empty());
        collect(&mut r);
        assert!(!r.states.contains_key(&s));
        assert_eq!(r.states.len(), 2);
        if round == 0 { retained = r.heap.stats().live_bytes; }
        assert_eq!(r.heap.stats().live_bytes, retained);
    }
}

#[test]
fn selection_rejects_concurrent_request_without_affecting_first() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a, b]);
    let first = frame(&mut r, 0, &[s]);
    let second = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, first));
    assert!(!run(&mut r, second));
    assert_eq!(tasks::get(second, tasks::STATE), FAILURE_STATE);
    assert!(Runtime::parked(first));
    assert_eq!(ca.borrow().receivers.len(), 1);
    assert_eq!(cb.borrow().receivers.len(), 1);
    r.cancel(std::ptr::null_mut(), second);
    let value = r.heap.int(11);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    // A committed request still reserves the selector until it publishes.
    let third = frame(&mut r, 0, &[s]);
    assert!(!run(&mut r, third));
    assert_eq!(tasks::get(third, tasks::STATE), FAILURE_STATE);
    assert!(!run(&mut r, first));
    assert_eq!(outcome(&r, first), (0, 11));
}

#[test]
fn selection_commit_wins_when_timeout_is_observed_before_origin_publication() {
    for publish_first in [false, true] {
        let mut r = runtime();
        let (a, _) = endpoint(&mut r, 0);
        let (b, _) = endpoint(&mut r, 0);
        let s = selector(&mut r, &[a, b]);
        let origin = frame(&mut r, 0, &[s]);
        assert!(run(&mut r, origin));
        let value = r.heap.int(42);
        let sender = frame(&mut r, 1, &[b, value]);
        assert!(!run(&mut r, sender));
        if publish_first { assert!(!run(&mut r, origin)); }
        let timer = r.settled_new(1, DONE, a);
        let bounded = frame(&mut r, 0, &[s]);
        set_state(&mut r, bounded, Box::new(Collection {
            strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
            consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
            ready: VecDeque::from([0]), inbox: vec![origin], positions: vec![],
            winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
            external: None, finishing: false, timed_out: false, independent: false,
        }));
        // The timer is observed first, although receive has already committed.
        // Function 2 supplies an empty error layout for the timer failure.
        consume(&mut r, std::ptr::null_mut(), bounded, 2, 1);
        let c = collection(&mut r, bounded);
        assert!(c.winner.is_some(), "committed message must survive the timeout boundary");
        assert!(c.failures.is_empty());
        assert_eq!(c.remaining, 0);
    }
}

#[test]
fn selection_costs_registration_cleanup_allocation_and_retained_bytes() {
    for count in [2, 8, 32] {
        let mut r = runtime();
        r.heap.allocations = Some(Box::default());
        let endpoints: Vec<_> = (0..count).map(|_| endpoint(&mut r, 1)).collect();
        let words: Vec<_> = endpoints.iter().map(|e| e.0).collect();
        let s = selector(&mut r, &words);
        let mut registration = 0;
        let mut cleanup = 0;
        for _ in 0..512 {
            let f = frame(&mut r, 0, &[s]);
            let start = std::time::Instant::now();
            assert!(run(&mut r, f));
            registration += start.elapsed().as_nanos();
            r.cancel(std::ptr::null_mut(), f);
            let start = std::time::Instant::now();
            assert!(!run(&mut r, f));
            cleanup += start.elapsed().as_nanos();
        }
        let queue_bytes: usize = endpoints.iter().map(|e| e.1.borrow().receivers.capacity() * size_of::<Word>()).sum();
        let allocations = |r: &Runtime| -> u64 {
            r.heap.allocations.as_ref().unwrap().kinds.values().map(|&(count, _)| count).sum()
        };
        let before = allocations(&r);
        let bytes_before = r.heap.stats().allocated_bytes;
        let value = r.heap.int(42);
        for _ in 0..512 {
            endpoints[0].1.borrow_mut().messages.push_back(value);
            let f = frame(&mut r, 0, &[s]);
            assert!(!run(&mut r, f));
            assert_eq!(outcome(&r, f).1, 42);
        }
        let per_round = (allocations(&r) - before) / 512;
        assert_eq!(per_round, 2, "one frame and one result, independent of alternatives");
        assert!(endpoints.iter().all(|e| e.1.borrow().receivers.is_empty()));
        println!("selection-cost n={count}: register={}ns cleanup={}ns heap_allocations/ready={per_round} heap_bytes/ready={} queue_capacity_bytes={queue_bytes} config_bytes={}",
            registration / 512, cleanup / 512, (r.heap.stats().allocated_bytes - bytes_before) / 512,
            count * size_of::<Rc<RefCell<Channel>>>());
    }
}

#[test]
fn selection_cold_cancel_registers_nothing_and_close_before_send_commits_nothing() {
    let mut r = runtime();
    let (a, ca) = endpoint(&mut r, 0);
    let (b, cb) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a, b]);
    let cold = r.future_new(0, &[s]);
    r.cancel(std::ptr::null_mut(), cold);
    assert_eq!(tasks::get(cold, tasks::STATE), FAILURE_STATE);
    assert!(ca.borrow().receivers.is_empty() && cb.borrow().receivers.is_empty());
    let waiting = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, waiting));
    r.channel_close(&ca);
    let value = r.heap.int(7);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    assert_eq!(tasks::get(sender, tasks::STATE), FAILURE_STATE);
    assert!(Runtime::parked(waiting));
    r.cancel(std::ptr::null_mut(), waiting);
    r.channel_close(&cb);
    assert!(!run(&mut r, waiting));
    assert!(r.is_cancelled(tasks::get(waiting, tasks::FAILURE)));
    assert!(ca.borrow().receivers.is_empty() && cb.borrow().receivers.is_empty());
}

#[test]
fn selection_commit_survives_cancellation_of_timeout_wrapper() {
    let mut r = runtime();
    let (a, _) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a]);
    let origin = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, origin));
    let value = r.heap.int(42);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    let timer = r.settled_new(1, DONE, a);
    let bounded = frame(&mut r, 0, &[s]);
    set_state(&mut r, bounded, Box::new(Collection {
        strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
        consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
        ready: VecDeque::from([1]), inbox: vec![], positions: vec![],
        winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
        external: None, finishing: false, timed_out: false, independent: false,
    }));
    match super::collect(&mut r, std::ptr::null_mut(), bounded, 0, Intrinsic::TimeoutWithin, true) {
        Done(item) => assert_eq!(number(&r, r.heap.field(item, 1)), 42),
        other => panic!("committed selection lost through timeout wrapper: {other:?}"),
    }
}

/// The origin of a timeout whose wrapper is cancelled during timer cleanup.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Origin {
    Selection,
    Receive,
    /// Not taking: an ordinary future that has settled with its value.
    Ordinary,
}

fn cancel_timeout_during_timer_cleanup(kind: Origin, intrinsic: Intrinsic) {
    let mut r = runtime();
    let (a, channel) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a]);
    let origin = match kind {
        Origin::Selection => frame(&mut r, 0, &[s]),
        Origin::Receive => frame(&mut r, 2, &[a]),
        Origin::Ordinary => {
            let value = r.heap.int(42);
            r.settled_new(3, DONE, value)
        }
    };
    if kind != Origin::Ordinary {
        assert!(run(&mut r, origin));
        let value = r.heap.int(42);
        let sender = frame(&mut r, 1, &[a, value]);
        assert!(!run(&mut r, sender));
        assert!(!run(&mut r, origin));
    }
    let committed = tasks::get(origin, RESULT);
    assert!(channel.borrow().messages.is_empty());
    assert!(channel.borrow().senders.is_empty());

    // A parked driver stands in for a timer whose cancellation cleanup has
    // not run yet. Run it explicitly only after cancelling the wrapper.
    let (clock, timer_channel) = endpoint(&mut r, 0);
    let timer = frame(&mut r, 2, &[clock]);
    assert!(run(&mut r, timer));
    let bounded = frame(&mut r, 0, &[s]);
    set_state(&mut r, bounded, Box::new(Collection {
        strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
        consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
        ready: VecDeque::from([0]), inbox: vec![], positions: vec![(timer, 1)],
        winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
        external: None, finishing: false, timed_out: false, independent: false,
    }));
    tasks::set(bounded, FLAGS, tasks::get(bounded, FLAGS) | tasks::INBOX);
    r.listen(timer, bounded);
    assert!(matches!(super::collect(&mut r, std::ptr::null_mut(), bounded, 0, intrinsic, false), Pending));
    let c = collection(&mut r, bounded);
    assert!(c.finishing && c.consumed[0] && c.cancelled[1]);
    assert_eq!(c.winner, Some(committed));
    assert_eq!(c.remaining, 1);
    assert_eq!(tasks::get(timer, tasks::STATE), tasks::RUNNING);

    // Deliver cancellation while the wrapper is waiting for timer cleanup.
    // Re-entry must still wait, and repeated delivery must preserve the winner.
    for _ in 0..2 {
        assert!(matches!(super::collect(&mut r, std::ptr::null_mut(), bounded, 0, intrinsic, true), Pending));
    }
    assert!(!run(&mut r, timer));
    assert!(r.is_cancelled(tasks::get(timer, tasks::FAILURE)));
    assert!(timer_channel.borrow().receivers.is_empty());
    let result = super::collect(&mut r, std::ptr::null_mut(), bounded, 0, intrinsic, false);
    match (kind, result) {
        (Origin::Selection, Done(item)) => {
            assert_eq!(item, committed);
            assert_eq!(number(&r, r.heap.field(item, 0)), 0);
            assert_eq!(number(&r, r.heap.field(item, 1)), 42);
        }
        // #1304: a plain receive is taking too; its committed value is kept.
        (Origin::Receive, Done(value)) => {
            assert_eq!(value, committed);
            assert_eq!(number(&r, value), 42);
        }
        (Origin::Ordinary, Failed(failure)) => assert!(r.is_cancelled(failure)),
        (kind, other) => panic!("{kind:?} origin during timer cleanup ({intrinsic:?}): {other:?}"),
    }
    assert_eq!(collection(&mut r, bounded).remaining, 0);
}

#[test]
fn selection_commit_survives_within_cancellation_during_timer_cleanup() {
    cancel_timeout_during_timer_cleanup(Origin::Selection, Intrinsic::TimeoutWithin);
}

#[test]
fn selection_commit_survives_before_cancellation_during_timer_cleanup() {
    cancel_timeout_during_timer_cleanup(Origin::Selection, Intrinsic::TimeoutBefore);
}

/// #1304 (pending the owner's approval): until then this receive was #940's
/// "ordinary future" and its 42 was expected lost.
#[test]
fn a_committed_receive_survives_timeout_cancellation_during_timer_cleanup() {
    for intrinsic in [Intrinsic::TimeoutWithin, Intrinsic::TimeoutBefore] {
        cancel_timeout_during_timer_cleanup(Origin::Receive, intrinsic);
    }
}

#[test]
fn timeout_cancellation_during_timer_cleanup_still_cancels_ordinary_future() {
    for intrinsic in [Intrinsic::TimeoutWithin, Intrinsic::TimeoutBefore] {
        cancel_timeout_during_timer_cleanup(Origin::Ordinary, intrinsic);
    }
}

// ---- #1335: what an origin ends with after its timer won ----

/// How a timeout's origin ends after its timer won and it was asked to stop.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Ending {
    Value,
    Failure,
    Cancelled,
    /// Cancelled, and a cleanup failed while it unwound.
    CancelledWithCleanupFailure,
}

/// What else happens around the timer's decision.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Around {
    Nothing,
    /// The wrapper itself is cancelled after the decision, before the origin ends.
    WrapperCancelled,
    /// Somebody else had requested the origin's cancellation before the timer won.
    OriginCancelledBefore,
}

/// The origin is a running task frame whose last `await` has finished (not parked, awaiting nothing), so the
/// cancellation the deadline requests waits for its next `await` (Bible 20.5) and the frame ends as `ending` says.
/// The outcome of the wrapper, and what the origin ended with.
fn origin_ends_after_time_won(ending: Ending, around: Around) -> (Box<Runtime>, Step, Word) {
    let mut r = runtime();
    let (a, _) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a]);
    let origin = frame(&mut r, 3, &[]);
    let zero = r.heap.int(0);
    let timer = r.settled_new(1, DONE, zero);
    let bounded = frame(&mut r, 0, &[s]);
    set_state(&mut r, bounded, Box::new(Collection {
        strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
        consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
        ready: VecDeque::new(), inbox: vec![], positions: vec![],
        winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
        external: None, finishing: false, timed_out: false, independent: false,
    }));
    if around == Around::OriginCancelledBefore {
        r.cancel(std::ptr::null_mut(), origin);
    }
    // Time wins: the origin is asked to stop and has not settled.
    consume(&mut r, std::ptr::null_mut(), bounded, 2, 1);
    assert!(r.cancel_requested(origin));
    assert_eq!(tasks::get(origin, tasks::STATE), tasks::RUNNING);
    let c = collection(&mut r, bounded);
    assert!(c.timed_out && c.finishing && c.cancelled[0] && c.winner.is_none());
    assert_eq!(c.independent, around == Around::OriginCancelledBefore);
    assert_eq!((c.failures.len(), c.remaining), (1, 1));
    if around == Around::WrapperCancelled {
        let external = r.cancelled_failure();
        collection(&mut r, bounded).external = Some(external);
    }
    let made = match ending {
        Ending::Value => {
            let value = r.heap.int(42);
            r.settle(origin, DONE, value);
            value
        }
        Ending::Failure => {
            let failure = r.failure_new(FailureKind::Program("its own".into()));
            r.settle(origin, FAILURE_STATE, failure);
            failure
        }
        Ending::Cancelled | Ending::CancelledWithCleanupFailure => {
            let failure = r.cancelled_failure();
            if ending == Ending::CancelledWithCleanupFailure {
                let cleanup = r.failure_new(FailureKind::Program("cleanup".into()));
                r.failure_link(failure, cleanup, true);
            }
            r.settle(origin, FAILURE_STATE, failure);
            failure
        }
    };
    consume(&mut r, std::ptr::null_mut(), bounded, 2, 0);
    assert_eq!(collection(&mut r, bounded).remaining, 0);
    let step = collect_finish(&mut r, std::ptr::null_mut(), bounded, 2);
    (r, step, made)
}

fn secondaries(r: &Runtime, failure: Word) -> Vec<Word> {
    r.failure(failure).expect("failure").secondary.clone()
}

#[test]
fn an_origin_that_ends_with_a_value_after_time_won_returns_it() {
    for around in [Around::Nothing, Around::OriginCancelledBefore] {
        let (r, step, made) = origin_ends_after_time_won(Ending::Value, around);
        match step {
            Done(value) => assert_eq!((value, number(&r, value)), (made, 42)),
            other => panic!("the value made after time won was lost ({around:?}): {other:?}"),
        }
    }
}

#[test]
fn an_origin_that_fails_after_time_won_throws_its_own_failure() {
    let (r, step, made) = origin_ends_after_time_won(Ending::Failure, Around::Nothing);
    match step {
        Failed(failure) => {
            assert_eq!(failure, made);
            assert!(secondaries(&r, failure).is_empty(), "TimedOut attached");
        }
        other => panic!("the origin's failure was not thrown: {other:?}"),
    }
}

#[test]
fn an_origin_stopped_by_the_deadline_still_times_out() {
    let (r, step, made) = origin_ends_after_time_won(Ending::Cancelled, Around::Nothing);
    match step {
        Failed(failure) => {
            assert!(failure != made && !r.is_cancelled(failure), "not TimedOut");
            assert!(secondaries(&r, failure).is_empty());
        }
        other => panic!("a stopped origin did not time out: {other:?}"),
    }
}

#[test]
fn a_cleanup_failure_of_a_stopped_origin_stays_under_timed_out() {
    let (r, step, made) = origin_ends_after_time_won(Ending::CancelledWithCleanupFailure, Around::Nothing);
    match step {
        Failed(failure) => {
            assert!(failure != made && !r.is_cancelled(failure), "not TimedOut");
            assert_eq!(secondaries(&r, failure), vec![made]);
        }
        other => panic!("a stopped origin did not time out: {other:?}"),
    }
}

#[test]
fn an_origin_cancelled_by_somebody_else_before_time_won_stays_cancelled() {
    let (r, step, made) = origin_ends_after_time_won(Ending::Cancelled, Around::OriginCancelledBefore);
    match step {
        Failed(failure) => assert!(failure == made && r.is_cancelled(failure), "TimedOut masks it"),
        other => panic!("an independent cancellation was lost: {other:?}"),
    }
}

#[test]
fn a_cancelled_wrapper_stays_cancelled_without_its_timed_out() {
    for ending in [Ending::Value, Ending::Cancelled] {
        let (r, step, made) = origin_ends_after_time_won(ending, Around::WrapperCancelled);
        match step {
            Failed(failure) => {
                assert!(failure != made && r.is_cancelled(failure));
                assert!(secondaries(&r, failure).is_empty(), "{ending:?}: TimedOut attached to the cancellation");
            }
            other => panic!("the wrapper's own cancellation was replaced ({ending:?}): {other:?}"),
        }
    }
    // A failure of the origin's own, or its cancellation carrying a cleanup failure, is still reported with the
    // wrapper's cancellation; only the wrapper's TimedOut is dropped.
    for ending in [Ending::Failure, Ending::CancelledWithCleanupFailure] {
        let (r, step, made) = origin_ends_after_time_won(ending, Around::WrapperCancelled);
        match step {
            Failed(failure) => {
                assert!(failure != made && r.is_cancelled(failure), "{ending:?}");
                assert_eq!(secondaries(&r, failure), vec![made], "{ending:?}");
            }
            other => panic!("the wrapper's own cancellation was replaced ({ending:?}): {other:?}"),
        }
    }
}

// ---- #1304: taking waits are finished at the commit ----

/// A task frame suspended at an `await` of `driver` (no scheduler: only the
/// cancellation's bookkeeping is observed).
fn awaiting(r: &mut Runtime, driver: Word) -> Word {
    let task = frame(r, 3, &[]);
    r.listen(driver, task);
    tasks::set(task, tasks::AWAITING, driver);
    task
}

#[test]
fn a_committed_receive_publishes_before_its_task_is_cancelled() {
    for capacity in [0, 1] {
        let mut r = runtime();
        let (a, channel) = endpoint(&mut r, capacity);
        let receive = frame(&mut r, 2, &[a]);
        assert!(run(&mut r, receive));
        let task = awaiting(&mut r, receive);
        let value = r.heap.int(5);
        let sender = frame(&mut r, 1, &[a, value]);
        assert!(!run(&mut r, sender));
        assert!(!Runtime::parked(receive), "the sender committed the receive");
        r.cancel(std::ptr::null_mut(), task);
        // Published before the request: the task was woken by the receive,
        // and its request waits for its next await (#663).
        assert_eq!(tasks::get(receive, tasks::STATE), DONE, "capacity {capacity}");
        assert_eq!(number(&r, tasks::get(receive, RESULT)), 5);
        assert_eq!(tasks::get(task, tasks::AWAITING), UNBOUND);
        assert!(r.ready.contains(&task));
        assert_eq!(tasks::get(task, FLAGS) & DELIVER_NOW, 0);
        assert!(r.cancel_requested(task));
        assert!(channel.borrow().messages.is_empty() && channel.borrow().receivers.is_empty());
    }
}

#[test]
fn a_committed_selection_publishes_before_its_task_is_cancelled() {
    let mut r = runtime();
    let (a, _) = endpoint(&mut r, 0);
    let (b, _) = endpoint(&mut r, 0);
    let s = selector(&mut r, &[a, b]);
    let selection = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, selection));
    let task = awaiting(&mut r, selection);
    let value = r.heap.int(7);
    let sender = frame(&mut r, 1, &[b, value]);
    assert!(!run(&mut r, sender));
    r.cancel(std::ptr::null_mut(), task);
    assert_eq!(outcome(&r, selection), (1, 7));
    assert_eq!(tasks::get(task, tasks::AWAITING), UNBOUND);
    assert_eq!(tasks::get(task, FLAGS) & DELIVER_NOW, 0);
    // The selector is free again: the committed request has published.
    let again = frame(&mut r, 0, &[s]);
    assert!(run(&mut r, again));
}

#[test]
fn a_sender_whose_message_was_taken_completes_before_its_task_is_cancelled() {
    let mut r = runtime();
    let (a, channel) = endpoint(&mut r, 0);
    let value = r.heap.int(9);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(run(&mut r, sender));
    let task = awaiting(&mut r, sender);
    let receive = frame(&mut r, 2, &[a]);
    assert!(!run(&mut r, receive));
    assert_eq!(number(&r, tasks::get(receive, RESULT)), 9);
    r.cancel(std::ptr::null_mut(), task);
    assert_eq!(tasks::get(sender, tasks::STATE), DONE, "the send reports success");
    assert_eq!(tasks::get(sender, RESULT), a);
    assert_eq!(tasks::get(task, FLAGS) & DELIVER_NOW, 0);
    assert!(channel.borrow().senders.is_empty());
}

#[test]
fn an_uncommitted_receive_is_cancelled_and_the_next_value_goes_to_the_next_waiter() {
    let mut r = runtime();
    let (a, channel) = endpoint(&mut r, 0);
    let receive = frame(&mut r, 2, &[a]);
    assert!(run(&mut r, receive));
    let task = awaiting(&mut r, receive);
    r.cancel(std::ptr::null_mut(), task);
    // Delivered to the parked receive: it withdraws and fails Cancelled.
    assert_eq!(tasks::get(receive, FLAGS) & DELIVER_NOW, DELIVER_NOW);
    assert!(!run(&mut r, receive));
    assert!(r.is_cancelled(tasks::get(receive, tasks::FAILURE)));
    assert!(channel.borrow().receivers.is_empty());
    let next = frame(&mut r, 2, &[a]);
    assert!(run(&mut r, next));
    let value = r.heap.int(6);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    assert!(!run(&mut r, next));
    assert_eq!(number(&r, tasks::get(next, RESULT)), 6);
}

#[test]
fn a_committed_receive_wins_when_timeout_is_observed_before_origin_publication() {
    let mut r = runtime();
    let (a, _) = endpoint(&mut r, 0);
    let origin = frame(&mut r, 2, &[a]);
    assert!(run(&mut r, origin));
    let value = r.heap.int(47);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    let timer = r.settled_new(1, DONE, a);
    let bounded = frame(&mut r, 2, &[a]);
    set_state(&mut r, bounded, Box::new(Collection {
        strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
        consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
        ready: VecDeque::from([1]), inbox: vec![], positions: vec![],
        winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
        external: None, finishing: false, timed_out: false, independent: false,
    }));
    consume(&mut r, std::ptr::null_mut(), bounded, 2, 1);
    let c = collection(&mut r, bounded);
    assert_eq!(c.winner.map(|w| number(&r, w)), Some(47), "the committed message survives the timer");
    let c = collection(&mut r, bounded);
    assert!(c.failures.is_empty());
    assert_eq!(c.remaining, 0);
}

#[test]
fn a_committed_receive_survives_cancellation_of_timeout_wrapper() {
    let mut r = runtime();
    let (a, _) = endpoint(&mut r, 0);
    let origin = frame(&mut r, 2, &[a]);
    assert!(run(&mut r, origin));
    let value = r.heap.int(42);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    let timer = r.settled_new(1, DONE, a);
    let bounded = frame(&mut r, 2, &[a]);
    set_state(&mut r, bounded, Box::new(Collection {
        strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
        consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
        ready: VecDeque::from([1]), inbox: vec![], positions: vec![],
        winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
        external: None, finishing: false, timed_out: false, independent: false,
    }));
    match super::collect(&mut r, std::ptr::null_mut(), bounded, 2, Intrinsic::TimeoutWithin, true) {
        Done(received) => assert_eq!(number(&r, received), 42),
        other => panic!("committed receive lost through timeout wrapper: {other:?}"),
    }
}

#[test]
fn a_wrapper_that_declines_a_delivered_cancellation_re_arms_the_task() {
    let mut r = runtime();
    let (a, _) = endpoint(&mut r, 0);
    let origin = frame(&mut r, 2, &[a]);
    assert!(run(&mut r, origin));
    let value = r.heap.int(42);
    let sender = frame(&mut r, 1, &[a, value]);
    assert!(!run(&mut r, sender));
    let timer = r.settled_new(1, DONE, a);
    let bounded = frame(&mut r, 2, &[a]);
    set_state(&mut r, bounded, Box::new(Collection {
        strategy: Strategy::Timeout, started: true, entries: vec![origin, timer],
        consumed: vec![false; 2], cancelled: vec![false; 2], remaining: 2,
        ready: VecDeque::from([1]), inbox: vec![], positions: vec![],
        winner: None, winner_repr: Repr::Ref, failures: vec![], failed: FastSet::default(),
        external: None, finishing: false, timed_out: false, independent: false,
    }));
    tasks::set(bounded, FLAGS, tasks::get(bounded, FLAGS) | PARKED);
    let task = awaiting(&mut r, bounded);
    r.cancel(std::ptr::null_mut(), task);
    // Delivered to the parked wrapper, which holds a committed receive.
    assert!(!r.cancel_requested(task));
    assert_eq!(tasks::get(bounded, FLAGS) & DELIVER_NOW, DELIVER_NOW);
    // As `drive` runs the wrapper: the timeout collection with the delivery, then its settlement.
    tasks::set(bounded, FLAGS, tasks::get(bounded, FLAGS) & !(DELIVER_NOW | PARKED));
    let Done(received) = super::collect(&mut r, std::ptr::null_mut(), bounded, 2, Intrinsic::TimeoutWithin, true) else {
        panic!("the wrapper keeps its committed receive");
    };
    assert_eq!(number(&r, received), 42);
    r.settle(bounded, DONE, received);
    assert_eq!(tasks::get(task, tasks::AWAITING), UNBOUND);
    // Declined: the request stays for the task's next await (Bible 20.5).
    assert!(r.cancel_requested(task), "a declined cancellation is re-armed");
}

#[test]
fn a_spawned_committed_receive_publishes_before_its_awaiting_task_is_cancelled() {
    for commit in [true, false] {
        let mut r = runtime();
        let (a, channel) = endpoint(&mut r, 0);
        // Started as a group starts it, then awaited: the awaited future is the receive itself.
        let receive = r.future_new(2, &[a]);
        r.spawn(std::ptr::null_mut(), receive);
        assert!(Runtime::parked(receive));
        let task = awaiting(&mut r, receive);
        if commit {
            let value = r.heap.int(5);
            let sender = frame(&mut r, 1, &[a, value]);
            assert!(!run(&mut r, sender));
        }
        r.cancel(std::ptr::null_mut(), task);
        if commit {
            assert_eq!(number(&r, tasks::get(receive, RESULT)), 5);
            assert_eq!(tasks::get(task, tasks::AWAITING), UNBOUND);
            assert_eq!(tasks::get(task, FLAGS) & DELIVER_NOW, 0);
            assert!(r.cancel_requested(task), "the request waits for the next await");
        } else {
            // Structured await: the uncommitted receive is cancelled with its sole awaiter.
            assert_eq!(tasks::get(task, FLAGS) & DELIVER_NOW, DELIVER_NOW);
            assert!(!run(&mut r, receive));
            assert!(r.is_cancelled(tasks::get(receive, tasks::FAILURE)));
            assert!(channel.borrow().receivers.is_empty());
        }
    }
}

/// #1396, the place in the driver loop that bumps the end's epoch: a listener that does not await (a collection, here
/// a race that has its winner) settles while still listed as a waiter of an entry that runs on. The end proved the
/// entry its own through the race (the end's task); once the race has settled, the entry, a Future from before the end
/// that nothing of the end awaits any more, is not the end's, and the end's memo must not say it is.
#[test]
fn a_listener_settling_while_its_entry_runs_makes_the_ends_memo_stale() {
    const RACE: &str = r#"sparrow 21
module "race-1396" "1.0.0"
type t0 int
type t1 future t0
type t2 role role0
type t3 object obj0
role role0 "Sequencing" {
    method "size" [] -> t0
    method "item" [t0] -> t1
}
object obj0 "Raced" { field "origins" t2 }
object obj1 "EmptyRace" {}
function f0 "race" async intrinsic "okkama.collect.Raced.winner" [obj1] [] {
    registers [t3]
    params [r0]
    result t0
}
function f1 "task" async {
    registers [t0]
    params []
    result t0
    0: const r0, int 0
    1: ret r0
}
"#;
    let mut r = Box::new(Runtime::new(crate::program::Loaded::new(okkama_sparrow::assemble(RACE).unwrap())).unwrap());
    r.end_memo.check = false;
    let entry = frame(&mut r, 1, &[]);
    let end = tasks::End { from: r.serial_now(), awaited: true };
    let race = frame(&mut r, 0, &[UNBOUND]);
    let winner = r.heap.int(7);
    set_state(&mut r, race, Box::new(Collection {
        strategy: Strategy::Race, started: true, entries: vec![entry], consumed: vec![true], cancelled: vec![false],
        remaining: 0, ready: VecDeque::new(), inbox: vec![], positions: vec![(entry, 0)],
        winner: Some(winner), winner_repr: Repr::Int, failures: vec![], failed: FastSet::default(),
        external: None, finishing: true, timed_out: false, independent: false,
    }));
    tasks::set(race, FLAGS, tasks::get(race, FLAGS) | tasks::INBOX | tasks::SPAWNED);
    r.listen(entry, race);
    assert!(r.of_the_end(entry, &end), "awaited by a task of the end");
    assert!(!run(&mut r, race), "the race settles");
    assert_eq!(tasks::get(race, tasks::STATE), DONE);
    assert_eq!(tasks::get(entry, tasks::STATE), tasks::RUNNING, "its entry runs on");
    assert!(!r.of_the_end(entry, &end), "nothing of the end awaits the entry any more");
}
