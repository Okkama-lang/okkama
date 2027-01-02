//! Sparrow's interpreter (#1120; design `okkama-docs/runtime/sparrow-interpreter-1079.md`): the same runtime as
//! the JIT's — heap, collector, `ops`, failures, regions, natives, intrinsics, budgets — with another executor of
//! function bodies. `SPARROW_CORE_INTERPRET=1` chooses it when a runtime is made (`Runtime::interp`); then no
//! function is compiled and every entry from Rust goes through the seam (`Runtime::invoke`, `Runtime::resume`).
//!
//! - **Semantics are the JIT's `SPARROW_CORE_PLAIN` path without Cranelift.** An instruction the JIT runs through
//!   a shared helper (`program::generic`, `program::failure_or_region`, calls of natives, intrinsics, closures,
//!   Futures) calls the same `rt_*` function here; the rest are branches of their own, each the meaning of the
//!   emitter's code for it. The interpreter decides no ownership rule of its own.
//! - **Frames are a register stack, not the Rust stack.** A call of an Okkama body pushes an activation (its
//!   registers in a chunk of the register stack, which never moves) and goes on in the same loop; only the
//!   runtime's own calls into Okkama code (a destroy, an intrinsic's callback, `Error.text`, a constant's init)
//!   enter [`invoke`] again on the Rust stack.
//! - **Roots are every register by its declared kind** (`Kind::traced`), with neither liveness nor the
//!   pointer-free proofs: the oracle must not depend on the analyses it checks. A dead register keeps an old value
//!   alive a little longer; nothing else differs.
//!   A tiered run (#1515) is no oracle: there an activation waiting for other code keeps only live values (#1520).
//! - **Dispatch is a `match` over the decoded `Instruction`**, with a plan per function made at its first call:
//!   the registers' initial words, the traced registers, and per instruction what its execution needs that the
//!   program says statically (a constant's word, the uses of a helper's instruction, a dispatch table).
//!
//! - **A failure follows the JIT's status protocol** (#1121): each activation it reaches is recorded once, and the
//!   first handler covering the instruction takes it with the activations above it left; `catch` asks
//!   `rt_catch`. Cleanups are the program's own code there (`region.unwind`, `resource.unwind`, `fail.*`), run
//!   through `rt_failure_op` as any instruction.
//!
//! - **An async body's registers are its Future's heap frame** (#1122): a suspension writes the resume point and
//!   leaves, a resumption executes the suspending instruction again, as the JIT's body does; such an activation
//!   is always the base of its entry, and an await-like instruction calls the same helper as the JIT.
//!
//! Rule for this file: a heap word is not held in a Rust local across a call that may collect, unless it is still
//! in a register (all registers are roots; the heap does not move objects). Operations follow the JIT's order: an
//! allocation first, then the reads of the registers that fill it.
#![allow(unsafe_code)]

use crate::heap::{self, Heap};
use crate::program::Kind;
use crate::runtime::{self, Ctx, FAILED, FailureKind, OK, Runtime};
use crate::word::{self, Repr, Word};
use okkama_sparrow::{Cmp, Constant, Instruction as I, Register, Target, Type};

/// Words in one chunk of the register stack; a bigger frame gets a chunk of its own.
const CHUNK: usize = 1 << 16;

/// The interpreter's state in a runtime: plans, the activations of every entry now running, the register stack.
pub(crate) struct Interp {
    plans: Vec<Option<Box<Plan>>>,
    /// Innermost last; every entry from Rust ([`invoke`]) adds its own after the ones running below it.
    activations: Vec<Activation>,
    stack: Stack,
    /// Role dispatch tables (`program::dispatch_table`), shared by the call sites of one (role, slot).
    tables: Vec<Box<[u64]>>,
    table_of: std::collections::HashMap<(u32, u32), u32>,
    /// Entries from Rust ([`invoke`], [`resume`]) now nested, and how many may nest (#1122, [`REENTRIES`]).
    depth: u32,
    reentries: u32,
    /// #1515: the thresholds of a run that compiles its hot code; `None` for the interpreter alone.
    pub(crate) tier: Option<Tier>,
    /// Calls and back edges of each function without code; [`REFUSED`] once the JIT could not compile it.
    calls: Vec<u32>,
    edges: Vec<u32>,
    /// #1865: the debugger of this run, when it has one: then every entry runs the loop that looks at places.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) hold: Option<Box<crate::debug::Hold>>,
}

impl std::fmt::Debug for Interp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Interp")
            .field("planned", &self.plans.iter().filter(|plan| plan.is_some()).count())
            .field("activations", &self.activations.len())
            .field("stack words", &self.stack.live)
            .finish_non_exhaustive()
    }
}

/// #1515: when a run that starts in the interpreter compiles a function: at its call number `calls`, or at back edge
/// number `edges` of its loops, entering the compiled code at the loop's header (OSR).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tier {
    pub calls: u32,
    pub edges: u32,
}

/// Whether a call makes its function compiled (#1519).
#[cfg(feature = "jit")]
pub(crate) enum Hot {
    No,
    /// Compile it; the interpreter may run this call meanwhile.
    Soon,
    /// This call must run compiled.
    Now,
}

/// How many back edges later a loop whose code a worker makes looks for it again.
#[cfg(feature = "jit")]
const LOOK_AGAIN: u32 = 64;

const TIER: &str = "SPARROW_CORE_TIER";

/// A counter of a function the JIT could not compile: it stays in the interpreter and is not tried again.
const REFUSED: u32 = u32::MAX;

impl Tier {
    /// #1519: a run's thresholds unless `SPARROW_CORE_TIER` says otherwise.
    const DEFAULT: Self = Self { calls: 50, edges: 5000 };

    /// `SPARROW_CORE_TIER=CALLS,EDGES`; `0` compiles every function at its first call. Unset or empty, the default,
    /// but a run that reports on compiled code (`SPARROW_CORE_STATS`, `_DUMP`, `_PROFILE_COMPILE`, `OKKAMA_DEV`)
    /// compiles all of it, since interpreted code is not in those reports. A value it cannot read is an error.
    pub(crate) fn from_env() -> Result<Option<Self>, String> {
        let Some(value) = Self::chosen() else {
            let reports = crate::env_switch::enabled("SPARROW_CORE_STATS")
                || crate::env_switch::enabled("SPARROW_CORE_PROFILE_COMPILE")
                || std::env::var_os("SPARROW_CORE_DUMP").is_some_and(|value| !value.is_empty())
                || okkama_devtrace::active();
            return Ok((!reports).then_some(Self::DEFAULT));
        };
        let text = value.to_string_lossy();
        if text == "0" {
            return Ok(None);
        }
        Self::parse(&text).map(Some).ok_or_else(|| format!("{TIER}: expected CALLS,EDGES, two counts from 1, or 0, got {text:?}"))
    }

    /// What `SPARROW_CORE_TIER` says, if anything.
    pub(crate) fn chosen() -> Option<std::ffi::OsString> {
        std::env::var_os(TIER).filter(|value| !value.is_empty())
    }

    fn parse(text: &str) -> Option<Self> {
        let (calls, edges) = text.split_once(',')?;
        let count = |text: &str| text.parse::<u32>().ok().filter(|&count| count > 0 && count < REFUSED);
        Some(Self { calls: count(calls)?, edges: count(edges)? })
    }
}

/// One active call of an Okkama body.
#[derive(Debug, Clone, Copy)]
struct Activation {
    function: u32,
    /// The instruction it is at while a callee runs (the call), or where it failed.
    pc: u32,
    regs: *mut Word,
    count: u32,
    /// The register stack's top before this frame.
    mark: Mark,
    /// #1122: the heap frame (the Future) of an async body, whose registers `regs` are; 0 for a synchronous call.
    frame: Word,
    waiting: Waiting,
}

/// #1520: what an activation waits for, while other code runs above it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Waiting {
    /// Nothing known: it is running, or in a helper. Every register may be needed.
    No,
    /// The callee of the call at `pc`, which has its arguments: it needs the registers live after the call.
    Callee,
    /// A helper that runs other code for the instruction at `pc` (an intrinsic, an await): it needs the registers live
    /// before the instruction, its operands among them.
    Helper,
}

/// What a function's execution needs that its code says statically, made at its first call.
#[derive(Debug)]
struct Plan {
    /// The registers' words when a frame starts: unbound, a float as `UNBOUND_RAW` (the JIT's initial values).
    init: Box<[Word]>,
    /// The registers the collector reads, with their representation.
    traced: Box<[(u32, Repr)]>,
    /// Per instruction.
    prep: Box<[Prep]>,
    /// #1520, a tiered run only: the registers live before each instruction (`None` inside: too large to know), made
    /// when first asked for, and by instruction the traced registers an activation waiting there keeps and drops.
    live: std::cell::OnceCell<Option<okkama_sparrow::LiveSets>>,
    waits: std::cell::RefCell<std::collections::HashMap<(u32, Waiting), Wait>>,
}

/// #1520: the traced registers a waiting activation needs, and the dead ones.
#[derive(Debug, Clone, Default)]
struct Wait {
    live: std::rc::Rc<[(u32, Repr)]>,
    dead: std::rc::Rc<[u32]>,
}

impl Plan {
    /// Is `register` live before instruction `pc` of `source`? True when the analysis is too large.
    fn live_before(&self, source: &okkama_sparrow::Function, pc: usize, register: usize) -> bool {
        let sets = self.live.get_or_init(|| okkama_sparrow::live_sets(source));
        sets.as_ref().is_none_or(|sets| pc >= source.code.len() || sets[pc][register / 64] >> (register % 64) & 1 != 0)
    }

    /// What an activation waiting at `pc` keeps. For a callee: the registers its continuation reads, after the call and
    /// in the handler that takes its failure, but not the arguments only the callee needs now, nor the result.
    fn wait(&self, source: &okkama_sparrow::Function, pc: u32, waiting: Waiting) -> Wait {
        if let Some(wait) = self.waits.borrow().get(&(pc, waiting)) {
            return wait.clone();
        }
        let mut defined = Vec::new();
        source.code[pc as usize].visit(&mut |access| {
            if let okkama_sparrow::Access::Def(register) = access {
                defined.push(register.0);
            }
        });
        let handler = source.handler_at(pc);
        let (live, dead): (Vec<_>, Vec<_>) = self.traced.iter().partition(|(register, _)| {
            if waiting == Waiting::Helper {
                return self.live_before(source, pc as usize, *register as usize);
            }
            let after = !defined.contains(register) && self.live_before(source, pc as usize + 1, *register as usize);
            after || handler.is_some_and(|handler| {
                let moves = &handler.target.moves;
                let written = handler.failure.0 == *register || moves.iter().any(|(to, _)| to.0 == *register);
                moves.iter().any(|(_, from)| from.0 == *register)
                    || (!written && self.live_before(source, handler.target.pc as usize, *register as usize))
            })
        });
        let wait = Wait { live: live.into(), dead: dead.into_iter().map(|(register, _)| register).collect() };
        self.waits.borrow_mut().insert((pc, waiting), wait.clone());
        wait
    }
}

/// The static part of one instruction's execution.
#[derive(Debug)]
enum Prep {
    None,
    /// `const`: its word (strings and big integers are runtime constants, roots).
    Word(Word),
    /// An instruction a shared helper runs: its uses in visit order and the register it defines.
    /// `region` when it is `rt_failure_op`'s (`program::failure_or_region`), else `rt_exec`'s.
    Uses { uses: Box<[Register]>, def: Option<Register>, region: bool },
    /// `obj.get` of a field a stub of `undef` may reach (#1076): the stub's word, and whether it is a `bool`.
    Stub { stub: Word, boolean: bool },
    /// `variant.get`: the case's object, and the stub check of its field (#1076).
    Case { object: u32, stub: Option<(Word, bool)> },
    /// `variant.new`: the case's object; `obj.next`: the declared object; `variant.tag`: the first case's object.
    Object(u32),
    /// `arr.new`: the representation argument of `rt_array`.
    Array(u64),
    /// `arr.get`, `arr.lookup` of a byte array (packed).
    Bytes,
    /// `call.role`: the dispatch table, and whether the slot makes a Future.
    Role { table: u32, asynchronous: bool },
    /// `call`: what the static callee is.
    Call(Callee),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Callee {
    /// An async function: the call makes its cold Future.
    Future,
    Native,
    Intrinsic,
    Body,
}

/// A position of the register stack's top.
#[derive(Debug, Clone, Copy)]
struct Mark {
    chunk: usize,
    top: usize,
}

/// Chunks of registers; a chunk is never reallocated, so a frame's registers stay where they are while the
/// runtime re-enters the interpreter above it. #1329: a chunk is a raw heap block, not a `Box`: a frame's pointer
/// comes from the block's address, never from a `&mut` to the whole chunk, which would invalidate the pointers of
/// the frames below it under Rust's aliasing models.
#[derive(Debug, Default)]
struct Stack {
    chunks: Vec<heap::Block>,
    chunk: usize,
    top: usize,
    /// Words of the live frames, and the most bytes they may take (the machine stack's size, #1120).
    live: u64,
    limit: u64,
}

impl Stack {
    /// Room for a frame of `words` registers, or `None` past the limit (a stack overflow).
    fn push(&mut self, words: usize) -> Option<(*mut Word, Mark)> {
        if (self.live + words as u64).saturating_mul(8) > self.limit {
            return None;
        }
        let mark = Mark { chunk: self.chunk, top: self.top };
        if let Some(chunk) = self.chunks.get_mut(self.chunk)
            && chunk.len() - self.top >= words
        {
            // SAFETY: `top + words` is within the chunk. `as_mut_ptr` borrows the block (its address), not its words.
            let regs = unsafe { chunk.as_mut_ptr().add(self.top) };
            self.top += words;
            self.live += words as u64;
            return Some((regs, mark));
        }
        // Chunks above the current one hold no live frame: a too small one is replaced.
        let next = if self.chunks.is_empty() { 0 } else { self.chunk + 1 };
        if self.chunks.get(next).is_none_or(|chunk| chunk.len() < words) {
            self.chunks.truncate(next);
            self.chunks.push(heap::Block::new(words.max(CHUNK), true));
        }
        self.chunk = next;
        self.top = words;
        self.live += words as u64;
        Some((self.chunks[next].as_mut_ptr(), mark))
    }

    fn pop(&mut self, mark: Mark, words: u32) {
        self.chunk = mark.chunk;
        self.top = mark.top;
        self.live -= u64::from(words);
    }
}

impl Interp {
    pub(crate) fn new(functions: usize) -> Self {
        Self {
            plans: (0..functions).map(|_| None).collect(),
            activations: Vec::new(),
            stack: Stack { limit: crate::STACK_BYTES, ..Stack::default() },
            tables: Vec::new(),
            table_of: std::collections::HashMap::new(),
            depth: 0,
            reentries: REENTRIES,
            tier: None,
            calls: vec![0; functions],
            edges: vec![0; functions],
            #[cfg(not(target_family = "wasm"))]
            hold: None,
        }
    }

    /// Count a call of `function`, which has no code: is it the one to compile it at? A loop that has no OSR entry
    /// (an async body's) or would lose its small-int version by one (#1113) is compiled at its first call.
    #[cfg(feature = "jit")]
    pub(crate) fn hot_call(&mut self, loaded: &crate::program::Loaded, function: usize) -> Hot {
        if self.tier.is_none() {
            return Hot::No;
        }
        let source = &loaded.program.functions[function];
        let hot = self.hot_closure_call(function);
        if self.calls[function] == 1
            && (crate::jit::small_loop(loaded, function) || (source.is_async && crate::jit::has_loop(source)))
        {
            return Hot::Now;
        }
        if hot { Hot::Soon } else { Hot::No }
    }

    /// Count a call of `function` through a closure with captures (#1517): is it the one to compile its closure
    /// entry at?
    #[cfg(feature = "jit")]
    pub(crate) fn hot_closure_call(&mut self, function: usize) -> bool {
        let Some(tier) = self.tier else { return false };
        let calls = &mut self.calls[function];
        if *calls == REFUSED {
            return false;
        }
        *calls = (*calls + 1).min(REFUSED - 1);
        *calls >= tier.calls
    }

    /// The JIT could not compile `function` (too large): the interpreter keeps it.
    #[cfg(feature = "jit")]
    pub(crate) fn refuse(&mut self, function: usize) {
        okkama_devtrace::event!("jit", "tier: function refused", function = function);
        self.calls[function] = REFUSED;
        self.edges[function] = REFUSED;
    }

    /// #1878: compile hot code of the functions that `may` names, and none of the others.
    #[cfg(all(feature = "jit", not(target_family = "wasm")))]
    pub(crate) fn tier_only(&mut self, tier: Tier, may: &[bool]) {
        self.tier = Some(tier);
        for (index, _) in may.iter().enumerate().filter(|(_, may)| !**may) {
            self.calls[index] = REFUSED;
            self.edges[index] = REFUSED;
        }
    }

    /// An activation that waits keeps only what it needs afterwards. Under a debugger it keeps everything: who looks at it may.
    fn forgets(&self) -> bool {
        #[cfg(not(target_family = "wasm"))]
        if self.hold.is_some() {
            return false;
        }
        self.tier.is_some()
    }

    /// Count a back edge of `function`: is it time to enter compiled code at the loop's header?
    #[cfg(feature = "jit")]
    fn hot_edge(&mut self, function: usize) -> bool {
        let Some(tier) = self.tier else { return false };
        let edges = &mut self.edges[function];
        if *edges == REFUSED {
            return false;
        }
        *edges = (*edges + 1).min(REFUSED - 1);
        *edges >= tier.edges
    }

    /// The code of `function`'s loop is being made: count some back edges before looking for it again.
    #[cfg(feature = "jit")]
    fn look_again(&mut self, function: usize) {
        if let Some(tier) = self.tier {
            self.edges[function] = tier.edges.saturating_sub(LOOK_AGAIN);
        }
    }

    /// The register stack takes at most `bytes` (a run's stack size; under a memory budget, capped by it).
    pub(crate) fn limit(&mut self, bytes: u64) {
        self.stack.limit = bytes;
    }

    /// #588: a session's extension added functions; the role tables are made again for its objects.
    pub(crate) fn extend(&mut self, functions: usize) {
        self.plans.resize_with(functions, || None);
        self.calls.resize(functions, 0);
        self.edges.resize(functions, 0);
        self.tables.clear();
        self.table_of.clear();
        for plan in self.plans.iter_mut() {
            // A plan's role sites name tables by index.
            if plan.as_ref().is_some_and(|plan| plan.prep.iter().any(|prep| matches!(prep, Prep::Role { .. }))) {
                *plan = None;
            }
        }
    }

    /// The roots of every active frame: each traced register, whatever its liveness. In a tiered run (#1520) an
    /// activation that waits for other code roots only what it needs afterwards, as the JIT's stack maps do: a function
    /// called once may wait for the rest of the run. Its dead registers are cleared: nothing visits a freed object when
    /// it goes on.
    pub(crate) fn roots(&self, functions: &[okkama_sparrow::Function], visit: &mut dyn FnMut(Word, Repr)) {
        for activation in &self.activations {
            let Some(plan) = &self.plans[activation.function as usize] else { continue };
            if activation.waiting != Waiting::No && self.forgets() {
                let wait = plan.wait(&functions[activation.function as usize], activation.pc, activation.waiting);
                for &register in wait.dead.iter() {
                    // SAFETY: as below; the activation reads none of them before it writes them.
                    unsafe { *activation.regs.add(register as usize) = crate::word::UNBOUND };
                }
                for &(register, repr) in wait.live.iter() {
                    // SAFETY: as below.
                    visit(unsafe { *activation.regs.add(register as usize) }, repr);
                }
                continue;
            }
            for &(register, repr) in plan.traced.iter() {
                // SAFETY: a live frame of `count` registers; traced indices are below it.
                visit(unsafe { *activation.regs.add(register as usize) }, repr);
            }
        }
    }

    /// What the debugger remembers is kept (#1879).
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn remembered(&self, loaded: &crate::program::Loaded, visit: &mut dyn FnMut(Word, Repr)) {
        let Some(history) = self.hold.as_ref().and_then(|hold| hold.history()) else { return };
        let mut objects = Vec::new();
        history.roots(|function, registers| {
            let kinds = &loaded.functions[function as usize].kinds;
            kinds.iter().zip(registers).filter(|(kind, _)| kind.traced()).for_each(|(kind, &word)| visit(word, kind.repr()));
        }, |object| objects.push(object));
        objects.into_iter().for_each(|object| visit(object, Repr::Ref));
    }

    /// Tell the debugger, if there is one, that activations were left ([`crate::debug::Hold::left`]).
    #[cfg(not(target_family = "wasm"))]
    fn left(&mut self, back: bool, heir: Option<(u32, Word)>) {
        if let Some(hold) = &mut self.hold {
            hold.left(self.activations.len(), self.activations.last().map(|below| below.function), back, heir);
        }
    }

    /// Leave every activation above `base`.
    fn pop_to(&mut self, base: usize) {
        while self.activations.len() > base {
            let activation = self.activations.pop().expect("an activation");
            self.stack.pop(activation.mark, activation.count);
        }
    }
}

/// #1331 (#1330 step 1): the runtime's interpreter behind a raw owner. Its activations and register stack are reached
/// through `*mut Interp` across entries (a runtime re-enters the interpreter above its own frames); a `Box` would be
/// retagged as unique at every deref, which kills (Stacked Borrows) or freezes (Tree Borrows) the pointers taken
/// before. The same size as the box it replaces (`Runtime.interp` keeps its layout).
#[repr(transparent)]
pub(crate) struct Owned(std::ptr::NonNull<Interp>);
impl Owned {
    pub(crate) fn new(interp: Interp) -> Self {
        Self(std::ptr::NonNull::from(Box::leak(Box::new(interp))))
    }
    /// The interpreter; every access goes through this pointer, never through a reference kept across a call.
    pub(crate) fn ptr(&self) -> *mut Interp {
        self.0.as_ptr()
    }
}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: made by `Box::leak` in `new`, dropped once.
        drop(unsafe { Box::from_raw(self.0.as_ptr()) });
    }
}
impl std::fmt::Debug for Owned {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // SAFETY: a live interpreter, read only for the duration of the call.
        unsafe { (*self.0.as_ptr()).fmt(f) }
    }
}

/// The runtime of `ctx` and its interpreter.
///
/// SAFETY: `ctx` is a live context whose runtime has an interpreter; the references are used only between calls
/// that reach the runtime through `ctx` themselves (helpers, natives), as machine code uses it.
unsafe fn parts<'a>(ctx: *mut Ctx) -> (&'a mut Runtime, *mut Interp) {
    // #1333: checked for a loan in debug builds (the interpreter derives it per instruction, so nothing is taken).
    let runtime = unsafe { crate::runtime::peek(ctx) };
    let interp: *mut Interp = runtime.interp.as_ref().expect("the interpreter").ptr();
    (runtime, interp)
}

/// Run synchronous `function` over `words` (the seam's interpreter branch): its result, with a failure or a stop
/// in `ctx.status` and the trace of the activations it left recorded.
pub(crate) fn invoke(ctx: *mut Ctx, function: usize, words: &[Word]) -> Word {
    okkama_devtrace::count!("interp", "entries from Rust");
    if deep(ctx) {
        return runtime::rt_stack_overflow(ctx);
    }
    let (_, interp) = unsafe { parts(ctx) };
    unsafe { (*interp).depth += 1 };
    let result = invoke_entered(ctx, function, words);
    unsafe { (*interp).depth -= 1 };
    result
}

/// The most entries from Rust that nest at once (#1122): each takes Rust stack (the loop, the helpers between),
/// whose overflow on wasm32 is a trap, not a failure; natively the stack limit decides (`deep`).
const REENTRIES: u32 = if cfg!(target_arch = "wasm32") { 200 } else { u32::MAX };

/// Is the Rust stack too deep for one more entry: below the context's stack limit, as the JIT's prologue checks
/// its SP, or past `REENTRIES` nested entries?
fn deep(ctx: *mut Ctx) -> bool {
    let marker = 0u8;
    if (&marker as *const u8 as u64) < unsafe { (*ctx).stack_limit } {
        return true;
    }
    let (_, interp) = unsafe { parts(ctx) };
    unsafe { (*interp).depth >= (*interp).reentries }
}

fn invoke_entered(ctx: *mut Ctx, function: usize, words: &[Word]) -> Word {
    let (runtime, interp) = unsafe { parts(ctx) };
    let source = &runtime.loaded.program.functions[function];
    if source.native.is_some() {
        return runtime::rt_native(ctx, function as u64, words.as_ptr(), words.len() as u64);
    }
    if source.intrinsic.is_some() {
        return crate::intrinsics::rt_intrinsic(ctx, function as u64, words.as_ptr(), words.len() as u64);
    }
    if source.is_async {
        // Callers make an async function's Future (`Runtime::future_new`) and run it through `resume`.
        let message = format!("{}: an async function is run as a Future, not called", source.symbol);
        return runtime::fatal(unsafe { &mut *ctx }, runtime, message);
    }
    let base = unsafe { (*interp).activations.len() };
    match enter(ctx, interp, function, words) {
        Entered::Frame => {}
        Entered::Stopped => {
            unsafe { (*interp).pop_to(base) };
            return 0;
        }
    }
    enter_loop(ctx, interp, base, 0)
}

/// Start or resume the async body of `frame` (#1122): its registers are the frame's (`tasks::REGISTERS`), so a
/// suspension writes the resume point and returns, and a resumption executes again the instruction that
/// suspended, as the JIT's body does. Every entry is a step. True while the body is pending.
pub(crate) fn resume(ctx: *mut Ctx, function: usize, frame: Word) -> bool {
    okkama_devtrace::count!("interp", "async bodies resumed");
    if deep(ctx) {
        runtime::rt_stack_overflow(ctx);
        return false;
    }
    let (runtime, interp) = unsafe { parts(ctx) };
    if let Err(message) = plan(runtime, interp, function) {
        runtime::fatal(unsafe { &mut *ctx }, runtime, message);
        return false;
    }
    let base = unsafe { (*interp).activations.len() };
    let mark = unsafe { Mark { chunk: (*interp).stack.chunk, top: (*interp).stack.top } };
    let regs = (frame + crate::tasks::REGISTERS) as *mut Word;
    unsafe { (*interp).activations.push(Activation { function: function as u32, pc: 0, regs, count: 0, mark, frame, waiting: Waiting::No }) };
    if step(ctx) {
        unsafe { (*interp).pop_to(base) };
        return false;
    }
    let start = match crate::tasks::get(frame, crate::tasks::RESUME) {
        0 => 0,
        resume => resume as usize - 1,
    };
    unsafe { (*interp).depth += 1 };
    let pending = enter_loop(ctx, interp, base, start) != 0;
    unsafe { (*interp).depth -= 1 };
    pending
}

enum Entered {
    /// A new activation is on top; the loop goes on in it.
    Frame,
    /// Its prologue stopped the run or failed (status set); nothing was pushed, or the push is undone by the
    /// caller's unwinding.
    Stopped,
}

/// Push an activation of body `function` with `words` as its parameters: the stack check, then the entry's step
/// (the JIT's prologue order). A stack overflow is a failure of the caller's instruction, so the callee is not in
/// the trace.
fn enter(ctx: *mut Ctx, interp: *mut Interp, function: usize, words: &[Word]) -> Entered {
    let (runtime, _) = unsafe { parts(ctx) };
    let plan = match plan(runtime, interp, function) {
        Ok(plan) => plan,
        Err(message) => {
            runtime::fatal(unsafe { &mut *ctx }, runtime, message);
            return Entered::Stopped;
        }
    };
    let interp = unsafe { &mut *interp };
    let count = plan.init.len();
    let Some((regs, mark)) = interp.stack.push(count) else {
        runtime::rt_stack_overflow(ctx);
        return Entered::Stopped;
    };
    // SAFETY: `count` fresh registers; the verifier gives every parameter a register below `count`.
    unsafe {
        std::ptr::copy_nonoverlapping(plan.init.as_ptr(), regs, count);
        let params = &runtime.loaded.program.functions[function].params;
        for (param, &word) in params.iter().zip(words) {
            *regs.add(param.0 as usize) = word;
        }
    }
    interp.activations.push(Activation { function: function as u32, pc: 0, regs, count: count as u32, mark, frame: 0, waiting: Waiting::No });
    if step(ctx) {
        return Entered::Stopped;
    }
    Entered::Frame
}

/// One budget step, when a budget is set: true when the run must stop.
#[inline(always)]
fn step(ctx: *mut Ctx) -> bool {
    {
        let runtime = unsafe { &*(*ctx).runtime };
        if !runtime.polled() || !runtime.budget.fuel.step() {
            return false;
        }
    }
    runtime::rt_poll(ctx);
    unsafe { (*ctx).status != OK }
}

/// The plan of `function`, made at its first call.
fn plan<'a>(runtime: &mut Runtime, interp: *mut Interp, function: usize) -> Result<&'a Plan, String> {
    // SAFETY: plans are boxed and kept while the runtime lives (an extension replaces only role plans, between
    // runs), so the reference outlives the loop that uses it.
    let interp = unsafe { &mut *interp };
    if let Some(plan) = &interp.plans[function] {
        return Ok(unsafe { &*(&**plan as *const Plan) });
    }
    let made = make_plan(runtime, interp, function)?;
    okkama_devtrace::count!("interp", "functions planned");
    let slot = &mut interp.plans[function];
    let plan: &Plan = slot.insert(Box::new(made));
    Ok(unsafe { &*(plan as *const Plan) })
}

fn make_plan(runtime: &mut Runtime, interp: &mut Interp, function: usize) -> Result<Plan, String> {
    let Runtime { loaded, heap, constants, literals, .. } = runtime;
    let program = &loaded.program;
    let source = &program.functions[function];
    let kinds = &loaded.functions[function].kinds;
    let init = kinds.iter().map(|kind| if *kind == Kind::Float { word::UNBOUND_RAW } else { word::UNBOUND }).collect();
    let traced = kinds.iter().enumerate().filter(|(_, kind)| kind.traced()).map(|(register, kind)| (register as u32, kind.repr())).collect();
    let ty = |register: &Register| program.ty(source.registers[register.0 as usize]);
    let stub_of = |object: usize, field: u32| -> Option<(Word, bool)> {
        if !loaded.may_hold_stub(object, field as usize) {
            return None;
        }
        let declared = program.objects[object].fields[field as usize].1;
        Some((word::unbound(Kind::of(program, declared).repr()), matches!(program.ty(declared), Some(Type::Bool))))
    };
    let bytes = |register: &Register| matches!(ty(register), Some(Type::Array(element)) if Kind::of(program, *element) == Kind::Byte);
    let unsupported = |pc: usize, instruction: &I| format!("{}:{pc}: {} is not supported by sparrow-core yet", source.symbol, instruction.mnemonic());
    let mut prep = Vec::with_capacity(source.code.len());
    for (pc, instruction) in source.code.iter().enumerate() {
        prep.push(match instruction {
            I::Const { value, .. } => Prep::Word(match value {
                Constant::Int(text) => {
                    let n: num_bigint::BigInt = text.parse().map_err(|_| "invalid integer constant".to_string())?;
                    literals.int(heap, constants, function, pc, n)
                }
                Constant::Bool(b) => Word::from(*b),
                Constant::Byte(b) => Word::from(*b),
                Constant::Char(c) => Word::from(u32::from(*c)),
                Constant::Float(bits) => *bits,
                Constant::Str(text) => literals.text(heap, constants, function, pc, text),
            }),
            other if crate::program::generic(other) || crate::program::failure_or_region(other) => {
                let (mut uses, mut def) = (Vec::new(), None);
                other.visit(&mut |access| match access {
                    okkama_sparrow::Access::Use(register) => uses.push(register),
                    okkama_sparrow::Access::Def(register) => def = Some(register),
                    _ => {}
                });
                Prep::Uses { uses: uses.into_boxed_slice(), def, region: crate::program::failure_or_region(other) }
            }
            I::ObjGet { object, field, .. } => match ty(object) {
                Some(Type::Object(declared)) => match stub_of(declared.0 as usize, *field) {
                    Some((stub, boolean)) => Prep::Stub { stub, boolean },
                    None => Prep::None,
                },
                _ => Prep::None,
            },
            I::VariantGet { value, case, field, .. } => match ty(value) {
                Some(Type::Variant(v)) => {
                    let object = program.variants[v.0 as usize].cases[*case as usize].1.0;
                    Prep::Case { object, stub: stub_of(object as usize, *field) }
                }
                _ => return Err(unsupported(pc, instruction)),
            },
            I::VariantNew { variant, case, .. } => Prep::Object(program.variants[variant.0 as usize].cases[*case as usize].1.0),
            I::VariantTag { value, .. } => match ty(value) {
                Some(Type::Variant(v)) => Prep::Object(program.variants[v.0 as usize].cases[0].1.0),
                _ => return Err(unsupported(pc, instruction)),
            },
            I::ObjNext { object, .. } => match ty(object) {
                Some(Type::Object(o) | Type::Successor(o)) => Prep::Object(o.0),
                _ => return Err(unsupported(pc, instruction)),
            },
            I::ArrayNew { dst, .. } => match ty(&dst.0) {
                Some(Type::Array(element)) if Kind::of(program, *element) == Kind::Byte => Prep::Array(runtime::ARRAY_BYTES),
                Some(Type::Array(element)) => Prep::Array(Kind::of(program, *element).repr() as u64),
                _ => return Err(unsupported(pc, instruction)),
            },
            I::ArrayGet { array, .. } | I::ArrayLookup { array, .. } if bytes(array) => Prep::Bytes,
            I::CallRole { role, slot, .. } => {
                let key = (role.0, *slot);
                let table = match interp.table_of.get(&key) {
                    Some(&table) => table,
                    None => {
                        interp.tables.push(crate::program::dispatch_table(program, role.0, *slot, program.objects.len()));
                        let table = (interp.tables.len() - 1) as u32;
                        interp.table_of.insert(key, table);
                        table
                    }
                };
                Prep::Role { table, asynchronous: crate::program::role_slot_is_async(program, *role, *slot) }
            }
            I::Call { function, .. } => {
                let callee = &program.functions[function.0 as usize];
                // FutureCompletions.completion reads its origins at the call (as the JIT does).
                let eager = callee.intrinsic.as_ref().is_some_and(|i| i.name == "okkama.collect.FutureCompletions.completion");
                Prep::Call(if callee.is_async && !eager {
                    Callee::Future
                } else if callee.native.is_some() {
                    Callee::Native
                } else if callee.intrinsic.is_some() {
                    Callee::Intrinsic
                } else {
                    Callee::Body
                })
            }
            _ => Prep::None,
        });
    }
    Ok(Plan { init, traced, prep: prep.into_boxed_slice(), live: Default::default(), waits: Default::default() })
}

/// The words of `registers` in `short`, or in `long` past its length.
#[inline(always)]
fn gather<'a>(regs: *const Word, registers: &[Register], short: &'a mut [Word; 16], long: &'a mut Vec<Word>) -> &'a [Word] {
    // SAFETY: verified register indices of the current frame.
    let read = |register: &Register| unsafe { *regs.add(register.0 as usize) };
    if registers.len() <= short.len() {
        for (slot, register) in short.iter_mut().zip(registers) {
            *slot = read(register);
        }
        &short[..registers.len()]
    } else {
        long.clear();
        long.extend(registers.iter().map(read));
        long
    }
}

/// The comparison `op` of an order.
#[inline(always)]
fn holds(op: Cmp, order: std::cmp::Ordering) -> bool {
    use std::cmp::Ordering::{Equal, Greater, Less};
    match op {
        Cmp::Eq => order == Equal,
        Cmp::Ne => order != Equal,
        Cmp::Lt => order == Less,
        Cmp::Le => order != Greater,
        Cmp::Gt => order == Greater,
        Cmp::Ge => order != Less,
    }
}

/// Two inline integers' exact operation, when its result is inline too; `None` takes the helper (`rt_int`), as
/// the JIT's overflow and divisor checks do.
#[inline(always)]
fn small_arithmetic(op: u64, left: Word, right: Word) -> Option<Word> {
    if left & right & 1 == 0 {
        return None;
    }
    let (a, b) = ((left as i64) >> 1, (right as i64) >> 1);
    match op {
        runtime::INT_ADD => word::small(a + b),
        runtime::INT_SUB => word::small(a - b),
        runtime::INT_MUL => a.checked_mul(b).and_then(word::small),
        // Divisors 0 and -1 go to the exact path.
        _ if b == 0 || b == -1 => None,
        runtime::INT_MOD => word::small(a % b),
        _ => word::small(a / b),
    }
}

/// Element `position` (in bounds) of `array`: a byte of a packed array, a flat or shared word, or a trie's.
#[inline(always)]
fn element(ctx: *mut Ctx, array: Word, header: u64, position: u64, bytes: bool) -> Word {
    // SAFETY: a live array with `position` inside it; the layouts are the heap's (see `jit::Emitter::element`).
    unsafe {
        if bytes {
            let first = if header & heap::SHARED != 0 { *((array + 8) as *const Word) } else { array + 8 };
            return Word::from(*((first + position) as *const u8));
        }
        if header & (heap::SHARED | heap::TRIE) == 0 {
            *((array + 8 + position * 8) as *const Word)
        } else if header & heap::SHARED != 0 {
            *((*((array + 8) as *const Word) + position * 8) as *const Word)
        } else {
            crate::ops::rt_trie_get(ctx, array, position)
        }
    }
}

/// A new cell of `words` words: from its class's free list, else through `rt_allocate` (a collection when due,
/// the memory budget's refusal as 0), as the JIT's inline allocation.
#[inline(always)]
fn allocate(ctx: *mut Ctx, words: usize) -> Word {
    if let Some(class) = Heap::class_of(words) {
        let head = unsafe { (*(*ctx).runtime).heap.free_head(class) };
        // SAFETY: the free list's head and its cells' second words are the heap's (see `Heap::allocate_class`).
        unsafe {
            let cell = *head;
            if cell != 0 {
                *head = *((cell + 8) as *const Word);
                return cell;
            }
        }
    }
    runtime::rt_allocate(ctx, words as u64)
}

/// A new object's resource identity, when its type can reach a destroy (the JIT's plain path).
#[inline(always)]
fn created(ctx: *mut Ctx, descriptor: u32, object: Word) {
    let due = {
        let runtime = unsafe { &*(*ctx).runtime };
        runtime.resources.enabled && runtime.resources.flags[descriptor as usize]
    };
    if due {
        crate::failures::rt_created(ctx, u64::from(descriptor), object);
    }
}

/// A program failure with `message` (what `rt_trap` makes).
#[cold]
#[inline(never)]
fn trap(ctx: *mut Ctx, message: &str) {
    let runtime = unsafe { &mut *(*ctx).runtime };
    let failure = runtime.failure_new(FailureKind::Program(message.to_owned()));
    unsafe {
        (*ctx).failure = failure;
        (*ctx).status = FAILED;
    }
}

/// `arr.get` outside the array: the failure names the index and the length (#1470, what `rt_index_trap` makes).
#[cold]
#[inline(never)]
fn index_trap(ctx: *mut Ctx, index: Word, length: u64) {
    let message = crate::texts::array_index(unsafe { &(*(*ctx).runtime).heap }, index, length);
    trap(ctx, &message);
}

/// The failure or stop of the innermost activation at `pc`, as the JIT's `check` after each instruction that may
/// fail: each activation the failure reaches is recorded (once, at the instruction it is at), then the first
/// handler covering that instruction takes it — the activations above it are left, the status is OK again, the
/// handler's edge is taken (a step when it goes back) and its register gets the failure. True when a handler
/// caught it: its activation is innermost, at the handler's target. Otherwise (no handler, or a stop: FATAL and
/// EXHAUSTED pass every handler) every activation above `base` is left.
#[cold]
#[inline(never)]
fn unwind(ctx: *mut Ctx, interp: *mut Interp, base: usize, pc: usize) -> bool {
    // #1331: no reference to the runtime or the interpreter lives across a helper (`rt_trace` derives its own from
    // `ctx`): each use takes a fresh one.
    let runtime: *mut Runtime = unsafe { (*ctx).runtime };
    macro_rules! it {
        () => {
            unsafe { &mut *interp }
        };
    }
    if unsafe { (*ctx).status } == FAILED {
        let top = it!().activations.len() - 1;
        it!().activations[top].pc = pc as u32;
        #[cfg(not(target_family = "wasm"))]
        let heeded = it!().hold.as_ref().is_some_and(|hold| hold.heeds());
        for index in (base..=top).rev() {
            let Activation { function, pc, regs, frame, .. } = it!().activations[index];
            // #1515: an async body may go on in compiled code at its next resumption: both name it by its heap frame.
            let activation = if frame != 0 { frame } else { regs as u64 };
            #[cfg(not(target_family = "wasm"))]
            if heeded && raised(ctx, interp, index) {
                break;
            }
            runtime::rt_trace(ctx, u64::from(function), u64::from(pc), activation);
            let source: *const okkama_sparrow::Function = unsafe { &(&(*runtime).loaded.program.functions)[function as usize] };
            // SAFETY: the code and handlers are never mutated while they run (as for `rt_exec`).
            let source = unsafe { &*source };
            let Some(handler) = source.handlers.iter().find(|h| (h.start..h.end).contains(&pc)) else { continue };
            okkama_devtrace::count!("interp", "failures caught");
            it!().pop_to(index + 1);
            unsafe { (*ctx).status = OK };
            let target = &handler.target;
            if target.pc <= pc && step(ctx) {
                break;
            }
            // The edge's moves read the old registers; the failure is written last.
            let read = |register: &Register| unsafe { *regs.add(register.0 as usize) };
            let moved: Vec<Word> = target.moves.iter().map(|(_, source)| read(source)).collect();
            for ((register, _), value) in target.moves.iter().zip(moved) {
                unsafe { *regs.add(register.0 as usize) = value };
            }
            unsafe { *regs.add(handler.failure.0 as usize) = (*ctx).failure };
            it!().activations[index].pc = target.pc;
            it!().activations[index].waiting = Waiting::No;
            #[cfg(not(target_family = "wasm"))]
            it!().left(false, None);
            return true;
        }
    }
    #[cfg(not(target_family = "wasm"))]
    let heir = it!().hold.is_some().then(|| heir(unsafe { &*runtime }, it!().activations[base].frame)).flatten();
    it!().pop_to(base);
    #[cfg(not(target_family = "wasm"))]
    it!().left(false, heir);
    false
}

/// The loop of this run: a debugger's has one of its own (#1865), so that an ordinary one checks nothing for it.
#[inline(always)]
fn enter_loop(ctx: *mut Ctx, interp: *mut Interp, base: usize, start: usize) -> Word {
    #[cfg(not(target_family = "wasm"))]
    if unsafe { (*interp).hold.is_some() } {
        return run::<true>(ctx, interp, base, start);
    }
    run::<false>(ctx, interp, base, start)
}

/// The innermost activation of `ctx` is at a place of its debugger: true when the debugger ended the run.
#[cfg(not(target_family = "wasm"))]
#[cold]
#[inline(never)]
fn held(ctx: *mut Ctx, interp: *mut Interp) -> bool {
    // SAFETY: as for `run`; the hold runs no code of the program, so nothing else reaches the interpreter meanwhile.
    let Interp { activations, hold, .. } = unsafe { &mut *interp };
    let (runtime, _) = unsafe { parts(ctx) };
    let stopped: &Runtime = runtime;
    let frames = |most| frames(activations, most, stopped);
    let at = activations.last().expect("an activation");
    let at = crate::debug::Frame { function: at.function, pc: at.pc };
    if hold.as_mut().expect("a debugger").arrive(at, activations.len(), frames, stopped) == crate::debug::After::Go {
        return false;
    }
    runtime.exhaust(unsafe { &mut *ctx }, crate::budget::Exhausted::Interrupted);
    true
}

/// The action that goes on when that of the Future `frame` is over, if it waits for it: its function and its Future.
#[cfg(not(target_family = "wasm"))]
#[cold]
fn heir(runtime: &Runtime, frame: Word) -> Option<(u32, Word)> {
    let heir = (frame != 0).then(|| runtime.heir(frame)).flatten()?;
    Some((runtime.function_of(heir) as u32, heir))
}

/// What the debugger sees of the `most` innermost activations, the innermost first.
#[cfg(not(target_family = "wasm"))]
fn frames<'r>(activations: &[Activation], most: usize, runtime: &'r Runtime) -> Vec<crate::debug::Active<'r>> {
    activations.iter().rev().take(most).map(|at| {
        let count = runtime.loaded.program.functions[at.function as usize].registers.len();
        // SAFETY: the registers of an activation, and each is a root, so the collector leaves what they name. Nothing of the
        // program runs while the debugger looks at them.
        let registers = unsafe { std::slice::from_raw_parts(at.regs.cast_const(), count) };
        crate::debug::Active { at: crate::debug::Frame { function: at.function, pc: at.pc }, registers, future: at.frame }
    }).collect()
}

/// The failure of `ctx` is about to reach the activation `index` (#1869), and every one above is still there: true when the
/// debugger stopped the run at it and ended it.
#[cfg(not(target_family = "wasm"))]
#[cold]
#[inline(never)]
fn raised(ctx: *mut Ctx, interp: *mut Interp, index: usize) -> bool {
    // SAFETY: as for `held`.
    let Interp { activations, hold, .. } = unsafe { &mut *interp };
    let (runtime, _) = unsafe { parts(ctx) };
    let hold = hold.as_mut().expect("a debugger");
    let at = crate::debug::Frame { function: activations[index].function, pc: activations[index].pc };
    let stopped: &Runtime = runtime;
    let Some(failure) = stopped.failure(unsafe { (*ctx).failure }) else { return false };
    // `test.skip` ends its test with a failure that says so.
    if stopped.host.as_ref().is_some_and(|host| host.test_skipped.is_some()) || !hold.meets(failure, at.function) {
        return false;
    }
    if hold.raised(at, index + 1, &frames(activations, usize::MAX, stopped), failure, stopped) == crate::debug::After::Go {
        return false;
    }
    runtime.exhaust(unsafe { &mut *ctx }, crate::budget::Exhausted::Interrupted);
    true
}

/// The loop: run the activation on top until the one at `base` returns (its result) or the run fails or stops
/// (0, the status set, every activation above `base` left).
///
/// `ctx` and `interp` as for [`parts`]; the activation at `base` was just entered. `HELD`: the run has a debugger.
fn run<const HELD: bool>(ctx: *mut Ctx, interp: *mut Interp, base: usize, start: usize) -> Word {
    let runtime: *mut Runtime = unsafe { (*ctx).runtime };
    macro_rules! rt {
        () => {
            unsafe { &mut *runtime }
        };
    }
    macro_rules! it {
        () => {
            unsafe { &mut *interp }
        };
    }
    let mut short: [Word; 16] = [0; 16];
    let mut long = Vec::new();
    let mut moved = Vec::new();
    // The current activation, held in locals.
    let mut function: usize;
    let mut code: &[I];
    let mut regs: *mut Word;
    let mut prep: &[Prep];
    let mut pc: usize = start;
    // The heap frame of the activation when it is an async body's (#1122).
    let mut this: Word;
    macro_rules! load {
        () => {{
            let activation = *it!().activations.last().expect("an activation");
            function = activation.function as usize;
            // SAFETY: the code is never mutated while it runs (as for `rt_exec`), and plans outlive the loop.
            let source: *const [I] = rt!().loaded.program.functions[function].code.as_slice();
            code = unsafe { &*source };
            let planned: *const [Prep] = it!().plans[function].as_ref().expect("a plan").prep.as_ref();
            prep = unsafe { &*planned };
            regs = activation.regs;
            this = activation.frame;
        }};
    }
    load!();
    // #1878: a debugger that stops where errors arise shows the whole way there, and machine code is not in it.
    #[cfg(feature = "jit")]
    macro_rules! interprets {
        () => {{
            #[cfg(not(target_family = "wasm"))]
            let interprets = HELD && it!().hold.as_ref().is_some_and(|hold| hold.heeds());
            #[cfg(target_family = "wasm")]
            let interprets = false;
            interprets
        }};
    }
    macro_rules! get {
        ($register:expr) => {
            unsafe { *regs.add($register.0 as usize) }
        };
    }
    macro_rules! set {
        ($register:expr, $value:expr) => {{
            let value = $value;
            unsafe { *regs.add($register.0 as usize) = value };
        }};
    }
    // The failure or stop of this instruction: on at a handler that caught it, or out of this entry.
    macro_rules! fail {
        () => {{
            if unwind(ctx, interp, base, pc) {
                load!();
                pc = it!().activations.last().expect("the handler's activation").pc as usize;
                continue;
            }
            return 0;
        }};
    }
    // After anything that may fail or stop.
    macro_rules! check {
        () => {
            if unsafe { (*ctx).status } != OK {
                fail!();
            }
        };
    }
    // #1520: a helper that runs other code for this instruction, maybe for long: the activation waits meanwhile.
    macro_rules! waits {
        ($helper:expr) => {{
            let activation = it!().activations.last_mut().expect("an activation");
            activation.pc = pc as u32;
            activation.waiting = Waiting::Helper;
            let result = $helper;
            it!().activations.last_mut().expect("an activation").waiting = Waiting::No;
            result
        }};
    }
    // After an await-like helper: pending leaves the async body (the base) to resume at this instruction; ready
    // defines `$dst` from `scratch`.
    macro_rules! suspend_unless_ready {
        ($outcome:expr, $dst:expr) => {{
            if $outcome == crate::tasks::AWAIT_PENDING {
                if it!().forgets() {
                    // #1520: a suspended body keeps what its continuation reads, as the JIT's does.
                    let source = &rt!().loaded.program.functions[function];
                    let plan = it!().plans[function].as_ref().expect("a plan");
                    for register in (0..source.registers.len()).filter(|&register| !plan.live_before(source, pc, register)) {
                        // SAFETY: a register of the frame.
                        unsafe { *regs.add(register) = 0 };
                    }
                }
                crate::tasks::set(this, crate::tasks::RESUME, pc as u64 + 1);
                #[cfg(not(target_family = "wasm"))]
                if HELD && let Some(hold) = &mut it!().hold {
                    hold.parks(base + 1, this);
                }
                it!().pop_to(base);
                return 1;
            }
            if let Some(dst) = $dst {
                set!(dst.0, unsafe { (*ctx).scratch });
            }
        }};
    }
    // Take an edge, then define `$register` as `$word` (a found element, a caught payload).
    macro_rules! jump_then {
        ($target:expr, $register:expr, $word:expr) => {{
            let target: &Target = $target;
            let word: Word = $word;
            if (target.pc as usize) <= pc && step(ctx) {
                fail!();
            }
            moved.clear();
            moved.extend(target.moves.iter().map(|(_, source)| get!(source)));
            for ((register, _), &value) in target.moves.iter().zip(&moved) {
                set!(register, value);
            }
            set!($register, word);
            pc = target.pc as usize;
            continue;
        }};
    }
    #[cfg(feature = "jit")]
    macro_rules! define_result {
        ($value:expr) => {{
            let dst = match &code[pc] {
                I::Call { dst, .. } | I::CallRole { dst, .. } | I::CallFn { dst, .. } => *dst,
                I::CallCap { dst, .. } => Some(*dst),
                other => unreachable!("a return into {}", other.mnemonic()),
            };
            if let Some(dst) = dst {
                set!(dst.0, $value);
            }
        }};
    }
    // Take an edge: a back-edge is a step; the moves read every source before they write.
    macro_rules! jump {
        ($target:expr) => {{
            let target: &Target = $target;
            if (target.pc as usize) <= pc && step(ctx) {
                fail!();
            }
            match target.moves.as_slice() {
                [] => {}
                [(dst, source)] => set!(dst, get!(source)),
                moves => {
                    moved.clear();
                    moved.extend(moves.iter().map(|(_, source)| get!(source)));
                    for ((dst, _), &value) in moves.iter().zip(&moved) {
                        set!(dst, value);
                    }
                }
            }
            #[cfg(feature = "jit")]
            if (target.pc as usize) <= pc && this == 0 && !interprets!() && it!().hot_edge(function) {
                // A collection while it compiles sees this activation's registers.
                let entry = match crate::jit::promote_loop(rt!(), function, target.pc as usize) {
                    Ok(crate::jit::Promotion::Code(entry)) => Some(entry),
                    Ok(crate::jit::Promotion::Later) => {
                        it!().look_again(function);
                        None
                    }
                    Err(_) => {
                        it!().refuse(function);
                        None
                    }
                };
                if let Some(entry) = entry {
                    // The next call of this function takes its ordinary code.
                    let hot = it!().tier.map_or(0, |tier| tier.calls);
                    it!().calls[function] = it!().calls[function].max(hot);
                    let activation = it!().activations.pop().expect("an activation");
                    // Its registers stay on the register stack until it returns: their address names the activation in
                    // traces (`rt_trace`) before and after the transfer, so no other activation may have it meanwhile.
                    // SAFETY: an OSR entry takes the registers' address.
                    let value = unsafe { crate::jit::invoke(entry, ctx, &[activation.regs as u64]) };
                    it!().stack.pop(activation.mark, activation.count);
                    if it!().activations.len() == base {
                        return value;
                    }
                    it!().activations.last_mut().expect("an activation").waiting = Waiting::No;
                    load!();
                    pc = it!().activations.last().expect("an activation").pc as usize;
                    check!();
                    define_result!(value);
                    pc += 1;
                    continue;
                }
            }
            pc = target.pc as usize;
            continue;
        }};
    }
    // Call body `callee` with `$words` (gathered): a new activation, or the failure of this instruction.
    macro_rules! call_body {
        ($callee:expr, $words:expr) => {{
            it!().activations.last_mut().expect("an activation").pc = pc as u32;
            #[cfg(feature = "jit")]
            if it!().tier.is_some() && !interprets!() && let Some(entry) = rt!().promoted($callee) {
                call_code!(entry, $words);
            }
            call_frame!($callee, $words)
        }};
    }
    // Call compiled code from the interpreter; its result or failure is this instruction's.
    #[cfg(feature = "jit")]
    macro_rules! call_code {
        ($entry:expr, $words:expr) => {{
            // SAFETY: a published entry takes the context and these words.
            it!().activations.last_mut().expect("an activation").waiting = Waiting::Callee;
            let value = unsafe { crate::jit::invoke($entry, ctx, $words) };
            it!().activations.last_mut().expect("an activation").waiting = Waiting::No;
            check!();
            define_result!(value);
            pc += 1;
            continue;
        }};
    }
    // Interpret body `callee` in a new activation.
    macro_rules! call_frame {
        ($callee:expr, $words:expr) => {{
            it!().activations.last_mut().expect("an activation").pc = pc as u32;
            match enter(ctx, interp, $callee, $words) {
                Entered::Frame => {
                    // The callee has the arguments in its registers.
                    let caller = it!().activations.len() - 2;
                    it!().activations[caller].waiting = Waiting::Callee;
                    load!();
                    pc = 0;
                    continue;
                }
                // A failed prologue (a stack overflow) is this instruction's failure: the callee is not in the
                // trace. An entry's step that stopped the run leaves every activation, the callee's too.
                Entered::Stopped => fail!(),
            }
        }};
    }
    // A dynamic call of `callee` (role, closure, cap): a native or an intrinsic through its helper, a body in a new
    // activation; the result, when there is one at once, goes to `$dst`.
    macro_rules! call_dynamic {
        ($callee:expr, $words:expr, $dst:expr) => {{
            let callee: usize = $callee;
            let source = &rt!().loaded.program.functions[callee];
            if source.native.is_some() || source.intrinsic.is_some() {
                let words: &[Word] = $words;
                let result = if source.native.is_some() {
                    runtime::rt_native(ctx, callee as u64, words.as_ptr(), words.len() as u64)
                } else {
                    waits!(crate::intrinsics::rt_intrinsic(ctx, callee as u64, words.as_ptr(), words.len() as u64))
                };
                check!();
                if let Some(dst) = $dst {
                    set!(dst.0, result);
                }
                pc += 1;
                continue;
            }
            if source.is_async {
                // The JIT cannot compile an async native or intrinsic either.
                let message = format!("{}: async natives and intrinsics are driven, not compiled", source.symbol);
                runtime::fatal(unsafe { &mut *ctx }, rt!(), message);
                fail!();
            }
            call_body!(callee, $words)
        }};
    }
    loop {
        #[cfg(not(target_family = "wasm"))]
        if HELD {
            // A `destroy` or a callback runs inside an instruction that no call published.
            it!().activations.last_mut().expect("an activation").pc = pc as u32;
            let depth = it!().activations.len();
            if it!().hold.as_mut().is_some_and(|hold| hold.looks(function, pc, depth, this)) && held(ctx, interp) {
                fail!();
            }
        }
        let instruction = &code[pc];
        #[cfg(test)]
        tests::executed(instruction.mnemonic());
        match instruction {
            I::Const { dst, .. } => {
                let Prep::Word(word) = prep[pc] else { unreachable!("a const has its word") };
                set!(dst.0, word);
            }
            I::Move { dst, source } => set!(dst.0, get!(source)),
            I::IntAdd { dst, left, right }
            | I::IntSub { dst, left, right }
            | I::IntMul { dst, left, right }
            | I::IntMod { dst, left, right }
            | I::IntDiv { dst, left, right } => {
                let op = match instruction {
                    I::IntAdd { .. } => runtime::INT_ADD,
                    I::IntSub { .. } => runtime::INT_SUB,
                    I::IntMul { .. } => runtime::INT_MUL,
                    I::IntMod { .. } => runtime::INT_MOD,
                    _ => runtime::INT_DIV,
                };
                let (l, r) = (get!(left), get!(right));
                let value = match small_arithmetic(op, l, r) {
                    Some(value) => value,
                    None => {
                        let value = runtime::rt_int(ctx, op, l, r);
                        check!();
                        value
                    }
                };
                set!(dst.0, value);
            }
            I::IntCmp { op, dst, left, right } => {
                let (l, r) = (get!(left), get!(right));
                let order = if l & r & 1 == 1 {
                    // Tagging keeps the order of inline integers.
                    (l as i64).cmp(&(r as i64))
                } else {
                    runtime::rt_int_order(ctx, l, r).cmp(&0)
                };
                set!(dst.0, Word::from(holds(*op, order)));
            }
            I::BoolNot { dst, operand } => set!(dst.0, get!(operand) ^ 1),
            I::BoolCmp { op, dst, left, right } | I::ByteCmp { op, dst, left, right } | I::CharCmp { op, dst, left, right } => {
                let order = (get!(left) as i64).cmp(&(get!(right) as i64));
                set!(dst.0, Word::from(holds(*op, order)));
            }
            I::FloatAdd { dst, left, right }
            | I::FloatSub { dst, left, right }
            | I::FloatMul { dst, left, right }
            | I::FloatDiv { dst, left, right } => {
                let (lw, rw) = (get!(left), get!(right));
                let (l, r) = (f64::from_bits(lw), f64::from_bits(rw));
                let (value, op) = match instruction {
                    I::FloatAdd { .. } => (l + r, crate::scalar::FLOAT_ADD),
                    I::FloatSub { .. } => (l - r, crate::scalar::FLOAT_SUB),
                    I::FloatMul { .. } => (l * r, crate::scalar::FLOAT_MUL),
                    _ => (l / r, crate::scalar::FLOAT_DIV),
                };
                let bits = if value.abs() <= f64::MAX {
                    value.to_bits()
                } else {
                    let bits = runtime::rt_float(ctx, op, lw, rw);
                    check!();
                    bits
                };
                set!(dst.0, bits);
            }
            I::FloatNeg { dst, operand } => set!(dst.0, (-f64::from_bits(get!(operand))).to_bits()),
            I::FloatAbs { dst, operand } => set!(dst.0, f64::from_bits(get!(operand)).abs().to_bits()),
            I::FloatCmp { op, dst, left, right } => {
                let (l, r) = (f64::from_bits(get!(left)), f64::from_bits(get!(right)));
                let flag = match op {
                    Cmp::Eq => l == r,
                    Cmp::Ne => l != r,
                    Cmp::Lt => l < r,
                    Cmp::Le => l <= r,
                    Cmp::Gt => l > r,
                    Cmp::Ge => l >= r,
                };
                set!(dst.0, Word::from(flag));
            }
            I::StrConcat { dst, left, right } => {
                let text = runtime::rt_concat(ctx, get!(left), get!(right));
                check!();
                set!(dst.0, text);
            }
            I::StrConcatN { dst, parts } => {
                let words = gather(regs, parts, &mut short, &mut long);
                let text = runtime::rt_concat_n(ctx, words.as_ptr(), words.len() as u64);
                check!();
                set!(dst.0, text);
            }
            I::ArrayNew { dst, elements } => {
                let Prep::Array(repr) = prep[pc] else { unreachable!("arr.new has its representation") };
                let words = gather(regs, elements, &mut short, &mut long);
                let array = runtime::rt_array(ctx, repr, words.as_ptr(), words.len() as u64);
                check!();
                set!(dst.0, array);
            }
            I::ArrayLen { dst, array } => {
                let header = rt!().heap.header_of(get!(array));
                set!(dst.0, ((header >> 32) << 1) | 1);
            }
            I::ArrayGet { dst, array, index } | I::ArrayLookup { array, index, value: dst, .. } => {
                let (array, index) = (get!(array), get!(index));
                let header = rt!().heap.header_of(array);
                let position = (index as i64 >> 1) as u64;
                // Unsigned: a negative position is outside too.
                let inside = index & 1 == 1 && position < header >> 32;
                if let I::ArrayLookup { found, missing, .. } = instruction {
                    if !inside {
                        jump!(missing);
                    }
                    // The edge's moves read the old registers; the element is written last.
                    jump_then!(found, dst.0, element(ctx, array, header, position, matches!(prep[pc], Prep::Bytes)));
                }
                if !inside {
                    index_trap(ctx, index, header >> 32);
                    fail!();
                }
                set!(dst.0, element(ctx, array, header, position, matches!(prep[pc], Prep::Bytes)));
            }
            // #1168: a fieldless value of a shareable type is its one shared instance.
            I::ObjNew { dst, object, fields } if fields.is_empty() && rt!().heap.shared_object(object.0).is_some() => {
                let shared = rt!().heap.shared_object(object.0).expect("shareable");
                set!(dst.0, shared);
            }
            I::ObjNew { dst, object, fields } => {
                let words = rt!().heap.object_words(object.0, fields.len());
                let pointer = allocate(ctx, words);
                if pointer == 0 {
                    fail!();
                }
                // A fresh cell of `words` words; the fields are read after the allocation.
                store(pointer, heap::header(heap::OBJECT, Repr::Raw, object.0));
                for (i, field) in fields.iter().enumerate() {
                    store(pointer + 8 + i as u64 * 8, get!(field));
                }
                set!(dst.0, pointer);
                created(ctx, object.0, pointer);
            }
            I::VariantNew { dst, fields, .. } => {
                let Prep::Object(object) = prep[pc] else { unreachable!("variant.new has its case") };
                if fields.is_empty()
                    && let Some(shared) = rt!().heap.shared_object(object)
                {
                    set!(dst.0, shared);
                    pc += 1;
                    continue;
                }
                let words = rt!().heap.object_words(object, fields.len());
                let pointer = allocate(ctx, words);
                if pointer == 0 {
                    fail!();
                }
                store(pointer, heap::header(heap::OBJECT, Repr::Raw, object));
                for (i, field) in fields.iter().enumerate() {
                    store(pointer + 8 + i as u64 * 8, get!(field));
                }
                set!(dst.0, pointer);
                created(ctx, object, pointer);
            }
            I::ObjGet { dst, object, field } => {
                let value = load(get!(object) + 8 + u64::from(*field) * 8);
                let value = match prep[pc] {
                    Prep::Stub { stub, boolean } if value == stub => {
                        if !boolean {
                            stub_read(ctx, function, pc);
                            fail!();
                        }
                        1
                    }
                    _ => value,
                };
                set!(dst.0, value);
            }
            I::ObjInit { object, field, value } => {
                #[cfg(not(target_family = "wasm"))]
                if HELD && let Some(history) = it!().hold.as_mut().and_then(|hold| hold.remembers()) {
                    history.binds(get!(object), *field as usize, rt!().heap.field(get!(object), *field as usize));
                }
                store(get!(object) + 8 + u64::from(*field) * 8, get!(value));
            }
            I::ObjNext { dst, object, updates } => {
                let Prep::Object(declared) = prep[pc] else { unreachable!("obj.next has its object") };
                let count = rt!().loaded.program.objects[declared as usize].fields.len();
                let words = rt!().heap.object_words(declared, count);
                let pointer = allocate(ctx, words);
                if pointer == 0 {
                    fail!();
                }
                let source = get!(object);
                // The header and fields of the source, into a fresh cell of the same layout.
                for word_index in 0..=count {
                    let value = match updates.iter().find(|(f, _)| *f as usize + 1 == word_index) {
                        Some((_, register)) => get!(register),
                        None => load(source + word_index as u64 * 8),
                    };
                    store(pointer + word_index as u64 * 8, value);
                }
                set!(dst.0, pointer);
                created(ctx, declared, pointer);
            }
            I::RoleWrap { dst, source, .. } | I::VariantOf { dst, source, .. } => set!(dst.0, get!(source)),
            I::VariantTag { dst, value } => {
                let Prep::Object(first) = prep[pc] else { unreachable!("variant.tag has its first case") };
                let descriptor = u64::from(heap::payload(rt!().heap.header_of(get!(value))));
                set!(dst.0, (descriptor.wrapping_sub(u64::from(first)) << 1) | 1);
            }
            I::VariantGet { dst, value, field, .. } => {
                let Prep::Case { object, stub } = prep[pc] else { unreachable!("variant.get has its case") };
                let pointer = get!(value);
                if heap::payload(rt!().heap.header_of(pointer)) != object {
                    trap(ctx, crate::texts::INACTIVE_CASE);
                    fail!();
                }
                let read = load(pointer + 8 + u64::from(*field) * 8);
                let read = match stub {
                    Some((stub, boolean)) if read == stub => {
                        if !boolean {
                            stub_read(ctx, function, pc);
                            fail!();
                        }
                        1
                    }
                    _ => read,
                };
                set!(dst.0, read);
            }
            I::Call { dst, function: callee, args } => {
                let Prep::Call(kind) = prep[pc] else { unreachable!("a call has its callee") };
                let callee = callee.0 as usize;
                let words = gather(regs, args, &mut short, &mut long);
                let result = match kind {
                    Callee::Body => call_body!(callee, words),
                    Callee::Future => crate::tasks::rt_future_new(ctx, callee as u64, words.as_ptr(), words.len() as u64),
                    Callee::Native => runtime::rt_native(ctx, callee as u64, words.as_ptr(), words.len() as u64),
                    Callee::Intrinsic => waits!(crate::intrinsics::rt_intrinsic(ctx, callee as u64, words.as_ptr(), words.len() as u64)),
                };
                check!();
                if let Some(dst) = dst {
                    set!(dst.0, result);
                }
            }
            I::CallRole { dst, receiver, args, .. } => {
                let Prep::Role { table, asynchronous } = prep[pc] else { unreachable!("call.role has its table") };
                let object = get!(receiver);
                let descriptor = heap::payload(rt!().heap.header_of(object)) as usize;
                let callee = it!().tables[table as usize][descriptor];
                if callee == u64::MAX {
                    runtime::fatal(unsafe { &mut *ctx }, rt!(), format!("call.role: no implementation for descriptor {descriptor}"));
                    fail!();
                }
                // The receiver, then the arguments.
                let words: &[Word] = if args.len() < short.len() {
                    short[0] = object;
                    for (slot, arg) in short[1..].iter_mut().zip(args) {
                        *slot = get!(arg);
                    }
                    &short[..=args.len()]
                } else {
                    long.clear();
                    long.push(object);
                    long.extend(args.iter().map(|arg| get!(arg)));
                    &long
                };
                if asynchronous {
                    // Async witnesses: the call makes a cold Future of the method.
                    let future = crate::tasks::rt_future_new(ctx, callee, words.as_ptr(), words.len() as u64);
                    check!();
                    if let Some(dst) = dst {
                        set!(dst.0, future);
                    }
                } else {
                    call_dynamic!(callee as usize, words, *dst);
                }
            }
            I::CallCap { dst, cap, ty, field } => {
                let Some(&(_, callee)) = rt!().loaded.program.caps[ty.0 as usize].fields.get(*field as usize) else {
                    runtime::fatal(unsafe { &mut *ctx }, rt!(), format!("call.cap: no field {field}"));
                    fail!();
                };
                let receiver = [get!(cap)];
                if rt!().loaded.program.functions[callee.0 as usize].is_async {
                    let future = crate::tasks::rt_future_new(ctx, u64::from(callee.0), receiver.as_ptr(), 1);
                    check!();
                    set!(dst.0, future);
                } else {
                    call_dynamic!(callee.0 as usize, &receiver, Some(*dst));
                }
            }
            I::Closure { dst, function: callee, captures } => {
                let words = gather(regs, captures, &mut short, &mut long);
                let closure = runtime::rt_closure(ctx, u64::from(callee.0), words.as_ptr(), words.len() as u64);
                check!();
                set!(dst.0, closure);
            }
            I::CallFn { dst, callee, args } => {
                // `rt_call_closure`'s rule: the captures fill the first parameters; an async function makes its
                // cold Future.
                let closure = get!(callee);
                let target = heap::payload(rt!().heap.header_of(closure)) as usize;
                let Some(mut entry) = rt!().invocations.get(target).copied() else {
                    runtime::fatal(unsafe { &mut *ctx }, rt!(), "invalid closure function".into());
                    fail!();
                };
                if rt!().closure_bridge_reference {
                    let source = &rt!().loaded.program.functions[target];
                    entry.params = source.params.len() as u32;
                    entry.is_async = source.is_async;
                }
                let Some(captured) = (entry.params as usize).checked_sub(args.len()) else {
                    runtime::fatal(unsafe { &mut *ctx }, rt!(), "closure argument count exceeds parameter count".into());
                    fail!();
                };
                long.clear();
                // #1517: a hot closure is called through its entry, as from compiled code.
                #[cfg(feature = "jit")]
                let mut interpret = false;
                #[cfg(feature = "jit")]
                if it!().tier.is_some() && !interprets!() && !entry.is_async {
                    it!().activations.last_mut().expect("an activation").pc = pc as u32;
                    match rt!().closure_target(closure, target, captured) {
                        runtime::ClosureTarget::Entry(code) => {
                            long.extend(args.iter().map(|arg| get!(arg)));
                            long.push(closure);
                            call_code!(code, &long);
                        }
                        runtime::ClosureTarget::Interpret => interpret = true,
                        runtime::ClosureTarget::Function => {}
                    }
                }
                long.extend((0..captured).map(|i| rt!().heap.capture(closure, i)));
                long.extend(args.iter().map(|arg| get!(arg)));
                #[cfg(feature = "jit")]
                if interpret {
                    call_frame!(target, &long);
                }
                if entry.is_async {
                    // Calling an async action makes its cold Future.
                    let future = rt!().future_new(target, &long);
                    if let Some(dst) = dst {
                        set!(dst.0, future);
                    }
                } else {
                    call_dynamic!(target, &long, *dst);
                }
            }
            I::Return { value } => {
                let value = value.map_or(0, |register| get!(register));
                if this != 0 {
                    #[cfg(not(target_family = "wasm"))]
                    let heir = if HELD { heir(rt!(), this) } else { None };
                    // An async body's outcome is reserved; `run_body` settles its Future (#587). It is the base.
                    crate::tasks::rt_complete(ctx, this, value);
                    it!().pop_to(base);
                    #[cfg(not(target_family = "wasm"))]
                    if HELD {
                        it!().left(true, heir);
                    }
                    return 0;
                }
                let activation = it!().activations.pop().expect("an activation");
                it!().stack.pop(activation.mark, activation.count);
                #[cfg(not(target_family = "wasm"))]
                if HELD {
                    it!().left(true, None);
                }
                if it!().activations.len() == base {
                    return value;
                }
                it!().activations.last_mut().expect("an activation").waiting = Waiting::No;
                load!();
                pc = it!().activations.last().expect("an activation").pc as usize;
                let dst = match &code[pc] {
                    I::Call { dst, .. } | I::CallRole { dst, .. } | I::CallFn { dst, .. } => *dst,
                    I::CallCap { dst, .. } => Some(*dst),
                    other => unreachable!("a return into {}", other.mnemonic()),
                };
                if let Some(dst) = dst {
                    set!(dst.0, value);
                }
            }
            I::Jump { target } => jump!(target),
            I::Branch { condition, then_target, else_target } => {
                if get!(condition) != 0 {
                    jump!(then_target)
                } else {
                    jump!(else_target)
                }
            }
            I::MapLookup { map, key, value, found, missing } => {
                let present = runtime::rt_map_find(ctx, function as u64, pc as u64, get!(map), get!(key));
                if present == 0 {
                    jump!(missing);
                }
                jump_then!(found, value.0, unsafe { (*ctx).scratch });
            }
            I::Throw { value } => {
                runtime::rt_throw(ctx, get!(value));
                fail!();
            }
            I::Trap { message, .. } => {
                trap(ctx, message);
                fail!();
            }
            I::Unreachable {} => {
                trap(ctx, crate::texts::UNREACHABLE);
                fail!();
            }
            I::FutSpawn { dst, future } => {
                let spawned = crate::tasks::rt_spawn(ctx, get!(future));
                check!();
                set!(dst.0, spawned);
            }
            I::Fut { op, dst, future } => {
                let result = crate::tasks::rt_fut(ctx, *op as u64, get!(future));
                check!();
                if let Some(dst) = dst {
                    set!(dst.0, result);
                }
            }
            I::ResourcePin { value } => crate::failures::rt_resource_pin(ctx, get!(value)),
            I::ResourceLeave { value } => {
                crate::failures::rt_resource_leave(ctx, get!(value));
                check!();
            }
            // The failure in a handler's register against the caught type: its payload, or the next test.
            I::Catch { failure, value, handler, next, .. } => {
                let matched = crate::failures::rt_catch(ctx, function as u64, pc as u64, get!(failure));
                if matched != 0 {
                    jump_then!(handler, value.0, unsafe { (*ctx).scratch });
                }
                jump!(next);
            }
            // #1122: an await-like helper of the async body `this`: ready (its value, if any, in `scratch`), failed
            // (the status), or pending: the body records where to resume, this very instruction, and leaves.
            I::Await { dst, future } | I::AwaitTake { dst, future } => {
                let outcome = if matches!(instruction, I::AwaitTake { .. }) {
                    waits!(crate::tasks::rt_await_take(ctx, this, get!(future)))
                } else {
                    waits!(crate::tasks::rt_await(ctx, this, get!(future)))
                };
                check!();
                suspend_unless_ready!(outcome, *dst);
            }
            I::RegionSettle { region, keep } => {
                let keep = keep.map_or(word::UNBOUND, |keep| get!(keep));
                let outcome = waits!(crate::tasks::rt_region_settle(ctx, this, get!(region), keep, word::UNBOUND));
                check!();
                suspend_unless_ready!(outcome, None::<okkama_sparrow::Dst>);
            }
            I::RegionSettleUnwind { dst, region, failure } => {
                let outcome = waits!(crate::tasks::rt_region_settle(ctx, this, get!(region), word::UNBOUND, get!(failure)));
                check!();
                suspend_unless_ready!(outcome, Some(*dst));
            }
            I::ResourceSettle { value } => {
                let outcome = waits!(crate::tasks::rt_resource_settle(ctx, this, get!(value), word::UNBOUND));
                check!();
                suspend_unless_ready!(outcome, None::<okkama_sparrow::Dst>);
            }
            I::ResourceSettleUnwind { dst, value, failure } => {
                let outcome = waits!(crate::tasks::rt_resource_settle(ctx, this, get!(value), get!(failure)));
                check!();
                suspend_unless_ready!(outcome, Some(*dst));
            }
            other => {
                let Prep::Uses { uses, def, region } = &prep[pc] else {
                    let message = format!("{}:{pc}: {} is not supported by sparrow-core yet", rt!().loaded.program.functions[function].symbol, other.mnemonic());
                    runtime::fatal(unsafe { &mut *ctx }, rt!(), message);
                    fail!();
                };
                let words = gather(regs, uses, &mut short, &mut long);
                let result = if *region {
                    crate::failures::rt_failure_op(ctx, function as u64, pc as u64, words.as_ptr())
                } else {
                    crate::ops::rt_exec(ctx, function as u64, pc as u64, words.as_ptr(), uses.as_ptr(), uses.len() as u64)
                };
                check!();
                if let Some(def) = def {
                    set!(def, result);
                }
            }
        }
        pc += 1;
    }
}

/// A word of the heap at `address` (a verified field or header of a live cell).
#[inline(always)]
fn load(address: Word) -> Word {
    // SAFETY: the verifier and the heap's layouts put `address` inside a live cell.
    unsafe { *(address as *const Word) }
}

/// Write a word of a cell being built or initialized (see [`load`]).
#[inline(always)]
fn store(address: Word, value: Word) {
    // SAFETY: as for `load`.
    unsafe { *(address as *mut Word) = value }
}

/// #1076: a read of a field that still holds the stub of `undef` (not a `bool`): the program fails.
#[cold]
#[inline(never)]
fn stub_read(ctx: *mut Ctx, function: usize, pc: usize) {
    let runtime = unsafe { &*(*ctx).runtime };
    let program = &runtime.loaded.program;
    let source = &program.functions[function];
    let ty = |register: &Register| program.ty(source.registers[register.0 as usize]);
    let (object, field) = match &source.code[pc] {
        I::ObjGet { object, field, .. } => match ty(object) {
            Some(Type::Object(declared)) => (declared.0 as usize, *field),
            _ => unreachable!("a checked obj.get reads an object"),
        },
        I::VariantGet { value, case, field, .. } => match ty(value) {
            Some(Type::Variant(v)) => (program.variants[v.0 as usize].cases[*case as usize].1.0 as usize, *field),
            _ => unreachable!("a checked variant.get reads a variant"),
        },
        _ => unreachable!("a stub check of a field read"),
    };
    let declared = &program.objects[object];
    let message = crate::texts::unbound_field(&declared.fields[field as usize].0, &declared.name);
    trap(ctx, &message);
}

#[cfg(test)]
#[path = "interp_tests.rs"]
mod tests;
