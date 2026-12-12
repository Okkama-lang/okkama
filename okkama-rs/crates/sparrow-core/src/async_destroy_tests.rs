//! #329: single-object cleanup uses the ordinary ownership and async protocols.
use super::*;
use crate::tasks::{self, *};

fn runtime(body: &str) -> Box<Runtime> {
    let source = format!(r#"sparrow 20
module "single-async-close" "1"
type t0 int
type t1 object obj0
type t2 object obj1
type t3 future t2
object obj0 "Guard" {{ field "gate" t2
 destroy f1
}}
object obj1 "Event" {{}}
function f0 "owner" async {{
 registers [t0]
 params []
 result t0
 0: const r0, int 7
 1: ret r0
}}
function f1 "Guard.destroy" async {{
 registers [t1, t2, t3, t2]
 params [r0]
 result void
{body}
}}
function f2 "Event.new" intrinsic "okkama.event.Event.new" [obj1] [] {{
 registers []
 params []
 result t2
}}
function f3 "Event.wait" async intrinsic "okkama.event.Event.wait" [] [] {{
 registers [t2]
 params [r0]
 result t2
}}
function f4 "Opener.open" async {{
 registers [t2]
 params [r0]
 result void
 0: call _, f5, [r0]
 1: ret _
}}
function f5 "Event.set" intrinsic "okkama.event.Event.set" [] [] {{
 registers [t2]
 params [r0]
 result void
}}
entry f0
"#);
    Box::new(Runtime::new(crate::program::Loaded::new(okkama_sparrow::assemble(&source).unwrap())).unwrap())
}

#[inline(always)]
fn context(runtime: &mut Runtime) -> Ctx {
    Ctx { status: OK, stack_limit: 0, failure: UNBOUND, runtime,
        entry_frame: crate::runtime::frame_pointer!(), scratch: UNBOUND }
}

fn region(runtime: &mut Runtime) -> Word {
    runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS])
}

fn guard(runtime: &mut Runtime, home: Word, gate: Word) -> Word {
    let object = runtime.heap.object_new(0, &[gate]);
    runtime.created(0, object);
    runtime.region_add(home, object, true);
    object
}

fn next(runtime: &mut Runtime, home: Word, keep: &[Word]) -> Closed {
    // Selection never calls machine code: ctx is unused for an async destroy.
    runtime.region_close_until(std::ptr::null_mut(), home, keep, None, true)
}

#[test]
fn single_async_close_keeps_reverse_creation_order_and_destroys_once() {
    let mut r = runtime(" 0: ret _");
    let home = region(&mut r);
    let older = guard(&mut r, home, UNBOUND);
    let newer = guard(&mut r, home, UNBOUND);
    // Deliberately track in the opposite order to creation.
    r.heap.set_field(home, 1, newer);
    r.heap.set_field(home, 2, older);
    for expected in [newer, older] {
        assert!(matches!(next(&mut r, home, &[]), Closed::Async(object, None) if object == expected));
        assert_eq!(r.owner_of(expected), Some(Owner::Dead));
    }
    assert!(matches!(next(&mut r, home, &[]), Closed::Done(None)));
    assert_eq!(r.region_len(home), 0);
    assert!(matches!(next(&mut r, home, &[]), Closed::Done(None)));
    // Also exercise the single-object path itself, including the scalar keep.
    let object = guard(&mut r, home, UNBOUND);
    assert!(matches!(next(&mut r, home, &[3]), Closed::Async(found, None) if found == object));
    assert!(matches!(next(&mut r, home, &[]), Closed::Done(None)));
}

#[test]
fn single_async_close_preserves_a_kept_graph_and_a_foreign_owner() {
    let mut r = runtime(" 0: ret _");
    let home = region(&mut r);
    let object = guard(&mut r, home, UNBOUND);
    let kept = r.heap.allocate_array(Repr::Ref, &[object]);
    assert!(matches!(next(&mut r, home, &[kept]), Closed::Done(None)));
    assert_eq!(r.owner_of(object), Some(Owner::Free));
    assert_eq!(r.region_len(home), 0);
    r.region_add(home, object, true);
    let other = region(&mut r);
    r.set_owner(object, Owner::Region(other));
    assert!(matches!(next(&mut r, home, &[]), Closed::Done(None)));
    assert_eq!(r.owner_of(object), Some(Owner::Region(other)));
}

#[test]
fn single_async_close_hands_a_pinned_object_to_its_holder() {
    let mut r = runtime(" 0: ret _");
    let home = region(&mut r);
    let object = guard(&mut r, home, UNBOUND);
    let holder = region(&mut r);
    r.pin(object, holder);
    assert!(matches!(next(&mut r, home, &[]), Closed::Done(None)));
    assert_eq!(r.owner_of(object), Some(Owner::Region(holder)));
    assert!(matches!(next(&mut r, holder, &[]), Closed::Async(found, None) if found == object));
}
#[test]
fn single_async_close_links_destroy_failure_and_keeps_unwind_primary() {
    crate::on_vm_thread(|| {
        for unwind in [false, true] {
            let mut r = runtime(" 0: trap confirm, \"destroy failed\"");
            let home = region(&mut r);
            guard(&mut r, home, UNBOUND);
            let this = r.future_new(0, &[]);
            let mut ctx = context(&mut r);
            let primary = if unwind { r.failure_new(FailureKind::Panic("body failed".into())) } else { UNBOUND };
            assert_eq!(rt_region_settle(&mut ctx, this, home, UNBOUND, primary), AWAIT_READY);
            let failure = if unwind {
                assert_eq!(ctx.status, OK);
                assert_eq!(ctx.scratch, primary);
                let secondary = &r.failure(primary).unwrap().secondary;
                assert_eq!(secondary.len(), 1);
                secondary[0]
            } else {
                assert_eq!(ctx.status, FAILED);
                ctx.failure
            };
            assert!(matches!(&r.failure(failure).unwrap().kind, FailureKind::Program(text) if text.contains("destroy failed")));
            assert_eq!(r.region_len(home), 0);
        }
        Ok(())
    }).unwrap();
}
#[test]
fn single_async_close_shields_a_suspended_destroy_and_roots_it_through_gc() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: obj.get r1, r0, 0\n 1: call r2, f3, [r1]\n 2: await r3, r2\n 3: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        let home = region(&mut r);
        let object = guard(&mut r, home, gate);
        let this = r.future_new(0, &[]);
        tasks::set(this, STATE, RUNNING);
        let mut ctx = context(&mut r);
        assert_eq!(rt_region_settle(&mut ctx, this, home, UNBOUND, UNBOUND), AWAIT_PENDING);
        let destroy = r.region_settling(home).0.unwrap();
        r.cancel(&mut ctx, this);
        assert_eq!(tasks::get(this, AWAITING), destroy, "cancellation must not detach the cleanup awaiter");
        assert!(r.ready.is_empty(), "cancellation must not resume the shielded destroy");
        // An ordinary explicit collection, not a GC-stress build: the region traces both receiver and future.
        r.heap.collect(|visit| { visit(home, Repr::Ref); visit(this, Repr::Ref); });
        assert_eq!(r.heap.field(object, 0), gate);
        assert_eq!(r.region_settling(home).0, Some(destroy));
        let event = r.event_of(gate).unwrap();
        r.event_set(&event);
        while let Some(frame) = r.ready.pop_front() {
            if frame != this { r.run_body(&mut ctx, frame); }
        }
        assert_eq!(tasks::get(destroy, STATE), DONE);
        assert_eq!(rt_region_settle(&mut ctx, this, home, UNBOUND, UNBOUND), AWAIT_READY);
        assert_eq!(ctx.status, OK);
        assert_eq!(r.region_len(home), 0);
        // The request survived shielding and is delivered at the next ordinary await.
        let ready = r.future_new(0, &[]);
        r.running.push(this);
        assert_eq!(rt_await(&mut ctx, this, ready), AWAIT_READY);
        r.running.pop();
        assert_eq!(ctx.status, FAILED);
        assert!(matches!(r.failure(ctx.failure).unwrap().kind, FailureKind::Cancelled));
        Ok(())
    }).unwrap();
}

#[test]
fn single_async_close_region_insertion_is_idempotent_inline_and_overflow() {
    let mut r = runtime(" 0: ret _");
    let home = region(&mut r);
    let mut objects = Vec::new();
    for _ in 0..REGION_SLOTS + 2 {
        let object = guard(&mut r, home, UNBOUND);
        r.region_push(home, object);
        objects.push(object);
    }
    for &object in &objects { r.region_push(home, object); }
    assert_eq!(r.region_len(home), objects.len());
    for &object in &objects { assert!(r.region_contains(home, object)); }
    for &expected in objects.iter().rev() {
        assert!(matches!(next(&mut r, home, &[]), Closed::Async(found, None) if found == expected));
    }
    assert!(matches!(next(&mut r, home, &[]), Closed::Done(None)));
}

#[test]
fn single_async_close_roots_the_receiver_before_its_future_exists() {
    let mut r = runtime(" 0: ret _");
    let home = region(&mut r);
    let object = guard(&mut r, home, UNBOUND);
    r.heap.watch(object);
    assert!(matches!(next(&mut r, home, &[]), Closed::Async(found, None) if found == object));
    r.heap.collect(|visit| visit(home, Repr::Ref));
    assert!(!r.heap.take_released().contains(&object), "the selected receiver must survive until future_new retains it");
    assert_eq!(r.owner_of(object), Some(Owner::Dead));
}

/// #1367: the destroy of a Guard waits for its gate (an Event).
const AWAITS_GATE: &str = " 0: obj.get r1, r0, 0\n 1: call r2, f3, [r1]\n 2: await r3, r2\n 3: ret _";

/// #1367: a root holding one Guard; `from`, the serial when the program's end began, is taken by the caller.
fn rooted_guard(runtime: &mut Runtime, gate: Word) -> (Word, Word) {
    let root = region(runtime);
    let object = guard(runtime, root, gate);
    runtime.resources.root = Some(root);
    runtime.roots.push((root, Repr::Ref));
    (root, object)
}

/// A RUNNING frame of `Opener.open` that sets `gate` when it runs, queued as a woken task.
fn ready_opener(runtime: &mut Runtime, gate: Word) -> Word {
    let opener = runtime.future_new(4, &[gate]);
    tasks::set(opener, STATE, RUNNING);
    runtime.roots.push((opener, Repr::Ref));
    runtime.ready.push_back(opener);
    opener
}

/// #1367 (owner, 2026-12-06): the program's end awaits an async destroy of what the root keeps. The destroy suspends
/// on its gate; a task made after the end began (the cleanup's own) runs and sets it, so the destroy completes, once,
/// and the root closes with no failure.
#[test]
fn the_root_awaits_a_suspended_destroy_while_a_task_of_the_end_runs() {
    crate::on_vm_thread(|| {
        let mut r = runtime(AWAITS_GATE);
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let (root, object) = rooted_guard(&mut r, gate);
        let mut from = crate::tasks::End { from: r.serial_now(), awaited: false };
        let opener = ready_opener(&mut r, gate);
        let mut ctx = context(&mut r);
        let (failure, awaited) = r.close_root_awaiting(&mut ctx, None, &mut from);
        assert!(awaited && failure.is_none() && ctx.status == OK);
        assert_eq!(tasks::get(opener, STATE), DONE, "a task of the end runs");
        assert_eq!(r.owner_of(object), Some(Owner::Dead));
        assert_eq!(r.region_len(root), 0);
        assert!(r.resources.root.is_none());
        // Closed once: nothing is left to destroy or await.
        assert_eq!(r.close_root_awaiting(&mut ctx, None, &mut from), (None, false));
        Ok(())
    }).unwrap();
}

/// #1367: a frame from before the end that nothing of the end awaits and that is not a task (here made by hand: no
/// program leaves one, Fable's review) is never resumed while the end awaits a destroy (the root closer may have
/// destroyed what it reads; before #1367 nothing ran after the root closed). The same opener, made before the end,
/// stays where it was; the destroy cannot complete, and that stall is the run's failure, worded for the end.
#[test]
fn the_end_never_resumes_a_task_left_from_before_and_reports_a_stalled_destroy() {
    crate::on_vm_thread(|| {
        let mut r = runtime(AWAITS_GATE);
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let opener = ready_opener(&mut r, gate);
        let (root, object) = rooted_guard(&mut r, gate);
        let mut from = crate::tasks::End { from: r.serial_now(), awaited: false };
        let mut ctx = context(&mut r);
        let (failure, awaited) = r.close_root_awaiting(&mut ctx, None, &mut from);
        assert!(awaited && ctx.status == OK);
        assert_eq!(tasks::get(opener, STATE), RUNNING, "a task from before the end is not resumed");
        let failure = failure.expect("a stalled destroy fails the run");
        assert!(matches!(&r.failure(failure).unwrap().kind,
            FailureKind::Program(text) if text == "the end of the program cannot complete: no task can make progress"));
        assert_eq!(r.owner_of(object), Some(Owner::Dead));
        assert_eq!(r.region_len(root), 0);
        Ok(())
    }).unwrap();
}

/// #1367 with #1315: a failing async destroy at the root is linked to the failure the run already ends with, as a
/// secondary, exactly once; the primary stays. Without a primary it is the primary.
#[test]
fn a_failing_destroy_the_end_awaits_follows_the_primary_failure() {
    crate::on_vm_thread(|| {
        for given in [false, true] {
            let mut r = runtime(" 0: trap confirm, \"destroy failed\"");
            let (root, object) = rooted_guard(&mut r, UNBOUND);
            let primary = given.then(|| r.failure_new(FailureKind::Panic("main failed".into())));
            if let Some(primary) = primary {
                r.roots.push((primary, Repr::Ref));
            }
            let mut from = crate::tasks::End { from: r.serial_now(), awaited: false };
            let mut ctx = context(&mut r);
            let (failure, awaited) = r.close_root_awaiting(&mut ctx, primary, &mut from);
            assert!(awaited && ctx.status == OK);
            let failure = failure.expect("a failure");
            let cleanup = match primary {
                Some(primary) => {
                    assert_eq!(failure, primary);
                    let secondary = &r.failure(primary).unwrap().secondary;
                    assert_eq!(secondary.len(), 1);
                    secondary[0]
                }
                None => failure,
            };
            assert!(matches!(&r.failure(cleanup).unwrap().kind, FailureKind::Program(text) if text.contains("destroy failed")));
            assert_eq!(r.owner_of(object), Some(Owner::Dead));
            assert_eq!(r.region_len(root), 0);
        }
        Ok(())
    }).unwrap();
}

/// A RUNNING frame of `Opener.open`, rooted, not queued.
fn running_frame(runtime: &mut Runtime, gate: Word) -> Word {
    let frame = runtime.future_new(4, &[gate]);
    tasks::set(frame, STATE, RUNNING);
    runtime.roots.push((frame, Repr::Ref));
    frame
}

/// #1367 (Fable's review of the first rule): the end resumes by state, not by birth. A frame made before the end
/// runs when a frame of the end awaits it (a cold Future a destroy starts, F5); a frame only a given-up frame awaits,
/// and a given-up frame, never (F1, F2); a frame nobody awaits is the end's when the end made it.
#[test]
fn the_end_resumes_its_own_work_by_state_not_by_birth() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let old = running_frame(&mut r, gate);
        let old_awaited = running_frame(&mut r, gate);
        let old_given_up = running_frame(&mut r, gate);
        let old_awaited_by_given_up = running_frame(&mut r, gate);
        r.abandon(old_given_up);
        r.listen(old_awaited_by_given_up, old_given_up);
        let end = End { from: r.serial_now(), awaited: true };
        let new = running_frame(&mut r, gate);
        r.listen(old_awaited, new);
        assert!(r.of_the_end(new, &end), "made by the end");
        assert!(r.of_the_end(old_awaited, &end), "awaited by the end's work");
        assert!(!r.of_the_end(old, &end), "from before, nobody of the end awaits it");
        assert!(!r.of_the_end(old_given_up, &end), "given up");
        assert!(!r.of_the_end(old_awaited_by_given_up, &end), "only a given-up frame awaits it");
        let new_given_up = running_frame(&mut r, gate);
        r.abandon(new_given_up);
        assert!(!r.of_the_end(new_given_up, &end), "given up, though the end made it");
        Ok(())
    }).unwrap();
}

/// #1367 (F1, F3): the tasks listed from a mark on are given up and unlisted (what the root's synchronous close
/// spawned, or tasks of the end that could not settle); a settled one is only unlisted; the ones before the mark stay.
#[test]
fn the_end_gives_up_the_tasks_listed_after_its_mark() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let kept = running_frame(&mut r, gate);
        let given_up = running_frame(&mut r, gate);
        let settled = running_frame(&mut r, gate);
        tasks::set(settled, STATE, DONE);
        for task in [kept, given_up, settled] {
            r.spawned.push(task);
        }
        r.abandon_spawned(1);
        assert_eq!(r.spawned, vec![kept]);
        assert_eq!(tasks::get(kept, FLAGS) & ABANDONED, 0);
        assert_ne!(tasks::get(given_up, FLAGS) & ABANDONED, 0);
        assert_eq!(tasks::get(settled, FLAGS) & ABANDONED, 0);
        Ok(())
    }).unwrap();
}

/// #1367 (Fable's review, F4): when the engine stopped the run during a destroy the end awaited (a fatal stop, an
/// exhausted budget), no round of the end follows: the task the destroy left is neither cancelled nor resumed.
#[test]
fn a_stopped_engine_ends_the_end_without_another_round() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let task = running_frame(&mut r, gate);
        r.spawned.push(task);
        let mut end = End { from: 0, awaited: true };
        let mut ctx = context(&mut r);
        ctx.status = crate::runtime::EXHAUSTED;
        let mut primary = None;
        assert!(!r.end_cleanup_round(&mut ctx, &mut primary, &mut end));
        assert_eq!(ctx.status, crate::runtime::EXHAUSTED);
        assert_eq!(tasks::get(task, FLAGS) & CANCEL_REQUESTED, 0, "not cancelled");
        assert_eq!(tasks::get(task, STATE), RUNNING);
        assert_eq!(r.spawned, vec![task]);
        Ok(())
    }).unwrap();
}

/// #1367 (F1): a Future the root closer closes while it runs is given up (its inputs are destroyed with the root);
/// a Future that has ended is only closed.
#[test]
fn the_root_closer_gives_up_a_future_it_closes_while_it_runs() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let root = region(&mut r);
        r.roots.push((root, Repr::Ref));
        let running = running_frame(&mut r, gate);
        let ended = running_frame(&mut r, gate);
        tasks::set(ended, STATE, DONE);
        r.region_add(root, running, true);
        r.region_add(root, ended, true);
        r.resources.root = Some(root);
        let mut end = End { from: r.serial_now(), awaited: false };
        let mut ctx = context(&mut r);
        assert_eq!(r.close_root_awaiting(&mut ctx, None, &mut end), (None, false));
        assert_eq!(r.owner_of(running), Some(Owner::Dead));
        assert_ne!(tasks::get(running, FLAGS) & ABANDONED, 0);
        assert_eq!(tasks::get(ended, FLAGS) & ABANDONED, 0);
        Ok(())
    }).unwrap();
}

/// #1367 (F1, F3): a round's drain neither cancels nor waits for a task the end gave up; it settles the end's own.
#[test]
fn the_ends_drain_skips_a_task_it_gave_up() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let given_up = running_frame(&mut r, gate);
        r.abandon(given_up);
        r.spawned.push(given_up);
        let end = End { from: r.serial_now(), awaited: true };
        let mut ctx = context(&mut r);
        assert!(r.shutdown_with::<true>(&mut ctx, &end).is_none());
        assert_eq!(ctx.status, OK, "no stall: nothing of the end is left to settle");
        assert_eq!(tasks::get(given_up, FLAGS) & CANCEL_REQUESTED, 0, "not cancelled");
        assert_eq!(tasks::get(given_up, STATE), RUNNING);
        Ok(())
    }).unwrap();
}

/// #1367 (F1): a task still listed when the end awaits its first destroy (here one the root's synchronous close would
/// have spawned) is given up and unlisted then: the end neither resumes nor cancels it later.
#[test]
fn the_end_gives_up_the_tasks_listed_when_it_awaits_its_first_destroy() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let (_, object) = rooted_guard(&mut r, UNBOUND);
        let task = running_frame(&mut r, gate);
        r.spawned.push(task);
        let mut end = End { from: 0, awaited: false };
        let mut ctx = context(&mut r);
        assert_eq!(r.close_root_awaiting(&mut ctx, None, &mut end), (None, true));
        assert!(r.spawned.is_empty());
        assert_ne!(tasks::get(task, FLAGS) & ABANDONED, 0);
        assert_eq!(r.owner_of(object), Some(Owner::Dead));
        Ok(())
    }).unwrap();
}

/// #1367 (F3): a task of the end that cannot settle when a round cancels it stalls the round once: the stall follows
/// the primary, the task is given up and unlisted, and the next round has nothing left to report.
#[test]
fn a_task_of_the_end_that_cannot_settle_stalls_one_round_only() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let mut end = End { from: r.serial_now(), awaited: true };
        let task = running_frame(&mut r, gate);
        r.spawned.push(task);
        let mut ctx = context(&mut r);
        let mut primary = None;
        assert!(!r.end_cleanup_round(&mut ctx, &mut primary, &mut end));
        assert_eq!(ctx.status, OK);
        let stall = primary.expect("the stall is the run's failure");
        assert!(matches!(&r.failure(stall).unwrap().kind, FailureKind::Program(text) if text.contains("cannot complete")));
        assert!(r.spawned.is_empty());
        assert_ne!(tasks::get(task, FLAGS) & ABANDONED, 0);
        assert!(!r.end_cleanup_round(&mut ctx, &mut primary, &mut end));
        assert_eq!(primary, Some(stall));
        assert!(r.failure(stall).unwrap().secondary.is_empty(), "reported once");
        Ok(())
    }).unwrap();
}

/// #1391: a RUNNING frame the end gave up (a task the root's synchronous close spawned, say), rooted.
fn given_up_frame(runtime: &mut Runtime, gate: Word) -> Word {
    let frame = running_frame(runtime, gate);
    runtime.abandon(frame);
    frame
}

/// #1391 (N1 of Fable's review of #1367): the end waits only for a timer or a native request of a frame it would
/// resume. A frame of the end, or one a frame of the end awaits, may wake it; a frame it gave up, a frame only a
/// given-up frame awaits, and a frame from before that nothing of the end awaits cannot.
#[test]
fn the_end_waits_only_for_timers_and_io_of_its_own_work() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let old = running_frame(&mut r, gate);
        let old_awaited = running_frame(&mut r, gate);
        let given_up = given_up_frame(&mut r, gate);
        let awaited_by_given_up = running_frame(&mut r, gate);
        r.listen(awaited_by_given_up, given_up);
        let end = End { from: r.serial_now(), awaited: true };
        let new = running_frame(&mut r, gate);
        r.listen(old_awaited, new);
        let later = crate::clock::Instant::now() + std::time::Duration::from_secs(86_400);
        assert!(!r.end_may_be_woken(&end), "nothing waits");
        for frame in [given_up, awaited_by_given_up, old] {
            r.timers.push((later, frame));
            r.io.requests.insert(frame, 1);
        }
        assert!(!r.end_may_be_woken(&end), "only frames the end never resumes wait");
        for (frame, timer) in [(new, true), (new, false), (old_awaited, true), (old_awaited, false)] {
            if timer {
                r.timers.push((later, frame));
            } else {
                r.io.requests.insert(frame, 2);
            }
            assert!(r.end_may_be_woken(&end), "{frame:#x}, timer {timer}");
            r.timers.retain(|&(_, waiting)| waiting != frame);
            r.io.requests.remove(&frame);
        }
        // A frame of the end that has settled wakes nothing.
        tasks::set(new, STATE, DONE);
        r.timers.push((later, new));
        assert!(!r.end_may_be_woken(&end));
        Ok(())
    }).unwrap();
}

/// #1391: the end's destroy stalls while a task the end gave up sleeps on a timer. The stall is reported at once,
/// before that timer fires: the timer is still pending when the report comes, and the given-up task stays where it
/// was (neither woken nor cancelled). Before, the report waited for the timer (and for I/O that might never come).
#[test]
fn a_stall_of_the_end_is_reported_before_a_given_up_tasks_timer_fires() {
    crate::on_vm_thread(|| {
        let mut r = runtime(AWAITS_GATE);
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let sleeper = given_up_frame(&mut r, gate);
        let deadline = crate::clock::Instant::now() + std::time::Duration::from_secs(2);
        r.timers.push((deadline, sleeper));
        let (root, object) = rooted_guard(&mut r, gate);
        let mut end = End { from: r.serial_now(), awaited: false };
        let mut ctx = context(&mut r);
        let (failure, awaited) = r.close_root_awaiting(&mut ctx, None, &mut end);
        assert!(awaited && ctx.status == OK);
        let failure = failure.expect("a stalled destroy fails the run");
        assert!(matches!(&r.failure(failure).unwrap().kind,
            FailureKind::Program(text) if text == "the end of the program cannot complete: no task can make progress"));
        assert_eq!(r.timers, vec![(deadline, sleeper)], "reported before the given-up task's timer fired");
        assert!(!r.ready.contains(&sleeper));
        assert_eq!(tasks::get(sleeper, STATE), RUNNING);
        assert_eq!(tasks::get(sleeper, FLAGS) & CANCEL_REQUESTED, 0, "not cancelled");
        assert_eq!(r.owner_of(object), Some(Owner::Dead));
        assert_eq!(r.region_len(root), 0);
        Ok(())
    }).unwrap();
}

/// #1394: frames from before the end, each awaited by the next, `length` of them; the last is awaited by `top`.
fn await_chain(runtime: &mut Runtime, gate: Word, length: usize, top: Word) -> Word {
    let leaf = running_frame(runtime, gate);
    let mut below = leaf;
    for _ in 1..length {
        let waiter = running_frame(runtime, gate);
        runtime.listen(below, waiter);
        below = waiter;
    }
    runtime.listen(below, top);
    leaf
}

/// #1394: a legitimate await chain of any depth under the end's work is the end's: a destroy of the end awaiting a
/// recursion 100 000 calls deep (before, a bound of 64 on the walk made a chain deeper than 61 calls a false stall).
/// The chain is not the end's when its top was given up, or when a frame on the way was.
#[test]
fn an_await_chain_of_any_depth_under_the_end_is_the_ends() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let end = End { from: r.serial_now(), awaited: true };
        let destroy = running_frame(&mut r, gate);
        let leaf = await_chain(&mut r, gate, 100_000, destroy);
        assert!(r.of_the_end(leaf, &end), "a deep chain under a frame of the end");
        let given_up = given_up_frame(&mut r, gate);
        let leaf = await_chain(&mut r, gate, 100_000, given_up);
        assert!(!r.of_the_end(leaf, &end), "a deep chain under a given-up frame");
        let destroy = running_frame(&mut r, gate);
        let middle = given_up_frame(&mut r, gate);
        r.listen(middle, destroy);
        let leaf = await_chain(&mut r, gate, 1_000, middle);
        assert!(!r.of_the_end(leaf, &end), "a given-up frame on the way");
        // A deep chain under a frame with two running waiters (a group's listeners): one given up, one of the end.
        let shared = running_frame(&mut r, gate);
        let given_up = given_up_frame(&mut r, gate);
        r.listen(shared, given_up);
        let leaf = await_chain(&mut r, gate, 1_000, shared);
        assert!(!r.of_the_end(leaf, &end), "the shared frame awaited only by a given-up frame");
        let destroy = running_frame(&mut r, gate);
        r.listen(shared, destroy);
        assert!(r.of_the_end(leaf, &end), "one waiter of the shared frame is the end's");
        // `end_may_be_woken` asks the same: the timer at the bottom of a deep chain of the end may wake it.
        let destroy = running_frame(&mut r, gate);
        let leaf = await_chain(&mut r, gate, 1_000, destroy);
        r.timers.push((crate::clock::Instant::now(), leaf));
        assert!(r.end_may_be_woken(&end));
        Ok(())
    }).unwrap();
}

/// #1394: an await cycle with no way out to the end's work is never the end's, and the walk ends; the same cycle is
/// the end's when a frame of the end also awaits one of its frames. Frames many waiters share (here layers of two,
/// each frame awaited by both of the next layer: 2^40 paths) are walked once each: the walk is linear.
#[test]
fn the_ends_walk_stops_at_await_cycles_and_visits_shared_waiters_once() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let a = running_frame(&mut r, gate);
        let b = running_frame(&mut r, gate);
        let c = running_frame(&mut r, gate);
        r.listen(a, b);
        r.listen(b, c);
        r.listen(c, a);
        let end = End { from: r.serial_now(), awaited: true };
        for frame in [a, b, c] {
            assert!(!r.of_the_end(frame, &end), "a closed await cycle");
        }
        let destroy = running_frame(&mut r, gate);
        r.listen(b, destroy);
        for frame in [a, b, c] {
            assert!(r.of_the_end(frame, &end), "a cycle the end's work also awaits");
        }
        let given_up = given_up_frame(&mut r, gate);
        let leaf = running_frame(&mut r, gate);
        let mut layer = vec![leaf];
        for _ in 0..40 {
            let next = [running_frame(&mut r, gate), running_frame(&mut r, gate)];
            for &below in &layer {
                for &waiter in &next {
                    r.listen(below, waiter);
                }
            }
            layer = next.to_vec();
        }
        for &top in &layer {
            r.listen(top, given_up);
        }
        assert!(!r.of_the_end(leaf, &end), "every path ends at the given-up frame");
        let destroy = running_frame(&mut r, gate);
        r.listen(layer[1], destroy);
        assert!(r.of_the_end(leaf, &end), "one path reaches the end's work");
        Ok(())
    }).unwrap();
}

/// #1394: a tail of frames that leads into an await cycle (the walk starts outside the cycle): the walk ends, and
/// the frames are the end's only when a frame of the end also awaits one of the cycle.
#[test]
fn the_ends_walk_ends_on_a_tail_into_an_await_cycle() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let end = End { from: r.serial_now(), awaited: true };
        for (tail, cycle) in [(1, 1), (1, 2), (5, 3), (3, 5), (100, 7), (7, 100), (63, 64), (64, 63), (1000, 1000)] {
            let ring: Vec<Word> = (0..cycle).map(|_| running_frame(&mut r, gate)).collect();
            for index in 0..cycle {
                r.listen(ring[index], ring[(index + 1) % cycle]);
            }
            let mut leaf = ring[0];
            for _ in 0..tail {
                let below = running_frame(&mut r, gate);
                r.listen(below, leaf);
                leaf = below;
            }
            assert!(!r.of_the_end(leaf, &end), "tail {tail}, cycle {cycle}: a closed cycle");
            let destroy = running_frame(&mut r, gate);
            r.listen(ring[cycle / 2], destroy);
            assert!(r.of_the_end(leaf, &end), "tail {tail}, cycle {cycle}: the end's work awaits the cycle");
            r.abandon(destroy);
            assert!(!r.of_the_end(leaf, &end), "tail {tail}, cycle {cycle}: that waiter given up");
        }
        Ok(())
    }).unwrap();
}

/// #1394: the rules the walk keeps from #1367. Only running waiters count (a settled one, such as a race's driver
/// that has its winner, is no path, on the chain and among several waiters); every path is tried, whatever the order
/// of the waiters; a task is the end's by itself only when no running frame awaits it.
#[test]
fn the_ends_walk_counts_running_waiters_only_and_tries_every_path() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        // Frames from before the end.
        let lone = running_frame(&mut r, gate);
        let shared = running_frame(&mut r, gate);
        let first = running_frame(&mut r, gate);
        let second = running_frame(&mut r, gate);
        let old_root = running_frame(&mut r, gate);
        let task = running_frame(&mut r, gate);
        let two_waiters_task = running_frame(&mut r, gate);
        let end = End { from: r.serial_now(), awaited: true };
        let settled = running_frame(&mut r, gate);
        tasks::set(settled, STATE, DONE);
        r.listen(lone, settled);
        assert!(!r.of_the_end(lone, &end), "only a settled waiter: as a frame from before that nobody awaits");
        let given_up = given_up_frame(&mut r, gate);
        let given_up_too = given_up_frame(&mut r, gate);
        r.listen(shared, given_up);
        r.listen(shared, given_up_too);
        r.listen(shared, settled);
        assert!(!r.of_the_end(shared, &end), "two given-up waiters and a settled one the end made");
        let destroy = running_frame(&mut r, gate);
        r.listen(first, destroy);
        r.listen(first, old_root);
        assert!(r.of_the_end(first, &end), "a frame of the end, then a frame from before that nobody awaits");
        r.listen(second, old_root);
        r.listen(second, destroy);
        assert!(r.of_the_end(second, &end), "a frame from before that nobody awaits, then a frame of the end");
        tasks::set(task, FLAGS, tasks::get(task, FLAGS) | SPAWNED);
        assert!(r.of_the_end(task, &end), "a task nobody awaits");
        // A given-up frame never runs, so in a program it never starts to await anything after the end proved the task
        // its own; made by hand here, the end's memo is told (#1396).
        r.listen(task, given_up);
        r.end_changed();
        assert!(!r.of_the_end(task, &end), "a task only a given-up frame awaits");
        tasks::set(two_waiters_task, FLAGS, tasks::get(two_waiters_task, FLAGS) | SPAWNED);
        r.listen(two_waiters_task, given_up);
        r.listen(two_waiters_task, given_up_too);
        assert!(!r.of_the_end(two_waiters_task, &end), "a task only two given-up frames await");
        Ok(())
    }).unwrap();
}

/// #1396: an await chain `depth` deep under a destroy of the end, unwound as the end's scheduler unwinds it: the frame
/// at the bottom is woken, the end asks for it, it settles and wakes the frame above, which the end asks for next, up
/// to the destroy. Every frame is the end's. The frames the end's walks examined (`END_WALK_STEPS_STAT`).
fn unwind_steps(depth: usize, memo: bool) -> u64 {
    let mut r = runtime(" 0: ret _");
    r.end_memo.on = memo;
    // The cross-check walks the rest of the chain at each memo hit (O(d²), not counted): on where that stays small.
    r.end_memo.check = depth <= 4_000;
    let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
    r.roots.push((gate, Repr::Ref));
    let end = End { from: r.serial_now(), awaited: true };
    let destroy = running_frame(&mut r, gate);
    let mut frame = await_chain(&mut r, gate, depth, destroy);
    r.end_memo.steps.set(0);
    let mut resumed = 0;
    loop {
        assert!(r.of_the_end(frame, &end), "depth {depth}: frame {resumed} of the chain is the end's");
        resumed += 1;
        let value = r.heap.int(0);
        r.settle(frame, DONE, value);
        let Some(next) = r.ready.pop_front() else { break };
        frame = next;
    }
    assert_eq!(resumed, depth + 1, "the chain and the destroy");
    r.end_memo.steps.get()
}

/// #1396: unwinding a recursion `d` deep in a destroy of the end costs the end's walks O(d) steps: the first frame
/// walks the chain, each frame above is found proven. Without the memo (`SPARROW_CORE_END_MEMO=0`, as before) it was
/// O(d²): about d²/2 steps.
#[test]
fn unwinding_a_deep_chain_at_the_end_walks_linearly() {
    crate::on_vm_thread(|| {
        let mut steps = Vec::new();
        for depth in [200, 4_000, 16_000] {
            let walked = unwind_steps(depth, true);
            assert!(walked <= 2 * depth as u64 + 2, "depth {depth}: {walked} steps");
            steps.push(walked);
        }
        // 4 times the depth, at most 4.2 times the steps (it was 16 times).
        assert!(steps[2] * 10 <= steps[1] * 42, "{steps:?}");
        for depth in [200, 4_000] {
            let walked = unwind_steps(depth, false);
            let depth = depth as u64;
            assert!(walked >= depth * depth / 2, "without the memo, depth {depth}: {walked} steps");
        }
        Ok(())
    }).unwrap();
}

/// #1396, the first place that bumps the end's epoch: a waiter is cancelled while the child it awaits runs on (a task
/// another frame awaits too: the cancellation leaves it, `remove_waiter`). The end proved the child its own through
/// that waiter; now only a given-up frame awaits it, and the end must not resume it.
#[test]
fn a_waiter_cancelled_while_its_child_runs_makes_the_ends_memo_stale() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        r.end_memo.check = false;
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let end = End { from: r.serial_now(), awaited: true };
        let child = running_frame(&mut r, gate);
        tasks::set(child, FLAGS, tasks::get(child, FLAGS) | SPAWNED);
        let given_up = given_up_frame(&mut r, gate);
        let waiter = running_frame(&mut r, gate);
        let destroy = running_frame(&mut r, gate);
        for awaiting in [waiter, given_up] {
            r.listen(child, awaiting);
            tasks::set(awaiting, AWAITING, child);
        }
        r.listen(waiter, destroy);
        assert!(r.of_the_end(child, &end), "awaited by the end's work");
        let mut ctx = context(&mut r);
        r.cancel(&mut ctx, waiter);
        assert_eq!(tasks::get(child, STATE), RUNNING, "the child runs on");
        assert_eq!(tasks::get(waiter, AWAITING), UNBOUND, "its waiter left it");
        assert!(!r.of_the_end(child, &end), "only a given-up frame awaits the child now");
        assert!(r.of_the_end(waiter, &end), "the cancelled waiter is still the end's");
        Ok(())
    }).unwrap();
}

/// #1396, the second place: a frame on the path is given up during the end (here a task the end lists from its mark on,
/// `abandon_spawned`, as after a round that could not settle). What it awaits was proven the end's through it.
#[test]
fn a_frame_given_up_during_the_end_makes_the_ends_memo_stale() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        r.end_memo.check = false;
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let end = End { from: r.serial_now(), awaited: true };
        let task = running_frame(&mut r, gate);
        tasks::set(task, FLAGS, tasks::get(task, FLAGS) | SPAWNED);
        r.spawned.push(task);
        let leaf = await_chain(&mut r, gate, 50, task);
        assert!(r.of_the_end(leaf, &end), "under a task of the end");
        r.abandon_spawned(0);
        assert!(!r.of_the_end(leaf, &end), "under a task the end gave up");
        Ok(())
    }).unwrap();
}

/// #1396, the third place: a collection. The end proved a frame its own through the frames that awaited it; they
/// settle, are reclaimed, and a frame the end gave up awaits a new frame made in the same cell. The memo must not
/// take the new frame for the old one.
#[test]
fn a_frame_cell_reused_after_a_collection_makes_the_ends_memo_stale() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        r.end_memo.check = false;
        r.heap.set_stress(true);
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let end = End { from: r.serial_now(), awaited: true };
        let given_up = given_up_frame(&mut r, gate);
        // Not rooted: reclaimed by the collection below.
        let old = r.future_new(4, &[gate]);
        tasks::set(old, STATE, RUNNING);
        let destroy = r.future_new(4, &[gate]);
        tasks::set(destroy, STATE, RUNNING);
        r.listen(old, destroy);
        assert!(r.of_the_end(old, &end), "awaited by the end's work");
        tasks::set(old, STATE, DONE);
        tasks::set(destroy, STATE, DONE);
        let ctx = context(&mut r);
        r.safepoint(ctx.entry_frame, &ctx, &[]);
        let mut made = Vec::new();
        let reused = loop {
            let frame = r.future_new(4, &[gate]);
            r.roots.push((frame, Repr::Ref));
            if frame == old {
                break frame;
            }
            made.push(frame);
            assert!(made.len() < 10_000, "the cell of the reclaimed frame was not reused");
        };
        tasks::set(reused, STATE, RUNNING);
        r.listen(reused, given_up);
        assert!(!r.of_the_end(reused, &end), "the new frame in the old cell: only a given-up frame awaits it");
        Ok(())
    }).unwrap();
}

/// #1396: a new end begins with an empty memo: what an earlier end of this runtime proved (a REPL's cell, an
/// embedding) is not taken for its own.
#[test]
fn a_new_end_does_not_take_what_an_earlier_end_proved() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        r.end_memo.check = false;
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let first = r.end_new();
        let frame = running_frame(&mut r, gate);
        assert!(r.of_the_end(frame, &first), "made by the first end");
        let second = r.end_new();
        assert!(!r.of_the_end(frame, &second), "made before the second end, nobody awaits it");
        Ok(())
    }).unwrap();
}

/// #1396: the cross-check. A frame given up behind the end's back (no `abandon`, as the tests before #1396 did by
/// hand) leaves the memo stale; with the check on, the memo hit is walked again and the runtime stops, naming it.
#[test]
fn the_ends_cross_check_catches_a_stale_memo() {
    crate::on_vm_thread(|| {
        let mut r = runtime(" 0: ret _");
        r.end_memo.check = true;
        let gate = r.run_function(2, crate::STACK_BYTES).unwrap();
        r.roots.push((gate, Repr::Ref));
        let end = End { from: r.serial_now(), awaited: true };
        let destroy = running_frame(&mut r, gate);
        let leaf = await_chain(&mut r, gate, 10, destroy);
        assert!(r.of_the_end(leaf, &end));
        tasks::set(destroy, FLAGS, tasks::get(destroy, FLAGS) | ABANDONED);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| r.of_the_end(leaf, &end)));
        let message = caught.expect_err("the check stops the run");
        let text = message.downcast_ref::<String>().cloned().unwrap_or_default();
        assert!(text.contains("#1396: the end's memo holds frame"), "{text}");
        r.end_memo.check = false;
        assert!(r.of_the_end(leaf, &end), "without the check the stale memo answers (what the check is for)");
        Ok(())
    }).unwrap();
}
