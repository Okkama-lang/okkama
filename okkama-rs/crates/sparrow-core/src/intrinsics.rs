//! Runtime-provided functions (SPB `intrinsic`). Synchronous ones run here;
//! async ones are driven by `drivers`. Each function's intrinsic is resolved
//! once when the program loads.
#![allow(unsafe_code)]
use crate::primitives::{self, State};
use crate::program::Kind;
use crate::runtime::{Ctx, FAILED, FailureKind, OK, Runtime};
use crate::word::{Repr, UNBOUND, Word};
use okkama_sparrow::Type;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intrinsic {
    /// The Future of a process worker (`worker`).
    Worker,
    WorkerPoolBind,
    WorkerPoolClose,
    Ordering,
    AtomicNew,
    AtomicValue,
    AtomicReplace,
    AtomicCompareReplace,
    AtomicClosed,
    AtomicClose,
    CancellationNew,
    TokenNew,
    Cancelling,
    Cancel,
    TokenRequested,
    TokenCheck,
    TokenWait,
    EventNew,
    EventNewReady,
    EventReady,
    EventSet,
    EventWait,
    LockNew,
    LockGuard,
    LockLocked,
    GrantClosed,
    GrantClose,
    SemaphorePermits,
    SemaphorePermit,
    BarrierWait,
    BarrierState,
    BarrierAbort,
    BarrierReset,
    BarrierRead(usize),
    ChannelNew,
    ChannelEndpoint,
    EndpointNew,
    Send,
    Receive,
    SelectionNew,
    SelectionItem,
    EndpointClose,
    GroupNew,
    DiscardingGroupNew,
    GroupStart,
    GroupActive,
    GroupCancel,
    GroupWait,
    ScopeResult,
    CollectAll,
    CollectRace,
    CollectFirst,
    TimeoutBefore,
    TimeoutWithin,
    StreamRemaining,
    StreamCompletion,
    TestOk,
    TestIs,
    TestIsnt,
    TestFail,
    TestSkip,
    /// `test.case(name)` opens a sub-case and says whether it runs (#809).
    TestCase,
    /// The end of the block `test.case` opened.
    TestCaseEnd,
    TestClose,
    TestText,
    TestBytes,
    /// `float.floor` … `float.tan` (#192): the name after `okkama.float.`.
    FloatFunction(&'static str),
    FloatAtan2,
    FloatMin,
    FloatMax,
    FloatClamp,
    FloatFinite,
    FloatNan,
    IntMin,
    IntMax,
    IntClamp,
    /// `(receiver, action name)`: a call through a role on an object whose construction is pending fails
    /// before its arguments are evaluated (#1475, Bible 12.10).
    ObjectReady,
    /// `(action value)`: the same for a bound action, one of the intrinsic's helpers; other closures pass.
    ClosureReady,
}

/// The elements of `function`'s array are put in order by what they are or hold, without an action of theirs.
#[cfg(all(feature = "jit", not(target_family = "wasm")))]
pub(crate) fn sorts_alone(program: &okkama_sparrow::Program, function: &okkama_sparrow::Function) -> bool {
    let array = function.params.first().and_then(|first| program.ty(function.registers[first.0 as usize]));
    matches!(array, Some(&Type::Array(element)) if natural_order(program, element).is_some() || key_parts(program, element).is_some())
}

impl Intrinsic {
    /// Runs nothing of the program and lets no task go on.
    #[cfg(all(feature = "jit", not(target_family = "wasm")))]
    pub(crate) fn is_alone(self) -> bool {
        use Intrinsic::*;
        matches!(self, FloatFunction(_) | FloatAtan2 | FloatMin | FloatMax | FloatClamp | FloatFinite | FloatNan | IntMin | IntMax | IntClamp | ObjectReady | ClosureReady
            | AtomicNew | AtomicValue | AtomicClosed | EventReady | LockLocked | SemaphorePermits | TokenRequested | BarrierRead(_))
    }

    pub fn resolve(name: &str) -> Option<Self> {
        use Intrinsic::*;
        Some(match name {
            crate::program::WORKER => Worker,
            "okkama.map.ParallelMapWorkers.bound" => WorkerPoolBind,
            "okkama.map.ParallelMapWorkers.close" => WorkerPoolClose,
            "okkama.array.ordering" => Ordering,
            "okkama.atomic.Atomic.new_value" => AtomicNew,
            "okkama.atomic.Atomic.value" => AtomicValue,
            "okkama.atomic.Atomic.replace" => AtomicReplace,
            "okkama.atomic.Atomic.compare_and_replace" => AtomicCompareReplace,
            "okkama.atomic.Atomic.closed" => AtomicClosed,
            "okkama.atomic.Atomic.close" => AtomicClose,
            "okkama.cancellation.Cancellation.new" => CancellationNew,
            "okkama.cancellation.CancellationToken.new" => TokenNew,
            "okkama.cancellation.Cancellation.cancelling" => Cancelling,
            "okkama.cancellation.Cancellation.cancel" => Cancel,
            "okkama.cancellation.CancellationToken.requested" => TokenRequested,
            "okkama.cancellation.CancellationToken.check" => TokenCheck,
            "okkama.cancellation.CancellationToken.wait" => TokenWait,
            "okkama.event.Event.new" => EventNew,
            "okkama.event.Event.new_ready" => EventNewReady,
            "okkama.event.Event.ready" => EventReady,
            "okkama.event.Event.set" => EventSet,
            "okkama.event.Event.wait" => EventWait,
            "okkama.lock.Lock.new" => LockNew,
            "okkama.lock.Lock.guard" => LockGuard,
            "okkama.lock.Lock.locked" => LockLocked,
            "okkama.lock.LockGuard.closed" | "okkama.semaphore.Permit.closed" => GrantClosed,
            "okkama.lock.LockGuard.close" | "okkama.semaphore.Permit.close" => GrantClose,
            "okkama.semaphore.Semaphore.permits" => SemaphorePermits,
            "okkama.semaphore.Semaphore.permit" => SemaphorePermit,
            "okkama.barrier.Barrier.wait" => BarrierWait,
            "okkama.barrier.Barrier.state" => BarrierState,
            "okkama.barrier.Barrier.abort" => BarrierAbort,
            "okkama.barrier.Barrier.reset" => BarrierReset,
            "okkama.barrier.BarrierState.parties" => BarrierRead(0),
            "okkama.barrier.BarrierState.waiters" => BarrierRead(1),
            "okkama.barrier.BarrierState.generation" => BarrierRead(2),
            "okkama.barrier.BarrierState.broken" => BarrierRead(3),
            "okkama.channel.Channel.new_capacity" => ChannelNew,
            "okkama.channel.Channel.sending" | "okkama.channel.Channel.receiving" => ChannelEndpoint,
            "okkama.channel.Sending.new" | "okkama.channel.Receiving.new" => EndpointNew,
            "okkama.channel.Sending.send" => Send,
            "okkama.channel.Receiving.item" => Receive,
            "okkama.channel.SelectedReceiving.new_receivers" => SelectionNew,
            "okkama.channel.SelectedReceiving.item" => SelectionItem,
            "okkama.channel.Sending.close" | "okkama.channel.Receiving.close" => EndpointClose,
            "okkama.scope.FutureGroup.new" => GroupNew,
            "okkama.scope.FutureGroup.start" => GroupStart,
            "okkama.scope.FutureGroup.active" => GroupActive,
            "okkama.scope.FutureGroup.cancel" => GroupCancel,
            "okkama.scope.FutureGroup.wait" => GroupWait,
            // #1291: the same group, letting go of a child when it finishes.
            "okkama.scope.DiscardingFutureGroup.new" => DiscardingGroupNew,
            "okkama.scope.DiscardingFutureGroup.start" => GroupStart,
            "okkama.scope.DiscardingFutureGroup.active" => GroupActive,
            "okkama.scope.DiscardingFutureGroup.cancel" => GroupCancel,
            "okkama.scope.DiscardingFutureGroup.wait" => GroupWait,
            "okkama.scope.FutureScope.outcome" => ScopeResult,
            "okkama.collect.AllFutures.results" => CollectAll,
            "okkama.collect.Raced.winner" => CollectRace,
            "okkama.collect.FirstSuccessful.outcome" => CollectFirst,
            "okkama.timeout.Before.outcome" => TimeoutBefore,
            "okkama.timeout.Within.outcome" => TimeoutWithin,
            "okkama.collect.FutureCompletions.remaining_count" => StreamRemaining,
            "okkama.collect.FutureCompletions.completion" => StreamCompletion,
            "okkama.test.ok" => TestOk,
            "okkama.test.is" => TestIs,
            "okkama.test.isnt" => TestIsnt,
            "okkama.test.fail" => TestFail,
            "okkama.test.skip" => TestSkip,
            "okkama.test.case" => TestCase,
            "okkama.test.case_end" => TestCaseEnd,
            "okkama.test.close" => TestClose,
            "okkama.test.text" => TestText,
            "okkama.test.bytes" => TestBytes,
            "okkama.float.floor" => FloatFunction("floor"),
            "okkama.float.ceil" => FloatFunction("ceil"),
            "okkama.float.round" => FloatFunction("round"),
            "okkama.float.trunc" => FloatFunction("trunc"),
            "okkama.float.exp" => FloatFunction("exp"),
            "okkama.float.ln" => FloatFunction("ln"),
            "okkama.float.log2" => FloatFunction("log2"),
            "okkama.float.log10" => FloatFunction("log10"),
            "okkama.float.sin" => FloatFunction("sin"),
            "okkama.float.cos" => FloatFunction("cos"),
            "okkama.float.tan" => FloatFunction("tan"),
            "okkama.float.atan2" => FloatAtan2,
            "okkama.float.min" => FloatMin,
            "okkama.float.max" => FloatMax,
            "okkama.float.clamp" => FloatClamp,
            "okkama.float.finite" => FloatFinite,
            "okkama.float.nan" => FloatNan,
            "okkama.int.min" => IntMin,
            "okkama.int.max" => IntMax,
            "okkama.int.clamp" => IntClamp,
            "okkama.object.ready" => ObjectReady,
            "okkama.closure.ready" => ClosureReady,
            _ => return None,
        })
    }
}

/// Outcome of a synchronous intrinsic.
enum Outcome {
    Value(Word, Repr),
    Fail(FailureKind),
    /// An existing failure (from a call) continues.
    Raise(Word),
    Fatal(String),
}
use Outcome::{Fail, Fatal, Raise, Value};

const VOID: Outcome = Value(UNBOUND, Repr::Raw);

fn program_failure(message: &str) -> Outcome {
    Fail(FailureKind::Program(message.into()))
}

/// Call intrinsic `function` with `count` argument words at `arguments`.
///
/// SAFETY: called from machine code with its context.
#[inline(never)]
pub extern "C" fn rt_intrinsic(ctx: *mut Ctx, function: u64, arguments: *const Word, count: u64) -> Word {
    let frame = crate::runtime::frame_pointer!();
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let mut words = [UNBOUND; 4];
    let count = (count as usize).min(words.len());
    words[..count].copy_from_slice(unsafe { std::slice::from_raw_parts(arguments, count) });
    let function = function as usize;
    runtime.count(|r| format!("intrinsic {}", r.loaded.program.functions[function].symbol));
    let outcome = match runtime.intrinsics[function] {
        Some(Intrinsic::Ordering) => {
            let result = ordering(ctx, runtime, function, words[0]);
            Value(result, Repr::Ref)
        }
        Some(intrinsic) => call(ctx, runtime, function, intrinsic, &words[..count]),
        None => {
            let name = runtime.loaded.program.functions[function].intrinsic.as_ref().map_or("", |i| i.name.as_str());
            Fatal(format!("intrinsic {name} is not available in sparrow-core yet"))
        }
    };
    let ctx = unsafe { &mut *ctx };
    match outcome {
        Value(result, repr) => {
            if ctx.status == OK {
                runtime.safepoint(frame, ctx, &[(result, repr)]);
            }
            result
        }
        Fail(kind) => {
            ctx.failure = runtime.failure_new(kind);
            ctx.status = FAILED;
            0
        }
        Raise(failure) => {
            ctx.failure = failure;
            ctx.status = FAILED;
            0
        }
        Fatal(message) => crate::runtime::fatal(ctx, runtime, message),
    }
}


/// The object descriptors an intrinsic names (results and thrown errors).
fn related(runtime: &Runtime, function: usize, index: usize) -> u32 {
    runtime.loaded.program.functions[function].intrinsic.as_ref().expect("intrinsic").objects[index].0
}

/// A thrown instance of the `index`th related object: an error enum's case
/// is an object of its payload (#290), and `contracts` checked that its fields
/// are exactly `fields` (#1090).
pub(crate) fn thrown(runtime: &mut Runtime, function: usize, index: usize, fields: &[Word]) -> FailureKind {
    let descriptor = related(runtime, function, index);
    FailureKind::Thrown(runtime.heap.object_new(descriptor, fields))
}

/// The std error `index` of the function, whose payload is the text of the reason (`InvalidArgument.because`).
pub(crate) fn refused(runtime: &mut Runtime, function: usize, index: usize, reason: &str) -> FailureKind {
    let reason = runtime.heap.allocate_text(reason);
    thrown(runtime, function, index, &[reason])
}

/// A float result of #192, or the failure of a result that is not finite.
fn float_result(result: Result<f64, String>) -> Outcome {
    match result {
        Ok(value) => Value(value.to_bits(), Repr::Raw),
        Err(message) => program_failure(&message),
    }
}

/// The order of two int words, small or big (#192).
fn integer_order(runtime: &Runtime, left: Word, right: Word) -> Ordering {
    use crate::heap::Integer::{Big, Small};
    match (runtime.heap.integer(left), runtime.heap.integer(right)) {
        (Small(a), Small(b)) => a.cmp(&b),
        (Small(a), Big(b)) => num_bigint::BigInt::from(a).cmp(b),
        (Big(a), Small(b)) => a.cmp(&num_bigint::BigInt::from(b)),
        (Big(a), Big(b)) => a.cmp(b),
    }
}

fn integer_text(runtime: &Runtime, value: Word) -> String {
    match runtime.heap.integer(value) {
        crate::heap::Integer::Small(n) => n.to_string(),
        crate::heap::Integer::Big(n) => n.to_string(),
    }
}

/// #1475: `receiver`'s construction is complete, or the call of `action` on it fails as the compiler's own check
/// at a direct call does (`Lowerer::check_constructed`): an unbound or `true` `$pending` is still under construction.
fn receiver_ready(runtime: &Runtime, receiver: Word, action: &str) -> Outcome {
    let descriptor = crate::heap::payload(runtime.heap.header_of(receiver)) as usize;
    let Some(Some(field)) = runtime.resources.pending.get(descriptor) else {
        return VOID;
    };
    if runtime.heap.field(receiver, *field as usize) == 0 {
        return VOID;
    }
    let object = &runtime.loaded.program.objects[descriptor].name;
    program_failure(&crate::texts::pending_call(action, object))
}

fn boolean(value: bool) -> Outcome {
    Value(Word::from(value), Repr::Raw)
}

fn call(ctx: *mut Ctx, runtime: &mut Runtime, function: usize, intrinsic: Intrinsic, args: &[Word]) -> Outcome {
    use Intrinsic::*;
    let new = |runtime: &mut Runtime, fields: &[Word]| runtime.heap.object_new(related(runtime, function, 0), fields);
    match intrinsic {
        WorkerPoolBind => match crate::worker::pool_bind(runtime, args[0]) {
            Ok(action) => Value(action, Repr::Ref),
            Err(message) => Fail(FailureKind::Program(message)),
        },
        // An Atomic is a heap cell: word 1 its value, word 2 closed (0 open, 1
        // closed). Machine code reads and writes it inline (see `jit`); here
        // are the calls through roles and the closed and equality cases.
        AtomicNew => Value(new(runtime, &[args[0], 0]), Repr::Ref),
        AtomicClosed => boolean(runtime.heap.field(args[0], 1) != 0),
        AtomicClose => {
            runtime.heap.set_field(args[0], 1, 1);
            runtime.heap.set_field(args[0], 0, UNBOUND);
            VOID
        }
        AtomicValue | AtomicReplace | AtomicCompareReplace => {
            if runtime.heap.field(args[0], 1) != 0 {
                return Fail(thrown(runtime, function, 0, &[]));
            }
            let current = runtime.heap.field(args[0], 0);
            match intrinsic {
                AtomicValue => {
                    let repr = runtime.loaded.functions[function].result.map_or(Repr::Raw, Kind::repr);
                    Value(current, repr)
                }
                AtomicReplace => {
                    runtime.heap.set_field(args[0], 0, args[1]);
                    VOID
                }
                _ => {
                    let f = &runtime.loaded.program.functions[function];
                    let ty = f.registers[f.params[1].0 as usize];
                    let equal = match crate::ops::equal(runtime, current, args[1], ty) {
                        Ok(equal) => equal,
                        Err(message) => return Fatal(message),
                    };
                    if equal {
                        runtime.heap.set_field(args[0], 0, args[2]);
                    }
                    boolean(equal)
                }
            }
        }
        // A token built directly (`CancellationToken()`) watches a request
        // nobody holds, so it is never requested: `requested()` is false,
        // `check()` does nothing and `wait()` waits until its Future is
        // cancelled (#1481). Tokens from `cancelling()` share their owner's.
        CancellationNew | TokenNew => {
            let object = new(runtime, &[]);
            runtime.state_new(object, State::Event(Rc::default()));
            Value(object, Repr::Ref)
        }
        Cancelling => {
            let Some(event) = runtime.event_of(args[0]) else {
                return program_failure("Invalid cancellation capability");
            };
            let crate::primitives::EventRef::Shared(event) = event else {
                return program_failure("Invalid cancellation capability");
            };
            let token = new(runtime, &[]);
            runtime.state_new(token, State::Event(event));
            Value(token, Repr::Ref)
        }
        Cancel | EventSet => {
            let Some(event) = runtime.event_of(args[0]) else {
                return program_failure(if intrinsic == Cancel { "Invalid cancellation capability" } else { "Invalid async event" });
            };
            runtime.event_set(&event);
            VOID
        }
        TokenRequested | TokenCheck | EventReady => {
            let Some(event) = runtime.event_of(args[0]) else {
                return program_failure(if intrinsic == EventReady { "Invalid async event" } else { "Invalid cancellation capability" });
            };
            let set = runtime.event_ready(&event);
            match intrinsic {
                TokenCheck if set => Fail(FailureKind::Cancelled),
                TokenCheck => VOID,
                _ => boolean(set),
            }
        }
        EventNew | EventNewReady => {
            let ready = intrinsic == EventNewReady && args[0] != 0;
            // An Event is a cell: `initial`, the set flag, its waiters.
            let object = new(runtime, &[Word::from(ready), Word::from(ready), UNBOUND]);
            Value(object, Repr::Ref)
        }
        LockNew => {
            let object = new(runtime, &[]);
            runtime.state_new(object, State::Pool(Rc::new(RefCell::new(primitives::Pool { remaining: 1, ..Default::default() }))));
            Value(object, Repr::Ref)
        }
        LockLocked => match runtime.pool_of(args[0], false) {
            Some(pool) => boolean(pool.borrow().remaining <= 0),
            None => program_failure("Invalid async lock"),
        },
        SemaphorePermits => match runtime.pool_of(args[0], true) {
            Some(pool) => Value(runtime.heap.int(Runtime::pool_available(&pool.borrow())), Repr::Int),
            None => program_failure("Cannot read field amount"),
        },
        GrantClosed | GrantClose => {
            let Some(State::Grant { pool, closed }) = runtime.states.get_mut(&args[0]) else {
                return program_failure("Invalid async lock guard");
            };
            if intrinsic == GrantClosed {
                return boolean(*closed);
            }
            if !std::mem::replace(closed, true) {
                let pool = pool.clone();
                runtime.pool_release(&pool);
            }
            VOID
        }
        BarrierState | BarrierAbort | BarrierReset => {
            let Some(barrier) = runtime.barrier_of(args[0]) else {
                return program_failure("Cannot read field amount");
            };
            match intrinsic {
                BarrierState => {
                    let snapshot = {
                        let b = barrier.borrow();
                        [b.parties, b.waiting.len() as i64, b.generation, i64::from(b.broken)]
                    };
                    let object = new(runtime, &[]);
                    runtime.state_new(object, State::Snapshot(snapshot));
                    Value(object, Repr::Ref)
                }
                BarrierAbort => {
                    runtime.barrier_break(&barrier);
                    VOID
                }
                _ => {
                    runtime.barrier_break(&barrier);
                    let mut b = barrier.borrow_mut();
                    b.generation += 1;
                    b.broken = false;
                    VOID
                }
            }
        }
        BarrierRead(field) => {
            let Some(State::Snapshot(snapshot)) = runtime.states.get(&args[0]) else {
                return program_failure("Invalid barrier state");
            };
            let value = snapshot[field];
            if field == 3 {
                boolean(value != 0)
            } else {
                Value(runtime.heap.int(value), Repr::Int)
            }
        }
        ChannelNew => {
            let Some(capacity) = runtime.small_or_big(args[0]).filter(|&n| n >= 0) else {
                if runtime.big_value(args[0]).sign() == num_bigint::Sign::Minus {
                    return Fail(refused(runtime, function, 1, "channel capacity cannot be negative"));
                }
                return Fail(refused(runtime, function, 1, "channel capacity is too large"));
            };
            if capacity > i64::from(i32::MAX) {
                return Fail(refused(runtime, function, 1, "channel capacity is too large"));
            }
            let object = new(runtime, &[]);
            let channel = primitives::Channel {
                capacity: capacity as usize,
                closed: false,
                repr: None,
                messages: Default::default(),
                senders: Default::default(),
                receivers: Default::default(),
                packet: UNBOUND,
                holders: 0,
                in_packets: 0,
                hidden: 0,
            };
            let channel = Rc::new(RefCell::new(channel));
            runtime.state_new(object, State::Channel(channel.clone()));
            runtime.channel_holder(&channel, related(runtime, function, 0) as usize, object);
            Value(object, Repr::Ref)
        }
        ChannelEndpoint => {
            let Some(channel) = runtime.channel_of(args[0]) else {
                return program_failure("Invalid channel endpoint");
            };
            let object = new(runtime, &[]);
            runtime.state_new(object, State::Channel(channel.clone()));
            runtime.channel_holder(&channel, related(runtime, function, 0) as usize, object);
            Value(object, Repr::Ref)
        }
        EndpointNew => Value(new(runtime, &[]), Repr::Ref),
        SelectionNew => {
            let endpoints = runtime.heap.elements(args[0]).into_owned();
            if endpoints.is_empty() {
                return Fail(refused(runtime, function, 1, "a selection needs at least one receiver"));
            }
            let mut seen = crate::word::FastSet::default();
            let mut channels = Vec::with_capacity(endpoints.len());
            for endpoint in endpoints {
                let Some(channel) = runtime.channel_of(endpoint) else {
                    return program_failure("Invalid channel endpoint");
                };
                if !seen.insert(Rc::as_ptr(&channel) as usize) {
                    return Fail(refused(runtime, function, 1, "two receivers of a selection share one channel"));
                }
                channels.push(channel);
            }
            let object = new(runtime, &[args[0]]);
            runtime.created(related(runtime, function, 0) as usize, object);
            runtime.state_new(object, State::Selection(primitives::Selection {
                channels: channels.into(), ..Default::default()
            }));
            Value(object, Repr::Ref)
        }
        EndpointClose => {
            let Some(channel) = runtime.channel_of(args[0]) else {
                return program_failure("Invalid channel endpoint");
            };
            runtime.channel_close(&channel);
            VOID
        }
        GroupNew | DiscardingGroupNew => {
            let object = new(runtime, &[]);
            runtime.created(related(runtime, function, 0) as usize, object);
            let discarding = intrinsic == DiscardingGroupNew;
            runtime.state_new(object, State::Group(primitives::Group { discarding, ..Default::default() }));
            Value(object, Repr::Ref)
        }
        GroupStart => {
            let (receiver, future) = (args[0], args[1]);
            let dead = runtime.owner_is_dead(receiver);
            let Some(group) = runtime.group_mut(receiver) else {
                return program_failure("Invalid future group");
            };
            let known = group.lists(future);
            if group.sealed && !known {
                return Fail(thrown(runtime, function, 0, &[]));
            }
            // #1291: a child its discarding group has let go is gone already: starting it again changes nothing.
            let discarding = group.discarding;
            if discarding && crate::tasks::get(future, crate::tasks::FLAGS) & crate::tasks::DISCARDED != 0 {
                return VOID;
            }
            // #817: after the group's owner closed, a new member has no group duty to join. It settles on its own:
            // a finished one releases its outcome at the call, a running one detaches to the root.
            let orphan = !known && dead;
            if !known {
                group.list(future);
                if !orphan {
                    runtime.group_own(receiver, future);
                    if discarding {
                        runtime.discarding_member(receiver, future);
                    }
                }
            }
            runtime.spawn(ctx, future);
            // #1291: a live discarding group that already holds it keeps it: it is not on its own.
            if orphan && unsafe { (*ctx).status } == crate::runtime::OK && !runtime.held_by_discarding_group(future) {
                if crate::tasks::get(future, crate::tasks::STATE) == crate::tasks::RUNNING {
                    okkama_devtrace::count!("runtime", if discarding {
                        "future detached to the root at start: its discarding group's owner closed"
                    } else {
                        "future detached to the root at start: its group's owner closed"
                    });
                    runtime.detach_to_root(future);
                } else if let Some(failure) = runtime.close_future(ctx, future) {
                    return Raise(failure);
                }
            }
            VOID
        }
        GroupActive => {
            let Some(group) = runtime.group_mut(args[0]) else {
                return program_failure("Invalid future group");
            };
            let active = group
                .entries
                .iter()
                .filter(|&&e| matches!(crate::tasks::get(e, crate::tasks::STATE), crate::tasks::COLD | crate::tasks::RUNNING))
                .count();
            Value(runtime.heap.int(active as i64), Repr::Int)
        }
        GroupCancel => {
            if runtime.group_mut(args[0]).is_none() {
                return program_failure("Invalid future group");
            }
            runtime.group_cancel(ctx, args[0]);
            VOID
        }
        StreamRemaining | StreamCompletion => {
            if let Err(outcome) = stream_init(ctx, runtime, function, args[0]) {
                return outcome;
            }
            if intrinsic == StreamCompletion {
                // Origins are read at the call; the request itself starts cold.
                return Value(runtime.future_new(function, args), Repr::Ref);
            }
            runtime.stream_poll(args[0], UNBOUND);
            let stream = runtime.stream_mut(args[0]).expect("stream");
            let remaining = (stream.entries.len() - stream.delivered) as i64;
            Value(runtime.heap.int(remaining), Repr::Int)
        }
        FloatFunction(name) => float_result(okkama_runtime_core::float::function(name, f64::from_bits(args[0]))),
        FloatAtan2 => float_result(okkama_runtime_core::float::atan2(f64::from_bits(args[0]), f64::from_bits(args[1]))),
        FloatMin => Value(okkama_runtime_core::float::min(f64::from_bits(args[0]), f64::from_bits(args[1])).to_bits(), Repr::Raw),
        FloatMax => Value(okkama_runtime_core::float::max(f64::from_bits(args[0]), f64::from_bits(args[1])).to_bits(), Repr::Raw),
        FloatClamp => float_result(okkama_runtime_core::float::clamp(
            f64::from_bits(args[0]),
            f64::from_bits(args[1]),
            f64::from_bits(args[2]),
        )),
        FloatFinite => boolean(f64::from_bits(args[0]).is_finite()),
        FloatNan => boolean(f64::from_bits(args[0]).is_nan()),
        IntMin => Value(if integer_order(runtime, args[1], args[0]).is_lt() { args[1] } else { args[0] }, Repr::Int),
        IntMax => Value(if integer_order(runtime, args[1], args[0]).is_gt() { args[1] } else { args[0] }, Repr::Int),
        IntClamp => {
            if integer_order(runtime, args[1], args[2]).is_gt() {
                return program_failure(&format!(
                    "clamp: low {} is above high {}",
                    integer_text(runtime, args[1]),
                    integer_text(runtime, args[2])
                ));
            }
            let chosen = if integer_order(runtime, args[0], args[1]).is_lt() {
                args[1]
            } else if integer_order(runtime, args[0], args[2]).is_gt() {
                args[2]
            } else {
                args[0]
            };
            Value(chosen, Repr::Int)
        }
        ObjectReady => {
            let action = runtime.heap.text(args[1]).to_owned();
            receiver_ready(runtime, args[0], &action)
        }
        ClosureReady => {
            let target = crate::heap::payload(runtime.heap.header_of(args[0]));
            let program = &runtime.loaded.program;
            let bound = program.functions[function]
                .intrinsic
                .as_ref()
                .is_some_and(|intrinsic| intrinsic.helpers.iter().any(|helper| helper.0 == target));
            if !bound {
                return VOID;
            }
            // A bound action's function is the action itself (`Node.read`, `Node.read#1`) or a role's member
            // thunk (`member.read#3`): its name is the last segment before any `#`.
            let symbol = &program.functions[target as usize].symbol;
            let action = symbol.split('#').next().unwrap_or(symbol).rsplit('.').next().unwrap_or(symbol).to_owned();
            receiver_ready(runtime, runtime.heap.capture(args[0], 0), &action)
        }
        TestOk | TestIs | TestIsnt | TestFail | TestClose | TestText | TestBytes => {
            if runtime.host.as_ref().is_none_or(|h| h.test_failures.is_none()) {
                return program_failure("The test capability is available only inside a running test");
            }
            let message = match intrinsic {
                TestOk => (args[0] == 0).then(|| "expected true, got false".to_owned()),
                TestFail => Some(runtime.heap.text(args[0]).to_owned()),
                TestClose => okkama_runtime_core::testing::close_failure(
                    f64::from_bits(args[0]),
                    f64::from_bits(args[1]),
                    f64::from_bits(args[2]),
                    crate::scalar::float_text,
                ),
                TestText => okkama_runtime_core::testing::text_failure(
                    runtime.heap.text(args[0]),
                    runtime.heap.text(args[1]),
                ),
                TestBytes => okkama_runtime_core::testing::bytes_failure(
                    &runtime.heap.byte_view(args[0]),
                    &runtime.heap.byte_view(args[1]),
                ),
                _ => {
                    let f = &runtime.loaded.program.functions[function];
                    let ty = f.registers[f.params[0].0 as usize];
                    let equal = match crate::ops::equal(runtime, args[0], args[1], ty) {
                        Ok(equal) => equal,
                        Err(message) => return Fatal(message),
                    };
                    if intrinsic == TestIs && !equal {
                        Some(format!("expected {}, got {}", show(runtime, args[1], ty), show(runtime, args[0], ty)))
                    } else if intrinsic == TestIsnt && equal {
                        Some(format!("expected values to differ, both were {}", show(runtime, args[0], ty)))
                    } else {
                        None
                    }
                }
            };
            if let Some(failures) = runtime.host.as_mut().and_then(|h| h.test_failures.as_mut()) {
                failures.extend(message);
            }
            VOID
        }
        TestCase => {
            if runtime.host.as_ref().is_none_or(|h| h.test_failures.is_none()) {
                return program_failure("The test capability is available only inside a running test");
            }
            let name = runtime.heap.text(args[0]).to_owned();
            let host = runtime.host.as_mut().expect("a running test");
            match host.test_cases.open(&name) {
                crate::test_report::SubCaseStart::Run => {
                    let parent = host.test_failures.replace(Vec::new()).unwrap_or_default();
                    host.test_cases.started(name, parent);
                    Value(1, Repr::Raw)
                }
                crate::test_report::SubCaseStart::Leave => Value(0, Repr::Raw),
                crate::test_report::SubCaseStart::Duplicate => {
                    if let Some(failures) = host.test_failures.as_mut() {
                        failures.push(format!("duplicate sub-case \"{name}\": a name runs once"));
                    }
                    Value(0, Repr::Raw)
                }
                crate::test_report::SubCaseStart::Nested(outer) => {
                    program_failure(&format!("test.case \"{name}\" inside test.case \"{outer}\": sub-cases do not nest"))
                }
            }
        }
        TestCaseEnd => {
            if let Some(host) = runtime.host.as_mut() {
                let failures = host.test_failures.take().unwrap_or_default();
                host.test_failures = Some(host.test_cases.finished(failures, None));
            }
            VOID
        }
        TestSkip => {
            if runtime.host.as_ref().is_none_or(|h| h.test_failures.is_none()) {
                return program_failure("The test capability is available only inside a running test");
            }
            let reason = runtime.heap.text(args[0]).to_owned();
            if let Some(host) = runtime.host.as_mut() {
                host.test_skipped.get_or_insert(reason);
            }
            // Ends the test: no `catch` takes a failure without a thrown value.
            program_failure("test skipped")
        }
        _ => Fatal(format!("intrinsic {intrinsic:?} is async")),
    }
}

/// A value as test reports show it (strings quoted at the top level). An object shows its type and
/// fields, a variant its case and payload (`Down.unavailable(3)`), as the source writes them (#756).
fn show(runtime: &Runtime, word: Word, ty: okkama_sparrow::TypeRef) -> String {
    let mut out = String::new();
    show_into(runtime, word, ty, true, 0, &mut out);
    out
}

fn show_into(
    runtime: &Runtime,
    word: Word,
    ty: okkama_sparrow::TypeRef,
    quoted: bool,
    depth: usize,
    out: &mut String,
) {
    let program = &runtime.loaded.program;
    match program.ty(ty) {
        Some(Type::Str) if quoted => {
            out.push('"');
            out.push_str(runtime.heap.text(word));
            out.push('"');
        }
        Some(Type::Str) => out.push_str(runtime.heap.text(word)),
        Some(Type::Bool) => out.push_str(if word == 0 { "false" } else { "true" }),
        // As the language prints them (#1009): a byte is 0..255, a char is the
        // character, quoted like a string where strings are.
        Some(Type::Byte) => out.push_str(&(word as u8).to_string()),
        Some(Type::Char) => {
            let ch = char::from_u32(word as u32).unwrap_or(char::REPLACEMENT_CHARACTER);
            if quoted {
                out.push('\'');
                out.push(ch);
                out.push('\'');
            } else {
                out.push(ch);
            }
        }
        Some(Type::Int) => out.push_str(&runtime.big_value(word).to_string()),
        Some(Type::Float) => out.push_str(&crate::scalar::float_text(f64::from_bits(word))),
        Some(Type::Rat) => out.push_str(&runtime.rational(word).to_string()),
        Some(Type::Enum(e)) => {
            let name = program.enums.get(e.0 as usize).and_then(|en| en.cases.get(word as u32 as usize));
            out.push_str(name.map_or("?", |n| n.as_str()));
        }
        Some(Type::Array(_)) if word != UNBOUND && runtime.heap.is_bytes(word) => {
            let bytes = runtime.heap.bytes(word);
            let items = bytes.iter().map(|&byte| byte.to_string()).collect::<Vec<_>>();
            out.push_str(&format!("[{}]", items.join(", ")));
        }
        Some(Type::Array(element)) => {
            let element = *element;
            out.push('[');
            for (i, &item) in runtime.heap.elements(word).iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                show_into(runtime, item, element, false, depth, out);
            }
            out.push(']');
        }
        Some(Type::Map(key, value)) => {
            let (key, value) = (*key, *value);
            out.push('{');
            if let Some(map) = runtime.heap.payload::<crate::ops::MapValue>(word) {
                for (i, &(k, v)) in map.entries.values().enumerate() {
                    if i > 0 {
                        out.push_str(", ");
                    }
                    show_into(runtime, k, key, false, depth, out);
                    out.push('=');
                    show_into(runtime, v, value, false, depth, out);
                }
            }
            out.push('}');
        }
        Some(Type::Any) => match runtime.heap.payload::<crate::ops::AnyBox>(word) {
            Some(boxed) => show_into(runtime, boxed.value, boxed.ty, quoted, depth, out),
            None => out.push_str("null"),
        },
        _ if word == UNBOUND => out.push_str("null"),
        _ if crate::heap::kind(runtime.heap.header_of(word)) == crate::heap::OBJECT => {
            show_object(runtime, word, depth, out);
        }
        // Closures, futures, handles: no value to show beyond their identity.
        _ => out.push_str(&format!("value@{word:x}")),
    }
}

/// An object as its source writes it (#756): a variant case as `Enum.case(payload, …)` or `Enum.case`,
/// any other object as `Type(field: value, …)`. `once let` slots are caches and stay out, as in `==`.
fn show_object(runtime: &Runtime, word: Word, depth: usize, out: &mut String) {
    use okkama_runtime_core::testing::{display_name, variant_name, SHOWN_DEPTH};
    let program = &runtime.loaded.program;
    let object = crate::heap::payload(runtime.heap.header_of(word)) as usize;
    let declaration = &program.objects[object];
    let case = program.variants.iter().find_map(|variant| {
        let case = variant.cases.iter().find(|(_, case)| case.0 as usize == object)?;
        Some(variant_name(&variant.name, &case.0))
    });
    let fields = declaration.fields.iter().enumerate().filter(|(_, (name, _))| !crate::ops::is_once_slot(name));
    let fields = fields.collect::<Vec<_>>();
    match &case {
        Some(case) if fields.is_empty() => {
            out.push_str(case);
            return;
        }
        Some(case) => out.push_str(case),
        None => out.push_str(&display_name(&declaration.name)),
    }
    out.push('(');
    if depth + 1 >= SHOWN_DEPTH && !fields.is_empty() {
        out.push_str("…)");
        return;
    }
    for (position, (index, (name, ty))) in fields.into_iter().enumerate() {
        if position > 0 {
            out.push_str(", ");
        }
        if case.is_none() {
            out.push_str(name);
            out.push_str(": ");
        }
        let field = runtime.heap.field(word, index);
        let unbound = match Kind::of(program, *ty) {
            Kind::Float | Kind::Raw | Kind::Byte => {
                field == crate::word::UNBOUND_RAW
            }
            _ => field == UNBOUND,
        };
        if unbound {
            out.push_str("null");
        } else if let Some(Type::Str) = program.ty(*ty) {
            out.push_str(&okkama_runtime_core::testing::literal(runtime.heap.text(field)));
        } else {
            show_into(runtime, field, *ty, false, depth + 1, out);
        }
    }
    out.push(')');
}

/// `stream_init` for drivers: Err(Some(failure)), or Err(None) when stopped.
pub(crate) fn stream_ready(ctx: *mut Ctx, runtime: &mut Runtime, function: usize, receiver: Word) -> Result<(), Option<Word>> {
    match stream_init(ctx, runtime, function, receiver) {
        Ok(()) => Ok(()),
        Err(Raise(failure)) => Err(Some(failure)),
        Err(Fail(kind)) => Err(Some(runtime.failure_new(kind))),
        Err(Fatal(message)) => {
            crate::runtime::fatal(unsafe { &mut *ctx }, runtime, message);
            Err(None)
        }
        Err(Value(..)) => Ok(()),
    }
}

/// Read the origins of a FutureCompletions once (again after a failed read).
fn stream_init(ctx: *mut Ctx, runtime: &mut Runtime, function: usize, receiver: Word) -> Result<(), Outcome> {
    if runtime.stream_mut(receiver).is_some() {
        return Ok(());
    }
    let program = &runtime.loaded.program;
    let source = &program.functions[function];
    let Some(Type::Object(owner)) = program.ty(source.registers[source.params[0].0 as usize]) else {
        return Err(Fatal("invalid FutureCompletions receiver".into()));
    };
    let Some(Type::Role(role)) = program.ty(program.objects[owner.0 as usize].fields[0].1) else {
        return Err(Fatal("invalid FutureCompletions origins".into()));
    };
    let role = role.0;
    let methods = &program.roles[role as usize].methods;
    let (Some(size_slot), Some(item_slot)) =
        (methods.iter().position(|m| m.name == "size"), methods.iter().position(|m| m.name == "item"))
    else {
        return Err(Fatal("invalid FutureCompletions origins".into()));
    };
    // The state exists while reading, so the inputs read so far are roots.
    runtime.state_new(receiver, State::Stream(Box::default()));
    let failed = |ctx: *mut Ctx, runtime: &mut Runtime| {
        runtime.states.remove(&receiver);
        let ctx = unsafe { &mut *ctx };
        if ctx.status == FAILED {
            ctx.status = OK;
            return Err(Raise(std::mem::replace(&mut ctx.failure, UNBOUND)));
        }
        Err(Fatal(runtime.fatal.clone().unwrap_or_default()))
    };
    let sequence = runtime.heap.field(receiver, 0);
    let Some(size) = call_role(ctx, runtime, sequence, role, size_slot as u32, &[]) else {
        return failed(ctx, runtime);
    };
    let size = runtime.small_or_big(size).unwrap_or(0).max(0);
    for index in 0..size {
        let position = runtime.heap.int(index);
        let Some(item) = call_role(ctx, runtime, sequence, role, item_slot as u32, &[position]) else {
            return failed(ctx, runtime);
        };
        runtime.stream_mut(receiver).expect("stream").entries.push(item);
    }
    let stream = runtime.stream_mut(receiver).expect("stream");
    stream.emitted = vec![false; stream.entries.len()];
    stream.cancelled = vec![false; stream.entries.len()];
    Ok(())
}


/// Call method `slot` of `role` on `receiver` through its witness; None
/// when it failed or stopped (the context says which).
pub(crate) fn call_role(ctx: *mut Ctx, runtime: &mut Runtime, receiver: Word, role: u32, slot: u32, args: &[Word]) -> Option<Word> {
    let descriptor = crate::heap::payload(runtime.heap.header_of(receiver)) as usize;
    let witness = runtime.loaded.program.objects[descriptor].does.iter().find(|w| w.role.0 == role)?;
    let function = witness.slots[slot as usize].0 as usize;
    let mut words = vec![receiver];
    words.extend_from_slice(args);
    call_function(ctx, runtime, function, &words)
}

/// `globals[index]` (#153): built by its init function at the first read,
/// then a root for the rest of the run.
pub(crate) fn global(ctx: &mut Ctx, runtime: &mut Runtime, index: usize) -> Result<Word, String> {
    if let Some(Some(word)) = runtime.globals.get(index) {
        return Ok(*word);
    }
    // A constant carried as data is built here, once, without its init
    // (#506); the data is not needed afterwards.
    let word = match runtime.loaded.program.globals[index].data.take() {
        Some(data) => {
            let ty = runtime.loaded.program.globals[index].ty;
            match crate::ops::materialize(runtime, &data, ty) {
                Ok(word) => word,
                Err(error) => {
                    runtime.loaded.program.globals[index].data = Some(data);
                    return Err(error);
                }
            }
        }
        None => {
            let init = runtime.loaded.program.globals[index].init.0 as usize;
            call_function(ctx, runtime, init, &[]).ok_or("the init of a constant failed")?
        }
    };
    // The root is registered with the constant's own representation: a
    // scalar constant is not a heap reference (#1009).
    let repr = runtime.kind_of(runtime.loaded.program.globals[index].ty).repr();
    runtime.constants.push((word, repr));
    runtime.globals[index] = Some(word);
    Ok(word)
}

/// Call a synchronous function (an async one makes its cold Future).
pub(crate) fn call_function(ctx: *mut Ctx, runtime: &mut Runtime, function: usize, args: &[Word]) -> Option<Word> {
    if runtime.loaded.program.functions[function].is_async {
        return Some(runtime.future_new(function, args));
    }
    let result = match runtime.invoke(ctx, function, args) {
        Ok(result) => result,
        Err(error) => {
            crate::runtime::fatal(unsafe { &mut *ctx }, runtime, error.0);
            return None;
        }
    };
    (unsafe { (*ctx).status } == OK).then_some(result)
}

/// Comparisons between two looks at the interrupt flag and the memory budget
/// in a sort of scalars or text (#238); a comparison costs nanoseconds.
const SORT_POLL: u32 = 4096;

/// `sort_by` with a comparison that may stop (#283). A stop leaves the sort by
/// unwinding with a private marker (`resume_unwind` runs no panic hook) and
/// is caught here, before any `extern "C"` frame. Answering the remaining
/// comparisons with `Equal` instead contradicts earlier answers, and Rust's
/// sort may detect that and panic.
#[cfg(not(panic = "abort"))]
fn sort_or_stop<T: Copy, E>(items: &mut [T], mut compare: impl FnMut(&T, &T) -> Result<Ordering, E>) -> Result<(), E> {
    struct Stop;
    let mut error = None;
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        items.sort_by(|a, b| match compare(a, b) {
            Ok(order) => order,
            Err(stop) => {
                error = Some(stop);
                std::panic::resume_unwind(Box::new(Stop))
            }
        })
    }));
    match outcome {
        Ok(()) => Ok(()),
        Err(payload) if payload.is::<Stop>() => Err(error.expect("a stop records its reason")),
        Err(payload) => std::panic::resume_unwind(payload),
    }
}

/// Where a panic aborts (wasm32, #1124) a stop cannot unwind out of the standard sort: the merge sort.
#[cfg(panic = "abort")]
fn sort_or_stop<T: Copy, E>(items: &mut [T], compare: impl FnMut(&T, &T) -> Result<Ordering, E>) -> Result<(), E> {
    merge_sort_or_stop(items, compare)
}

/// A stable bottom-up merge sort whose comparison may stop it: runs of 1, 2, 4… merge between two copies of
/// `items`, which takes the result only when the sort completes, so a stop leaves it as it was. No comparison is
/// made after a stop.
#[cfg_attr(not(panic = "abort"), allow(dead_code))]
fn merge_sort_or_stop<T: Copy, E>(
    items: &mut [T],
    mut compare: impl FnMut(&T, &T) -> Result<Ordering, E>,
) -> Result<(), E> {
    let length = items.len();
    let (mut from, mut to) = (items.to_vec(), items.to_vec());
    let mut width = 1;
    while width < length {
        for start in (0..length).step_by(2 * width) {
            let middle = (start + width).min(length);
            let end = (start + 2 * width).min(length);
            let (mut left, mut right) = (start, middle);
            for slot in &mut to[start..end] {
                // The left run goes first on a tie: the sort is stable.
                let take_left = right == end
                    || (left < middle && compare(&from[left], &from[right])? != Ordering::Greater);
                if take_left {
                    *slot = from[left];
                    left += 1;
                } else {
                    *slot = from[right];
                    right += 1;
                }
            }
        }
        std::mem::swap(&mut from, &mut to);
        width *= 2;
    }
    items.copy_from_slice(&from);
    Ok(())
}

/// The natural order `ordering` sorts scalars and text by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NaturalOrder {
    Int,
    Float,
    Rat,
    Str,
    /// Bytes and chars: their raw words.
    Raw,
}

/// A stable sort of scalars or text in their natural order. A long sort stops for the interrupt flag or
/// the memory budget (#238): every few thousand comparisons look at them, and a stop leaves the sort at
/// once (#283).
/// True when the items were all small ints (the fast path took them), so the sorted array may be born SMALLS (#1186).
pub(crate) fn sort_natural(runtime: &Runtime, items: &mut [Word], order: NaturalOrder)
    -> Result<bool, crate::budget::Exhausted>
{
    // #1150: small ints with no budget to poll: their tagged words order as the ints (2v + 1), and equal ones are
    // indistinguishable, so an unstable sort of the words is the stable sort of the values.
    if order == NaturalOrder::Int && !runtime.polled() && items.iter().all(|&word| word & 1 == 1) {
        items.sort_unstable_by_key(|&word| word as i64);
        return Ok(true);
    }
    let mut compared = 0u32;
    sort_or_stop(items, |&a, &b| {
        compared = compared.wrapping_add(1);
        if compared.is_multiple_of(SORT_POLL)
            && runtime.polled()
            && let Some(what) = runtime.over_budget()
        {
            return Err(what);
        }
        Ok(natural_compare(runtime, order, a, b))
    })
    .map(|()| false)
}

fn natural_compare(runtime: &Runtime, order: NaturalOrder, a: Word, b: Word) -> Ordering {
    match order {
        // Without allocating for small integers (#1009).
        NaturalOrder::Int => integer_order(runtime, a, b),
        NaturalOrder::Float => f64::from_bits(a).partial_cmp(&f64::from_bits(b)).unwrap_or(Ordering::Equal),
        NaturalOrder::Rat => runtime.rational(a).compare(runtime.rational(b)),
        NaturalOrder::Str => runtime.heap.text(a).cmp(runtime.heap.text(b)),
        NaturalOrder::Raw => a.cmp(&b),
    }
}

/// The natural order of values of type `ty`, when it has one.
fn natural_order(program: &okkama_sparrow::Program, ty: okkama_sparrow::TypeRef) -> Option<NaturalOrder> {
    match program.ty(ty)? {
        Type::Int => Some(NaturalOrder::Int),
        Type::Float => Some(NaturalOrder::Float),
        Type::Rat => Some(NaturalOrder::Rat),
        Type::Str => Some(NaturalOrder::Str),
        Type::Byte | Type::Char => Some(NaturalOrder::Raw),
        _ => None,
    }
}

/// One natural key of an element: the fields that lead to it, its order, and whether the order is turned around.
#[derive(Clone, Debug, PartialEq, Eq)]
struct KeyPart {
    path: Vec<usize>,
    order: NaturalOrder,
    descending: bool,
}

/// How many natural keys one element may be sorted by without its `order` action, and how deep they may lie.
const KEY_PARTS: usize = 8;

/// The natural keys that decide the order of `element`, first to last, when the `order` of its object, and of the
/// objects it is ordered by, only compares fields ([`okkama_sparrow::ObjectDecl::order`], #1932): a `Ranked` with its
/// key, a `Descending`, a `Keys`, an object of the program's own. Sorting by them then runs no action for a comparison.
/// None when a key has an order of its own.
fn key_parts(program: &okkama_sparrow::Program, element: okkama_sparrow::TypeRef) -> Option<Vec<KeyPart>> {
    fn collect(
        program: &okkama_sparrow::Program,
        ty: okkama_sparrow::TypeRef,
        path: &mut Vec<usize>,
        descending: bool,
        parts: &mut Vec<KeyPart>,
    ) -> Option<()> {
        if let Some(order) = natural_order(program, ty) {
            parts.push(KeyPart { path: path.clone(), order, descending });
            return (parts.len() <= KEY_PARTS).then_some(());
        }
        let Type::Object(object) = program.ty(ty)? else { return None };
        let declared = &program.objects[object.0 as usize];
        // An object may be ordered by a field of its own type.
        if declared.order.is_empty() || path.len() == KEY_PARTS {
            return None;
        }
        for key in &declared.order {
            let index = key.field as usize;
            path.push(index);
            let found = collect(program, declared.fields[index].1, path, descending != key.descending, parts);
            path.pop();
            found?;
        }
        Some(())
    }
    let mut parts = Vec::new();
    collect(program, element, &mut Vec::new(), false, &mut parts)?;
    Some(parts)
}

/// Items by their natural keys, stably; a long sort stops as [`sort_natural`] does.
fn sort_keyed(runtime: &Runtime, items: &mut [Word], parts: &[KeyPart]) -> Result<(), crate::budget::Exhausted> {
    let key = |item: Word, part: &KeyPart| part.path.iter().fold(item, |at, &index| runtime.heap.field(at, index));
    let width = parts.len();
    let mut keys: Vec<Word> = Vec::with_capacity(items.len() * width);
    for &item in items.iter() {
        keys.extend(parts.iter().map(|part| key(item, part)));
    }
    // Small ints order as their tagged words, and the complement of a word turns the order around.
    let smalls = !runtime.polled()
        && parts.iter().all(|part| part.order == NaturalOrder::Int)
        && keys.iter().all(|&word| word & 1 == 1);
    if smalls {
        for row in keys.chunks_exact_mut(width) {
            for (word, part) in row.iter_mut().zip(parts) {
                if part.descending {
                    *word = !*word;
                }
            }
        }
    }
    let sorted: Vec<Word> = if smalls && width == 1 {
        let mut keyed: Vec<(i64, Word)> = keys.iter().map(|&word| word as i64).zip(items.iter().copied()).collect();
        keyed.sort_by_key(|&(word, _)| word);
        keyed.into_iter().map(|(_, item)| item).collect()
    } else if smalls && width == 2 {
        let mut keyed: Vec<(i64, i64, Word)> =
            keys.as_chunks().0.iter().zip(items.iter()).map(|(&[a, b], &item)| (a as i64, b as i64, item)).collect();
        keyed.sort_by_key(|&(first, second, _)| (first, second));
        keyed.into_iter().map(|(_, _, item)| item).collect()
    } else {
        // The first key beside the row: most comparisons end with it.
        let mut rows: Vec<(Word, usize)> = keys.chunks_exact(width).map(|row| row[0]).zip(0..).collect();
        let mut compared = 0u32;
        let ordered = |part: &KeyPart, left: Word, right: Word| {
            if smalls {
                return (left as i64).cmp(&(right as i64));
            }
            let order = natural_compare(runtime, part.order, left, right);
            if part.descending { order.reverse() } else { order }
        };
        sort_or_stop(&mut rows, |&(left, a), &(right, b)| {
            compared = compared.wrapping_add(1);
            if compared.is_multiple_of(SORT_POLL)
                && runtime.polled()
                && let Some(what) = runtime.over_budget()
            {
                return Err(what);
            }
            let first = ordered(&parts[0], left, right);
            Ok(parts[1..].iter().zip(1..).fold(first, |order, (part, at)| {
                order.then_with(|| ordered(part, keys[a * width + at], keys[b * width + at]))
            }))
        })?;
        rows.into_iter().map(|(_, row)| items[row]).collect()
    };
    items.copy_from_slice(&sorted);
    Ok(())
}

/// A stable bottom-up merge sort whose comparison says whether the left element is greater than the right
/// one (only then is the right one taken first), or None when it failed. The first failure stops the sort:
/// no later comparison runs.
pub(crate) fn merge_order(mut items: Vec<Word>, mut greater: impl FnMut(Word, Word) -> Option<bool>)
    -> Option<Vec<Word>>
{
    let mut width = 1;
    while width < items.len() {
        let mut merged = Vec::with_capacity(items.len());
        let mut left = 0;
        while left < items.len() {
            let mid = (left + width).min(items.len());
            let end = (mid + width).min(items.len());
            let (mut i, mut j) = (left, mid);
            while i < mid && j < end {
                // Take the right element only when the left one is greater.
                if greater(items[i], items[j])? {
                    merged.push(items[j]);
                    j += 1;
                } else {
                    merged.push(items[i]);
                    i += 1;
                }
            }
            merged.extend_from_slice(&items[i..mid]);
            merged.extend_from_slice(&items[j..end]);
            left = end;
        }
        items = merged;
        width *= 2;
    }
    Some(items)
}

/// Stable ordering of an array: natural order for scalars and text, otherwise
/// a bottom-up merge sort over `compare::Comparing<T>.order`; items ordered by
/// keys that are scalars or texts go by those keys.
fn ordering(ctx: *mut Ctx, runtime: &mut Runtime, function: usize, source: Word) -> Word {
    let program = &runtime.loaded.program;
    let f = &program.functions[function];
    let Some(Type::Array(element)) = program.ty(f.registers[f.params[0].0 as usize]).cloned() else {
        return 0;
    };
    let kind = Kind::of(program, element);
    let mut items = runtime.heap.elements(source).to_vec();
    let natural = natural_order(program, element);
    let keyed = if natural.is_none() { key_parts(program, element) } else { None };
    let repr = kind.repr();
    if let Some(natural) = natural {
        let smalls = match sort_natural(runtime, &mut items, natural) {
            Ok(smalls) => smalls,
            Err(what) => return runtime.exhaust(unsafe { &mut *ctx }, what),
        };
        if kind == Kind::Byte {
            let bytes: Vec<u8> = items.iter().map(|&w| w as u8).collect();
            return runtime.heap.allocate_bytes(&bytes);
        }
        let array = runtime.heap.allocate_array(repr, &items);
        // #1186: the small-int sort proved every item small: a permutation of them is born SMALLS.
        if smalls {
            runtime.heap.mark_smalls(array);
        }
        return array;
    }
    if let Some(parts) = keyed {
        return match sort_keyed(runtime, &mut items, &parts) {
            Ok(()) => runtime.heap.allocate_array(repr, &items),
            Err(what) => runtime.exhaust(unsafe { &mut *ctx }, what),
        };
    }
    let Some((role, slot, greater)) = comparing(runtime, element) else {
        let ctx = unsafe { &mut *ctx };
        return crate::runtime::fatal(ctx, runtime, "invalid array ordering signature".into());
    };
    // The source keeps every element alive while comparisons run.
    runtime.roots.push((source, Repr::Ref));
    let sorted = merge_order(items, |left, right| {
        order(ctx, runtime, role, slot, left, right).map(|result| result == greater)
    });
    runtime.roots.pop();
    match sorted {
        Some(items) => runtime.heap.allocate_array(repr, &items),
        None => 0,
    }
}

/// The `order` method of `compare::Comparing<T>` for element type `element`,
/// and the word of `compare::Order.greater`.
fn comparing(runtime: &Runtime, element: okkama_sparrow::TypeRef) -> Option<(u32, u32, Word)> {
    let program = &runtime.loaded.program;
    program.roles.iter().enumerate().find_map(|(r, decl)| {
        if !decl.name.starts_with("compare::Comparing<") {
            return None;
        }
        let (s, method) = decl
            .methods
            .iter()
            .enumerate()
            .find(|(_, m)| m.name == "order" && m.params == [element])?;
        let Type::Enum(e) = program.ty(method.result?)? else {
            return None;
        };
        let en = program.enums.get(e.0 as usize)?;
        if en.name != "compare::Order" || en.cases != ["less", "equal", "greater"] {
            return None;
        }
        let accepts = match program.ty(element)? {
            Type::Object(o) => program.objects[o.0 as usize].does.iter().any(|w| w.role.0 as usize == r),
            Type::Role(expected) => expected.0 as usize == r,
            _ => false,
        };
        accepts.then_some((r as u32, s as u32, (u64::from(e.0) << 32) | 2))
    })
}

/// `left.order(right)` through the role; None when it failed.
fn order(ctx: *mut Ctx, runtime: &mut Runtime, role: u32, slot: u32, left: Word, right: Word) -> Option<Word> {
    call_role(ctx, runtime, left, role, slot, &[right])
}

#[cfg(test)]
mod sort_tests {
    use super::{merge_sort_or_stop, sort_or_stop};

    /// A sort that may stop: this build's, or the merge sort of builds where a panic aborts (#1124).
    type Sort = fn(&mut [u64], &mut dyn FnMut(&u64, &u64) -> Result<std::cmp::Ordering, u32>) -> Result<(), u32>;
    const SORTS: [Sort; 2] = [|items, compare| sort_or_stop(items, compare), |items, compare| merge_sort_or_stop(items, compare)];

    /// A stop in the middle of a long sort ends it with the stop, at once and
    /// without a panic, wherever it lands (#283).
    #[test]
    fn a_stop_leaves_the_sort_without_a_panic() {
        for (sort, stop_at) in SORTS.iter().flat_map(|sort| [1u32, 7, 500, 4096, 30_000].map(|stop_at| (sort, stop_at))) {
            let mut items: Vec<u64> = (0..100_000u64).map(|i| (i * 7919 + 13) % 1_000_003).collect();
            let mut compared = 0u32;
            let before: std::collections::BTreeMap<u64, usize> = items.iter().fold(Default::default(), |mut counts, &item| {
                *counts.entry(item).or_default() += 1;
                counts
            });
            let outcome = sort(&mut items, &mut |a, b| {
                compared += 1;
                if compared == stop_at {
                    return Err(stop_at);
                }
                Ok(a.cmp(b))
            });
            assert_eq!(outcome, Err(stop_at));
            assert_eq!(compared, stop_at, "no comparison after the stop");
            let after: std::collections::BTreeMap<u64, usize> = items.iter().fold(Default::default(), |mut counts, &item| {
                *counts.entry(item).or_default() += 1;
                counts
            });
            assert_eq!(after, before, "the slice stays a permutation");
        }
    }

    #[test]
    fn without_a_stop_the_sort_is_stable() {
        for merge in [false, true] {
            let mut items: Vec<(u32, u32)> = (0..10_001u32).map(|i| ((i * 7919) % 7, i)).collect();
            let compare = |a: &(u32, u32), b: &(u32, u32)| Ok::<_, ()>(a.0.cmp(&b.0));
            if merge { merge_sort_or_stop(&mut items, compare) } else { sort_or_stop(&mut items, compare) }.expect("no stop");
            assert_eq!(items.len(), 10_001);
            assert!(items.windows(2).all(|w| w[0].0 < w[1].0 || (w[0].0 == w[1].0 && w[0].1 < w[1].1)), "merge: {merge}");
        }
    }

    /// #1932: the keys follow what the program says of each object, however deep, and not the objects' names.
    #[test]
    fn keys_follow_the_fields_objects_are_ordered_by() {
        use super::{KeyPart, NaturalOrder, key_parts};
        let program = okkama_sparrow::assemble(
            "sparrow 25\nmodule \"keys\" \"1.0.0\"\ntype t0 int\ntype t1 str\ntype t2 object obj0\ntype t3 object obj1\ntype t4 object obj2\ntype t5 object obj3\nobject obj0 \"Pair\" {\n field \"note\" t1\n field \"name\" t1\n field \"level\" t0\n order 2 descending\n order 1\n}\nobject obj1 \"Turned\" {\n field \"pair\" t2\n order 0 descending\n}\nobject obj2 \"compare::Descending<int>\" {\n field \"key\" t0\n}\nobject obj3 \"Chain\" {\n field \"next\" t5\n order 0\n}\nfunction f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
        )
        .unwrap();
        let part = |path: &[usize], order, descending| KeyPart { path: path.to_vec(), order, descending };
        let keys = |ty| key_parts(&program, okkama_sparrow::TypeRef(ty));
        assert_eq!(keys(2), Some(vec![part(&[2], NaturalOrder::Int, true), part(&[1], NaturalOrder::Str, false)]));
        assert_eq!(keys(3), Some(vec![part(&[0, 2], NaturalOrder::Int, false), part(&[0, 1], NaturalOrder::Str, true)]));
        assert_eq!(keys(4), None, "an object with a name of std that says nothing");
        assert_eq!(keys(5), None, "an object ordered by one of its own type");
    }

    /// #1150: small ints sort by their tagged words, with or without big ones among them: the same order as their
    /// values, negatives, duplicates and the small range's ends included.
    #[test]
    fn ints_sort_in_value_order_small_or_big() {
        use crate::word;
        let program = okkama_sparrow::assemble(
            "sparrow 25\nmodule \"sort\" \"1.0.0\"\ntype t0 int\nfunction f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
        )
        .unwrap();
        let mut runtime = crate::runtime::Runtime::new(crate::program::Loaded::new(program)).unwrap();
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut values: Vec<i64> = (0..5000)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed % 2001) as i64 - 1000
            })
            .collect();
        values.extend([word::SMALL_MIN, word::SMALL_MAX, 0, -1, word::SMALL_MIN, 7, 7]);
        for big in [false, true] {
            let mut items: Vec<u64> = values.iter().map(|&n| word::small(n).unwrap()).collect();
            if big {
                items.push(runtime.heap.big(num_bigint::BigInt::from(word::SMALL_MAX) * 4));
                items.push(runtime.heap.big(num_bigint::BigInt::from(word::SMALL_MIN) * 4));
            }
            super::sort_natural(&runtime, &mut items, super::NaturalOrder::Int).unwrap();
            let sorted: Vec<num_bigint::BigInt> = items.iter().map(|&w| match runtime.heap.integer(w) {
                crate::heap::Integer::Small(n) => num_bigint::BigInt::from(n),
                crate::heap::Integer::Big(n) => n.clone(),
            }).collect();
            assert!(sorted.windows(2).all(|pair| pair[0] <= pair[1]), "big: {big}");
            assert_eq!(sorted.len(), values.len() + if big { 2 } else { 0 });
        }
    }
}
