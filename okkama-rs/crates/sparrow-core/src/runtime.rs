//! Runtime state shared with machine code, runtime helpers called from it, and
//! root enumeration for the collector.
//!
//! Generated code receives a [`Ctx`] pointer. A failure sets `status` (and
//! `failure`), and every caller checks it after each call or helper, so
//! failures unwind through machine frames without Rust unwinding. Helpers that
//! may allocate collect at their end when the heap asks for it; roots are the
//! machine frames above the helper (found through frame records and Cranelift
//! stack maps), runtime constants and the context.
#![allow(unsafe_code)]

use crate::Error;
use crate::heap::{self, Heap, Integer, Payload};
use crate::program::{Kind, Loaded};
use crate::budget::Exhausted;
use crate::word::{Repr, UNBOUND, Word};
use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};

pub const OK: u64 = 0;
/// A language failure is pending in `Ctx::failure`.
pub const FAILED: u64 = 1;
/// The engine stopped (unsupported construct, internal invariant).
pub const FATAL: u64 = 2;
/// A budget ran out or the host interrupted the run (`budget`); like
/// `FATAL`, it unwinds every activation without handlers.
pub const EXHAUSTED: u64 = 3;
/// Stack kept below the limit machine code checks: room for one frame
/// (`jit::MAX_FRAME`) and the Rust helpers it calls.
pub const STACK_HEADROOM: u64 = 1 << 20;

/// Shared with machine code; offsets come from `offset_of!`.
#[repr(C)]
#[derive(Debug)]
pub struct Ctx {
    pub status: u64,
    pub stack_limit: u64,
    pub failure: Word,
    pub runtime: *mut Runtime,
    /// Frame pointer of the Rust function that entered machine code; the
    /// collector's frame walk ends there.
    pub entry_frame: u64,
    /// Second result of helpers that return a flag (a found map value).
    pub scratch: Word,
}

/// A language failure value: what failed, where it passed, what caused it.
#[derive(Debug)]
pub struct Failure {
    pub kind: FailureKind,
    /// (function, pc) of each activation it unwound through, innermost first;
    /// at most `TRACE_LIMIT` of them, the rest only counted (#1009). Past the
    /// limit the last `TRACE_TAIL` slots are a ring of the outermost
    /// activations seen so far (#1034): read it through [`Failure::sites`].
    pub trace: Vec<(u32, u32)>,
    /// Activations between the head and the tail of the trace, not recorded.
    pub trace_omitted: u64,
    pub cause: Option<Word>,
    pub secondary: Vec<Word>,
    last_frame: Option<(u32, u64)>,
}
#[derive(Debug)]
pub enum FailureKind {
    Cancelled,
    /// A `NativeFailure` object from a provider.
    Native(Word),
    Thrown(Word),
    Program(String),
    Panic(String),
}
impl Payload for Failure {
    fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        if let FailureKind::Thrown(value) | FailureKind::Native(value) = self.kind {
            visit(value, Repr::Ref);
        }
        for &word in self.cause.iter().chain(&self.secondary) {
            visit(word, Repr::Ref);
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// #588: the capacities of a session runtime: functions (the invocation table) and object descriptors (the role
/// dispatch tables).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacities {
    pub functions: usize,
    pub objects: usize,
}

/// One stable invocation record per function, shared with generated static,
/// role and async calls. Only `code` changes, after code/maps publication.
/// Captures are a per-closure prefix, not a per-function count: the same
/// function may be closed over different prefixes with different fn types.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct Invocation {
    pub code: u64,
    pub params: u32,
    pub is_async: bool,
}

impl Invocation {
    fn capture_count(self, count: u64) -> Result<usize, &'static str> {
        if count > u64::from(self.params) {
            return Err("closure argument count exceeds parameter count");
        }
        // count <= params < 2^32, before conversion/subtraction.
        Ok(self.params as usize - count as usize)
    }
}

/// The runtime of one program.
///
/// Layout rule (0.7.3 micro regression, #1320; docs/map/decisions.md): `repr(C)` keeps the declared order, so the hot
/// fields (read per instruction, call, await or allocation) come first and keep their offsets when a field is added.
/// A new field goes into the cold part at the end; a new hot field at the end of the hot part, with a micro A/B. A hot
/// path never holds a `Runtime` by value (`worker::spawn` is out of line for this): on `ops::rt_exec`'s frame its size
/// set the stack every generic instruction probed. `layout_tests` guards the order.
#[derive(Debug)]
#[repr(C)]
pub struct Runtime {
    pub heap: Heap,
    pub loaded: Loaded,
    #[cfg(feature = "jit")]
    pub jit: crate::jit::Jit,
    /// #1149: vectors `split` and `replace` keep across calls (cleared before each use).
    pub(crate) scratch_offsets: Vec<usize>,
    pub(crate) scratch_ranges: Vec<(usize, usize)>,
    pub(crate) scratch_words: Vec<Word>,
    /// Stable allocation embedded in machine code; code is 0 until compiled.
    pub invocations: Box<[Invocation]>,
    /// Constants embedded in machine code; always roots.
    pub constants: Vec<(Word, Repr)>,
    /// Values held by Rust while machine code runs (entry arguments, results).
    pub roots: Vec<(Word, Repr)>,
    /// `const` arrays and maps (#153), built at their first read; each is
    /// then also in `constants`, so it stays a root.
    pub globals: Vec<Option<Word>>,
    pub resources: crate::failures::Resources,
    /// Async frames ready to resume; spawned tasks; frames running on the
    /// machine stack (innermost last). All are roots.
    pub ready: std::collections::VecDeque<Word>,
    pub spawned: Vec<Word>,
    pub running: Vec<Word>,
    /// Sleeping drivers by deadline; roots.
    pub timers: Vec<(crate::clock::Instant, Word)>,
    /// Async primitive state by owning object (see `primitives`).
    pub states: crate::word::FastMap<Word, crate::primitives::State>,
    /// Native provider of each function, resolved once.
    pub natives: Vec<Option<okkama_runtime_abi::Native>>,
    pub(crate) external: Vec<Option<std::rc::Rc<crate::host::native_ext::Binding>>>,
    /// Intrinsic of each function, resolved once.
    pub intrinsics: Vec<Option<crate::intrinsics::Intrinsic>>,
    /// Objects whose state the runtime holds, by descriptor (#956): `==` compares them by identity.
    pub(crate) held: Vec<bool>,
    /// Native provider state; taken out while a provider runs.
    pub(crate) host: Option<Box<crate::host::Heap>>,
    pub io: crate::io::Io,
    /// Event counts by name when `SPARROW_CORE_STATS` is set (diagnostics).
    pub stats: Option<Box<std::collections::HashMap<String, u64>>>,
    /// Budgets of the next run (`budget::Limits`); set before it starts.
    pub limits: crate::budget::Limits,
    /// A native panicked: the runtime's state is unknown and it runs nothing more.
    pub poisoned: bool,
    pub(crate) budget: Budget,
    /// #1120: the interpreter, when `SPARROW_CORE_INTERPRET` chose it at construction; then no function is ever
    /// compiled, every code address stays 0, and the collector finds the roots of active frames in its register
    /// stack instead of machine frames. One engine per runtime: stacks are never mixed.
    pub(crate) interp: Option<crate::interp::Owned>,
    // ---- Cold: off the per-op path (setup, shutdown, diagnostics, rare async bookkeeping). ----
    /// #588: the capacities of a session runtime (`Runtime::session`), which `extend` grows within.
    capacities: Option<Capacities>,
    /// #588: the session region (what the REPL's variables own) and the values the last cell kept; GC roots.
    session: (Option<Word>, Option<Word>),
    /// Same-binary diagnostic control, read once at runtime construction.
    pub(crate) closure_bridge_reference: bool,
    pub fatal: Option<String>,
    /// The last failure `describe` reported, as the OCS protocol sees it.
    pub uncaught: Option<crate::Uncaught>,
    /// #1317: (member, failure) of the result destroys that failed when a discarding group let go of a member, in
    /// order, to report at the end of the run unless someone awaited the member since (roots).
    pub(crate) let_go_failures: Vec<(Word, Word)>,
    /// #1943: the failures of tasks that nothing awaits.
    pub(crate) lost: Box<crate::lost::Lost>,
    /// #1346: finished children whose result pins (`pin_result_borrows`) a closing region keeps until its destroys,
    /// async ones included, have all run: (that region, the child). Cold: only closes with such children touch it.
    pub(crate) result_pins: Vec<(Word, Word)>,
    /// #1347: each channel's live packet (the region owning its unread messages) to its channel, so that a capability
    /// entering or leaving another channel's packet is counted (`Channel::in_packets`). Cold: only capabilities of
    /// channels that change owner, and packets made or closed, touch it.
    pub(crate) channel_packets: Box<crate::word::FastMap<Word, std::rc::Weak<std::cell::RefCell<crate::primitives::Channel>>>>,
    /// #1320: the spawned and let-go tasks that failed, by failure record, until the failure is delivered or the
    /// task leaves `spawned` and `let_go_failures` (which keep every word here alive): `delivered` finds the tasks a
    /// record carries without scanning `spawned`.
    pub(crate) failed_tasks: Box<crate::word::FastMap<Word, crate::tasks::FailedTasks>>,
    /// When this runtime was made: `--stats` reports the run's wall time, so
    /// machine code ≈ run − compile − collection (#55).
    created: crate::clock::Instant,
    /// The command (`sparrow`, FILE.spb) process workers run; empty
    /// when the embedder configured none.
    pub worker_command: Vec<std::ffi::OsString>,
    /// Workers run in this instance, each on a runtime of its own (#1127: `worker_emulated`): always without the
    /// host; with it, for an embedding that asks (the playground's native run), instead of processes.
    pub emulated_workers: bool,
    /// #1222: the word of each program literal already made, by its instruction, and of each engine text, by
    /// content (`literals`); every word there is also in `constants`.
    pub(crate) literals: Box<crate::literals::Literals>,
    /// #1396: bumped wherever a frame the end proved its own may stop being so (`Runtime::end_changed`): the end's
    /// memo (`end_memo`) holds for one value of it.
    pub(crate) end_epoch: u64,
    /// #1396: the frames the program's end proved its own (`of_the_end`), with its switches and step count.
    pub(crate) end_memo: Box<crate::tasks::EndMemo>,
    /// The Future the scheduler runs for, while it does: a debugger shows it as the program's own task (#1876).
    pub(crate) main: Word,
}

/// Budget state of the current run.
#[derive(Debug, Default)]
pub(crate) struct Budget {
    pub exhausted: Option<Exhausted>,
    steps_left: Option<u64>,
    /// Size of the slice given at the last refill.
    slice: u64,
    meter: Option<crate::budget::Meter>,
    pub written: u64,
    /// Steps left in the current slice; machine code polls below zero.
    pub fuel: crate::budget::Fuel,
    /// The memory budget caps the machine stack: overflowing it is running
    /// out of memory (#241).
    pub stack_capped: bool,
    /// #1129: whether code polls the fuel cell (entries and back-edges), fixed at this runtime's first run. The
    /// JIT compiles it into each function and the interpreter reads it at each step, so both take it from here.
    pub polled: Option<bool>,
}

/// Frame pointer of the calling function's own frame record. The JIT's root walk
/// follows frame records from a helper; without the JIT nothing reads it (0, #1124:
/// the `asm!` exists for aarch64 and x86_64 only).
#[cfg(feature = "jit")]
macro_rules! frame_pointer {
    () => {{
        let frame: u64;
        // SAFETY: reads the frame pointer register of the current function.
        #[cfg(target_arch = "aarch64")]
        unsafe {
            std::arch::asm!("mov {}, x29", out(reg) frame)
        };
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::asm!("mov {}, rbp", out(reg) frame)
        };
        frame
    }};
}
#[cfg(not(feature = "jit"))]
macro_rules! frame_pointer {
    () => {
        0u64
    };
}

impl Runtime {
    /// A runtime for a loaded program. A `Loaded` is verified by construction
    /// outside the crate (`Loaded::verified`, #1009).
    pub fn new(loaded: Loaded) -> Result<Self, Error> {
        Self::with_limits(loaded, crate::budget::Limits::default())
    }

    /// Bind the embedding's extensions before any function can run.
    pub fn with_limits(loaded: Loaded, limits: crate::budget::Limits) -> Result<Self, Error> {
        crate::contracts::check(&loaded)?;
        Self::checked(loaded, limits)
    }

    /// The same for a program that `contracts::check` has passed.
    pub(crate) fn checked(loaded: Loaded, mut limits: crate::budget::Limits) -> Result<Self, Error> {
        limits.load_extensions()?;
        let mut runtime = Self::assemble(loaded)?;
        if !limits.extensions.is_empty() {
            runtime.external = crate::ext::bind(&runtime.loaded, &limits.extensions, runtime.host.as_mut().expect("native host"))?;
        }
        runtime.limits = limits;
        Ok(runtime)
    }

    /// #588: a runtime that later programs may extend (`extend`), within `capacities`. Machine code embeds the
    /// invocation table's base and each role dispatch table's base, so both are allocated at their capacity now
    /// and never relocated.
    pub fn session(loaded: Loaded, capacities: Capacities) -> Result<Self, Error> {
        Self::session_with_limits(loaded, capacities, crate::budget::Limits::default())
    }

    /// A session with the embedding's static extension registry.
    pub fn session_with_limits(mut loaded: Loaded, capacities: Capacities, limits: crate::budget::Limits) -> Result<Self, Error> {
        crate::contracts::check(&loaded)?;
        loaded.check_every_field();
        let functions = loaded.program.functions.len();
        if functions > capacities.functions || loaded.program.objects.len() > capacities.objects {
            return Err(Error("the program exceeds the session's capacities".into()));
        }
        let mut runtime = Self::with_limits(loaded, limits)?;
        let empty = Invocation { code: 0, params: 0, is_async: false };
        let mut invocations = vec![empty; capacities.functions];
        invocations[..functions].copy_from_slice(&runtime.invocations);
        runtime.invocations = invocations.into_boxed_slice();
        #[cfg(feature = "jit")]
        {
            runtime.jit.cold.object_capacity = capacities.objects;
        }
        runtime.capacities = Some(capacities);
        Ok(runtime)
    }

    /// Does this runtime run everything in the interpreter (it never compiles hot code, #1515)?
    pub(crate) fn interprets_only(&self) -> bool {
        self.tier().is_none() && self.interp.is_some()
    }

    /// #1515: the thresholds of a run that compiles its hot code.
    pub(crate) fn tier(&self) -> Option<crate::Tier> {
        // SAFETY: the interpreter's state lives as long as the runtime; a copy is read.
        self.interp.as_ref().and_then(|interp| unsafe { (*interp.ptr()).tier })
    }

    /// #1121: run on `engine` from now on, whatever `SPARROW_CORE_INTERPRET` said; before anything ran (a runtime
    /// never mixes the two engines' frames).
    pub fn use_engine(&mut self, engine: crate::Engine) {
        debug_assert!(self.invocations.iter().all(|entry| entry.code == 0), "an engine is chosen before code runs");
        self.interp = match engine {
            #[cfg(feature = "jit")]
            crate::Engine::Jit => {
                self.jit.cold.tiered = false;
                None
            }
            #[cfg(feature = "jit")]
            crate::Engine::Tiered(tier) => {
                self.jit.cold.tiered = true;
                let mut interp = crate::interp::Interp::new(self.loaded.program.functions.len());
                interp.tier = Some(tier);
                Some(crate::interp::Owned::new(interp))
            }
            crate::Engine::Interpreter => {
                #[cfg(feature = "jit")]
                {
                    self.jit.cold.tiered = false;
                }
                // #1122: its frames trace every register; nothing has been allocated with the old layouts' frames.
                self.loaded.without_pointer_free();
                self.heap.relayout(self.loaded.layouts());
                Some(crate::interp::Owned::new(crate::interp::Interp::new(self.loaded.program.functions.len())))
            }
        };
    }

    /// #1865: a debugger holds this run, which is on the interpreter.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn hold(&mut self, hold: Box<crate::debug::Hold>) {
        let interp = self.interp.as_ref().expect("the interpreter").ptr();
        // SAFETY: a live interpreter, and nothing of it runs: before the run, or while its scheduler waits.
        unsafe { (*interp).hold = Some(hold) };
    }

    /// #1878: what the debugger of this run cannot see is compiled when it is hot, as in any run.
    #[cfg(all(feature = "jit", not(target_family = "wasm")))]
    pub(crate) fn tier_unseen(&mut self, tier: crate::Tier) {
        let interp = self.interp.as_ref().expect("the interpreter").ptr();
        // SAFETY: as for `hold`.
        let interp = unsafe { &mut *interp };
        let closed = interp.hold.as_mut().expect("a debugger").closed(&self.loaded.program);
        interp.tier_only(tier, &closed);
        self.jit.cold.tiered = true;
    }

    /// The debugger's hold, for another run or for [`Runtime::idles`].
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn release(&mut self) -> Option<Box<crate::debug::Hold>> {
        // SAFETY: as for `hold`.
        self.interp.as_ref().and_then(|interp| unsafe { (*interp.ptr()).hold.take() })
    }

    /// Whether a debugger holds this run.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn is_held(&self) -> bool {
        // SAFETY: as for `hold`, and this only reads.
        self.interp.as_ref().is_some_and(|interp| unsafe { (*interp.ptr()).hold.is_some() })
    }

    /// A debugger gives each task a number (#1876).
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn tell_spawned(&mut self, future: Word) {
        let Some(interp) = &self.interp else { return };
        // SAFETY: as for `hold`: the interpreter waits in the helper that spawns.
        if let Some(hold) = unsafe { &mut (*interp.ptr()).hold } {
            hold.spawned(future);
        }
    }

    /// A debugger that looks back shows an object as it was before its destructor began (#1879).
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn tell_destroyed(&mut self, object: Word) {
        let Some(interp) = &self.interp else { return };
        // SAFETY: as for `tell_spawned`.
        if let Some(history) = unsafe { &mut (*interp.ptr()).hold }.as_mut().and_then(|hold| hold.remembers()) {
            history.destroys(object);
        }
    }

    /// No task is ready (#1867): true when the debugger, if there is one, ended the run.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn idles(&mut self, ctx: *mut Ctx) -> bool {
        let Some(mut hold) = self.release() else { return false };
        let after = hold.idles(self);
        self.hold(hold);
        if after == crate::debug::After::Go {
            return false;
        }
        self.exhaust(unsafe { &mut *ctx }, Exhausted::Interrupted);
        true
    }

    /// A new closure of `closure`'s function over the same captures (`worker.bind`).
    pub(crate) fn closure_copy(&mut self, closure: Word) -> Word {
        let function = heap::payload(self.heap.header_of(closure));
        let words = self.heap.layouts().closures[function as usize].len() - 1;
        let captures: Vec<Word> = (0..words).map(|i| self.heap.capture(closure, i)).collect();
        self.heap.closure_new(function, &captures)
    }

    /// The root Future of an async entry leaves the GC roots once its run is over.
    fn drop_root(&mut self, root: Word) {
        if let Some(index) = self.roots.iter().rposition(|&(word, _)| word == root) {
            self.roots.remove(index);
        }
    }

    /// #588: a cell's kept values become the session's: what the previous kept values own and `kept` still
    /// reaches moves to a new session region, what the cell made and `kept` reaches is adopted, and the old
    /// region closes with what no variable keeps any more (dropped and rebound variables), destroys in their
    /// usual order. `kept` stays rooted until the next call. A destroy's failure is returned after all of them ran.
    pub fn session_keep(self: &mut Box<Self>, kept: Word) -> Result<(), Error> {
        self.roots.push((kept, Repr::Ref));
        let region = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + crate::failures::REGION_SLOTS]);
        self.roots.pop();
        let old = self.session.0.replace(region);
        self.session.1 = Some(kept);
        if let Some(old) = old {
            self.region_transfer(old, region, kept);
        }
        self.region_add(region, kept, true);
        match old {
            Some(old) => self.close_session_region(old),
            None => Ok(()),
        }
    }

    /// #588: `:reset` and exit: the session region closes; every value it owns is destroyed once.
    pub fn session_close(self: &mut Box<Self>) -> Result<(), Error> {
        self.session.1 = None;
        match self.session.0.take() {
            Some(region) => self.close_session_region(region),
            None => Ok(()),
        }
    }

    fn close_session_region(self: &mut Box<Self>, region: Word) -> Result<(), Error> {
        let marker = 0u8;
        let mut ctx = Ctx {
            status: OK,
            stack_limit: (&marker as *const u8 as u64).saturating_sub(crate::stack_bytes().saturating_sub(STACK_HEADROOM)),
            failure: UNBOUND,
            runtime: self.ctx_root(),
            entry_frame: frame_pointer!(),
            scratch: UNBOUND,
        };
        self.roots.push((region, Repr::Ref));
        let failure = self.region_close(&mut ctx, region, &[], None);
        self.roots.pop();
        match failure {
            Some(failure) => Err(Error(self.describe(&mut ctx, failure))),
            None if ctx.status == OK => Ok(()),
            None => Err(Error(self.fatal.clone().unwrap_or_else(|| "engine failure".into()))),
        }
    }

    /// #588: extend a session runtime with `program`, which must begin with the loaded program: every published
    /// function, object, type, role, variant, cap and global, its function metadata, its trace layouts and its
    /// ownership metadata unchanged; only new entries after them. Prepared on copies, then committed by steps that
    /// cannot fail, so a rejected extension leaves the runtime exactly as it was. Compiled code keeps working:
    /// it refers only to published indices, through tables that are never relocated.
    pub fn extend(&mut self, program: okkama_sparrow::Program) -> Result<(), Error> {
        let Some(capacities) = self.capacities else {
            return Err(Error("only a session runtime can be extended".into()));
        };
        if self.poisoned {
            return Err(Error("internal error: the runtime is unusable after a panic in a native".into()));
        }
        // ---- prepare: nothing live changes ----
        program.verify().map_err(|error| Error(error.to_string()))?;
        let mut loaded = Loaded::new(program);
        // #1122: the interpreter's runtime loaded without the pointer-free proofs, and so does its extension, or
        // its function metadata and frame layouts would differ from the published ones in every function. #1515: a run
        // that compiles its hot code keeps the proofs.
        if self.interprets_only() {
            loaded.without_pointer_free();
        }
        loaded.check_every_field();
        crate::contracts::check(&loaded)?;
        let external = crate::ext::bind(&loaded, &self.limits.extensions, self.host.as_mut().expect("native host"))?;
        let (old, new) = (&self.loaded.program, &loaded.program);
        let prefix = |what: &str, same: bool| if same { Ok(()) } else {
            Err(Error(format!("the extension changes published {what}")))
        };
        prefix("types", new.types.starts_with(&old.types))?;
        prefix("enums", new.enums.starts_with(&old.enums))?;
        prefix("roles", new.roles.starts_with(&old.roles))?;
        prefix("objects", new.objects.starts_with(&old.objects))?;
        prefix("variants", new.variants.starts_with(&old.variants))?;
        prefix("handles", new.handles.starts_with(&old.handles))?;
        prefix("caps", new.caps.starts_with(&old.caps))?;
        prefix("globals", new.globals.starts_with(&old.globals))?;
        prefix("functions", new.functions.starts_with(&old.functions))?;
        // Ownership first: turning resources on also changes every frame's layout, and this is the reason to say.
        let resources = crate::failures::Resources::new(new);
        prefix("ownership metadata", self.resources.metadata_prefix_of(&resources))?;
        prefix("function metadata", loaded.functions.starts_with(&self.loaded.functions))?;
        let layouts = loaded.layouts();
        let published = self.heap.layouts();
        prefix("object layouts", layouts.objects.starts_with(&published.objects))?;
        prefix("closure layouts", layouts.closures.starts_with(&published.closures))?;
        prefix("frame layouts", layouts.frames.starts_with(&published.frames))?;
        // #1168: a published type keeps its sharing; an extension that makes it held (or otherwise unshareable)
        // would leave its shared instance where a fresh one is required.
        let held = held_objects(new);
        let shareable = shareable_objects(new, &held, &layouts);
        let published = shareable_objects(old, &self.held, self.heap.layouts());
        prefix("object sharing", shareable.starts_with(&published))?;
        let (functions, objects) = (new.functions.len(), new.objects.len());
        if functions > capacities.functions {
            return Err(Error(format!("the session holds at most {} functions", capacities.functions)));
        }
        if objects > capacities.objects {
            return Err(Error(format!("the session holds at most {} object types", capacities.objects)));
        }
        let from = old.functions.len();
        let records = new.functions[from..].iter().map(|f| {
            Ok(Invocation {
                code: 0,
                params: u32::try_from(f.params.len()).map_err(|_| Error("too many function parameters".into()))?,
                is_async: f.is_async,
            })
        }).collect::<Result<Vec<_>, Error>>()?;
        let natives: Vec<_> = new.functions[from..].iter()
            .map(|f| f.native.as_deref().and_then(okkama_runtime_abi::Native::resolve)).collect();
        let intrinsics: Vec<_> = new.functions[from..].iter()
            .map(|f| f.intrinsic.as_ref().and_then(|i| crate::intrinsics::Intrinsic::resolve(&i.name))).collect();
        let objects_before = old.objects.len();
        let globals = new.globals.len();
        // ---- commit: infallible steps; new functions are callable only once their records are written ----
        self.heap.set_identity_words(resources.inline.iter().map(Option::is_some).collect());
        self.heap.extend_layouts(layouts);
        self.resources.extend_metadata(resources);
        self.invocations[from..functions].copy_from_slice(&records);
        self.natives.extend(natives);
        self.external = external;
        self.intrinsics.extend(intrinsics);
        self.heap.set_shareable(shareable);
        self.held = held;
        self.globals.resize(globals, None);
        #[cfg(feature = "jit")]
        self.jit.extend_dispatch(&loaded.program, objects_before);
        #[cfg(not(feature = "jit"))]
        let _ = objects_before;
        if let Some(interp) = &self.interp {
            // SAFETY: between runs (an extension), when no reference to the interpreter is alive.
            unsafe { (*interp.ptr()).extend(functions) };
        }
        if let Some(host) = &mut self.host {
            host.extend(&loaded.program);
        }
        self.loaded = loaded;
        Ok(())
    }


    fn assemble(mut loaded: Loaded) -> Result<Self, Error> {
        // #1124: a build without the JIT has only the interpreter.
        let interpret = !cfg!(feature = "jit") || crate::env_switch::enabled("SPARROW_CORE_INTERPRET");
        // #1515: hot code of an interpreted run is compiled.
        let tier = if interpret { None } else { crate::interp::Tier::from_env().map_err(Error)? };
        if interpret {
            loaded.without_pointer_free();
        }
        let mut heap = Heap::new(loaded.layouts());
        heap.set_stress(crate::env_switch::enabled("SPARROW_CORE_GC_STRESS"));
        // #1185: the A/B switch of marking long arrays a slice at a time, read once here.
        heap.set_mark_slices(crate::env_switch::enabled_or("SPARROW_CORE_MARK_SLICES", true));
        // #1186: the A/B switch of int arrays as collector leaves.
        heap.set_smalls(crate::env_switch::enabled_or("SPARROW_CORE_SMALLS", true));
        if crate::env_switch::enabled("SPARROW_CORE_STATS") {
            heap.allocations = Some(Box::default());
        }
        let invocations = loaded.program.functions.iter().map(|f| {
            Ok(Invocation {
                code: 0,
                params: u32::try_from(f.params.len()).map_err(|_| Error("too many function parameters".into()))?,
                is_async: f.is_async,
            })
        }).collect::<Result<Box<[_]>, Error>>()?;
        // #1250: a malformed packet threshold stops the program before it runs, as other count switches do.
        crate::env_switch::count("SPARROW_CORE_PACKET_MIN", crate::failures::PACKET_MIN_MAX).map_err(Error)?;
        let resources = crate::failures::Resources::new(&loaded.program);
        heap.set_identity_words(resources.inline.iter().map(Option::is_some).collect());
        heap.set_shareable(shareable_objects(&loaded.program, &held_objects(&loaded.program), &loaded.layouts()));
        let intrinsics = loaded
            .program
            .functions
            .iter()
            .map(|f| f.intrinsic.as_ref().and_then(|i| crate::intrinsics::Intrinsic::resolve(&i.name)))
            .collect();
        Ok(Self {
            scratch_offsets: Vec::new(),
            scratch_ranges: Vec::new(),
            scratch_words: Vec::new(),
            resources,
            ready: std::collections::VecDeque::new(),
            spawned: Vec::new(),
            running: Vec::new(),
            let_go_failures: Vec::new(),
            lost: Box::default(),
            result_pins: Vec::new(),
            channel_packets: Default::default(),
            failed_tasks: Default::default(),
            literals: Default::default(),
            timers: Vec::new(),
            states: crate::word::FastMap::default(),
            external: vec![None; loaded.program.functions.len()],
            natives: loaded
                .program
                .functions
                .iter()
                .map(|f| f.native.as_deref().and_then(okkama_runtime_abi::Native::resolve))
                .collect(),
            intrinsics,
            held: held_objects(&loaded.program),
            host: Some(Box::new(crate::host::Heap::new(&loaded.program))),
            io: crate::io::Io::default(),
            stats: crate::env_switch::enabled("SPARROW_CORE_STATS").then(Box::default),
            created: crate::clock::Instant::now(),
            worker_command: Vec::new(),
            emulated_workers: !cfg!(feature = "host"),
            limits: crate::budget::Limits::default(),
            poisoned: false,
            budget: Budget::default(),
            interp: (interpret || tier.is_some()).then(|| {
                let mut interp = crate::interp::Interp::new(loaded.program.functions.len());
                interp.tier = tier;
                crate::interp::Owned::new(interp)
            }),
            heap,
            #[cfg(feature = "jit")]
            jit: crate::jit::Jit::for_run(tier.is_some())?,
            invocations,
            capacities: None,
            session: (None, None),
            closure_bridge_reference: std::env::var_os("SPARROW_CORE_CLOSURE_BRIDGE").is_some_and(|value| value == "reference"),
            globals: vec![None; loaded.program.globals.len()],
            loaded,
            constants: Vec::new(),
            roots: Vec::new(),
            fatal: None,
            uncaught: None,
            end_epoch: 0,
            end_memo: Box::new(crate::tasks::EndMemo::new()),
            main: UNBOUND,
        })
    }

    /// Collect when the heap asks for it. `frame` is the frame pointer of a
    /// runtime helper called directly from machine code; `extra` are words
    /// the helper still holds.
    #[inline(always)]
    pub fn safepoint(&mut self, frame: u64, ctx: &Ctx, extra: &[(Word, Repr)]) {
        // #1175: the check is inline in every allocating helper; the collection is out of line, so a safepoint
        // that is not due pays for neither its frame nor its prologue.
        if self.heap.needs_collection() {
            self.collect_at_safepoint(frame, ctx, extra);
        }
    }

    #[cold]
    #[inline(never)]
    fn collect_at_safepoint(&mut self, frame: u64, ctx: &Ctx, extra: &[(Word, Repr)]) {
        self.count(|_| "gc collection".into());
        // #1396: a frame's cell may be reused after this: the end's memo is stale.
        self.end_changed();
        let started = self.heap.allocations.is_some().then(crate::clock::Instant::now);
        self.prune_spawned();
        self.prune_root();
        #[cfg(feature = "jit")]
        let jit = &self.jit;
        // SAFETY: at a safepoint the interpreter's code holds no reference to it (`run` takes them per instruction),
        // so a shared one for the root walk aliases nothing that writes.
        let interp = self.interp.as_ref().map(|interp| unsafe { &*interp.ptr() });
        let constants = &self.constants;
        let roots = &self.roots;
        // The scheduler's roots are visited where they live, without a
        // vector of them per collection (#434).
        let (ready, spawned, running) = (&self.ready, &self.spawned, &self.running);
        let (timers, requests) = (&self.timers, &self.io.requests);
        let states = &self.states;
        // #817: the root region of detached Futures, until the root closer closes it.
        let mut kept: Vec<Word> = self.resources.root.into_iter().collect();
        // #1291: members discarding groups have yet to let go.
        kept.extend(self.resources.discarded.iter().copied());
        // #1317: let-go failures still to report.
        kept.extend(self.let_go_failures.iter().flat_map(|&(frame, failure)| [frame, failure]));
        // #1943: failures still to write.
        kept.extend(self.lost.records());
        let mut search = self.lost.search(&self.spawned);
        let may_be_lost = |task: &&Word| self.lost.may_hold(**task);
        // #588: the session region and the values the REPL keeps.
        kept.extend(self.session.0.into_iter().chain(self.session.1));
        // #915: the pinned identities, their holders and pins waiting for a taker.
        kept.extend(self.pin_roots());
        // #1250: kept packets live while their token or a member does.
        let packets = &self.resources.packets;
        let loaded = &self.loaded;
        let functions = &loaded.program.functions;
        self.heap.collect_with(|visit| {
            // A group's tasks are kept only while the group is reachable some
            // other way (#503); running and parked tasks are roots of their own.
            for state in states.values() {
                if !matches!(state, crate::primitives::State::Group(_)) {
                    state.trace(visit);
                }
            }
            match interp {
                // #1120: the interpreter's active frames are its register stack; `frame` is a Rust frame.
                Some(interp) => {
                    interp.roots(functions, visit);
                    #[cfg(not(target_family = "wasm"))]
                    interp.remembered(loaded, visit);
                    // #1515: a mixed stack's roots are both engines' frames; each walk skips the other's.
                    #[cfg(feature = "jit")]
                    if interp.tier.is_some() {
                        // SAFETY: as below.
                        unsafe { jit.frame_roots(frame, ctx.entry_frame, visit) };
                    }
                }
                // SAFETY: frame records above a helper called from machine code
                // lead through JIT frames to the Rust entry.
                #[cfg(feature = "jit")]
                None => unsafe { jit.frame_roots(frame, ctx.entry_frame, visit) },
                // #1124: without the JIT every runtime interprets (`assemble`).
                #[cfg(not(feature = "jit"))]
                None => {
                    let _ = (frame, ctx.entry_frame);
                    unreachable!("a runtime without the JIT always has its interpreter")
                }
            }
            for &(word, repr) in constants.iter().chain(roots).chain(extra) {
                visit(word, repr);
            }
            visit(ctx.failure, Repr::Ref);
            for &record in &kept {
                visit(record, Repr::Ref);
            }
            let tasks = ready.iter().chain(spawned.iter().filter(|task| !may_be_lost(task))).chain(running);
            for &task in tasks.chain(timers.iter().map(|(_, frame)| frame)).chain(requests.keys()) {
                visit(task, Repr::Ref);
            }
        }, |marked, visit| {
            let mut found = false;
            let keep = &mut |word: Word, repr: Repr| {
                found |= repr.pointer(word).is_some_and(|object| !marked(object));
                visit(word, repr);
            };
            for (&object, state) in states.iter() {
                if matches!(state, crate::primitives::State::Group(_)) && marked(object) {
                    state.trace(keep);
                }
            }
            if !packets.is_empty() {
                Runtime::packet_ephemerons(packets, marked, keep);
            }
            // #1943: once nothing else is found, what the program does not reach is lost.
            if !found {
                search.look(marked, visit);
            }
        });
        if search.has_found() {
            self.lose(search);
        }
        let released = self.heap.take_released();
        self.discarding_released(&released);
        self.resources.forget(&released);
        for object in &released {
            self.states.remove(object);
        }
        if let Some(host) = &mut self.host {
            // #1324: what the states that outlived this collection declared, now held.
            let native = host.released(&released);
            self.heap.settle_native(native);
        } else {
            // A provider has the host (`with_host`), and no collection runs inside one: here the host would miss
            // its released handles and the heap the settled native bytes it subtracts on a later release (#1324).
            debug_assert!(false, "a collection while a native provider holds the host");
        }
        #[cfg(not(target_family = "wasm"))]
        if let Some(interp) = &self.interp
            // SAFETY: as above, and the walk is over.
            && let Some(history) = unsafe { &mut (*interp.ptr()).hold }.as_mut().and_then(|hold| hold.remembers())
        {
            history.collected(self.heap.held_bytes());
        }
        if let (Some(allocations), Some(started)) = (&mut self.heap.allocations, started) {
            allocations.around_nanos += started.elapsed().as_nanos() as u64;
        }
    }

    /// Count an event (only when statistics are on).
    #[inline]
    pub fn count(&mut self, event: impl FnOnce(&Runtime) -> String) {
        if self.stats.is_some() {
            let key = event(self);
            if let Some(stats) = &mut self.stats {
                *stats.entry(key).or_default() += 1;
            }
        }
    }

    /// The statistics report, most frequent first.
    pub fn stats_report(&self) -> Option<String> {
        let stats = self.stats.as_ref()?;
        let heap = self.heap.stats();
        let extra = [
            ("invocation metadata, bytes".to_string(), std::mem::size_of_val(&*self.invocations) as u64),
            ("heap bytes allocated".to_string(), heap.allocated_bytes as u64),
            ("heap live bytes, mean after collection".to_string(), (heap.live_sum / heap.collections.max(1)) as u64),
            ("collections".to_string(), heap.collections as u64),
            // Rust memory owned by heap objects, estimated (#331).
            ("owned Rust bytes charged, estimate".to_string(), heap.external_allocated_bytes as u64),
            // #1324: with the bytes live extension states declared.
            ("owned Rust and declared native bytes live after the last collection, estimate".to_string(), heap.external_live_bytes as u64),
            ("collections triggered by owned Rust memory".to_string(), heap.external_collections as u64),
            // #1185: where the heap's memory went, at its most.
            ("heap pages, peak bytes".to_string(), heap.peaks.page_bytes as u64),
            ("heap empty pages kept, peak".to_string(), heap.peaks.empty_pages_kept as u64),
            ("heap large objects, peak bytes".to_string(), heap.peaks.large_bytes as u64),
            ("heap mark work list, peak bytes".to_string(), heap.peaks.mark_bytes as u64),
            // #1186: what marking read of arrays, and the arrays it found to hold small ints only.
            ("collection array elements traced".to_string(), heap.elements_traced),
            ("collection array elements scanned for smalls".to_string(), heap.elements_scanned),
            ("arrays marked small".to_string(), heap.smalls_set),
            // #1186: large builder buffers a resize moved (and the bytes copied), and hinted room unused at finish.
            ("builder large buffers moved".to_string(), heap.large_moves),
            ("builder large buffer bytes moved".to_string(), heap.large_bytes_moved),
            ("builder hinted room unused, elements".to_string(), heap.hinted_unused),
            ("heap liveness map, peak bytes".to_string(), heap.peaks.liveness_bytes as u64),
            // #1300: large @byte values extensions hold pinned for their jobs at the end of the run.
            ("extension @byte bytes pinned".to_string(), heap.pinned_bytes as u64),
        ];
        #[cfg(feature = "jit")]
        let helpers = self.jit.helper_calls();
        #[cfg(not(feature = "jit"))]
        let helpers: Vec<(String, u64)> = Vec::new();
        // Runtime allocations by kind (objects by type) and collection time.
        let program = &self.loaded.program;
        let allocations: Vec<(String, u64)> = self
            .heap
            .allocations
            .iter()
            .flat_map(|allocations| {
                allocations
                    .kinds
                    .iter()
                    .flat_map(|(&(kind, descriptor), &(count, bytes))| {
                        let what = match kind {
                            "object" => format!("object {}", program.objects.get(descriptor as usize).map_or("?", |object| object.name.as_str())),
                            other => other.to_string(),
                        };
                        [(format!("alloc runtime {what}, count"), count), (format!("alloc runtime {what}, bytes"), bytes)]
                    })
                    .chain(allocations.live.iter().flat_map(|(&(kind, descriptor), &(count, bytes))| {
                        let what = match kind {
                            "object" => format!("object {}", program.objects.get(descriptor as usize).map_or("?", |object| object.name.as_str())),
                            other => other.to_string(),
                        };
                        [(format!("live after the last collection {what}, count"), count), (format!("live after the last collection {what}, bytes"), bytes)]
                    }))
                    .chain([
                        ("collection, microseconds".to_string(), allocations.collection_nanos / 1000),
                        ("collection marking, microseconds".to_string(), allocations.mark_nanos / 1000),
                        ("collection sweep, microseconds".to_string(), allocations.sweep_nanos / 1000),
                        (
                            "collection around it in the runtime, microseconds".to_string(),
                            allocations.around_nanos.saturating_sub(allocations.collection_nanos) / 1000,
                        ),
                        ("run, microseconds".to_string(), self.created.elapsed().as_micros() as u64),
                    ])
            })
            .collect();
        // #1396: the end's walks, when it asked any.
        let end_steps = self.end_memo.steps.get();
        let end_walks = (end_steps > 0).then(|| (crate::tasks::END_WALK_STEPS_STAT.to_string(), end_steps));
        let mut entries: Vec<_> = stats
            .iter()
            .chain(end_walks.iter().map(|(k, v)| (k, v)))
            .chain(extra.iter().map(|(k, v)| (k, v)))
            .chain(helpers.iter().map(|(k, v)| (k, v)))
            .chain(allocations.iter().map(|(k, v)| (k, v)))
            .collect();
        entries.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        Some(entries.iter().map(|(k, v)| format!("{v:>12} {k}\n")).collect())
    }

    pub fn failure_new(&mut self, kind: FailureKind) -> Word {
        self.heap.allocate_payload(Box::new(Failure {
            kind,
            trace: Vec::new(),
            trace_omitted: 0,
            cause: None,
            secondary: Vec::new(),
            last_frame: None,
        }))
    }

    /// A `NativeFailure` made by the runtime itself. A program without that object (the compiler brings it along with
    /// what can fail so) keeps the message as a runtime failure.
    pub(crate) fn native_failure(&mut self, domain: &str, code: &str, operation: &str, message: &str) -> FailureKind {
        let Some(descriptor) = self.loaded.program.objects.iter().position(|object| object.is_native_failure()) else {
            return FailureKind::Program(message.to_owned());
        };
        let fields = [domain, code, operation, message].map(|text| self.heap.allocate_text(text));
        FailureKind::Native(self.heap.object_new(descriptor as u32, &fields))
    }

    pub fn failure(&self, word: Word) -> Option<&Failure> {
        self.heap.payload::<Failure>(word)
    }

    fn integer_value(&self, word: Word) -> BigInt {
        match self.heap.integer(word) {
            Integer::Small(n) => BigInt::from(n),
            Integer::Big(n) => n.clone(),
        }
    }
}

// ---- helpers called from machine code ----
//
// SAFETY (all helpers): `ctx` is the context the generated code was entered
// with; its runtime pointer is valid and not otherwise borrowed while machine
// code runs.

unsafe fn runtime<'a>(ctx: *mut Ctx) -> (&'a mut Ctx, &'a mut Runtime, Held) {
    let (runtime, held) = unsafe { derive(ctx) };
    (unsafe { &mut *ctx }, runtime, held)
}

/// #1333 (#1330 step 3): what a helper holds while it uses the runtime it derived from `ctx`. Under debug
/// assertions the loan is out of `ctx` (null) until this drops and puts it back, so code that the helper's frame
/// calls with `ctx` alone must get a loan of its own (`Runtime::lend_to_ctx`) before it may derive the runtime: a
/// derivation without one fails at once, nested or not. In release builds it is empty and nothing is taken.
#[must_use = "the runtime stays borrowed from `ctx` while this lives"]
#[derive(Debug)]
pub(crate) struct Held {
    #[cfg(debug_assertions)]
    ctx: *mut Ctx,
    #[cfg(debug_assertions)]
    runtime: *mut Runtime,
}

#[cfg(debug_assertions)]
impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: the context outlives the helper that derived from it; this puts back what `derive` took.
        unsafe { (*self.ctx).runtime = self.runtime };
    }
}

/// The runtime lent to `ctx`, for a helper (#1330 rule 1: only helpers and the interpreter derive it). Debug builds
/// take the loan out of `ctx` for the life of the returned `Held` and check that there was one.
///
/// SAFETY: `ctx` is the live context of a helper's call, derived from the parameter itself (not through a `&mut Ctx`
/// that is used afterwards), and its runtime is not otherwise borrowed meanwhile.
#[inline(always)]
pub(crate) unsafe fn derive<'a>(ctx: *mut Ctx) -> (&'a mut Runtime, Held) {
    // SAFETY: the caller's contract.
    let runtime = unsafe { (*ctx).runtime };
    #[cfg(debug_assertions)]
    {
        if runtime.is_null() {
            loan_missing();
        }
        // SAFETY: as above.
        unsafe { (*ctx).runtime = std::ptr::null_mut() };
        (unsafe { &mut *runtime }, Held { ctx, runtime })
    }
    #[cfg(not(debug_assertions))]
    {
        (unsafe { &mut *runtime }, Held {})
    }
}

/// The runtime lent to `ctx`, for code that derives it again and again within one loan and keeps no reference across
/// a call that takes `ctx` (the interpreter, `jit::invoke`'s spread adapter): nothing is taken, but debug builds
/// check that there is a loan, so a missing one fails with the same message as in `derive`.
///
/// SAFETY: `ctx` is a live context and its runtime is not otherwise borrowed while the reference is used.
#[inline(always)]
pub(crate) unsafe fn peek<'a>(ctx: *mut Ctx) -> &'a mut Runtime {
    // SAFETY: the caller's contract.
    let runtime = unsafe { (*ctx).runtime };
    #[cfg(debug_assertions)]
    if runtime.is_null() {
        loan_missing();
    }
    // SAFETY: as above.
    unsafe { &mut *runtime }
}

/// #1333: a derivation found no loan in `ctx`: a frame that holds the runtime (a helper that derived it, or Rust code
/// with `&mut Runtime`) gave `ctx` to code that derives it without lending its own reference first.
#[cfg(debug_assertions)]
#[cold]
#[inline(never)]
#[track_caller]
fn loan_missing() -> ! {
    panic!(
        "internal error (#1333 loan check): the runtime was derived from the context without a loan; the frame that \
         holds the runtime must call this code through `Runtime::lend_to_ctx` (or `lend_open`)"
    )
}

fn fail(ctx: &mut Ctx, runtime: &mut Runtime, kind: FailureKind) -> Word {
    ctx.failure = runtime.failure_new(kind);
    ctx.status = FAILED;
    0
}

pub(crate) fn fatal(ctx: &mut Ctx, runtime: &mut Runtime, message: String) -> Word {
    if runtime.fatal.is_none() {
        runtime.fatal = Some(message);
    }
    ctx.status = FATAL;
    0
}

/// Slow path of inline allocation: collect if due, then a cell of `words`.
/// Under a memory budget, 0 when the allocation would cross it (status
/// `EXHAUSTED`); machine code then returns.
#[inline(never)]
pub extern "C" fn rt_allocate(ctx: *mut Ctx, words: u64) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    runtime.count(|_| "allocation slow path".into());
    if let (Some(limit), Some(used)) = (runtime.limits.memory, runtime.memory_used()) {
        // A small cell comes from a new page when its free list is empty.
        let bytes = match Heap::class_of(words as usize) {
            Some(_) => crate::heap::PAGE_BYTES,
            None => words as usize * 8,
        };
        if used.saturating_add(bytes as i64) > limit as i64 {
            return runtime.exhaust(ctx, Exhausted::Memory);
        }
    }
    runtime.safepoint(frame, ctx, &[]);
    runtime.heap.allocate(words as usize)
}

/// A step slice is used up (or the run must stop): charge it, check the
/// other budgets and the interrupt flag, and give the next slice.
#[inline(never)]
pub extern "C" fn rt_poll(ctx: *mut Ctx) {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    // #1136: an embedding that batches output hands it over here, so none waits while the program computes.
    okkama_runtime_core::stdout::tick();
    if let Some(what) = runtime.over_budget() {
        runtime.exhaust(ctx, what);
        return;
    }
    match runtime.refill() {
        // The step that polled is the first of the new slice.
        Some(fuel) => runtime.budget.fuel.set(fuel - 1),
        None => {
            runtime.exhaust(ctx, Exhausted::Steps);
        }
    }
}

impl Runtime {
    /// Stop the run because `what` ran out; the first reason is kept.
    pub(crate) fn exhaust(&mut self, ctx: &mut Ctx, what: Exhausted) -> Word {
        self.budget.exhausted.get_or_insert(what);
        ctx.status = EXHAUSTED;
        self.budget.fuel.set(0);
        0
    }

    /// What the memory budget measures now (#269): the process allocator's
    /// bytes beyond the start of the run, or this runtime's heap. In `i64` on
    /// every target (#1124: `isize` is 32 bits on wasm32).
    pub(crate) fn memory_used(&self) -> Option<i64> {
        self.limits.memory?;
        match self.limits.memory_scope {
            crate::budget::MemoryScope::Process => self.budget.meter.as_ref().map(crate::budget::Meter::used),
            crate::budget::MemoryScope::Runtime => Some(self.heap.held_bytes() as i64),
        }
    }

    /// Would `bytes` more cross the memory budget?
    pub(crate) fn would_exceed(&self, bytes: u64) -> bool {
        match (self.limits.memory, self.memory_used()) {
            (Some(limit), Some(used)) => used.saturating_add(bytes.min(i64::MAX as u64) as i64) > limit as i64,
            _ => false,
        }
    }

    /// The reason to stop at a poll, other than steps.
    pub(crate) fn over_budget(&self) -> Option<Exhausted> {
        if let Some(what) = self.budget.exhausted {
            return Some(what);
        }
        if self.limits.interrupted() {
            return Some(Exhausted::Interrupted);
        }
        match (self.limits.memory, self.memory_used()) {
            (Some(limit), Some(used)) if used > limit as i64 => Some(Exhausted::Memory),
            _ => None,
        }
    }

    /// Charge the slice just used and size the next; None when the step
    /// budget is spent.
    fn refill(&mut self) -> Option<i64> {
        let slice = self.limits.slice();
        let Some(left) = &mut self.budget.steps_left else {
            return Some(slice as i64);
        };
        *left = left.saturating_sub(self.budget.slice);
        if *left == 0 {
            return None;
        }
        self.budget.slice = (*left).min(slice);
        Some(self.budget.slice as i64)
    }

    /// Start the budgets of a run: the first slice of steps.
    fn start_budget(&mut self) -> Result<i64, Error> {
        // #1129: a run whose budgets would poll where earlier runs compiled code that does not (or the other way)
        // is refused: the code would keep the first runs' choice, and the engines must agree on it.
        let polled = self.limits.polled();
        match self.budget.polled {
            Some(fixed) if fixed != polled => return Err(Error(polling_fixed(fixed))),
            _ => self.budget.polled = Some(polled),
        }
        if let Some(limit) = self.limits.memory {
            // A budget of the runtime reads its heap and needs no probe.
            let meter = match self.limits.memory_scope {
                crate::budget::MemoryScope::Process => {
                    let probe = crate::budget::memory_probe().ok_or_else(|| {
                        Error("a memory budget needs a memory probe (sparrow_core::budget::set_memory_probe)".into())
                    })?;
                    Some(*self.budget.meter.get_or_insert_with(|| crate::budget::Meter::start(probe)))
                }
                crate::budget::MemoryScope::Runtime => None,
            };
            self.heap.watch = Some(crate::budget::Watch::new(meter, limit, &self.budget.fuel));
        }
        let slice = self.limits.slice();
        Ok(match self.limits.steps {
            None => slice as i64,
            Some(steps) => {
                self.budget.steps_left = Some(steps);
                self.budget.slice = steps.min(slice);
                self.budget.slice as i64
            }
        })
    }

    /// #1129: do this runtime's code and its interpreter poll the fuel cell? Fixed at the first run; before it,
    /// what the budgets say now.
    pub(crate) fn polled(&self) -> bool {
        self.budget.polled.unwrap_or_else(|| self.limits.polled())
    }

    /// The report of an exhausted run.
    pub(crate) fn exhausted_report(&mut self) -> Error {
        let message = self.budget.exhausted.unwrap_or(Exhausted::Interrupted).message();
        self.uncaught = Some(crate::Uncaught { category: "exhausted", error_type: None, message: message.into(), trace: Vec::new(), trace_omitted: 0, trace_offset: 0, cause_traces: Vec::new() });
        Error(message.into())
    }
}

/// #1129: the refusal of a run whose step, memory or interrupt budgets differ, in being set at all, from the first
/// run of the runtime.
#[cold]
fn polling_fixed(fixed: bool) -> String {
    let (first, now) = if fixed { ("with", "without") } else { ("without", "with") };
    format!(
        "this runtime first ran {first} a step, memory or interrupt budget and now runs {now} one: \
         its code keeps polling as it was compiled; set the budgets before the first run"
    )
}

/// Compile a function on its first call; returns its code address.
#[cfg(feature = "jit")]
#[inline(never)]
pub extern "C" fn rt_compile(ctx: *mut Ctx, function: u64) -> u64 {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    match crate::jit::compile(runtime, function as usize) {
        Ok(code) => code,
        Err(error) => fatal(ctx, runtime, error.0),
    }
}

pub const INT_ADD: u64 = 0;
pub const INT_SUB: u64 = 1;
pub const INT_MUL: u64 = 2;
pub const INT_MOD: u64 = 3;
pub const INT_DIV: u64 = 4;

/// Exact integer arithmetic beyond the inline fast path.
#[inline(never)]
pub extern "C" fn rt_int(ctx: *mut Ctx, op: u64, left: Word, right: Word) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    // Borrow BigInt operands instead of cloning them; inline ones are widened.
    fn widen(n: Integer<'_>) -> std::borrow::Cow<'_, BigInt> {
        match n {
            Integer::Small(n) => std::borrow::Cow::Owned(BigInt::from(n)),
            Integer::Big(n) => std::borrow::Cow::Borrowed(n),
        }
    }
    let (l, r) = (widen(runtime.heap.integer(left)), widen(runtime.heap.integer(right)));
    let result = match op {
        INT_ADD => &*l + &*r,
        INT_SUB => &*l - &*r,
        INT_MUL => {
            // The product's size is known before the (long) multiplication.
            if runtime.would_exceed((l.bits() + r.bits()) / 8) {
                return runtime.exhaust(ctx, Exhausted::Memory);
            }
            &*l * &*r
        }
        INT_MOD => {
            if r.is_zero() {
                return fail(ctx, runtime, FailureKind::Program("Modulo by zero".into()));
            }
            &*l % &*r
        }
        _ => {
            // #1686: the words of `rat.new`, which `(a / b).int()` was before.
            if r.is_zero() {
                return fail(ctx, runtime, FailureKind::Program("Division by zero".into()));
            }
            &*l / &*r
        }
    };
    let word = runtime.heap.big(result);
    if runtime.heap.needs_collection() {
        runtime.safepoint(frame, ctx, &[(word, Repr::Int)]);
    }
    // #1147 (A4): machine code checks no status after add, subtract or multiply without a memory budget or polling.
    debug_assert!(
        op >= INT_MOD || ctx.status == OK || runtime.limits.memory.is_some() || runtime.polled(),
        "an int operation failed where machine code does not check"
    );
    word
}

/// Integer order beyond two inline integers: -1, 0 or 1.
#[inline(never)]
pub extern "C" fn rt_int_order(ctx: *mut Ctx, left: Word, right: Word) -> i64 {
    let (_, runtime, _held) = unsafe { runtime(ctx) };
    match runtime.integer_value(left).cmp(&runtime.integer_value(right)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

#[inline(never)]
pub extern "C" fn rt_concat(ctx: *mut Ctx, left: Word, right: Word) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    // A string holds at most 4 GiB (#985), as `join` already checked.
    if let Some(message) = crate::ops::concat_too_long(runtime, left, right) {
        return fail(ctx, runtime, FailureKind::Program(message));
    }
    // The size of what is allocated is known before the copy (#72): a
    // memory budget stops it here.
    let Some(word) = crate::ops::concat_text(runtime, left, right, |runtime, bytes| !runtime.would_exceed(bytes as u64)) else {
        return runtime.exhaust(ctx, Exhausted::Memory);
    };
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

/// #1177: `str.concat_n`, the `count` parts at `parts` (a stack slot of the caller) in one string.
#[inline(never)]
pub extern "C" fn rt_concat_n(ctx: *mut Ctx, parts: *const Word, count: u64) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let parts = unsafe { std::slice::from_raw_parts(parts, count as usize) };
    let word = match crate::ops::concat_parts(runtime, parts, |runtime, bytes| !runtime.would_exceed(bytes as u64)) {
        Err(message) => return fail(ctx, runtime, FailureKind::Program(message)),
        Ok(None) => return runtime.exhaust(ctx, Exhausted::Memory),
        Ok(Some(word)) => word,
    };
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

/// `rt_array` representation argument for a packed byte array.
pub const ARRAY_BYTES: u64 = 3;

/// Array from `count` words at `elements` (a stack slot of the caller).
#[inline(never)]
pub extern "C" fn rt_array(ctx: *mut Ctx, repr: u64, elements: *const Word, count: u64) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let elements = unsafe { std::slice::from_raw_parts(elements, count as usize) };
    let word = if elements.is_empty() {
        // #1168: one shared empty array per representation.
        runtime.heap.empty_array(repr)
    } else if repr == ARRAY_BYTES {
        let bytes: Vec<u8> = elements.iter().map(|&w| w as u8).collect();
        runtime.heap.allocate_bytes(&bytes)
    } else {
        runtime.heap.allocate_array(Repr::from_bits(repr), elements)
    };
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

/// A program failure with a constant message string.
#[inline(never)]
pub extern "C" fn rt_trap(ctx: *mut Ctx, message: Word) -> Word {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let message = runtime.heap.text(message).to_owned();
    fail(ctx, runtime, FailureKind::Program(message))
}

/// `arr.get` outside the array (#1470): the failure names `index` (an int word, small or big) and `length`. Only the
/// cold branch of the bounds check calls it.
#[cold]
#[inline(never)]
pub extern "C" fn rt_index_trap(ctx: *mut Ctx, index: Word, length: u64) -> Word {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let message = crate::texts::array_index(&runtime.heap, index, length);
    fail(ctx, runtime, FailureKind::Program(message))
}

/// The machine stack ran out at a function entry: the memory budget when it
/// caps the stack, otherwise the failure `Stack overflow`.
#[inline(never)]
pub extern "C" fn rt_stack_overflow(ctx: *mut Ctx) -> Word {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    if runtime.budget.stack_capped {
        return runtime.exhaust(ctx, Exhausted::Memory);
    }
    fail(ctx, runtime, FailureKind::Program("Stack overflow".into()))
}

/// `throw value`.
#[inline(never)]
pub extern "C" fn rt_throw(ctx: *mut Ctx, value: Word) -> Word {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let header = runtime.heap.header_of(value);
    let native = heap::kind(header) == heap::OBJECT
        && runtime.loaded.program.objects[heap::payload(header) as usize].is_native_failure();
    fail(ctx, runtime, if native { FailureKind::Native(value) } else { FailureKind::Thrown(value) })
}

/// The most activations a failure's trace records (8 MiB of sites).
pub const TRACE_LIMIT: usize = 1 << 20;
/// Of those, the outermost ones kept once the trace is full (#1034): a stack
/// overflow still shows how the recursion was entered (`main` and its callers).
pub const TRACE_TAIL: usize = 1 << 12;

impl Failure {
    /// Record one more activation, the next one outwards.
    pub(crate) fn record(&mut self, site: (u32, u32)) {
        record_site(&mut self.trace, &mut self.trace_omitted, site, TRACE_LIMIT, TRACE_TAIL);
    }

    /// The recorded activations innermost first: the head, then the tail in
    /// order; `trace_omitted` of them are missing between the two.
    pub fn sites(&self) -> Vec<crate::Site> {
        ordered_sites(&self.trace, self.trace_omitted, TRACE_TAIL)
    }
}

/// Up to `limit` sites are pushed; after that each new one overwrites the
/// oldest of the last `tail` slots and counts one omitted activation (#1034).
fn record_site(trace: &mut Vec<(u32, u32)>, omitted: &mut u64, site: (u32, u32), limit: usize, tail: usize) {
    if trace.len() < limit {
        trace.push(site);
    } else {
        let at = limit - tail + (*omitted % tail as u64) as usize;
        trace[at] = site;
        *omitted += 1;
    }
}

/// The trace in unwinding order: a full trace's ring starts at its oldest slot.
fn ordered_sites(trace: &[(u32, u32)], omitted: u64, tail: usize) -> Vec<crate::Site> {
    let site = |&(function, pc): &(u32, u32)| crate::Site { function, pc };
    if omitted == 0 {
        return trace.iter().map(site).collect();
    }
    let (head, ring) = trace.split_at(trace.len() - tail);
    let oldest = (omitted % tail as u64) as usize;
    head.iter().chain(&ring[oldest..]).chain(&ring[..oldest]).map(site).collect()
}

/// Record that the pending failure reaches `function` at `pc` in the
/// activation `frame` names; each activation is recorded once, at the pc where
/// the failure first reached it (a rethrow does not add it again). `frame` is
/// the JIT's frame pointer (minus the inline depth for an inlined callee, #926),
/// an async body's heap frame on both engines — it stays put while the body
/// suspends and resumes at another stack depth (#1122) — and otherwise the
/// interpreter's register base.
#[inline(never)]
pub extern "C" fn rt_trace(ctx: *mut Ctx, function: u64, pc: u64, frame: u64) {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let failure = ctx.failure;
    if let Some(failure) = runtime.heap.payload_mut::<Failure>(failure)
        && failure.last_frame != Some((function as u32, frame)) {
            // A stack overflow unwinds through tens of millions of
            // activations: about a million innermost and the outermost few
            // thousand are kept, the ones between counted (#1009, #1034).
            failure.record((function as u32, pc as u32));
            failure.last_frame = Some((function as u32, frame));
        }
}

/// Call a native provider with `count` argument words at `arguments`.
#[inline(never)]
pub extern "C" fn rt_native(ctx: *mut Ctx, function: u64, arguments: *const Word, count: u64) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    // SAFETY: the caller's argument slot outlives the call; natives do not collect.
    let arguments = unsafe { std::slice::from_raw_parts(arguments, count as usize) };
    runtime.count(|r| format!("native {}", r.loaded.program.functions[function as usize].symbol));
    // A panicking provider must not unwind through machine code: it stops the
    // run with an internal error and poisons the runtime (H-14).
    let called = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        crate::natives::call(runtime, function as usize, arguments)
    }));
    let called = match called {
        Ok(called) => called,
        Err(payload) => {
            let symbol = runtime.loaded.program.functions[function as usize].symbol.clone();
            runtime.poisoned = true;
            return fatal(ctx, runtime, format!("internal error in native {symbol}: {}", panic_text(&*payload)));
        }
    };
    match called {
        Ok((word, repr)) => {
            runtime.safepoint(frame, ctx, &[(word, repr)]);
            word
        }
        Err(crate::natives::Refusal::Failure(kind)) => fail(ctx, runtime, kind),
        Err(crate::natives::Refusal::Raise(failure)) => {
            ctx.failure = failure;
            ctx.status = FAILED;
            0
        }
        Err(crate::natives::Refusal::Fatal(message)) => fatal(ctx, runtime, message),
        Err(crate::natives::Refusal::Exhausted(what)) => runtime.exhaust(ctx, what),
    }
}

impl Runtime {
    /// Run the synchronous entry function; returns its integer result.
    pub fn run_entry(self: &mut Box<Self>, stack: u64) -> Result<i64, Error> {
        let entry = self
            .loaded
            .program
            .entry
            // A program without `main` fails when execution starts, with an ordinary runtime report.
            .ok_or_else(|| Error("RuntimeError: Program requires main() declaration".into()))?
            .0 as usize;
        let result = self.run_function(entry, stack)?;
        match self.heap.integer(result) {
            Integer::Small(n) => Ok(n),
            // Past i64 the result is out of range as surely as within it: the
            // same message the CLIs give for any result outside 0..255 (#1009).
            Integer::Big(n) => n.to_i64().ok_or_else(|| Error(format!("RuntimeError: main() must return an int in 0..255, got {n}"))),
        }
    }

    /// Run a parameterless function (sync or async) to completion; its
    /// result word, or the report of its failure.
    pub fn run_function(self: &mut Box<Self>, entry: usize, stack: u64) -> Result<Word, Error> {
        if !self.loaded.program.functions[entry].params.is_empty() {
            return Err(Error("parameterized entry is not supported".into()));
        }
        self.run_function_with(entry, &[], stack)
    }

    /// Run a function (sync or async) over `arguments` to completion: its
    /// result word, or the report of its failure (process workers).
    pub fn run_function_with(self: &mut Box<Self>, entry: usize, arguments: &[Word], stack: u64) -> Result<Word, Error> {
        self.run_to_stop(entry, arguments, stack).map_err(|stop| match stop {
            Stop::Failure(_, report) | Stop::Engine(report) => report,
        })
    }

    /// `run_function_with`, with the failure value a run ended with at hand (a worker sends it on, #1507).
    pub(crate) fn run_to_stop(self: &mut Box<Self>, entry: usize, arguments: &[Word], stack: u64) -> Result<Word, Stop> {
        if self.poisoned {
            return Err(Stop::Engine(Error("internal error: the runtime is unusable after a panic in a native".into())));
        }
        let function = &self.loaded.program.functions[entry];
        if function.params.len() != arguments.len() {
            return Err(Stop::Engine(Error("argument count mismatch".into())));
        }
        let asynchronous = function.is_async;
        let fuel = self.start_budget().map_err(Stop::Engine)?;
        self.budget.fuel.set(fuel);
        // A memory budget also bounds the machine stack.
        self.budget.stack_capped = self.limits.memory.is_some_and(|memory| memory.max(2 << 20) < stack);
        let stack = self.limits.memory.map_or(stack, |memory| stack.min(memory.max(2 << 20)));
        if let Some(interp) = &self.interp {
            // #1120, #1141: the register stack is bounded as the machine stack is, for a sync and an async entry.
            // SAFETY: before the run's context exists, when no reference to the interpreter is alive.
            unsafe { (*interp.ptr()).limit(stack) };
        }
        let marker = 0u8;
        let mut ctx = Ctx {
            status: OK,
            // R2: the VM thread has a large stack; keep a headroom below the limit.
            stack_limit: (&marker as *const u8 as u64).saturating_sub(stack.saturating_sub(STACK_HEADROOM)),
            failure: UNBOUND,
            runtime: self.ctx_root(),
            entry_frame: frame_pointer!(),
            scratch: UNBOUND,
        };
        // An async entry runs its own root Future through the same scheduler (draft 3 §3).
        let result = if asynchronous {
            // The root Future, its task tree, then shutdown of spawned tasks.
            let root = self.future_new(entry, arguments);
            self.roots.push((root, Repr::Ref));
            unsafe { *((root + crate::tasks::STATE) as *mut u64) = crate::tasks::RUNNING };
            self.run_body(&mut ctx, root);
            if ctx.status == OK {
                self.schedule(&mut ctx, root);
            }
            // #1315: the failure the run ends with: a spawned task's unobserved failure (§20.13), else the root
            // Future's own. The root closes on that path too, so what it keeps is destroyed exactly once (Bible
            // 11.4), and a destroy that fails there is attached to that failure as a secondary.
            let mut primary = if ctx.status == OK { self.shutdown(&mut ctx) } else { None };
            if ctx.status == OK
                && unsafe { *((root + crate::tasks::STATE) as *const u64) } == crate::tasks::FAILURE_STATE
            {
                let failure = unsafe { *((root + crate::tasks::FAILURE) as *const u64) };
                // #1318 (owner, 2026-12-04): when a task's failure ends the run, main's own failure follows it as a
                // secondary, with the failures of its scope's destroys already linked to it (linking allocates
                // nothing).
                primary = Some(match primary {
                    Some(primary) if primary != failure => self.failure_link(primary, failure, true),
                    Some(primary) => primary,
                    None => failure,
                });
            }
            // Shutdown let go of the spawned tasks: the failure stays alive while the root's destroys run.
            let mut rooted = primary.is_some();
            if let Some(failure) = primary {
                self.roots.push((failure, Repr::Ref));
            }
            // #1309: members that ended while shutdown settled the tasks leave the root before it closes, on a
            // failing exit too, so the root closes what it closes on a normal one.
            if ctx.status == OK && !self.resources.discarded.is_empty() {
                self.drain_discarded(&mut ctx);
            }
            // #1317: a let-go member's failed result destroy, before or at shutdown (`fold_let_go_failures`).
            primary = self.fold_let_go_failures(primary, ctx.status == OK);
            if !rooted && let Some(failure) = primary {
                self.roots.push((failure, Repr::Ref));
                rooted = true;
            }
            // #817: the root closer, after the spawned tasks settled: outcomes of Futures that outlived their owners.
            // #1367: it awaits their async destroys; what such a destroy left ends as main's work did.
            let mut closed = primary;
            if ctx.status == OK {
                // #1367: the end of the program; what it gives up is never resumed (`tasks::End`, `of_the_end`).
                let mut end = self.end_new();
                let awaited;
                (closed, awaited) = self.close_root_awaiting(&mut ctx, primary, &mut end);
                if awaited {
                    while self.end_cleanup_round(&mut ctx, &mut closed, &mut end) {}
                }
                // #1395: what the end gave up never runs again, in a later run of this runtime either.
                if end.awaited {
                    self.forget_abandoned();
                }
            }
            if rooted {
                self.roots.pop();
            }
            // #1309, #1311: after the root closed (a run the engine stopped leaves its regions open).
            if ctx.status == OK {
                self.dev_left_owned_at_shutdown();
            }
            if ctx.status == OK
                && let Some(failure) = closed {
                    ctx.failure = failure;
                    ctx.status = FAILED;
                }
            let result = unsafe { *((root + crate::tasks::RESULT) as *const u64) };
            // #588: a session's cell hands its result on, as `await.take` does: the root Future's cache gives up
            // what it owns, so the session adopts the result exactly as after a synchronous cell.
            if self.capacities.is_some() && ctx.status == OK {
                self.take_outcome(root);
            }
            // #588: a session runs many entries; the root Future is not kept past its run. The caller roots the
            // result before it allocates.
            self.drop_root(root);
            result
        } else {
            match self.invoke(&mut ctx, entry, arguments) {
                Ok(result) => result,
                Err(error) => {
                    fatal(&mut ctx, self, error.0);
                    return Err(Stop::Engine(Error(self.fatal.clone().unwrap_or_default())));
                }
            }
        };
        match ctx.status {
            OK => Ok(result),
            FAILED => {
                ctx.status = OK;
                let failure = ctx.failure;
                let report = self.describe(&mut ctx, failure);
                Err(Stop::Failure(failure, Error(report)))
            }
            EXHAUSTED => Err(Stop::Engine(self.exhausted_report())),
            _ => Err(Stop::Engine(Error(self.fatal.clone().unwrap_or_else(|| "engine failure".into())))),
        }
    }
}

/// How a run ended without a result.
pub(crate) enum Stop {
    /// The program's failure and its report. The value is not a root: use it before the next allocation.
    Failure(Word, Error),
    /// The engine's own end: an exhausted budget, an internal error.
    Engine(Error),
}

pub(crate) use frame_pointer;

// ---- the engine seam (#1120) ----
//
// Rust enters Okkama code in six places: a synchronous entry, a closure called by its helper, an async body
// started or resumed, a function an intrinsic calls, a destroy, and `Error.text` of a failure report. All of them
// go through these two methods, and the collector's one root walk (`safepoint`) asks the same engine for the
// roots of its frames. The JIT's published code is read first, as before; only a function without code takes the
// cold branch, where the interpreter (every function has no code there) or the JIT's compiler runs.

impl Runtime {
    /// Run synchronous `function` over `words` (its parameters) on this runtime's engine; its result word, with
    /// a failure or a stop in `ctx.status`. `Err` only when the JIT could not compile the function: each caller
    /// reports that as it did before the seam.
    #[cfg(feature = "jit")]
    #[inline]
    pub(crate) fn invoke(&mut self, ctx: *mut Ctx, function: usize, words: &[Word]) -> Result<Word, Error> {
        let code = match self.invocations[function].code {
            0 => return self.invoke_cold(ctx, function, words),
            code => code,
        };
        // SAFETY: compiled functions take the context and their parameters. #1332: machine code and its helpers
        // reach the runtime through `ctx`, so it holds this frame's reference while they run.
        Ok(self.lend_to_ctx(ctx, |ctx| unsafe { crate::jit::invoke(code, ctx, words) }))
    }

    /// Start or resume the async body of `frame` (a RUNNING frame of `function`): true while it is pending.
    ///
    /// #1332: the body runs under an open loan (`lend_open`), on both engines: `ctx.runtime` is not put back here.
    /// `run_body`, the only caller, holds what `ctx` held before and puts it back when it returns.
    #[cfg(feature = "jit")]
    #[inline]
    pub(crate) fn resume(&mut self, ctx: *mut Ctx, function: usize, frame: Word) -> Result<bool, Error> {
        let code = match self.invocations[function].code {
            0 => return self.resume_cold(ctx, function, frame),
            code => code,
        };
        // SAFETY: async bodies take their frame.
        Ok(self.lend_open(ctx, |ctx| unsafe { crate::jit::invoke(code, ctx, &[frame]) }) != 0)
    }

    /// #1515: the code to call `function` by in a run that may interpret it: its published code, or the code made now
    /// when this call makes it hot; `None`: interpret this call (also a function the JIT could not compile).
    #[cfg(feature = "jit")]
    pub(crate) fn promoted(&mut self, function: usize) -> Option<u64> {
        let code = self.invocations[function].code;
        if code != 0 {
            return Some(code);
        }
        let interp = self.interp.as_ref()?.ptr();
        // SAFETY: the interpreter's state lives as long as the runtime; no reference into it is held here.
        let made = match unsafe { (*interp).hot_call(&self.loaded, function) } {
            crate::interp::Hot::No => return None,
            crate::interp::Hot::Soon => crate::jit::promote_body(self, function),
            crate::interp::Hot::Now => crate::jit::compile(self, function).map(crate::jit::Promotion::Code),
        };
        match made {
            Ok(crate::jit::Promotion::Code(code)) => Some(code),
            Ok(crate::jit::Promotion::Later) => None,
            Err(_) => {
                // SAFETY: as above.
                unsafe { (*interp).refuse(function) };
                None
            }
        }
    }

    /// #1517: how to call `closure` (of synchronous `function`, with `captured` captures) in a tiered run. A closure
    /// made before its function was hot has no entry (the interpreter writes none, and compiled code writes what is
    /// there when it makes the closure): the entry is recorded in the closure here once it exists, so compiled code
    /// calls the closure directly from then on. A closure entry is compiled when the function's closure calls make it
    /// hot, without the function's ordinary code, which closures with captures do not use.
    #[cfg(feature = "jit")]
    pub(crate) fn closure_target(&mut self, closure: Word, function: usize, captured: usize) -> ClosureTarget {
        if captured == 0 {
            // A function of the arguments alone: its ordinary code is the entry (#1110).
            let code = self.invocations[function].code;
            if code != 0 {
                self.heap.set_closure_entry(closure, code);
            }
            return ClosureTarget::Function;
        }
        if !crate::jit::has_closure_entry(&self.loaded.program.functions[function]) {
            return ClosureTarget::Function;
        }
        let mut code = self.jit.closure_code(function, captured);
        if code == 0 && let Some(interp) = self.interp.as_ref().map(crate::interp::Owned::ptr) {
            // SAFETY: the interpreter's state lives as long as the runtime; no reference into it is held here.
            if unsafe { (*interp).hot_closure_call(function) } {
                match crate::jit::promote_closure(self, function, captured) {
                    Ok(crate::jit::Promotion::Code(compiled)) => code = compiled,
                    Ok(crate::jit::Promotion::Later) => {}
                    // SAFETY: as above.
                    Err(_) => unsafe { (*interp).refuse(function) },
                }
            }
        }
        if code != 0 {
            okkama_devtrace::count!("jit", "tier: closures given their entry");
            self.heap.set_closure_entry(closure, code);
            ClosureTarget::Entry(code)
        } else if self.invocations[function].code != 0 {
            ClosureTarget::Function
        } else {
            ClosureTarget::Interpret
        }
    }

    /// A function without code: the interpreter runs it, or the JIT compiles it first.
    #[cfg(feature = "jit")]
    #[cold]
    #[inline(never)]
    fn invoke_cold(&mut self, ctx: *mut Ctx, function: usize, words: &[Word]) -> Result<Word, Error> {
        let code = if self.interp.is_some() {
            match self.promoted(function) {
                Some(code) => code,
                None => return Ok(self.lend_to_ctx(ctx, |ctx| crate::interp::invoke(ctx, function, words))),
            }
        } else {
            crate::jit::compile(self, function)?
        };
        // SAFETY: compiled functions take the context and their parameters. #1332: machine code and its helpers
        // reach the runtime through `ctx`, so it holds this frame's reference while they run.
        Ok(self.lend_to_ctx(ctx, |ctx| unsafe { crate::jit::invoke(code, ctx, words) }))
    }

    #[cfg(feature = "jit")]
    #[cold]
    #[inline(never)]
    fn resume_cold(&mut self, ctx: *mut Ctx, function: usize, frame: Word) -> Result<bool, Error> {
        let code = if self.interp.is_some() {
            match self.promoted(function) {
                Some(code) => code,
                None => return Ok(self.lend_open(ctx, |ctx| crate::interp::resume(ctx, function, frame))),
            }
        } else {
            crate::jit::compile(self, function)?
        };
        // SAFETY: async bodies take their frame.
        Ok(self.lend_open(ctx, |ctx| unsafe { crate::jit::invoke(code, ctx, &[frame]) }) != 0)
    }

    /// Without the JIT (#1124) the interpreter runs every function: no code is ever published.
    #[cfg(not(feature = "jit"))]
    #[inline]
    pub(crate) fn invoke(&mut self, ctx: *mut Ctx, function: usize, words: &[Word]) -> Result<Word, Error> {
        Ok(self.lend_to_ctx(ctx, |ctx| crate::interp::invoke(ctx, function, words)))
    }

    /// #1331 (#1330, a loan at the seam): lend this reference to `ctx` for `body`, then put back what `ctx` held.
    /// Code that reaches the runtime only through `ctx` (helpers, the interpreter) derives it from this reference
    /// meanwhile, so its writes are its child's, not a foreign write under this frame's protected `&mut`. `body`
    /// cannot touch `self`: the borrow checker sees to that.
    ///
    /// #1332: the loan also exposes the reference's provenance. Machine code reads and writes fields of the runtime
    /// (the free lists' heads) at addresses fixed at compile time, not through `ctx`; by the model such an access
    /// may only use an exposed tag, and this one is the entering frame's. It costs no instruction.
    #[inline]
    pub(crate) fn lend_to_ctx<T>(&mut self, ctx: *mut Ctx, body: impl FnOnce(*mut Ctx) -> T) -> T {
        let runtime: *mut Runtime = self;
        let _ = runtime.expose_provenance();
        // SAFETY: `ctx` is the live context of this run (the callers' contract for every `*mut Ctx`).
        let lent = unsafe { std::ptr::replace(&raw mut (*ctx).runtime, runtime) };
        let result = body(ctx);
        // SAFETY: as above.
        unsafe { (*ctx).runtime = lent };
        result
    }

    /// #1332: a loan as `lend_to_ctx` makes it, left open: when `body` returns, `ctx.runtime` is not put back. The
    /// caller of the lender does that: it reads `ctx.runtime` before it calls the lender and writes that value back
    /// before it returns itself (`run_body` around `resume`). Until then nothing may derive the runtime from `ctx`
    /// without a loan of its own, which is the rule everywhere outside a loan; `lend_to_ctx` and a nested open loan
    /// save and put back whatever `ctx` holds, so they nest inside the gap.
    ///
    /// Why not `lend_to_ctx`: a store between the return of an async body and `run_body`'s `running.pop` cost 2-3 ns
    /// per resumption on the Linux release build (any store there did, to any address; #1332). The same store after
    /// the pop is free, and `run_body` keeps it there.
    ///
    /// Checked builds leave null instead of the ended loan, so a derivation in the gap fails at once, as on the null
    /// root.
    #[inline]
    pub(crate) fn lend_open<T>(&mut self, ctx: *mut Ctx, body: impl FnOnce(*mut Ctx) -> T) -> T {
        let runtime: *mut Runtime = self;
        let _ = runtime.expose_provenance();
        // SAFETY: `ctx` is the live context of this run (the callers' contract for every `*mut Ctx`).
        unsafe { (*ctx).runtime = runtime };
        let result = body(ctx);
        if cfg!(debug_assertions) {
            // SAFETY: as above.
            unsafe { (*ctx).runtime = std::ptr::null_mut() };
        }
        result
    }

    /// #1331, #1332: the runtime a new context starts with. Under debug assertions it is null, on both engines, so a
    /// path that derives the runtime from `ctx` on the outer level without a loan (`lend_to_ctx`) fails at once
    /// instead of writing under a protected `&mut Runtime`; otherwise it is this runtime, as before.
    fn ctx_root(&mut self) -> *mut Runtime {
        if cfg!(debug_assertions) { std::ptr::null_mut() } else { self }
    }

    #[cfg(not(feature = "jit"))]
    #[inline]
    pub(crate) fn resume(&mut self, ctx: *mut Ctx, function: usize, frame: Word) -> Result<bool, Error> {
        Ok(self.lend_open(ctx, |ctx| crate::interp::resume(ctx, function, frame)))
    }
}

/// Representation of an argument or result kind for root reporting.
pub fn repr_of(kind: Option<Kind>) -> Repr {
    kind.map_or(Repr::Raw, Kind::repr)
}


/// Float operation whose inline result was not finite (or a zero divisor).
#[inline(never)]
pub extern "C" fn rt_float(ctx: *mut Ctx, op: u64, left: u64, right: u64) -> u64 {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    match crate::scalar::float_binary(op, f64::from_bits(left), f64::from_bits(right)) {
        Ok(value) => value.to_bits(),
        Err(message) => fail(ctx, runtime, FailureKind::Program(message.into())),
    }
}

/// A closure of `function` capturing `count` words at `captures`.
#[inline(never)]
pub extern "C" fn rt_closure(ctx: *mut Ctx, function: u64, captures: *const Word, count: u64) -> Word {
    let frame = frame_pointer!();
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    let Some(entry) = usize::try_from(function).ok().and_then(|index| runtime.invocations.get(index)) else {
        return fatal(ctx, runtime, "invalid closure function".into());
    };
    if count > u64::from(entry.params) {
        return fatal(ctx, runtime, "closure capture count exceeds parameter count".into());
    }
    // The verified caller supplies `count` initialized words (a non-null
    // spill address even for zero captures); count fits the function layout.
    let captures = unsafe { std::slice::from_raw_parts(captures, count as usize) };
    let closure = runtime.heap.closure_new(function as u32, captures);
    runtime.safepoint(frame, ctx, &[(closure, Repr::Ref)]);
    closure
}

/// Call a closure with `count` argument words: its captures fill the leading
/// parameters of its function.
#[inline(never)]
pub extern "C" fn rt_call_closure(ctx: *mut Ctx, closure: Word, arguments: *const Word, count: u64) -> Word {
    let (ctx_ref, runtime, _held) = unsafe { runtime(ctx) };
    runtime.count(|_| "closure call".into());
    let function = heap::payload(runtime.heap.header_of(closure)) as usize;
    let Some(mut entry) = runtime.invocations.get(function).copied() else {
        return fatal(ctx_ref, runtime, "invalid closure function".into());
    };
    if runtime.closure_bridge_reference {
        let source = &runtime.loaded.program.functions[function];
        entry.params = source.params.len() as u32;
        entry.is_async = source.is_async;
    }
    let captured = match entry.capture_count(count) {
        Ok(captured) => captured,
        Err(message) => return fatal(ctx_ref, runtime, message.into()),
    };
    let params = entry.params as usize;
    // Keep initialized storage until removing it has a measured benefit.
    // No uninitialized Word or partially initialized slice reaches any path.
    // More than 8 parameters (#1074) take a vector, called through `jit::spread`.
    let mut short = [UNBOUND; 8];
    let mut long = Vec::new();
    let words: &mut [Word] = if params <= 8 {
        &mut short
    } else {
        long.resize(params, UNBOUND);
        &mut long
    };
    for (i, word) in words.iter_mut().enumerate().take(captured) {
        *word = runtime.heap.capture(closure, i);
    }
    if runtime.closure_bridge_reference || params > 8 {
        words[captured..params].copy_from_slice(unsafe { std::slice::from_raw_parts(arguments, count as usize) });
    } else {
        // Bound the short copy explicitly. Inspect optimized target code:
        // a Rust loop alone does not promise absence of memcpy/memmove.
        for i in 0..8 {
            if i >= count as usize {
                break;
            }
            // SAFETY: i < count <= params <= 8; captured + count = params.
            // The verified caller's spill contains count initialized words.
            words[captured + i] = unsafe { *arguments.add(i) };
        }
    }
    if entry.is_async {
        // Calling an async action makes its cold Future.
        return runtime.future_new(function, &words[..params]);
    }
    #[cfg(feature = "jit")]
    if runtime.jit.cold.tiered && !runtime.closure_bridge_reference {
        match runtime.closure_target(closure, function, captured) {
            ClosureTarget::Entry(code) => {
                // The arguments, then the closure: at most `params` words, since it has a capture.
                words.copy_within(captured..params, 0);
                words[count as usize] = closure;
                let words = &words[..count as usize + 1];
                // SAFETY: a closure entry takes these words. #1332: as `invoke`.
                return runtime.lend_to_ctx(ctx, |ctx| unsafe { crate::jit::invoke(code, ctx, words) });
            }
            ClosureTarget::Interpret => {
                return runtime.lend_to_ctx(ctx, |ctx| crate::interp::invoke(ctx, function, &words[..params]));
            }
            ClosureTarget::Function => {}
        }
    }
    match runtime.invoke(ctx, function, &words[..params]) {
        Ok(result) => result,
        Err(error) => fatal(ctx_ref, runtime, error.0),
    }
}

/// #1517: how [`Runtime::closure_target`] answers.
#[cfg(feature = "jit")]
pub(crate) enum ClosureTarget {
    /// Through this entry: the arguments, then the closure.
    Entry(u64),
    /// As any call of the function, with the captures before the arguments.
    Function,
    /// The same, interpreted; the call is counted.
    Interpret,
}

/// #1515: compiled code of a tiered run calls a function that has no code: interpret it, or compile it now.
#[cfg(feature = "jit")]
#[inline(never)]
pub extern "C" fn rt_call_cold(ctx: *mut Ctx, function: u64, arguments: *const Word, count: u64) -> Word {
    let (ctx_ref, runtime, _held) = unsafe { runtime(ctx) };
    let words = unsafe { std::slice::from_raw_parts(arguments, count as usize) };
    match runtime.invoke(ctx, function as usize, words) {
        Ok(result) => result,
        Err(error) => fatal(ctx_ref, runtime, error.0),
    }
}

/// Look a key up: 1 and the value in `scratch` when present, else 0.
#[inline(never)]
pub extern "C" fn rt_map_find(ctx: *mut Ctx, function: u64, pc: u64, map: Word, key: Word) -> u64 {
    let (ctx, runtime, _held) = unsafe { runtime(ctx) };
    match crate::ops::map_find(runtime, function as usize, pc as usize, map, key) {
        Some(value) => {
            ctx.scratch = value;
            1
        }
        None => 0,
    }
}

/// The message of a panic payload.
pub(crate) fn panic_text(payload: &(dyn std::any::Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| text.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "panic".into())
}

/// #1168: the object types whose fieldless values may share one instance: no fields, no destroy, not a runtime
/// object, not held by the runtime (Atomic, Event, …: keyed by address or written in place), no traced slot, and
/// not throwable (a rethrow is recognised by the thrown value's address, so a fresh `throw` must be a fresh value).
pub(crate) fn shareable_objects(program: &okkama_sparrow::Program, held: &[bool], layouts: &crate::heap::Layouts) -> Vec<bool> {
    program.objects.iter().enumerate().map(|(descriptor, object)| {
        object.fields.is_empty()
            && object.destroy.is_none()
            && !object.builtin
            && !held.get(descriptor).copied().unwrap_or(true)
            && layouts.objects.get(descriptor).is_some_and(Vec::is_empty)
            && !object.does.iter().any(|witness| program.roles[witness.role.0 as usize].is_error())
    }).collect()
}

/// Objects whose state the runtime holds rather than their fields (#956): an
/// `Atomic`, a channel and its ends, an event, a lock. They are the receivers of
/// the runtime's object intrinsics (`okkama.<family>.<Object>.<action>`, the
/// compiler's table of runtime-backed objects): the result of a constructor
/// (`new…`) and the first parameter of an action. A constructor's parameters are
/// values, not the object. Two of them are equal only when they are the same
/// object.
pub(crate) fn held_objects(program: &okkama_sparrow::Program) -> Vec<bool> {
    let mut held = vec![false; program.objects.len()];
    for function in &program.functions {
        let Some(intrinsic) = &function.intrinsic else { continue };
        let parts: Vec<&str> = intrinsic.name.split('.').collect();
        let [_, _, object, action] = parts[..] else { continue };
        if !object.starts_with(|c: char| c.is_ascii_uppercase()) {
            continue;
        }
        // A constructor makes the object (its result); an action receives it (its first parameter).
        let ty = if action.starts_with("new") {
            match function.result {
                Some(result) => result,
                None => continue,
            }
        } else {
            let Some(receiver) = function.params.first() else { continue };
            function.registers[receiver.0 as usize]
        };
        if let Some(okkama_sparrow::Type::Object(id) | okkama_sparrow::Type::Successor(id)) = program.ty(ty)
            && let Some(slot) = held.get_mut(id.0 as usize)
        {
            *slot = true;
        }
    }
    held
}

/// The layout rule of `Runtime` (docs/map/decisions.md, 0.7.3 micro regression): a change here moves the fields the
/// per-op paths read; re-measure the micro A/B (v0.7.2 against the candidate, both seeds) and then update the numbers.
#[cfg(test)]
mod layout_tests {
    use super::Runtime;
    use std::mem::offset_of;

    #[test]
    fn layout_runtime_keeps_the_hot_part_first() {
        assert_eq!(offset_of!(Runtime, heap), 0, "the heap leads the hot part");
        assert!(offset_of!(Runtime, loaded) < offset_of!(Runtime, resources), "the hot part keeps its declared order");
        assert!(offset_of!(Runtime, interp) < offset_of!(Runtime, capacities), "the hot part ends before the cold one");
    }

    /// `ops::rt_exec` runs every generic instruction; a `Runtime` built by value on its frame (an emulated worker's,
    /// through an inlined `worker::spawn`) made the runtime's size the cost of each call. The attribute is the guard.
    #[test]
    fn layout_worker_spawn_stays_out_of_rt_exec() {
        let source = include_str!("worker.rs");
        assert!(
            source.contains("#[inline(never)]\n#[cold]\npub fn spawn("),
            "worker::spawn must stay out of line: it builds a Runtime by value"
        );
    }

    /// Pinned on macOS aarch64 with the default features (`jit`, and `host`: `Io` has host fields) in the test build
    /// (`Jit` has a test-only field, so they exceed a release build's by a constant). Other targets and feature sets
    /// are guarded only by the test above.
    #[cfg(all(feature = "jit", feature = "host", target_os = "macos", target_arch = "aarch64"))]
    #[test]
    fn layout_runtime_hot_part_and_size_are_pinned() {
        assert_eq!(offset_of!(Runtime, capacities), PINNED_COLD, "the hot part changed: re-measure the micro A/B");
        assert_eq!(std::mem::size_of::<Runtime>(), PINNED_SIZE, "Runtime's size changed: re-measure the micro A/B");
    }

    // #1404: +8 (5944 → 5952, 6296 → 6304) for the `dev_call` helper's id in `Helpers` (Phase A's jit-calls entries).
    // #1519: +8 for the `builder_copy` helper's id.
    // #1876: +8 (6312 → 6320) for `main`, behind every other field.
    // #1943: +8 for `lost`, in the cold part.
    #[cfg(all(feature = "jit", feature = "host", target_os = "macos", target_arch = "aarch64"))]
    const PINNED_COLD: usize = 5960;
    #[cfg(all(feature = "jit", feature = "host", target_os = "macos", target_arch = "aarch64"))]
    const PINNED_SIZE: usize = 6328;
}

#[cfg(test)]
mod embedding_tests {
    use super::*;
    use crate::budget::{Limits, NativeGroup};
    use okkama_sparrow::{Dst, FuncRef, Function, Instruction as I, Program, Register, Type, TypeRef};

    #[test]
    fn closure_bridge_counts_are_checked_before_access() {
        // #1074: any number of parameters, more than 8 as well.
        for params in [0, 1, 2, 8, 9, 20] {
            let entry = Invocation { code: 0, params, is_async: false };
            for count in 0..=u64::from(params) {
                assert_eq!(entry.capture_count(count), Ok(params as usize - count as usize));
            }
            assert_eq!(entry.capture_count(u64::from(params) + 1), Err("closure argument count exceeds parameter count"));
            assert_eq!(entry.capture_count(u64::MAX), Err("closure argument count exceeds parameter count"));
        }
        let entry = Invocation { code: 0, params: u32::MAX, is_async: true };
        assert_eq!(entry.capture_count(u64::from(u32::MAX)), Ok(0));
        assert_eq!(entry.capture_count(0), Ok(u32::MAX as usize));
    }

    /// #1009: outside the crate a `Loaded` is made only from a verified
    /// program: a hand-made one with a parameter register out of range is
    /// refused before any analysis indexes it.
    #[test]
    fn public_runtimes_verify_their_program() {
        let source = "sparrow 25\nmodule \"bad\" \"1.0.0\"\ntype t0 int\n\
            function f0 \"f\" {\n registers [t0]\n params [r0]\n result t0\n 0: ret r0\n}\n";
        let good = okkama_sparrow::assemble(source).unwrap();
        assert!(Runtime::new(Loaded::verified(good.clone()).unwrap()).is_ok());
        let mut bad = good;
        bad.functions[0].params = vec![okkama_sparrow::Register(7)];
        assert!(Loaded::verified(bad).is_err());
    }

    fn bridge_runtime() -> Box<Runtime> {
        let source = "sparrow 25\nmodule \"bridge\" \"1.0.0\"\ntype t0 int\n\
            function f0 \"sync\" {\n registers [t0, t0]\n params [r0, r1]\n result t0\n 0: ret r0\n}\n\
            function f1 \"async\" async {\n registers [t0]\n params [r0]\n result t0\n 0: ret r0\n}\n";
        Box::new(Runtime::new(Loaded::new(okkama_sparrow::assemble(source).unwrap())).unwrap())
    }

    fn bridge_context(runtime: &mut Runtime) -> Ctx {
        Ctx { status: OK, stack_limit: 0, failure: UNBOUND, runtime, entry_frame: 0, scratch: UNBOUND }
    }

    /// #1333: a helper's derivation takes the loan out of `ctx` until its `Held` drops; code it calls with `ctx`
    /// alone may derive again only under a loan of its own. (Debug builds: release builds take nothing.)
    #[cfg(debug_assertions)]
    #[test]
    fn loan_check_takes_the_loan_and_wants_a_new_one_for_nested_code() {
        let mut runtime = bridge_runtime();
        let mut ctx = bridge_context(&mut runtime);
        let ctx: *mut Ctx = &mut ctx;
        let lent = unsafe { (*ctx).runtime };
        {
            let (outer, _held) = unsafe { derive(ctx) };
            assert!(unsafe { (*ctx).runtime }.is_null(), "taken while the helper holds it");
            // Nested code with `ctx` alone: without a loan the derivation fails with the check's message.
            let missing = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (_, _held) = unsafe { derive(ctx) };
            }));
            let payload = missing.expect_err("a derivation without a loan");
            let message = payload.downcast_ref::<&str>().copied().unwrap_or_default();
            assert!(message.contains("#1333 loan check"), "{message}");
            assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { peek(ctx) }.loaded.program.functions.len())).is_err());
            // Under the outer frame's loan it may.
            let inner = outer.lend_to_ctx(ctx, |ctx| {
                let (inner, _held) = unsafe { derive(ctx) };
                inner as *mut Runtime
            });
            assert_eq!(inner, outer as *mut Runtime);
            assert!(unsafe { (*ctx).runtime }.is_null(), "the loan put back what the helper left: still taken");
        }
        assert_eq!(unsafe { (*ctx).runtime }, lent, "put back when the helper's hold ends");
    }

    #[test]
    fn closure_bridge_invalid_helpers_fail_before_touching_input() {
        for reference in [false, true] {
            for count in [3, u64::MAX] {
                let mut runtime = bridge_runtime();
                runtime.closure_bridge_reference = reference;
                let closure = runtime.heap.closure_new(0, &[]);
                let mut ctx = bridge_context(&mut runtime);
                // No readable arguments: invalid counts must fail before a read.
                assert_eq!(rt_call_closure(&mut ctx, closure, std::ptr::null(), count), 0);
                assert_eq!(ctx.status, FATAL);
                assert_eq!(runtime.fatal.as_deref(), Some("closure argument count exceeds parameter count"));
            }
        }
        for (function, count, expected) in [
            (0, 3, "closure capture count exceeds parameter count"),
            (0, u64::MAX, "closure capture count exceeds parameter count"),
            (u64::MAX, 0, "invalid closure function"),
        ] {
            let mut runtime = bridge_runtime();
            let mut ctx = bridge_context(&mut runtime);
            assert_eq!(rt_closure(&mut ctx, function, std::ptr::null(), count), 0);
            assert_eq!(ctx.status, FATAL);
            assert_eq!(runtime.fatal.as_deref(), Some(expected));
        }
    }

    /// #1517: a closure made before its function's closure entry gets it: the one whose call makes the function hot, and
    /// one made earlier at its next call. The function's ordinary code is not compiled for them.
    #[cfg(feature = "jit")]
    #[test]
    fn closure_tier_gives_an_early_closure_its_entry() {
        let mut runtime = bridge_runtime();
        runtime.use_engine(crate::Engine::Tiered(crate::Tier { calls: 2, edges: 2 }));
        let small = |n: i64| crate::word::small(n).unwrap();
        let (first, second) = (runtime.heap.closure_new(0, &[small(7)]), runtime.heap.closure_new(0, &[small(8)]));
        let mut ctx = bridge_context(&mut runtime);
        let argument = [small(1)];
        let mut call = |runtime: &mut Runtime, closure| {
            ctx.runtime = runtime;
            let result = rt_call_closure(&mut ctx, closure, argument.as_ptr(), 1);
            assert_eq!(ctx.status, OK);
            result
        };
        assert_eq!(call(&mut runtime, first), small(7));
        assert_eq!(runtime.heap.field(first, 0), 0, "interpreted: no entry yet");
        assert_eq!(call(&mut runtime, first), small(7), "interpreted while a worker makes the entry (#1519)");
        runtime.jit.settle();
        assert_eq!(call(&mut runtime, first), small(7));
        let entry = runtime.heap.field(first, 0);
        assert_ne!(entry, 0, "the first call after the entry is made records it");
        assert_eq!(runtime.heap.field(second, 0), 0);
        assert_eq!(call(&mut runtime, second), small(8), "its own capture");
        assert_eq!(runtime.heap.field(second, 0), entry);
        assert_eq!(runtime.heap.capture(second, 0), small(8), "the capture is kept");
        assert_eq!(runtime.invocations[0].code, 0, "no ordinary code for closure calls");
    }

    /// #1519: code a worker is making that is needed at once (here, asked for by `compile`) is waited for and
    /// published once; without workers the call that makes a function hot compiles it.
    #[cfg(feature = "jit")]
    #[test]
    fn tier_code_made_behind_is_published_once() {
        let tier = crate::Engine::Tiered(crate::Tier { calls: 1, edges: 1 });
        let mut runtime = bridge_runtime();
        runtime.use_engine(tier);
        assert_eq!(runtime.promoted(1), None, "a worker makes it");
        let code = crate::jit::compile(&mut runtime, 1).unwrap();
        assert_eq!(runtime.invocations[1].code, code);
        assert_eq!(runtime.promoted(1), Some(code));
        runtime.jit.settle();
        assert_eq!(crate::jit::compile(&mut runtime, 1).unwrap(), code);

        let mut runtime = bridge_runtime();
        runtime.use_engine(tier);
        runtime.limits.memory = Some(1 << 30);
        assert_eq!(runtime.promoted(1), Some(runtime.invocations[1].code).filter(|&code| code != 0), "made in the call");
    }

    /// #1515: a function the JIT cannot compile stays interpreted, and is tried once.
    #[cfg(feature = "jit")]
    #[test]
    fn closure_tier_interprets_what_cannot_be_compiled() {
        let mut runtime = bridge_runtime();
        runtime.use_engine(crate::Engine::Tiered(crate::Tier { calls: 1, edges: 1 }));
        runtime.limits.memory = Some(1);
        let small = |n: i64| crate::word::small(n).unwrap();
        let closure = runtime.heap.closure_new(0, &[small(7)]);
        let mut ctx = bridge_context(&mut runtime);
        assert_eq!(rt_call_closure(&mut ctx, closure, [small(1)].as_ptr(), 1), small(7));
        assert_eq!(ctx.status, OK);
        runtime.limits = Limits::default();
        ctx.runtime = &mut *runtime;
        assert_eq!(rt_call_closure(&mut ctx, closure, [small(1)].as_ptr(), 1), small(7));
        assert_eq!(runtime.heap.field(closure, 0), 0, "refused for good");
    }

    #[cfg(feature = "jit")]
    #[test]
    fn closure_bridge_invocation_publication_is_stable() {
        let mut runtime = bridge_runtime();
        let base = runtime.invocations.as_ptr();
        assert_eq!(std::mem::size_of::<Invocation>(), 16);
        assert_eq!(std::mem::offset_of!(Invocation, code), 0);
        assert!(runtime.invocations.iter().all(|entry| entry.code == 0));
        for function in [0, 1] {
            let entry = runtime.invocations[function];
            let address = crate::jit::compile(&mut runtime, function).unwrap();
            assert_ne!(address, 0);
            assert_eq!(runtime.invocations.as_ptr(), base);
            assert_eq!(runtime.invocations[function].code, address);
            assert_eq!(runtime.invocations[function].params, entry.params);
            assert_eq!(runtime.invocations[function].is_async, entry.is_async);
            assert_eq!(crate::jit::compile(&mut runtime, function).unwrap(), address);
        }
    }

    #[cfg(feature = "jit")]
    #[test]
    fn closure_bridge_compilation_failure_does_not_publish_code() {
        let mut runtime = bridge_runtime();
        // A tiny compile-cost budget refuses even this one-instruction body.
        // No large fixture or machine-code invocation is needed.
        runtime.limits.memory = Some(1);
        let closure = runtime.heap.closure_new(0, &[crate::word::small(1).unwrap(), crate::word::small(2).unwrap()]);
        let mut ctx = bridge_context(&mut runtime);
        assert_eq!(rt_call_closure(&mut ctx, closure, [].as_ptr(), 0), 0);
        assert_eq!(ctx.status, FATAL);
        assert!(runtime.fatal.as_deref().unwrap().contains("compiling it would take more than"));
        assert_eq!(runtime.invocations[0].code, 0);
        assert_eq!(runtime.invocations[0].params, 2);
        // A failed compilation left no callable address; the compiler can
        // still finalize the same declaration after its budget is restored.
        runtime.limits = Limits::default();
        assert_ne!(crate::jit::compile(&mut runtime, 0).unwrap(), 0);
    }

    /// `main` returns the wall clock: one native of the Clock group.
    fn clock() -> Box<Runtime> {
        let native = Function {
            symbol: "runtime/time@1::wall_clock/0".into(),
            is_async: false,
            native: Some("runtime/time@1::wall_clock/0".into()),
            intrinsic: None,
            registers: Vec::new(),
            params: Vec::new(),
            result: Some(TypeRef(0)),
            code: Vec::new(),
            handlers: Vec::new(),
        };
        let main = Function {
            symbol: "main".into(),
            is_async: false,
            native: None,
            intrinsic: None,
            registers: vec![TypeRef(0)],
            params: Vec::new(),
            result: Some(TypeRef(0)),
            code: vec![
                I::Call { dst: Some(Dst(Register(0))), function: FuncRef(0), args: Vec::new() },
                I::Return { value: Some(Register(0)) },
            ],
            handlers: Vec::new(),
        };
        let program = Program {
            module: "app".into(),
            version: "1.0.0".into(),
            types: vec![Type::Int],
            functions: vec![native, main],
            entry: Some(FuncRef(1)),
            ..Program::default()
        };
        program.verify().unwrap();
        Box::new(Runtime::new(Loaded::new(program)).unwrap())
    }

    #[test]
    fn a_native_outside_the_permitted_groups_fails_the_program() {
        let mut runtime = clock();
        runtime.limits = Limits { natives: Some(vec![NativeGroup::Fs]), ..Limits::default() };
        let error = runtime.run_function(1, 1 << 24).unwrap_err();
        assert!(error.0.contains("Native runtime/time@1::wall_clock/0 needs the Clock permission"), "{}", error.0);
        let mut runtime = clock();
        runtime.limits = Limits { natives: Some(vec![NativeGroup::Clock]), ..Limits::default() };
        assert!(runtime.run_function(1, 1 << 24).is_ok());
    }

    #[test]
    fn a_panicking_native_is_an_internal_error_and_poisons_the_runtime() {
        let mut runtime = clock();
        crate::natives::PANIC_NEXT.with(|next| next.set(true));
        let error = runtime.run_function(1, 1 << 24).unwrap_err();
        assert!(error.0.contains("internal error in native runtime/time@1::wall_clock/0: provider failure"), "{}", error.0);
        assert!(runtime.poisoned);
        let again = runtime.run_function(1, 1 << 24).unwrap_err();
        assert!(again.0.contains("unusable"), "{}", again.0);
        // A fresh runtime in the same process works.
        assert!(clock().run_function(1, 1 << 24).is_ok());
    }
}

#[cfg(test)]
mod trace_tests {
    use super::{ordered_sites, record_site};
    use crate::Site;

    fn recorded(count: u32, limit: usize, tail: usize) -> (Vec<Site>, u64) {
        let (mut trace, mut omitted) = (Vec::new(), 0);
        for activation in 0..count {
            record_site(&mut trace, &mut omitted, (activation, 0), limit, tail);
        }
        (ordered_sites(&trace, omitted, tail), omitted)
    }

    fn functions(sites: &[Site]) -> Vec<u32> {
        sites.iter().map(|site| site.function).collect()
    }

    /// #1034: a trace cut at its limit keeps the innermost activations and the
    /// outermost ones (the entry frames), in unwinding order, and counts the
    /// ones between.
    #[test]
    fn a_full_trace_keeps_its_head_and_its_tail() {
        let (sites, omitted) = recorded(8, 8, 3);
        assert_eq!((functions(&sites), omitted), ((0..8).collect(), 0));
        let (sites, omitted) = recorded(9, 8, 3);
        assert_eq!((functions(&sites), omitted), (vec![0, 1, 2, 3, 4, 6, 7, 8], 1));
        for count in [10, 11, 12, 100, 101] {
            let (sites, omitted) = recorded(count, 8, 3);
            assert_eq!(functions(&sites), vec![0, 1, 2, 3, 4, count - 3, count - 2, count - 1], "{count}");
            assert_eq!(omitted, u64::from(count) - 8, "{count}");
        }
    }
}

// #1404: compiled only into diagnostic JIT entries (OKKAMA_DEV=jit-calls).
#[cfg(feature = "jit")]
pub extern "C" fn rt_dev_call(_ctx: *mut Ctx, function: u64, closure: u64) {
    okkama_devtrace::count!("jit-calls", format!("{} {function}", if closure == 0 { "entry" } else { "closure" }));
}
