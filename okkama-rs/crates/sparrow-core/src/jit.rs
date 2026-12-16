//! Whole-function compilation to machine code (Cranelift), lazily on first call.
//!
//! Every function takes the context and its parameters as words and returns
//! one word (floats travel as bits). Calls go through the code table: a zero
//! entry compiles the callee first. Known ordinary entries already published
//! in this runtime can embed their stable address (see docs/ready-callees.md).
//! Integer and reference registers are
//! declared for stack maps unless every definition is proven pointer-free.
//! Every collecting call remains a precise safepoint; the
//! collector walks frame records (frame pointers are preserved) and reads the
//! spilled slots of each frame from the map of its return address.
#![allow(unsafe_code)]

use crate::Error;
use crate::heap::{self, Heap};
use crate::intrinsics::Intrinsic;
use crate::program::{Kind, dispatch_table, failure_or_region, generic, suspends};
use crate::runtime::{self, Ctx, FAILED, OK, Runtime};
use crate::word::{self, Repr, Word};
use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::ir::{AbiParam, Block, InstBuilder, MemFlagsData, Signature, StackSlotData, StackSlotKind, TrapCode, Value, types};
use cranelift_codegen::settings::{self, Configurable};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::{FuncId, Linkage, Module, ModuleReloc, default_libcall_names};
use okkama_sparrow::{Cmp, Constant, Instruction as I, Target, Type};
use std::collections::BTreeMap;

/// What a runtime helper may do, beyond computing its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// Allocates heap objects.
    Allocates,
    /// May collect (a safepoint: the caller's frame is walked for roots).
    Collects,
    /// Runs machine code (compiled functions, destroys, async bodies).
    Reenters,
    /// May set a failure status, which machine code reads after the call or
    /// returns to its caller.
    Fails,
}

/// One description per helper (H-06): its Rust signature, checked at compile
/// time (the function must coerce to exactly that `extern "C"` pointer type;
/// each scalar is 8 bytes), the Cranelift signature derived from it, and its
/// effects. A panic inside a helper aborts with its message at the `extern
/// "C"` boundary and never unwinds through machine code.
macro_rules! helpers {
    ($(
        $(#[$meta:meta])* $field:ident = $function:path
        as ($ctx:ident $(, $arg:ident: $ty:ty)*) $(-> $ret:ty)? ; [$($effect:ident),*];
    )*) => {
        #[derive(Debug)]
        struct Helpers { $($(#[$meta])* $field: FuncId,)* }

        /// Every helper and its effects, in declaration order.
        pub const HELPERS: &[(&str, &[Effect])] = &[$($(#[$meta])* (stringify!($field), &[$(Effect::$effect),*]),)*];


        $(
            $(#[$meta])*
            const _: () = {
                $(assert!(std::mem::size_of::<$ty>() == 8
                    || (std::mem::size_of::<$ty>() == 16 && std::mem::align_of::<$ty>() == 8));)*
                $(assert!(std::mem::size_of::<$ret>() == 8);)?
            };
            $(#[$meta])*
            const _: extern "C" fn(*mut Ctx $(, $ty)*) $(-> $ret)? = $function;
        )*

        fn declare_helpers(builder: &mut JITBuilder) {
            $($(#[$meta])* builder.symbol(concat!("sparrow_core_", stringify!($field)), $function as *const u8);)*
        }

        fn import_helpers(module: &mut JITModule) -> Result<Helpers, Error> {
            Ok(Helpers { $($(#[$meta])* $field: {
                let mut signature = module.make_signature();
                signature.params.push(AbiParam::new(types::I64));
                $(let _ = stringify!($arg);
                    for _ in 0..std::mem::size_of::<$ty>() / 8 {
                        signature.params.push(AbiParam::new(types::I64));
                    }
                )*
                $(let _ = stringify!($ret); signature.returns.push(AbiParam::new(types::I64));)?
                module
                    .declare_function(concat!("sparrow_core_", stringify!($field)), Linkage::Import, &signature)
                    .map_err(|e| Error(format!("JIT helper: {e}")))?
            },)* })
        }

        impl Helpers {
            /// The ids in `HELPERS` order.
            fn ids(&self) -> Vec<FuncId> {
                vec![$($(#[$meta])* self.$field),*]
            }
        }
    };
}

helpers! {
    allocate = runtime::rt_allocate as (ctx, words: u64) -> Word; [Allocates, Collects];
    poll = runtime::rt_poll as (ctx); [Fails];
    compile = runtime::rt_compile as (ctx, function: u64) -> u64; [Fails];
    dev_call = runtime::rt_dev_call as (ctx, function: u64, closure: u64); [];
    int = runtime::rt_int as (ctx, op: u64, left: Word, right: Word) -> Word; [Allocates, Collects, Fails];
    int_order = runtime::rt_int_order as (ctx, left: Word, right: Word) -> i64; [];
    concat = runtime::rt_concat as (ctx, left: Word, right: Word) -> Word; [Allocates, Collects, Fails];
    concat_n = runtime::rt_concat_n as (ctx, parts: *const Word, count: u64) -> Word; [Allocates, Collects, Fails];
    array = runtime::rt_array as (ctx, repr: u64, elements: *const Word, count: u64) -> Word; [Allocates, Collects];
    trap = runtime::rt_trap as (ctx, message: Word) -> Word; [Allocates, Fails];
    index_trap = runtime::rt_index_trap as (ctx, index: Word, length: u64) -> Word; [Allocates, Fails];
    stack_overflow = runtime::rt_stack_overflow as (ctx) -> Word; [Allocates, Fails];
    throw = runtime::rt_throw as (ctx, value: Word) -> Word; [Allocates, Fails];
    trace = runtime::rt_trace as (ctx, function: u64, pc: u64, frame: u64); [];
    native = runtime::rt_native as (ctx, function: u64, arguments: *const Word, count: u64) -> Word; [Allocates, Collects, Fails];
    float = runtime::rt_float as (ctx, op: u64, left: u64, right: u64) -> u64; [Allocates, Fails];
    exec = crate::ops::rt_exec as (ctx, function: u64, pc: u64, uses: *const Word, registers: *const okkama_sparrow::Register, count: u64) -> Word; [Allocates, Collects, Reenters, Fails];
    call_closure = runtime::rt_call_closure as (ctx, closure: Word, arguments: *const Word, count: u64) -> Word; [Allocates, Collects, Reenters, Fails];
    call_cold = runtime::rt_call_cold as (ctx, function: u64, arguments: *const Word, count: u64) -> Word; [Allocates, Collects, Reenters, Fails];
    map_find = runtime::rt_map_find as (ctx, function: u64, pc: u64, map: Word, key: Word) -> u64; [];
    intrinsic = crate::intrinsics::rt_intrinsic as (ctx, function: u64, arguments: *const Word, count: u64) -> Word; [Allocates, Collects, Reenters, Fails];
    failure_op = crate::failures::rt_failure_op as (ctx, function: u64, pc: u64, uses: *const Word) -> Word; [Allocates, Collects, Reenters, Fails];
    catch = crate::failures::rt_catch as (ctx, function: u64, pc: u64, failure: Word) -> u64; [Allocates];
    created = crate::failures::rt_created as (ctx, descriptor: u64, object: Word); [];
    region_add = crate::failures::rt_region_add as (ctx, region: Word, value: Word, own: u64) -> Word; [Allocates];
    region_new = crate::failures::rt_region_new as (ctx) -> Word; [Allocates];
    region_leave = crate::failures::rt_region_leave as (ctx, region: Word, keep: *const Word, count: u64); [Allocates, Collects, Reenters, Fails];
    resource_pin = crate::failures::rt_resource_pin as (ctx, object: Word); [];
    dev_site = crate::failures::rt_dev_site as (ctx, kind: u64, function: u64, pc: u64); [];
    resource_leave = crate::failures::rt_resource_leave as (ctx, object: Word); [Allocates, Collects, Reenters, Fails];
    builder_push = crate::ops::rt_builder_push as (ctx, builder: Word, item: Word) -> Word; [Allocates];
    builder_new = crate::ops::rt_builder_new as (ctx, repr: u64) -> Word; [Allocates, Collects];
    builder_learned = crate::ops::rt_builder_learned as (ctx, repr: u64, site: u64) -> Word; [Allocates, Collects];
    builder_sized = crate::ops::rt_builder_sized as (ctx, repr: u64, count: Word) -> Word; [Allocates, Collects];
    builder_copy = crate::ops::rt_builder_copy as (ctx, builder: Word) -> Word; [Allocates, Collects];
    builder_finish = crate::ops::rt_builder_finish as (ctx, builder: Word, packed: u64) -> Word; [Allocates, Collects, Fails];
    rat_new = crate::ops::rt_rat_new as (ctx, left: Word, right: Word) -> Word; [Allocates, Collects, Fails];
    map_len = crate::ops::rt_map_len as (ctx, map: Word) -> Word; [Allocates, Collects];
    trie_get = crate::ops::rt_trie_get as (ctx, array: Word, position: u64) -> Word; [Allocates];
    int_text = crate::ops::rt_int_text as (ctx, word: Word) -> Word; [Allocates, Collects, Fails];
    future_new = crate::tasks::rt_future_new as (ctx, function: u64, arguments: *const Word, count: u64) -> Word; [Allocates, Collects, Fails];
    await_take = crate::tasks::rt_await_take as (ctx, this: Word, future: Word) -> u64; [Collects, Reenters, Fails];
    await_ = crate::tasks::rt_await as (ctx, this: Word, future: Word) -> u64; [Collects, Reenters, Fails];
    region_settle = crate::tasks::rt_region_settle as (ctx, this: Word, region: Word, keep: Word, failure: Word) -> u64; [Allocates, Collects, Reenters, Fails];
    resource_settle = crate::tasks::rt_resource_settle as (ctx, this: Word, object: Word, failure: Word) -> u64; [Allocates, Collects, Reenters, Fails];
    complete = crate::tasks::rt_complete as (ctx, frame: Word, value: Word); [Collects, Reenters];
    spawn = crate::tasks::rt_spawn as (ctx, future: Word) -> Word; [Reenters, Fails];
    fut = crate::tasks::rt_fut as (ctx, op: u64, future: Word) -> Word; [Reenters, Fails];
}

const COMPILE_HEADER: &str = "; compile\tfunction\tinstructions\tregisters\tsuspensions\tclif blocks\tclif instructions\tsafepoints\tcode bytes\tframe bytes\tdeclare\tliveness\temit\tfinalize\tcodegen\tmaps\tdefinitions\ttables (microseconds)";

pub struct Jit {
    module: JITModule,
    helpers: Helpers,
    ids: BTreeMap<usize, FuncId>,
    /// Each function's entries besides its body (`Entry::Closure` #1110, `Entry::Osr` #1515); a slot holds the code
    /// once published (0 before).
    entry_ids: BTreeMap<(usize, Entry), FuncId>,
    entries: BTreeMap<(usize, Entry), Box<u64>>,
    /// Closure entries a compiled function's `fn.closure` asked for, compiled after it.
    closure_requests: Vec<(usize, usize)>,
    /// #1113: the general version of each function that got a small-int version (the published code), which
    /// the small version restarts in when an int leaves the tagged-small range.
    /// Compiled at the first restart (0 until then): a call that stays small never compiles it.
    /// #1519: also of each loop entry whose code is a small-int version.
    general: BTreeMap<(usize, Entry), Box<General>>,
    general_ids: BTreeMap<(usize, Entry), FuncId>,
    /// #457, #1186: the JIT's cold state (boxed, and `compile_threads` a byte: the JIT lies inline in the runtime's
    /// hot part, whose layout is pinned, `runtime::layout_tests`), in the slot `compile_threads` had: code batches and
    /// the learned builder sizes.
    pub(crate) cold: Box<Cold>,
    isa: cranelift_codegen::isa::OwnedTargetIsa,
    pool: Option<background::Pool>,
    pending: BTreeMap<usize, Vec<usize>>,
    /// #1147: background workers (default 1 with a second core; 0: all compilation on the VM thread).
    /// The pool starts on the first speculation; `pending` records submitted functions and their lazy callees.
    compile_threads: u8,
    /// `SPARROW_CORE_SMALL_INTS=0` compiles no small-int versions (A/B in one binary).
    small_ints: bool,
    /// #1527: small-int versions that fill builders, make objects and inline calls (`SPARROW_CORE_SMALL_VALUES`).
    small_values: bool,
    /// #1184: one finiteness test per group of float operations (`SPARROW_CORE_FLOAT_GROUPS`).
    float_groups: FloatGroups,
    /// Stack map of each call site: return address, the frame's FP-to-SP
    /// distance, and the SP offsets of its live words.
    maps: Vec<(u64, u32, Vec<u32>)>,
    /// Address ranges of compiled functions, sorted by start.
    ranges: Vec<(u64, u64)>,
    /// (role, slot) → function index by object descriptor (u64::MAX: none).
    dispatch: BTreeMap<(u32, u32), Box<[u64]>>,
    /// The registers each `rt_exec` call site passes, in visit order: the
    /// helper reads them instead of visiting the instruction on every call
    /// (#325). Machine code holds their addresses, so they live as long.
    operands: Vec<Box<[okkama_sparrow::Register]>>,
    /// Calls of each helper (`HELPERS` order) from code compiled under
    /// `--stats`; machine code increments them, other code does not count.
    helper_counts: Box<[u64]>,
    /// The largest machine frame compiled, bytes (`--stats`).
    largest_frame: u32,
    /// Functions whose CLIF and machine code go to stderr (`SPARROW_CORE_DUMP`).
    dump: Chosen,
    /// Functions compiled without Cranelift's optimizations, and the target
    /// that does it (`SPARROW_CORE_UNOPTIMIZED`).
    unoptimized: Chosen,
    unoptimized_isa: Option<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>>,
    /// Functions compiled without the core's inline fast paths: each
    /// instruction that has one runs through the shared slow path instead
    /// (`SPARROW_CORE_PLAIN`).
    plain: Chosen,
    /// Keep lazy dispatch for selected callers (`SPARROW_CORE_OLD_DISPATCH`).
    old_dispatch: Chosen,
    /// Callers compiled without inlining (`SPARROW_CORE_NO_INLINE`, #927), for differential runs.
    no_inline: Chosen,
    /// #1182: when blocks are sealed (`SPARROW_CORE_SEAL`).
    seal: seal::SealPolicy,
    #[cfg(test)]
    emitted: BTreeMap<usize, cranelift_codegen::ir::Function>,
    /// Async bodies whose stack maps Cranelift's frontend keeps, as before
    /// #354 (`SPARROW_CORE_FRONTEND_MAPS`); synchronous functions always do
    /// (#362).
    frontend_maps: Chosen,
    /// Allocations of each inline allocation site compiled under `--stats`:
    /// its label and the count and bytes machine code adds there (#55).
    alloc_sites: Vec<(String, Box<[u64; 2]>)>,
    /// Where compilation spends its time (`SPARROW_CORE_PROFILE_COMPILE=1`,
    /// #345): a line per function on stderr, and Cranelift's own passes,
    /// summed, when the JIT is dropped.
    profile: Option<cranelift_codegen::timing::PassTimes>,
    /// #1074: the adapter that calls compiled code of each arity over 8 from Rust (see [`Jit::spread`]).
    spreads: BTreeMap<usize, u64>,
}

impl Drop for Jit {
    fn drop(&mut self) {
        if let Some(passes) = &self.profile {
            eprintln!("; Cranelift passes, all compiled functions\n{passes}");
        }
    }
}

/// Functions chosen by symbol in an environment variable: a comma-separated
/// list, or `*` for all. Bisecting a wrong result over these lists narrows it
/// to one compiled function without rebuilding (#44).
#[derive(Debug, Default)]
struct Chosen {
    all: bool,
    symbols: std::collections::BTreeSet<String>,
}

impl Chosen {
    fn from_env(variable: &str) -> Self {
        let Some(text) = std::env::var_os(variable) else {
            return Self::default();
        };
        let text = text.to_string_lossy();
        let symbols: std::collections::BTreeSet<String> =
            text.split(',').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
        Self { all: symbols.contains("*"), symbols }
    }

    fn any(&self) -> bool {
        self.all || !self.symbols.is_empty()
    }

    fn has(&self, symbol: &str) -> bool {
        self.all || self.symbols.contains(symbol)
    }
}

impl Jit {
    /// #588: fill the dispatch entries of the objects an extension appended, in place (the tables are as long as
    /// the session's object capacity).
    pub(crate) fn extend_dispatch(&mut self, program: &okkama_sparrow::Program, from: usize) {
        for (&(role, slot), table) in &mut self.dispatch {
            for (descriptor, object) in program.objects.iter().enumerate().skip(from) {
                if let Some(witness) = object.does.iter().find(|w| w.role.0 == role) {
                    table[descriptor] = u64::from(witness.slots[slot as usize].0);
                }
            }
        }
    }
}

#[path = "jit/background.rs"]
mod background;
#[path = "jit/passes.rs"]
mod passes;
mod seal;
#[path = "jit/float_group.rs"]
mod float_group;
#[path = "jit/range_facts.rs"]
mod range_facts;
/// Which functions get a small-int version (#1113, #1527).
mod small;
use float_group::FloatGroups;

/// The target for compiled code, at a Cranelift optimization level.
fn target(opt_level: &str) -> Result<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>, Error> {
    target_with(opt_level, "backtracking")
}

/// #1404 (item 5): the target of cheap codegen: no optimizations, single-pass register allocation.
fn cheap_target() -> Result<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>, Error> {
    target_with("none", "single_pass")
}

fn target_with(opt_level: &str, regalloc: &str) -> Result<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>, Error> {
    let mut flags = settings::builder();
    let set = |flags: &mut settings::Builder, name: &str, value: &str| {
        flags.set(name, value).map_err(|e| Error(format!("JIT flag {name}: {e}")))
    };
    set(&mut flags, "opt_level", opt_level)?;
    set(&mut flags, "regalloc_algorithm", regalloc)?;
    set(&mut flags, "is_pic", "false")?;
    set(&mut flags, "use_colocated_libcalls", "false")?;
    // The collector walks frame records to find each frame's stack map.
    set(&mut flags, "preserve_frame_pointers", "true")?;
    // Cranelift's IR verifier checks the emitter, not the program: a quarter
    // of the compile time of a large async program (#345). Debug builds,
    // and so the gate's debug tests, keep it; `SPARROW_CORE_VERIFY=1` turns
    // it on in a release build.
    let verify = cfg!(debug_assertions)
        || crate::env_switch::enabled("SPARROW_CORE_VERIFY");
    set(&mut flags, "enable_verifier", if verify { "true" } else { "false" })?;
    cranelift_native::builder()
        .map_err(|e| Error(format!("JIT target: {e}")))?
        .finish(settings::Flags::new(flags))
        .map_err(|e| Error(format!("JIT target: {e}")))
}

/// Largest machine frame of a compiled function: a quarter of the stack
/// headroom (`STACK_HEADROOM`), leaving the rest to the Rust helpers below the
/// deepest machine frame.
pub const MAX_FRAME: u64 = crate::runtime::STACK_HEADROOM / 4;

/// Memory compiling one function may take (#73). Machine-code liveness and
/// register allocation keep a set per Cranelift block, so the cost is about
/// Σ registers live at an instruction × blocks it emits — quadratic for k
/// values live across k fallible instructions. A memory budget lowers it.
pub const MAX_COMPILE_BYTES: u64 = 256 << 20;
/// Compiler bytes per live register in one block (measured: about 58).
const BYTES_PER_LIVE_BLOCK: u64 = 64;
/// No instruction emits more blocks than this (inline allocation, checks).
const MAX_BLOCKS_PER_INSTRUCTION: u64 = 16;

/// The compile-cost limit for its refusal (#1066): whole MiB from 1 MiB, KiB
/// below (a budget under 1 MiB printed "more than 0 MiB"), bytes below 1 KiB.
fn compile_limit_text(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} bytes"),
        1024..0x10_0000 => format!("{} KiB", bytes >> 10),
        _ => format!("{} MiB", bytes >> 20),
    }
}

impl std::fmt::Debug for Jit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Jit")
            .field("functions", &self.ids.len())
            .field("safepoints", &self.maps.len())
            .finish_non_exhaustive()
    }
}

impl Jit {
    pub fn new() -> Result<Self, Error> {
        // The layout perturbation of the micro A/B (#933, `code_memory`).
        let shift = crate::env_switch::bytes("SPARROW_CORE_CODE_SHIFT", crate::code_memory::MAX_SHIFT).map_err(Error)?;
        Self::with_code_shift(shift.unwrap_or(0))
    }

    /// The closure entry of `function` for `captures` captures, or 0.
    pub(crate) fn closure_code(&self, function: usize, captures: usize) -> u64 {
        self.entry_code(function, Entry::Closure(captures))
    }

    /// The published code of `function`'s `entry` (not its body), or 0.
    fn entry_code(&self, function: usize, entry: Entry) -> u64 {
        self.entries.get(&(function, entry)).map_or(0, |slot| **slot)
    }

    /// Tests: refuse `function` as too large, and inline nothing, so that its callers call it.
    #[cfg(test)]
    pub(crate) fn refuse(&mut self, function: usize) {
        self.cold.refused.insert(function);
        self.no_inline = Chosen { all: true, ..Chosen::default() };
    }

    /// The JIT of a run that interprets code until it is hot (#1515), or compiles everything at its first call.
    pub(crate) fn for_run(tiered: bool) -> Result<Self, Error> {
        let mut jit = Self::new()?;
        jit.cold.tiered = tiered;
        Ok(jit)
    }

    /// A JIT whose functions start `shift` bytes past their pages (#933).
    pub(crate) fn with_code_shift(shift: usize) -> Result<Self, Error> {
        let isa = target("speed")?;
        // #1205: both read through `env_switch`, so a value they cannot read is an error, not the default.
        let compile_threads = crate::env_switch::count("SPARROW_CORE_COMPILE_THREADS", 64).map_err(Error)?;
        // #1185: the A/B switch of dropping a compiled unit's Cranelift context.
        let _ = KEEP_UNIT_CONTEXT.set(crate::env_switch::enabled("SPARROW_CORE_KEEP_UNIT_CONTEXT"));
        let reloads = match crate::env_switch::choice("SPARROW_CORE_RELOADS", &["always", "never"]).map_err(Error)? {
            Some(0) => ReloadPolicy::Always,
            Some(_) => ReloadPolicy::Never,
            None => ReloadPolicy::NotInLoops,
        };
        let _ = RELOADS.set(reloads);
        let seal = seal::read_policy()?;
        let unoptimized = Chosen::from_env("SPARROW_CORE_UNOPTIMIZED");
        let unoptimized_isa = if unoptimized.any() { Some(target("none")?) } else { None };
        let batching = match crate::env_switch::choice("SPARROW_CORE_CODE_BATCH", &["0", "callees", "page"]).map_err(Error)? {
            None | Some(0) => Batching::Off,
            Some(1) => Batching::Callees,
            Some(_) => Batching::Page,
        };
        let float_groups = FloatGroups::from_env().map_err(Error)?;
        let jit_isa = isa.clone();
        let mut builder = JITBuilder::with_isa(isa, default_libcall_names());
        let memory = crate::code_memory::CodeMemory::new(shift);
        let meter = memory.meter();
        builder.memory_provider(Box::new(memory));
        declare_helpers(&mut builder);
        let mut module = JITModule::new(builder);
        let helpers = import_helpers(&mut module)?;
        Ok(Self {
            module,
            helpers,
            ids: BTreeMap::new(),
            entry_ids: BTreeMap::new(),
            entries: BTreeMap::new(),
            closure_requests: Vec::new(),
            general: BTreeMap::new(),
            general_ids: BTreeMap::new(),
            // #1147: one worker where there is a second core (two were no faster on the ladder, for +3 MB more peak
            // footprint: each worker's heap keeps Cranelift's working set); `SPARROW_CORE_COMPILE_THREADS=0` compiles
            // everything on the VM thread.
            compile_threads: compile_threads.map_or_else(
                || std::thread::available_parallelism().map_or(0, |cores| u8::from(cores.get() > 1)),
                |threads| u8::try_from(threads).expect("at most 64 compile threads"),
            ),
            cold: Box::new(Cold {
                batching,
                meter,
                parked: BTreeMap::new(),
                startup: Startup::from_env()?,
                #[cfg(test)]
                refused: std::collections::BTreeSet::new(),
                builder_hints: crate::env_switch::enabled_or("SPARROW_CORE_BUILDER_HINTS", true),
                builder_sites: BTreeMap::new(),
                hints: vec![0],
                tiered: false,
                promoting: std::collections::BTreeSet::new(),
                promote_behind: crate::env_switch::enabled_or("SPARROW_CORE_PROMOTE_BEHIND", true),
                object_capacity: 0,
            }),
            isa: jit_isa,
            pool: None,
            pending: BTreeMap::new(),
            small_ints: crate::env_switch::enabled_or("SPARROW_CORE_SMALL_INTS", true),
            small_values: crate::env_switch::enabled_or("SPARROW_CORE_SMALL_VALUES", true),
            float_groups,
            maps: Vec::new(),
            ranges: Vec::new(),
            dispatch: BTreeMap::new(),
            operands: Vec::new(),
            helper_counts: vec![0; HELPERS.len()].into_boxed_slice(),
            largest_frame: 0,
            dump: Chosen::from_env("SPARROW_CORE_DUMP"),
            unoptimized,
            unoptimized_isa,
            plain: Chosen::from_env("SPARROW_CORE_PLAIN"),
            old_dispatch: Chosen::from_env("SPARROW_CORE_OLD_DISPATCH"),
            no_inline: Chosen::from_env("SPARROW_CORE_NO_INLINE"),
            seal,
            #[cfg(test)]
            emitted: BTreeMap::new(),
            frontend_maps: Chosen::from_env("SPARROW_CORE_FRONTEND_MAPS"),
            alloc_sites: Vec::new(),
            profile: crate::env_switch::enabled("SPARROW_CORE_PROFILE_COMPILE")
                .then(|| {
                    eprintln!("{COMPILE_HEADER}");
                    cranelift_codegen::timing::PassTimes::default()
                }),
            spreads: BTreeMap::new(),
        })
    }

    /// #1074: code `extern "C" fn(ctx, words: *const Word, code) -> Word` that calls `code`, a function
    /// compiled here taking `arity` words after the context, with the `arity` words at `words`. Rust calls
    /// compiled code through a signature it names, which [`invoke`] does for up to 8 words; a wider call
    /// (a closure over a function of many parameters) goes through this adapter, one per arity, compiled on
    /// its first use. It holds no value across its call, and the collector passes over its frame as over a
    /// Rust one: it is not in `ranges`.
    pub(crate) fn spread(&mut self, arity: usize) -> Result<u64, Error> {
        if let Some(&code) = self.spreads.get(&arity) {
            return Ok(code);
        }
        let mut signature = self.module.make_signature();
        for _ in 0..3 {
            signature.params.push(AbiParam::new(types::I64));
        }
        signature.returns.push(AbiParam::new(types::I64));
        let id = self
            .module
            .declare_function(&format!("spread{arity}"), Linkage::Local, &signature)
            .map_err(|e| Error(format!("JIT declare: {e}")))?;
        let mut context = self.module.make_context();
        context.func.signature = signature;
        let mut frontend = FunctionBuilderContext::new();
        {
            let config = self.module.target_config();
            let mut builder = FunctionBuilder::new(&mut context.func, &mut frontend);
            let entry = builder.create_block();
            builder.append_block_params_for_function_params(entry);
            builder.switch_to_block(entry);
            let (ctx, words, code) = (builder.block_params(entry)[0], builder.block_params(entry)[1], builder.block_params(entry)[2]);
            let mut values = Vec::with_capacity(1 + arity);
            values.push(ctx);
            for index in 0..arity {
                let offset = i32::try_from(index * 8).map_err(|_| Error(format!("a call of {arity} words is too wide")))?;
                values.push(builder.ins().load(types::I64, MEMORY, words, offset));
            }
            let callee = builder.import_signature(self.signature(arity));
            let call = builder.ins().call_indirect(callee, code, &values);
            let result = builder.inst_results(call)[0];
            builder.ins().return_(&[result]);
            builder.seal_all_blocks();
            builder.finalize(config);
        }
        self.module.define_function(id, &mut context).map_err(|e| Error(format!("spread{arity}: {e:?}")))?;
        self.module.finalize_definitions().map_err(|e| Error(format!("JIT finalize: {e}")))?;
        let code = self.module.get_finalized_function(id) as u64;
        self.spreads.insert(arity, code);
        Ok(code)
    }

    /// `--stats` lines of the helpers machine code called, and the largest
    /// machine frame.
    pub(crate) fn helper_calls(&self) -> Vec<(String, u64)> {
        HELPERS
            .iter()
            .zip(self.helper_counts.iter())
            .filter(|(_, count)| **count > 0)
            .map(|((name, _), &count)| (format!("helper {name}"), count))
            .chain([
                ("largest machine frame, bytes".to_string(), u64::from(self.largest_frame)),
                ("stack map sites".to_string(), self.maps.len() as u64),
                ("stack map root words, static sum".to_string(), self.maps.iter().map(|(_, _, slots)| slots.len() as u64).sum()),
            ])
            .chain(self.alloc_sites.iter().filter(|(_, counts)| counts[0] > 0).flat_map(|(site, counts)| {
                [(format!("alloc site {site}, count"), counts[0]), (format!("alloc site {site}, bytes"), counts[1])]
            }))
            .collect()
    }

    fn in_code(&self, address: u64) -> bool {
        let index = self.ranges.partition_point(|&(start, _)| start <= address);
        index > 0 && address < self.ranges[index - 1].1
    }

    /// Report the traced values of every machine frame above `frame`, the
    /// frame pointer of a runtime function called from machine code.
    ///
    /// SAFETY: frame records from `frame` up to `entry` are live frames; those
    /// returning into code compiled here have stack maps.
    pub(crate) unsafe fn frame_roots(&self, mut frame: u64, entry: u64, visit: &mut dyn FnMut(Word, Repr)) {
        // Rust frames between machine frames (a helper that calls a closure)
        // are passed over; the walk ends at the frame that entered machine code.
        // A deep stack repeats a few return addresses (recursion): a small direct-mapped cache of what each one
        // resolved to spares the two binary searches per frame (#917: deep, ~100 000 frames per collection).
        const NOT_CODE: u32 = u32::MAX;
        const NO_MAP: u32 = u32::MAX - 1;
        let mut cache = [(0u64, 0u32); 64];
        while frame != 0 && frame != entry {
            let (caller, ret) = unsafe { (*(frame as *const u64), *((frame + 8) as *const u64)) };
            let slot = &mut cache[((ret >> 2) & 63) as usize];
            let resolved = if slot.0 == ret && ret != 0 {
                slot.1
            } else {
                let resolved = if !self.in_code(ret) {
                    NOT_CODE
                } else {
                    match self.maps.binary_search_by_key(&ret, |(address, _, _)| *address) {
                        Ok(index) => index as u32,
                        Err(_) => NO_MAP,
                    }
                };
                *slot = (ret, resolved);
                resolved
            };
            if resolved == NOT_CODE {
                frame = caller;
                continue;
            }
            if resolved != NO_MAP {
                let index = resolved as usize;
                // The machine frame's SP at the call, from its own FP (`caller`):
                // the callee's frame record says nothing about where the caller's
                // SP was (Linux puts the record below the callee's saved registers).
                let sp = caller - u64::from(self.maps[index].1);
                for &offset in &self.maps[index].2 {
                    // Integer slots and pointers share one rule: a pointer is
                    // non-zero with a clear low bit.
                    visit(unsafe { *((sp + u64::from(offset)) as *const u64) }, Repr::Int);
                }
            }
            frame = caller;
        }
    }

    fn signature(&self, params: usize) -> Signature {
        let mut signature = self.module.make_signature();
        for _ in 0..=params {
            signature.params.push(AbiParam::new(types::I64));
        }
        signature.returns.push(AbiParam::new(types::I64));
        signature
    }
}

/// Call compiled code with the context and `words` as parameters: up to 8
/// words directly, more through [`Jit::spread`] (#1074).
///
/// SAFETY: `code` is a function compiled here taking exactly `words.len()`
/// parameters after the context.
pub(crate) unsafe fn invoke(code: u64, ctx: *mut Ctx, words: &[Word]) -> Word {
    type W = Word;
    let c = ctx;
    let w = words;
    unsafe {
        match w.len() {
            0 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx) -> W>(code)(c),
            1 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W) -> W>(code)(c, w[0]),
            2 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W) -> W>(code)(c, w[0], w[1]),
            3 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W, W) -> W>(code)(c, w[0], w[1], w[2]),
            4 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W, W, W) -> W>(code)(c, w[0], w[1], w[2], w[3]),
            5 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W, W, W, W) -> W>(code)(c, w[0], w[1], w[2], w[3], w[4]),
            6 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W, W, W, W, W) -> W>(code)(c, w[0], w[1], w[2], w[3], w[4], w[5]),
            7 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W, W, W, W, W, W) -> W>(code)(c, w[0], w[1], w[2], w[3], w[4], w[5], w[6]),
            8 => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, W, W, W, W, W, W, W, W) -> W>(code)(c, w[0], w[1], w[2], w[3], w[4], w[5], w[6], w[7]),
            // #1074: wider calls through the adapter of their arity.
            arity => {
                // #1333: checked for a loan in debug builds; nothing taken, the reference ends before the call.
                let runtime = crate::runtime::peek(c);
                match runtime.jit.spread(arity) {
                    Ok(spread) => std::mem::transmute::<u64, extern "C" fn(*mut Ctx, *const W, u64) -> W>(spread)(c, w.as_ptr(), code),
                    Err(error) => crate::runtime::fatal(&mut *c, runtime, error.0),
                }
            }
        }
    }
}

/// Instructions where control enters other than by falling through: the
/// first, every jump/branch/lookup/catch target, every handler target and
/// every `await` (its resume point). Only these get their own Cranelift
/// block: a block per instruction made stack-map liveness and register
/// allocation quadratic in straight-line code with many live values (#73).
fn leaders(source: &okkama_sparrow::Function) -> Vec<bool> {
    let mut leaders = vec![false; source.code.len()];
    let mut mark = |target: &Target| {
        if let Some(leader) = leaders.get_mut(target.pc as usize) {
            *leader = true;
        }
    };
    for instruction in &source.code {
        match instruction {
            I::Jump { target } => mark(target),
            I::Branch { then_target, else_target, .. } => {
                mark(then_target);
                mark(else_target);
            }
            I::Catch { handler, next, .. } => {
                mark(handler);
                mark(next);
            }
            I::ArrayLookup { found, missing, .. } | I::MapLookup { found, missing, .. } => {
                mark(found);
                mark(missing);
            }
            _ => {}
        }
    }
    for handler in &source.handlers {
        mark(&handler.target);
    }
    for (pc, instruction) in source.code.iter().enumerate() {
        if suspends(instruction) {
            leaders[pc] = true;
        }
    }
    if let Some(first) = leaders.first_mut() {
        *first = true;
    }
    leaders
}

/// Compile `function` unless it is compiled; returns its code address.
pub fn compile(runtime: &mut Runtime, function: usize) -> Result<u64, Error> {
    let _instructions = okkama_devtrace::instruction_span!("first-call compilation inclusive");
    okkama_devtrace::event!("jit", "unit demanded", function = function as u64 & !GENERAL_VERSION);
    let address = if function as u64 & GENERAL_VERSION != 0 {
        // #1113: a small-int version's first restart.
        let (function, entry) = general_requested(function as u64);
        compile_entry(runtime, function, entry, Version::General)?
    } else if let Some(address) = finish_promotion(runtime, (function, Entry::Body))? {
        address
    } else if first_version(runtime, function) == Version::Small {
        compile_entry(runtime, function, Entry::Body, Version::Small)?
    } else {
        compile_ordinary(runtime, function)?
    };
    // #1110: the closure entries its closures will be called through. One that cannot be compiled stays 0, and
    // those closures keep the general path.
    while let Some((callee, captures)) = runtime.jit.closure_requests.pop() {
        let entry = Entry::Closure(captures);
        if runtime.jit.entries.get(&(callee, entry)).is_some_and(|slot| **slot == 0) {
            let _ = compile_entry(runtime, callee, entry, Version::Ordinary);
        }
    }
    Ok(address)
}

/// The version a function's first code is. #1113: a small-int one's general version waits for a restart.
fn first_version(runtime: &mut Runtime, function: usize) -> Version {
    if runtime.invocations[function].code == 0 && runtime.jit.small_ints && !runtime.polled() && small_eligible(runtime, function) {
        runtime.jit.general.entry((function, Entry::Body)).or_default();
        return Version::Small;
    }
    Version::Ordinary
}

/// #1519: the version of the code a running loop is entered in at header `pc`: the small-int one where the function has
/// it, so that a loop which began in the interpreter runs as fast as one compiled from its call. It restarts from the
/// registers the interpreter left, in the general code of the same entry.
fn loop_version(runtime: &mut Runtime, function: usize, pc: usize) -> Version {
    if runtime.jit.small_ints
        && !runtime.polled()
        && small_eligible(runtime, function)
        && small::loop_entry(&runtime.loaded, function, pc)
    {
        runtime.jit.general.entry((function, Entry::Osr(pc))).or_default();
        return Version::Small;
    }
    Version::Ordinary
}

/// The version of the code `entry` is first entered in.
fn entry_version(runtime: &mut Runtime, function: usize, entry: Entry) -> Version {
    match entry {
        Entry::Body => first_version(runtime, function),
        Entry::Closure(_) => Version::Ordinary,
        Entry::Osr(pc) => loop_version(runtime, function, pc),
    }
}

/// #1519: what a tiered run does with a function or loop that has become hot.
pub(crate) enum Promotion {
    /// Its code.
    Code(u64),
    /// A worker makes the code: interpret meanwhile.
    Later,
}

/// #1519: code for hot `function`, entered by `entry`. The unit is emitted here, which reads the runtime's state, and a
/// worker turns it into machine code while the interpreter goes on; a later call or back edge installs it. Where
/// background codegen is not possible the code is made now.
fn promote(runtime: &mut Runtime, function: usize, entry: Entry) -> Result<Promotion, Error> {
    if !runtime.jit.cold.promote_behind || !background_possible(runtime) {
        return match entry {
            Entry::Body => compile(runtime, function),
            entry => {
                let version = entry_version(runtime, function, entry);
                compile_entry(runtime, function, entry, version)
            }
        }
        .map(Promotion::Code);
    }
    let key = (function, entry);
    if runtime.jit.cold.promoting.contains(&key) {
        return match runtime.jit.workers().finished(key) {
            None => Ok(Promotion::Later),
            Some(unit) => {
                runtime.jit.cold.promoting.remove(&key);
                okkama_devtrace::count!("jit", "tier: units made behind");
                unit.and_then(|unit| install(runtime, unit)).map(Promotion::Code)
            }
        };
    }
    // Its callees first: code made while a callee has none reaches it through the helper for good, so what the worker
    // is making is waited for, and the calls are as direct as when nothing is made behind.
    let mut waiting = false;
    for callee in callees_behind(runtime, function) {
        waiting |= matches!(promote(runtime, callee, Entry::Body), Ok(Promotion::Later));
    }
    if waiting {
        okkama_devtrace::count!("jit", "tier: promotions put off for a callee");
        return Ok(Promotion::Later);
    }
    let version = entry_version(runtime, function, entry);
    match emit_unit(runtime, function, entry, version)? {
        Emitted::Published(address) => Ok(Promotion::Code(address)),
        Emitted::Unit(unit) => {
            runtime.jit.cold.promoting.insert(key);
            runtime.jit.workers().submit(key, unit);
            Ok(Promotion::Later)
        }
    }
}

/// #1519: the functions whose code a worker is making that `function` calls statically, itself or in a callee that may be
/// inlined in it.
fn callees_behind(runtime: &Runtime, function: usize) -> Vec<usize> {
    let promoting = &runtime.jit.cold.promoting;
    let mut behind = Vec::new();
    if promoting.is_empty() {
        return behind;
    }
    let functions = &runtime.loaded.program.functions;
    let mut look = |caller: usize, inlined: &mut Vec<usize>| {
        for instruction in &functions[caller].code {
            if let I::Call { function: callee, .. } = instruction {
                let callee = callee.0 as usize;
                if callee != function && promoting.contains(&(callee, Entry::Body)) && !behind.contains(&callee) {
                    behind.push(callee);
                }
                if inline_candidate(&functions[callee]) && !inlined.contains(&callee) {
                    inlined.push(callee);
                }
            }
        }
    };
    let mut inlined = Vec::new();
    look(function, &mut inlined);
    for callee in inlined {
        look(callee, &mut Vec::new());
    }
    behind
}

/// #1519: the code of an entry a worker is making, needed now: waited for (made here when no worker has started).
fn finish_promotion(runtime: &mut Runtime, key: background::Key) -> Result<Option<u64>, Error> {
    if !runtime.jit.cold.promoting.remove(&key) {
        return Ok(None);
    }
    let unit = match runtime.jit.workers().take(key) {
        None => return Ok(None),
        Some(background::Taken::Done(unit)) => unit?,
        Some(background::Taken::Queued(mut unit)) => {
            let symbol = unit.symbol.clone();
            codegen(&runtime.jit, &mut unit, &symbol)?;
            unit
        }
    };
    install(runtime, unit).map(Some)
}

/// #1515: a hot function's ordinary code.
pub(crate) fn promote_body(runtime: &mut Runtime, function: usize) -> Result<Promotion, Error> {
    promote(runtime, function, Entry::Body)
}

/// #1517: may closures of `source` with captures get a closure entry (#1110)?
pub(crate) fn has_closure_entry(source: &okkama_sparrow::Function) -> bool {
    !source.is_async && source.native.is_none() && source.intrinsic.is_none() && source.code.len() <= CLOSURE_ENTRY_INSTRUCTIONS
}

/// #1517: the closure entry of hot `function` for `captures` captures.
pub(crate) fn promote_closure(runtime: &mut Runtime, function: usize, captures: usize) -> Result<Promotion, Error> {
    promote(runtime, function, Entry::Closure(captures))
}

/// #1515: has `function` a loop that its small-int version (#1113) runs? Only a version of plain instructions: a loop
/// that makes values (#1527) starts in the interpreter as any other.
pub(crate) fn small_loop(loaded: &crate::program::Loaded, function: usize) -> bool {
    has_loop(&loaded.program.functions[function]) && small::plain(loaded, function)
}

/// #1515: the code that takes the registers of an interpreted activation of synchronous `function` and goes on at loop
/// header `pc`.
pub(crate) fn promote_loop(runtime: &mut Runtime, function: usize, pc: usize) -> Result<Promotion, Error> {
    promote(runtime, function, Entry::Osr(pc))
}

/// The largest function, in instructions, that gets a closure entry of its own (#1110): a second compilation of
/// its body.
const CLOSURE_ENTRY_INSTRUCTIONS: usize = 400;

/// `rt_compile`'s request for the general version of a function with a small-int one (#1113).
pub(crate) const GENERAL_VERSION: u64 = 1 << 63;

/// The request for the general version of `entry` of `function`: the function in the low half, above it 0 for its body
/// or the loop header after one (#1519).
fn general_request(function: usize, entry: Entry) -> u64 {
    let header = match entry {
        Entry::Osr(pc) => pc as u64 + 1,
        _ => 0,
    };
    GENERAL_VERSION | header << 32 | function as u64
}

/// The registers of `source` that hold one scalar constant wherever they hold a value, each with a `const` that sets
/// it: nothing else writes them.
fn constant_registers(source: &okkama_sparrow::Function) -> Vec<(okkama_sparrow::Register, usize)> {
    #[derive(Clone, Copy, PartialEq)]
    enum Holds {
        Nothing,
        Constant(usize),
        Anything,
    }
    let mut holds = vec![Holds::Nothing; source.registers.len()];
    for param in &source.params {
        holds[param.0 as usize] = Holds::Anything;
    }
    for (pc, instruction) in source.code.iter().enumerate() {
        for register in okkama_sparrow::written(source, pc) {
            let slot = &mut holds[register.0 as usize];
            *slot = match (instruction, *slot) {
                (I::Const { dst, value: Constant::Str(_) }, _) if dst.0 == register => Holds::Anything,
                (I::Const { dst, .. }, Holds::Nothing) if dst.0 == register => Holds::Constant(pc),
                (I::Const { dst, value }, Holds::Constant(first))
                    if dst.0 == register && matches!(&source.code[first], I::Const { value: other, .. } if other == value) =>
                {
                    Holds::Constant(first)
                }
                _ => Holds::Anything,
            };
        }
    }
    let constant = |(register, holds): (usize, Holds)| match holds {
        Holds::Constant(pc) => Some((okkama_sparrow::Register(register as u32), pc)),
        _ => None,
    };
    holds.into_iter().enumerate().filter_map(constant).collect()
}

/// The function and the entry a [`general_request`] names.
fn general_requested(request: u64) -> (usize, Entry) {
    let entry = match (request & !GENERAL_VERSION) >> 32 {
        0 => Entry::Body,
        header => Entry::Osr(header as usize - 1),
    };
    (request as u32 as usize, entry)
}

/// How the code `compile_entry` makes is entered: every entry is a compilation of the whole body with a prologue of
/// its own.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Entry {
    /// The function's code: the parameters as arguments, or an async body's frame.
    Body,
    /// #1110: for closures with this many captures: the remaining arguments, then the closure, which the prologue
    /// reads the captures from.
    Closure(usize),
    /// #1515: for an interpreted activation of a synchronous function at this loop header: the address of its
    /// registers.
    Osr(usize),
}

/// Which code of a function `compile_entry` makes (#1113).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Version {
    /// The only version: the function's code.
    Ordinary,
    /// The general version of a function that also gets a small-int one, which restarts in it.
    General,
    /// The small-int version, published as the function's code.
    Small,
}

/// #1113: does `function` get a small-int version (`small`)? `SPARROW_CORE_SMALL_VALUES=0` keeps it to the plain
/// instructions (the A/B switch of #1527); so do the switches that compile a function without inline paths.
fn small_eligible(runtime: &Runtime, function: usize) -> bool {
    let jit = &runtime.jit;
    let symbol = runtime.loaded.program.functions[function].symbol.as_str();
    let values = jit.small_values && !jit.plain.has(symbol);
    let calls = values && !jit.no_inline.has(symbol) && !jit.old_dispatch.has(symbol) && !jit.unoptimized.has(symbol);
    small::Admission { loaded: &runtime.loaded, resources: &runtime.resources, values, calls }.admits(function)
}

/// #1147 (step 2): a function's first compile. With background codegen on, a unit emitted ahead (by a caller's
/// speculation) is taken back and installed; otherwise it is emitted now, its own lazy static callees are emitted
/// and submitted for later, and it is compiled here.
///
/// #457: a function a caller's batch placed is published now; otherwise the function compiled here is finalized
/// with the callees that fit in the room its last page leaves (`gather`).
fn compile_ordinary(runtime: &mut Runtime, function: usize) -> Result<u64, Error> {
    let background = background_allowed(runtime);
    if let Some(address) = take_parked(runtime, function, background)? {
        return Ok(address);
    }
    let batch = background && runtime.jit.cold.batching != Batching::Off;
    if background && let Some(address) = take_pending(runtime, function, batch)? {
        return Ok(address);
    }
    let mut unit = match emit_unit(runtime, function, Entry::Body, Version::Ordinary)? {
        Emitted::Published(address) => return Ok(address),
        Emitted::Unit(unit) => unit,
    };
    if background {
        let lazy = unit.lazy.clone();
        speculate(runtime, function, function, &lazy, 0);
    }
    let symbol = unit.symbol.clone();
    codegen(&runtime.jit, &mut unit, &symbol)?;
    install_with(runtime, unit, batch)
}

/// #457: how a first compile fills its batch (`SPARROW_CORE_CODE_BATCH`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Batching {
    /// Unset or `0` (the default): every compile is a batch of its own (one page or more per function).
    Off,
    /// `callees`: only callees speculation has emitted already (nothing compiled beyond #1147's speculation).
    Callees,
    /// `page`: also callees emitted for the batch, breadth first, while they fit.
    Page,
}

/// #457: the largest callee placed with its caller, in SPB instructions, and the most placed with one caller: they
/// bound the codegen a first call waits for (riders are the constructors and accessors that took a page each).
const RIDER_INSTRUCTIONS: usize = 64;
const RIDERS: usize = 16;
/// A rider starts on a cache line of its own: its offset in the line does not depend on the code before it.
const RIDER_ALIGNMENT: u64 = 64;

/// The JIT's cold state.
///
/// #457: code batches (`SPARROW_CORE_CODE_BATCH`, a prototype, off by default; only with background codegen). A first
/// compile is finalized together with small static callees whose code fits in the room left on its last page
/// (`meter`, from the code memory). `parked`: such callees, placed but not called yet; each is published at its
/// first call.
///
/// #1186: learned builder sizes (`SPARROW_CORE_BUILDER_HINTS=0`: off). Each `builder.new` the JIT emits is a site,
/// numbered by its `(function, pc)` from 1 (an inlined copy is its callee's site; a recompilation finds the same
/// number); `hints[site]` is the length its last builder finished with, the room the next one starts with when the
/// two lengths before agreed within a factor of two (`ops::HINT_AGREED`, the entry's top bit).
pub(crate) struct Cold {
    batching: Batching,
    meter: crate::code_memory::Meter,
    parked: BTreeMap<usize, Parked>,
    /// #1404: the start-up switches and the reusable compile state, boxed here too so that `Jit`'s size stays pinned.
    startup: Startup,
    /// Tests: functions whose definition fails, as a frame over the limit fails it.
    #[cfg(test)]
    refused: std::collections::BTreeSet<usize>,
    builder_hints: bool,
    builder_sites: BTreeMap<(usize, usize), u32>,
    /// Index 0 is no site.
    pub(crate) hints: Vec<u32>,
    /// #1515: functions may have no code and be interpreted (`Interp::tier`).
    pub(crate) tiered: bool,
    /// #1519: promoted entries whose code a worker makes while the interpreter goes on
    /// (`SPARROW_CORE_PROMOTE_BEHIND=0` compiles them on the VM thread, which waits).
    promoting: std::collections::BTreeSet<background::Key>,
    promote_behind: bool,
    /// #588: the object capacity of a session runtime. Machine code embeds a dispatch table's address and indexes
    /// it by descriptor, so a session's tables are this long from the start and an extension fills new entries in
    /// place; 0 outside a session.
    pub(crate) object_capacity: usize,
}

impl Cold {
    /// #1186: the site number of the `builder.new` at `pc` of `function`.
    pub(crate) fn builder_site(&mut self, function: usize, pc: usize) -> u32 {
        let next = u32::try_from(self.hints.len()).expect("builder sites fit a u32");
        let site = *self.builder_sites.entry((function, pc)).or_insert(next);
        if site == next {
            self.hints.push(0);
        }
        site
    }
}

/// #1404 (Part B): first compiles without the work a short run never uses. Each is a process switch, on by default
/// unless said otherwise, so that one binary gives both sides of an A/B.
struct Startup {
    /// `SPARROW_CORE_HELD_CLOSURES=0` turns it off. The closure entries a unit's emission asks for are compiled when
    /// the unit is installed: a unit emitted ahead (speculation) and never called asks for none (F2).
    held_closures: bool,
    /// `SPARROW_CORE_REUSE_CONTEXTS=1` turns it on; off by default: the fit of codegen per unit shows no fixed cost
    /// (−0.6% instructions on the CLI fixture for +1.1–1.4 MiB of footprint the threads' contexts keep). Emission
    /// reuses the builder's context (`frontend`), and codegen runs in a Cranelift context its thread owns
    /// (`codegen_with`): the unit carries only its function there, and its code and the names its relocations use
    /// back (#1185's shape), instead of a context allocated per unit.
    reuse_contexts: bool,
    frontend: Option<FunctionBuilderContext>,
    /// `SPARROW_CORE_SKIP_COLD=0` turns it off: speculation passes over callees called only on a way to a throw.
    skip_cold: bool,
    /// `SPARROW_CORE_SKIP_STALE=0` turns it off: speculation drops a unit that would be stale at its call, and a
    /// queued unit that became stale leaves the queue (`cancel_stale`).
    skip_stale: bool,
    /// `SPARROW_CORE_CHEAP_CODEGEN=<n>`, off by default (item 5; it changes compiled code, so the owner decides after
    /// a quiet-window A/B): a unit with no loop and at least `n` CLIF instructions is compiled without Cranelift's
    /// optimizations and with its single-pass register allocator (`cheap_isa`).
    cheap_codegen: Option<usize>,
    cheap_isa: Option<std::sync::Arc<dyn cranelift_codegen::isa::TargetIsa>>,
}

impl Startup {
    fn from_env() -> Result<Self, Error> {
        let cheap_codegen = crate::env_switch::count("SPARROW_CORE_CHEAP_CODEGEN", usize::MAX).map_err(Error)?;
        Ok(Self {
            held_closures: crate::env_switch::enabled_or("SPARROW_CORE_HELD_CLOSURES", true),
            reuse_contexts: crate::env_switch::enabled("SPARROW_CORE_REUSE_CONTEXTS"),
            frontend: None,
            skip_cold: crate::env_switch::enabled_or("SPARROW_CORE_SKIP_COLD", true),
            skip_stale: crate::env_switch::enabled_or("SPARROW_CORE_SKIP_STALE", true),
            cheap_codegen,
            cheap_isa: cheap_codegen.map(|_| cheap_target()).transpose()?,
        })
    }
}

/// #457: a function a caller's batch placed, waiting for its first call.
struct Parked {
    address: u64,
    /// The static callees its code left lazy: one published since makes it stale, as a background unit is.
    lazy: Vec<usize>,
    /// #1404 (F2): the closure entries its code asked for, requested when it is published (`take_parked`).
    closures: Vec<(usize, usize)>,
}

/// #457: publish `function`'s placed code at its first call. Its code is the unit #1147's speculation would have
/// installed now, so the same rules apply: none where background codegen is not allowed now (a memory budget or
/// polling since), and none when it is stale; then the placed code stays unused and the function is compiled
/// again under a definition of its own.
fn take_parked(runtime: &mut Runtime, function: usize, background: bool) -> Result<Option<u64>, Error> {
    let Some(parked) = runtime.jit.cold.parked.remove(&function) else { return Ok(None) };
    let stale = parked.lazy.iter().any(|&callee| runtime.invocations[callee].code != 0);
    if background && !stale {
        okkama_devtrace::count!("jit", "batch: riders called");
        runtime.invocations[function].code = parked.address;
        // #1404: published now, so its closure entries are asked for now (`compile` compiles them after it), and a
        // unit emitted ahead that calls it lazily is stale.
        runtime.jit.closure_requests.extend(parked.closures);
        cancel_stale(runtime, function);
        return Ok(Some(parked.address));
    }
    okkama_devtrace::count!("jit", "batch: riders compiled again");
    let jit = &mut runtime.jit;
    let signature = jit.signature(runtime.loaded.program.functions[function].params.len());
    let id = jit.module.declare_anonymous_function(&signature).map_err(|e| Error(format!("JIT declare: {e}")))?;
    jit.ids.insert(function, id);
    Ok(None)
}

/// Background codegen only where nothing measures or bounds the compile: no statistics, profile or dump, no memory
/// budget, no polling, no session (a session's tables grow in place).
fn background_allowed(runtime: &Runtime) -> bool {
    !runtime.jit.cold.tiered && background_possible(runtime)
}

fn background_possible(runtime: &Runtime) -> bool {
    let jit = &runtime.jit;
    jit.compile_threads > 0
        && runtime.stats.is_none()
        && jit.profile.is_none()
        && !jit.dump.any()
        && runtime.limits.memory.is_none()
        && !runtime.polled()
        && jit.cold.object_capacity == 0
}

/// The unit emitted ahead for `function`, compiled and installed; None when there is none, or it is stale (a
/// static callee it left lazy has been published since: compiled now, that call would be direct), or its codegen
/// failed (compiled now, the error comes again).
fn take_pending(runtime: &mut Runtime, function: usize, batch: bool) -> Result<Option<u64>, Error> {
    let Some(lazy) = runtime.jit.pending.remove(&function) else { return Ok(None) };
    let taken = runtime.jit.pool.as_ref().and_then(|pool| pool.take((function, Entry::Body)));
    let stale = lazy.iter().any(|&callee| runtime.invocations[callee].code != 0);
    let unit = match taken {
        None => return Ok(None),
        Some(_) if stale => {
            okkama_devtrace::count!("jit", "background units stale");
            okkama_devtrace::event!("jit", "unit stale", fn = runtime.loaded.program.functions[function].symbol.as_str(), function = function,
                callee = lazy.iter().find(|&&callee| runtime.invocations[callee].code != 0).copied().unwrap_or(0));
            return Ok(None);
        }
        Some(background::Taken::Queued(mut unit)) => {
            okkama_devtrace::count!("jit", "background units taken back");
            let symbol = unit.symbol.clone();
            codegen(&runtime.jit, &mut unit, &symbol)?;
            unit
        }
        Some(background::Taken::Done(Ok(unit))) => {
            okkama_devtrace::count!("jit", "background units compiled");
            unit
        }
        Some(background::Taken::Done(Err(_))) => return Ok(None),
    };
    install_with(runtime, unit, batch).map(Some)
}

/// Functions emitted ahead per level, and the most waiting at once.
const SPECULATION_DEPTH: usize = 2;
const SPECULATION_PENDING: usize = 64;

/// Can `function` be compiled ahead of its first call (#1147, #457)? A synchronous Okkama function with no code yet,
/// placed or published, whose code is its ordinary version (not a small-int one, compiled at its call).
fn speculable(runtime: &Runtime, function: usize) -> bool {
    let source = &runtime.loaded.program.functions[function];
    runtime.invocations[function].code == 0
        && !runtime.jit.cold.parked.contains_key(&function)
        && !source.is_async
        && source.native.is_none()
        && source.intrinsic.is_none()
        && !(runtime.jit.small_ints && small_eligible(runtime, function))
}

/// Emit `callees` (static, synchronous, not compiled, not waiting yet) of `caller` ahead of their first call and
/// submit them, with their own lazy callees to `SPECULATION_DEPTH`. Never `compiling`, the function whose compile
/// speculates: a callee that calls it back reaches it, and its code is being made now (#1442).
///
/// #1404 (Part B): not a callee `caller` calls only on its way to a throw (`SPARROW_CORE_SKIP_COLD=0` keeps them),
/// and not a unit that would be stale at its call: one whose lazy calls include `compiling` or a function emitted
/// ahead already, both published before it in the order calls run (`SPARROW_CORE_SKIP_STALE=0` keeps them).
fn speculate(runtime: &mut Runtime, compiling: usize, caller: usize, callees: &[usize], depth: usize) {
    let Startup { skip_cold, skip_stale, .. } = runtime.jit.cold.startup;
    let cold = if skip_cold { cold_callees(&runtime.loaded.program.functions[caller]) } else { Vec::new() };
    for &callee in callees {
        if runtime.jit.pending.len() >= SPECULATION_PENDING {
            return;
        }
        if callee == compiling || runtime.jit.pending.contains_key(&callee) || !speculable(runtime, callee) {
            continue;
        }
        if cold.contains(&callee) {
            okkama_devtrace::count!("jit", "speculation: cold callees skipped");
            continue;
        }
        if skip_stale && calls_ahead(runtime, callee, compiling) {
            okkama_devtrace::count!("jit", "speculation: units skipped, stale ahead");
            continue;
        }
        let Ok(Emitted::Unit(unit)) = emit_unit(runtime, callee, Entry::Body, Version::Ordinary) else { continue };
        okkama_devtrace::count!("jit", "background units emitted");
        if skip_stale && unit.lazy.iter().any(|lazy| *lazy == compiling || runtime.jit.pending.contains_key(lazy)) {
            okkama_devtrace::count!("jit", "speculation: units dropped, stale ahead");
            continue;
        }
        let lazy = unit.lazy.clone();
        okkama_devtrace::event!("jit", "unit speculated", function = callee, caller = caller, depth = depth,
            lazy = format!("{lazy:?}"));
        runtime.jit.pending.insert(callee, lazy.clone());
        runtime.jit.workers().submit((callee, Entry::Body), unit);
        if depth + 1 < SPECULATION_DEPTH {
            speculate(runtime, compiling, callee, &lazy, depth + 1);
        }
    }
}

/// #1404 (Part B, `SPARROW_CORE_SKIP_STALE`): does `callee` call, never inlined, `compiling` or a function emitted
/// ahead? Such a call stays lazy in its code, and that function is published before `callee` is called, so its unit
/// would be stale: known here from its bytecode, before it is emitted. (A call that may be inlined is left to the check
/// of the emitted unit's lazy calls.)
fn calls_ahead(runtime: &Runtime, callee: usize, compiling: usize) -> bool {
    let functions = &runtime.loaded.program.functions;
    functions[callee].code.iter().any(|instruction| match instruction {
        I::Call { function, .. } => {
            let target = function.0 as usize;
            (target == compiling || runtime.jit.pending.contains_key(&target)) && !inline_candidate(&functions[target])
        }
        _ => false,
    })
}

/// Could a call of `source` be inlined (the part of `Emitter::inlinable` that depends on the callee alone)?
fn inline_candidate(source: &okkama_sparrow::Function) -> bool {
    !source.is_async
        && source.native.is_none()
        && source.intrinsic.is_none()
        && source.handlers.is_empty()
        && source.code.len() <= INLINE_CALLEE
        && !source.code.iter().any(|instruction| matches!(instruction, I::Catch { .. }) || suspends(instruction))
        && !has_loop(source)
}

/// #1404 (Part B): the functions `source` calls statically only on a way to a throw: every such call is followed,
/// through unconditional jumps, by a throw, raise, panic or trap before any branch or return (an error made and
/// thrown). A run that does not fail never calls them.
fn cold_callees(source: &okkama_sparrow::Function) -> Vec<usize> {
    let cold = |pc: usize| {
        let mut at = pc + 1;
        for _ in 0..16 {
            match source.code.get(at) {
                Some(I::Throw { .. } | I::Raise { .. } | I::Panic { .. } | I::Trap { .. } | I::Unreachable {}) => return true,
                Some(I::Jump { target }) => at = target.pc as usize,
                Some(instruction) if !instruction.is_terminator() => at += 1,
                _ => return false,
            }
        }
        false
    };
    let mut sites: BTreeMap<usize, bool> = BTreeMap::new();
    for (pc, instruction) in source.code.iter().enumerate() {
        if let I::Call { function, .. } = instruction {
            *sites.entry(function.0 as usize).or_insert(true) &= cold(pc);
        }
    }
    sites.into_iter().filter_map(|(function, cold)| cold.then_some(function)).collect()
}

/// #1404 (Part B, `SPARROW_CORE_SKIP_STALE`): `published` has code now, so a unit emitted ahead that calls it lazily
/// is stale (its first call compiles it again). One still queued is taken out of the queue before a worker compiles it.
fn cancel_stale(runtime: &mut Runtime, published: usize) {
    let jit = &mut runtime.jit;
    if !jit.cold.startup.skip_stale || jit.pending.is_empty() {
        return;
    }
    let Some(pool) = jit.pool.as_ref() else { return };
    let stale: Vec<usize> = jit.pending.iter().filter(|(_, lazy)| lazy.contains(&published)).map(|(&function, _)| function).collect();
    for function in stale {
        if pool.cancel((function, Entry::Body)) {
            okkama_devtrace::count!("jit", "speculation: queued units cancelled, stale");
            jit.pending.remove(&function);
        }
    }
}

/// The code of `function` for `entry`: emitted, compiled by Cranelift and installed (#1147: three steps, so the middle
/// one can run elsewhere); `version` says which version of a function with a small-int one it is (#1113), and is
/// `Ordinary` for an entry that is not the body.
fn compile_entry(runtime: &mut Runtime, function: usize, entry: Entry, version: Version) -> Result<u64, Error> {
    if version != Version::General && let Some(address) = finish_promotion(runtime, (function, entry))? {
        return Ok(address);
    }
    match emit_unit(runtime, function, entry, version)? {
        Emitted::Published(address) => Ok(address),
        Emitted::Unit(mut unit) => {
            let symbol = runtime.loaded.program.functions[function].symbol.clone();
            codegen(&runtime.jit, &mut unit, &symbol)?;
            install(runtime, unit)
        }
    }
}

/// #1147: an emitted function waiting for its machine code.
struct Unit {
    function: usize,
    entry: Entry,
    version: Version,
    id: FuncId,
    context: cranelift_codegen::Context,
    /// #1185: the machine code, taken out of `context` after codegen, which then keeps only the names its
    /// relocations use (`SPARROW_CORE_KEEP_UNIT_CONTEXT=1`: the code stays in the whole context).
    code: Option<cranelift_codegen::CompiledCode>,
    call_sites: [u64; 3],
    clif: Option<(usize, usize)>,
    started: Option<std::time::Instant>,
    marks: Vec<std::time::Instant>,
    dump: bool,
    /// `SPARROW_CORE_UNOPTIMIZED` names it.
    unoptimized: bool,
    /// #1404 (item 5): large and without a loop, under `SPARROW_CORE_CHEAP_CODEGEN`.
    cheap: bool,
    /// #1404 (item 3): compiled in its thread's context (`SPARROW_CORE_REUSE_CONTEXTS`).
    reuse: bool,
    symbol: String,
    /// #1147: the static callees its calls left lazy (not compiled when it was emitted).
    lazy: Vec<usize>,
    /// #1404 (F2): the closure entries (function, captures) its code asked for, requested when it is installed.
    closures: Vec<(usize, usize)>,
}

// One value per compile, moved straight into codegen: boxing the unit would only add an allocation.
#[allow(clippy::large_enum_variant)]
enum Emitted {
    /// Already compiled: its code.
    Published(u64),
    Unit(Unit),
}

/// Cranelift's code generation of an emitted unit, at the JIT's level (or without optimizations where
/// `SPARROW_CORE_UNOPTIMIZED` says so).
fn codegen(jit: &Jit, unit: &mut Unit, symbol: &str) -> Result<(), Error> {
    if jit.profile.is_none() {
        passes::install();
    }
    let isa: &dyn cranelift_codegen::isa::TargetIsa = match (&jit.unoptimized_isa, &jit.cold.startup.cheap_isa) {
        (Some(isa), _) if unit.unoptimized => &**isa,
        (_, Some(isa)) if unit.cheap => &**isa,
        _ => jit.module.isa(),
    };
    codegen_with(isa, unit, symbol)
}

/// Codegen with `isa`: what a compile worker runs (#1147).
fn codegen_with(isa: &dyn cranelift_codegen::isa::TargetIsa, unit: &mut Unit, symbol: &str) -> Result<(), Error> {
    let _span = okkama_devtrace::span!("jit", "codegen");
    let _instructions = okkama_devtrace::instruction_span!(format!("codegen {symbol}"));
    let keep = KEEP_UNIT_CONTEXT.get().copied().unwrap_or(false);
    if unit.reuse && !keep {
        // #1404 (item 3): the unit's function compiled in the context this thread keeps; the unit takes back its code
        // and its function's parameters (the names its relocations use), as #1185 leaves them below, and the context
        // is cleared with its allocations (the CLIF's, the analyses', the register allocator's) kept for the next one.
        return COMPILER.with(|compiler| {
            let mut compiler = compiler.borrow_mut();
            compiler.func = std::mem::replace(&mut unit.context.func, cranelift_codegen::ir::Function::new());
            compiler.want_disasm = unit.context.want_disasm;
            let result = compiler.compile(isa, &mut Default::default()).map(|_| ()).map_err(|e| Error(format!("{symbol}: Compilation({:?})", e.inner)));
            unit.code = compiler.take_compiled_code();
            unit.context.func.params = std::mem::replace(&mut compiler.func.params, cranelift_codegen::ir::function::FunctionParameters::new());
            compiler.clear();
            result
        });
    }
    // The text `define_function` gave a Cranelift error.
    unit.context.compile(isa, &mut Default::default()).map_err(|e| Error(format!("{symbol}: Compilation({:?})", e.inner)))?;
    // #1185: a compiled unit may wait for its call the whole run (speculated, or parked by a batch). It keeps its
    // machine code and the names its relocations use; the CLIF and Cranelift's scratch go now, on the thread that
    // made them (the register allocator's context keeps the size of the function it allocated).
    if !keep {
        unit.code = unit.context.take_compiled_code();
        let params = std::mem::replace(&mut unit.context.func.params, cranelift_codegen::ir::function::FunctionParameters::new());
        unit.context = cranelift_codegen::Context::new();
        unit.context.func.params = params;
    }
    Ok(())
}

fn emit_unit(runtime: &mut Runtime, function: usize, entry: Entry, version: Version) -> Result<Emitted, Error> {
    let published = match (entry, version) {
        (_, Version::General) => runtime.jit.general.get(&(function, entry)).map_or(0, |slot| slot.code),
        (Entry::Body, _) => runtime.invocations[function].code,
        (entry, _) => runtime.jit.entry_code(function, entry),
    };
    if published != 0 {
        return Ok(Emitted::Published(published));
    }
    let _instructions = okkama_devtrace::instruction_span!(format!("emit {}", runtime.loaded.program.functions[function].symbol));
    let _span = okkama_devtrace::span!("jit", "compile");
    okkama_devtrace::count!("jit", "functions compiled");
    let closure_reference = runtime.closure_bridge_reference;
    let general_code = (version == Version::Small).then(|| &*runtime.jit.general[&(function, entry)] as *const General as u64);
    // #1129: the polling of this runtime's code, as the interpreter reads it.
    let polled = runtime.polled();
    let Runtime { heap, loaded, jit, invocations, constants, literals, limits, budget, stats, .. } = runtime;
    let resources = &runtime.resources;
    let started = stats.is_some().then(std::time::Instant::now);
    // Stage boundaries under `SPARROW_CORE_PROFILE_COMPILE` (#345).
    let profiling = jit.profile.is_some();
    let mut marks: Vec<std::time::Instant> = Vec::new();
    macro_rules! mark {
        () => {
            if profiling {
                marks.push(std::time::Instant::now());
            }
        };
    }
    mark!();
    let program = &loaded.program;
    let source = &program.functions[function];
    let symbol = source.symbol.as_str();
    if source.is_async && (source.native.is_some() || source.intrinsic.is_some()) {
        return Err(Error(format!("{}: async natives and intrinsics are driven, not compiled", source.symbol)));
    }
    let params = match entry {
        Entry::Body if source.is_async => 1,
        Entry::Body => source.params.len(),
        Entry::Closure(captures) => source.params.len() - captures + 1,
        Entry::Osr(_) => 1,
    };
    let known = match (entry, version) {
        (_, Version::General) => jit.general_ids.get(&(function, entry)).copied(),
        (Entry::Body, _) => jit.ids.get(&function).copied(),
        (entry, _) => jit.entry_ids.get(&(function, entry)).copied(),
    };
    let id = match known {
        Some(id) => id,
        None => {
            let signature = jit.signature(params);
            let name = match (entry, version) {
                (Entry::Osr(pc), Version::General) => format!("f{function}o{pc}g"),
                (_, Version::General) => format!("f{function}g"),
                (Entry::Body, _) => format!("f{function}"),
                (Entry::Closure(captures), _) => format!("f{function}c{captures}"),
                (Entry::Osr(pc), _) => format!("f{function}o{pc}"),
            };
            let id = jit
                .module
                .declare_function(&name, Linkage::Local, &signature)
                .map_err(|e| Error(format!("JIT declare: {e}")))?;
            match (entry, version) {
                (_, Version::General) => jit.general_ids.insert((function, entry), id),
                (Entry::Body, _) => jit.ids.insert(function, id),
                (entry, _) => jit.entry_ids.insert((function, entry), id),
            };
            id
        }
    };
    mark!();
    // Live registers per instruction, for the cost of large functions only:
    // a function whose instructions × registers × blocks cannot reach the
    // limit skips the analysis.
    let cost_limit = limits.memory.map_or(MAX_COMPILE_BYTES, |memory| memory.min(MAX_COMPILE_BYTES)) / BYTES_PER_LIVE_BLOCK;
    let bound = (source.code.len() as u64)
        .saturating_mul(source.registers.len() as u64)
        .saturating_mul(MAX_BLOCKS_PER_INSTRUCTION);
    let live = if bound > cost_limit {
        Some(okkama_sparrow::live_counts(source).ok_or_else(|| {
            Error(format!("{}: too large to compile ({} instructions, {} registers)", source.symbol, source.code.len(), source.registers.len()))
        })?)
    } else {
        None
    };
    mark!();
    let plain = jit.plain.has(symbol);
    let late_bound = plain || jit.old_dispatch.has(symbol) || jit.unoptimized.has(symbol);
    let no_inline = late_bound || jit.no_inline.has(symbol);
    // Explicit roots for async bodies (#354), unless the analysis is too
    // large: there Cranelift's reloads after every call made more than half
    // of the code. A synchronous function keeps Cranelift's stack maps, which
    // cost a third less in call-heavy code such as recursion (#362).
    let explicit = source.is_async && !jit.frontend_maps.has(symbol);
    let seal_policy = jit.seal;
    // #552: a big async body keeps every register in its heap frame (stored at definition, loaded at use), so a
    // suspension copies nothing; otherwise each await saves and reloads every register, O(awaits × registers).
    let suspensions = source.code.iter().filter(|instruction| suspends(instruction)).count();
    let resident = frame_resident(source.is_async, suspensions, source.registers.len(), plain);
    let frame_live = (source.is_async && !resident).then(|| okkama_sparrow::live_sets(source).map(std::sync::Arc::new)).flatten();
    let root_live = if explicit && !resident { frame_live.clone() } else { None };
    let config = jit.module.target_config();
    let mut context = jit.module.make_context();
    context.func.signature = jit.signature(params);
    // #1404: the builder's context of the previous emission, when reuse keeps it.
    let mut frontend = jit.cold.startup.frontend.take().unwrap_or_default();
    // #1404 (F2): the closure entries this emission asks for, from here on in the requests.
    let requested = jit.closure_requests.len();
    let call_sites;
    let lazy;
    {
        let mut builder = FunctionBuilder::new(&mut context.func, &mut frontend);
        let mut emit = Emitter {
            builder: &mut builder,
            heap,
            loaded,
            jit,
            invocations,
            late_bound,
            constants,
            literals,
            resources,
            function,
            kinds: &loaded.functions[function].kinds,
            vars: Vec::new(),
            blocks: Vec::new(),
            ctx: None,
            frame: None,
            polled,
            count_helpers: stats.is_some(),
            closure_reference,
            fuel: budget.fuel.address(),
            refusable: limits.memory.is_some(),
            pc: 0,
            spill_area: None,
            live,
            cost: 0,
            cost_limit,
            plain,
            root_live,
            frame_live,
            resident,
            roots: None,
            call_sites: [0; 3],
            inline: None,
            inlined: 0,
            no_inline,
            exits: BTreeMap::new(),
            fail_return: None,
            lazy: Vec::new(),
            entry,
            osr_registers: None,
            small: general_code,
            facts: range_facts::Facts::default(),
            repeating: false,
            loops: None,
            small_safepoints: version == Version::Small && small::has_safepoints(source),
            kept: Vec::new(),
            entry_args: Vec::new(),
            left: Vec::new(),
            restart: None,
            counted_restart: None,
            counts_restarts: version == Version::Small && has_loop(source),
            own: (entry == Entry::Body && version != Version::General && !source.is_async && !late_bound).then_some((function, id)),
            seal_early: seal_policy == seal::SealPolicy::Early && !source.is_async,
            seals: seal::Seals::default(),
            open: cranelift_codegen::entity::EntitySet::new(),
            seal_plan: seal::SealPlan::default(),
            seal_refused: None,
            float_group: None,
        };
        emit.body(version != Version::General)?;
        call_sites = emit.call_sites;
        lazy = std::mem::take(&mut emit.lazy);
        let seals = std::mem::take(&mut emit.seals);
        mark!();
        // #1151 (Fable): a synchronous function with a loop does not reload values live across safepoints from their
        // stack slots (the collector never moves objects, so slot and value agree): its loop amortizes keeping them in
        // callee-saved registers. Without a loop, reloading stays cheaper (recursion, closures, role methods).
        // `SPARROW_CORE_RELOADS=always` (every function reloads) or `never` (no synchronous one does) for comparison.
        let no_reloads = !source.is_async
            && match reload_policy() {
                ReloadPolicy::Always => false,
                ReloadPolicy::NotInLoops => has_loop(source),
                ReloadPolicy::Never => true,
            };
        builder.set_stack_map_reloads(!no_reloads);
        // #1182: no branch was made into a block after it was sealed early (in release builds too).
        if seal_policy == seal::SealPolicy::Early {
            seal::check(builder.func, &seals, program)?;
        }
        builder.seal_all_blocks();
        builder.finalize(config);
    }
    // Finalized, the builder's context is empty again.
    if jit.cold.startup.reuse_contexts {
        jit.cold.startup.frontend = Some(frontend);
    }
    // #1404 (F2): held with the unit, released when it is installed; a unit emitted ahead and never called asks for
    // no closure entry.
    let closures = if jit.cold.startup.held_closures { jit.closure_requests.split_off(requested) } else { Vec::new() };
    {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("jit");
        if GATE.on() {
            // #1182's counts: block parameters, those stored as stack-map definitions, and CLIF instructions.
            let (params, stored) = seal::block_params(&context.func);
            okkama_devtrace::count("jit", "clif block params", params);
            okkama_devtrace::count("jit", "clif block params needing stack maps", stored);
            okkama_devtrace::count("jit", "clif instructions", context.func.dfg.num_insts() as u64);
        }
    }
    mark!();
    // Sample before codegen, only for the diagnostic report (#481).
    let clif = profiling.then(|| {
        #[cfg(test)]
        profile_tests::SAMPLES.with(|samples| samples.set(samples.get() + 1));
        (context.func.layout.blocks().count(), context.func.dfg.num_insts())
    });
    #[cfg(test)]
    if entry == Entry::Body && version != Version::General {
        jit.emitted.insert(function, context.func.clone());
    }
    let dump = jit.dump.has(symbol);
    if dump {
        // Callees by their CLIF names: the runtime's helpers and the program's functions.
        let callees: String = context
            .func
            .params
            .user_named_funcs()
            .values()
            .map(|name| {
                let id = FuncId::from_u32(name.index);
                let linkage = jit.module.declarations().get_function_decl(id).linkage_name(id).into_owned();
                let callee = match linkage.strip_prefix('f').and_then(|n| n.parse::<usize>().ok()) {
                    Some(n) => program.functions[n].symbol.clone(),
                    None => linkage,
                };
                format!(";   u{}:{} = {callee}\n", name.namespace, name.index)
            })
            .collect();
        eprintln!("; CLIF of {symbol} (f{function}), before Cranelift's passes\n{callees}{}", context.func.display());
        context.set_disasm(true);
    }
    okkama_devtrace::event!("jit", "unit emitted", fn = symbol, function = function, entry = format!("{entry:?}"),
        has_loop = has_loop(source),
        version = match version { Version::Ordinary => "ordinary", Version::Small => "small", Version::General => "general" },
        instructions = context.func.dfg.num_insts(),
        blocks = context.func.layout.blocks().count(),
        block_parameters = context.func.layout.blocks().map(|b| context.func.dfg.block_params(b).len()).sum::<usize>());
    let unoptimized = jit.unoptimized_isa.is_some() && jit.unoptimized.has(symbol);
    let reuse = jit.cold.startup.reuse_contexts;
    let cheap = jit.cold.startup.cheap_codegen.is_some_and(|size| context.func.dfg.num_insts() >= size && !has_loop(source));
    let symbol = symbol.to_string();
    Ok(Emitted::Unit(Unit { function, entry, version, id, context, code: None, call_sites, clif, started, marks, dump, unoptimized, cheap, reuse, symbol, lazy, closures }))
}

/// #1147: the second half of a compile: the compiled unit's code defined, finalized, registered and published.
fn install(runtime: &mut Runtime, unit: Unit) -> Result<u64, Error> {
    install_with(runtime, unit, false)
}

/// [`install`]; with `batch` (#457) the riders [`gather`] defines after the unit share its finalization and are
/// registered with it, parked until their first call.
fn install_with(runtime: &mut Runtime, unit: Unit, batch: bool) -> Result<u64, Error> {
    let _instructions = okkama_devtrace::instruction_span!(format!("install {}", unit.symbol));
    let alignment = code_alignment(&runtime.jit, &unit);
    define(&mut runtime.jit, &unit, alignment)?;
    let Unit { function, entry, version, id, context, code, call_sites, clif, started, mut marks, dump, lazy, closures, .. } = unit;
    let profiling = runtime.jit.profile.is_some();
    macro_rules! mark {
        () => {
            if profiling {
                marks.push(std::time::Instant::now());
            }
        };
    }
    mark!();
    let riders = if batch { gather(runtime, function, &lazy) } else { Vec::new() };
    let Runtime { loaded, jit, invocations, stats, .. } = runtime;
    let source = &loaded.program.functions[function];
    let symbol = source.symbol.as_str();
    let compiled = compiled_of(&code, &context);
    let (maps, fp_to_sp) = stack_maps(compiled);
    jit.largest_frame = jit.largest_frame.max(fp_to_sp);
    let size = compiled.code_info().total_size;
    mark!();
    jit.module
        .finalize_definitions()
        .map_err(|e| Error(format!("JIT finalize: {e}")))?;
    mark!();
    okkama_devtrace::count!("jit", "functions placed", 1 + riders.len() as u64);
    if !riders.is_empty() {
        okkama_devtrace::count!("jit", "batch: riders placed", riders.len() as u64);
    }
    // Riders are registered now and published at their first call (`take_parked`).
    for rider in riders {
        let (maps, fp_to_sp) = stack_maps(rider.compiled());
        jit.largest_frame = jit.largest_frame.max(fp_to_sp);
        let size = rider.compiled().code_info().total_size;
        let address = jit.module.get_finalized_function(rider.id) as u64;
        okkama_devtrace::event!("jit", "code placed", fn = rider.symbol.as_str(), address = format!("{address:#x}"), bytes = size, rider = true);
        register_code(&mut jit.maps, &mut jit.ranges, address, size, fp_to_sp, maps);
        jit.cold.parked.insert(rider.function, Parked { address, lazy: rider.lazy, closures: rider.closures });
    }
    let safepoints = maps.len();
    let (root_words, traced, omitted) = if dump || profiling || stats.is_some() {
        let root_words: usize = maps.iter().map(|(_, words)| words.len()).sum();
        let info = &loaded.functions[function];
        let omitted = info.kinds.iter().zip(&info.pointer_free).filter(|(kind, free)| kind.traced() && **free).count();
        let traced = info.kinds.iter().filter(|kind| kind.traced()).count() - omitted;
        (root_words, traced, omitted)
    } else {
        (0, 0, 0)
    };
    if dump || profiling {
        eprintln!("; roots\t{symbol}\ttraced registers {traced}\tomitted registers {omitted}\tstack-map words {root_words}");
    }
    let address = jit.module.get_finalized_function(id) as u64;
    okkama_devtrace::event!("jit", "code placed", fn = symbol, address = format!("{address:#x}"), bytes = size);
    register_code(&mut jit.maps, &mut jit.ranges, address, size, fp_to_sp, maps);
    // Publish only after finalization and registration of maps/ranges. All
    // static/role/async/closure users read this same stable record; a closure entry its own slot (#1110).
    match (entry, version) {
        (_, Version::General) => jit.general.entry((function, entry)).or_default().code = address,
        (Entry::Body, _) => invocations[function].code = address,
        (entry, _) => **jit.entries.entry((function, entry)).or_insert_with(|| Box::new(0)) = address,
    }
    let published = entry == Entry::Body && version != Version::General;
    mark!();
    if let Some(passes) = jit.profile.as_mut() {
        let clif = clif.expect("profiling sampled CLIF before codegen");
        passes.add(&cranelift_codegen::timing::take_current());
        let micros: Vec<String> = marks.windows(2).map(|pair| (pair[1] - pair[0]).as_micros().to_string()).collect();
        report_compile(format_args!(
            "; compile\t{symbol}\t{}\t{}\t{}\t{}\t{}\t{safepoints}\t{size}\t{fp_to_sp}\t{}",
            source.code.len(),
            source.registers.len(),
            source.code.iter().filter(|instruction| suspends(instruction)).count(),
            clif.0,
            clif.1,
            micros.join("\t")
        ));
    }
    if dump && let Some(listing) = &compiled.vcode {
        eprintln!("; machine code of {symbol} at {address:#x}, {size} bytes, frame {fp_to_sp} bytes\n{listing}");
    }
    if let (Some(stats), Some(started)) = (stats, started) {
        // Emitted sites, not executed calls; no machine-code instrumentation.
        for (kind, count) in ["ready static", "lazy static", "dynamic"].into_iter().zip(call_sites) {
            *stats.entry(format!("call dispatch {kind}, sites")).or_default() += count;
        }
        let micros = started.elapsed().as_micros() as u64;
        for (key, value) in [
            (format!("compile {symbol}, microseconds"), micros),
            (format!("machine code {symbol}, bytes"), u64::from(size)),
            (format!("roots {symbol}, traced registers"), traced as u64),
            (format!("roots {symbol}, omitted registers"), omitted as u64),
            (format!("roots {symbol}, stack-map words"), root_words as u64),
            ("compile, microseconds".to_string(), micros),
            ("machine code, bytes".to_string(), u64::from(size)),
        ] {
            *stats.entry(key).or_default() += value;
        }
        // #457: whole pages; without background codegen (as under `--stats`) every function has pages of its own.
        stats.insert("machine code, committed bytes".to_string(), jit.cold.meter.committed() as u64);
    }
    // #1404 (F2): its closure entries, compiled after it (`compile`).
    jit.closure_requests.extend(closures);
    if published {
        cancel_stale(runtime, function);
    }
    Ok(address)
}

/// #457: a compiled unit's code defined in the JIT module, to be finalized with its batch. A machine frame over the
/// limit is the unit's error, found before anything is defined.
fn define(jit: &mut Jit, unit: &Unit, alignment: u64) -> Result<(), Error> {
    let compiled = unit.compiled();
    let (_, fp_to_sp) = stack_maps(compiled);
    // The prologue compares SP with the stack limit after reserving the
    // frame; a frame within the headroom below that limit cannot reach the
    // guard page before the comparison fails (#25).
    if u64::from(fp_to_sp) > MAX_FRAME {
        return Err(Error(format!("{}: machine frame of {fp_to_sp} bytes exceeds the {} KiB limit", unit.symbol, MAX_FRAME >> 10)));
    }
    #[cfg(test)]
    if jit.cold.refused.contains(&unit.function) {
        return Err(Error(format!("{}: refused by the test", unit.symbol)));
    }
    jit.module
        .define_function_bytes(unit.id, alignment, compiled.code_buffer(), &unit.relocs())
        .map_err(|e| Error(format!("{}: {e:?}", unit.symbol)))
}

impl Jit {
    /// Tests: wait until the workers have made every unit submitted.
    #[cfg(test)]
    pub(crate) fn settle(&mut self) {
        self.workers().settle();
    }

    /// The compile workers, started at the first unit.
    fn workers(&mut self) -> &mut background::Pool {
        let (threads, isa, unoptimized, cheap) = (self.compile_threads, &self.isa, &self.unoptimized_isa, &self.cold.startup.cheap_isa);
        self.pool.get_or_insert_with(|| background::Pool::new(threads.into(), isa.clone(), unoptimized.clone(), cheap.clone()))
    }
}

/// The alignment a unit's code is placed at.
fn code_alignment(jit: &Jit, unit: &Unit) -> u64 {
    let compiled = unit.compiled();
    let isa = jit.module.isa();
    u64::from(compiled.buffer.min_alignment).max(u64::from(isa.function_alignment().minimum)).max(isa.symbol_alignment())
}

impl Unit {
    fn relocs(&self) -> Vec<ModuleReloc> {
        let compiled = self.compiled();
        compiled.buffer.relocs().iter().map(|reloc| ModuleReloc::from_mach_reloc(reloc, &self.context.func, self.id)).collect()
    }

    fn compiled(&self) -> &cranelift_codegen::CompiledCode {
        compiled_of(&self.code, &self.context)
    }
}

/// A compiled unit's machine code: taken out after codegen (#1185), or still in its context.
fn compiled_of<'a>(code: &'a Option<cranelift_codegen::CompiledCode>, context: &'a cranelift_codegen::Context) -> &'a cranelift_codegen::CompiledCode {
    code.as_ref().or_else(|| context.compiled_code()).expect("compiled function")
}

/// A compiled function's stack maps (return offset, SP offsets of its live words) and the distance from its frame's
/// FP down to its SP inside the body.
fn stack_maps(compiled: &cranelift_codegen::CompiledCode) -> (Vec<(u32, Vec<u32>)>, u32) {
    let maps = compiled
        .buffer
        .user_stack_maps()
        .iter()
        .map(|(ret, _, map)| (*ret, map.entries().map(|(_, offset)| offset).collect()))
        .collect();
    (maps, compiled.buffer.frame_layout().map_or(0, |layout| layout.frame_to_fp_offset))
}

/// #457: the riders of `function`'s batch, defined after it: its static callees left lazy, breadth first, that are
/// small (`RIDER_INSTRUCTIONS`), at most `RIDERS`, each compiled (taken from the pool when speculation emitted it,
/// waited for or compiled here, so membership never depends on how far the worker got; under `Batching::Page` also
/// emitted here) and defined while its code fits in the room the batch leaves on its last page, so a rider commits
/// no page. The first that does not fit ends the batch and waits in the pool for its first call. One that calls
/// `function` lazily (published next, it would make the rider stale) or is stale already is left as it is. One that
/// fails to compile is left to its first call, where the error comes again: a callee's failure never fails its
/// caller.
fn gather(runtime: &mut Runtime, function: usize, lazy: &[usize]) -> Vec<Unit> {
    let mut riders = Vec::new();
    let mut queue: std::collections::VecDeque<usize> = lazy.iter().copied().collect();
    let mut seen = std::collections::BTreeSet::from([function]);
    while let Some(callee) = queue.pop_front() {
        let room = runtime.jit.cold.meter.room() as u64;
        if room == 0 || riders.len() == RIDERS {
            break;
        }
        if !seen.insert(callee)
            || !speculable(runtime, callee)
            || runtime.loaded.program.functions[callee].code.len() > RIDER_INSTRUCTIONS
        {
            continue;
        }
        let invocations = &runtime.invocations;
        let stale = |lazy: &[usize]| lazy.iter().any(|&lazy| lazy == function || invocations[lazy].code != 0);
        let unit = if let Some(waiting) = runtime.jit.pending.get(&callee) {
            if stale(waiting) {
                continue;
            }
            match take_unit(runtime, callee) {
                Some(unit) => unit,
                None => continue,
            }
        } else if runtime.jit.cold.batching == Batching::Page {
            let Ok(Emitted::Unit(mut unit)) = emit_unit(runtime, callee, Entry::Body, Version::Ordinary) else { continue };
            // Emitted just now, it calls lazily only what is unpublished: if that includes `function`, published
            // next, the rider would be stale at its call. Its own call compiles it.
            if unit.lazy.contains(&function) {
                continue;
            }
            let symbol = unit.symbol.clone();
            if codegen(&runtime.jit, &mut unit, &symbol).is_err() {
                continue;
            }
            unit
        } else {
            continue;
        };
        let alignment = code_alignment(&runtime.jit, &unit).max(RIDER_ALIGNMENT);
        let size = unit.compiled().code_buffer().len() as u64;
        // Aligned, it starts within `alignment - 1` bytes of the room's start.
        if size + alignment > room {
            give_back(runtime, unit);
            break;
        }
        runtime.jit.pending.remove(&callee);
        if define(&mut runtime.jit, &unit, alignment).is_err() {
            continue;
        }
        queue.extend(unit.lazy.iter().copied());
        riders.push(unit);
    }
    riders
}

/// #457: a speculation's unit out of the pool for a batch (compiled here when still queued); None when there is none
/// or its codegen failed: then it no longer waits, and its first call compiles it (the error comes again there).
fn take_unit(runtime: &mut Runtime, function: usize) -> Option<Unit> {
    let taken = runtime.jit.pool.as_ref().and_then(|pool| pool.take((function, Entry::Body)));
    let unit = match taken {
        Some(background::Taken::Queued(mut unit)) => {
            let symbol = unit.symbol.clone();
            codegen(&runtime.jit, &mut unit, &symbol).is_ok().then_some(unit)
        }
        Some(background::Taken::Done(Ok(unit))) => Some(unit),
        Some(background::Taken::Done(Err(_))) | None => None,
    };
    if unit.is_none() {
        runtime.jit.pending.remove(&function);
    }
    unit
}

/// #457: a compiled unit a batch does not place waits for its function's first call, as a speculation's does.
fn give_back(runtime: &mut Runtime, unit: Unit) {
    let jit = &mut runtime.jit;
    jit.pending.insert(unit.function, unit.lazy.clone());
    jit.workers().give_back((unit.function, Entry::Body), unit);
}

/// Register a compiled function's stack maps and code range (#1108). A function's code is one range that no other
/// function's overlaps, so its maps go in as one sorted batch at their place in the address order (a binary search
/// and a splice), without sorting every map of the runtime again; code addresses need not grow from one function
/// to the next.
fn register_code(
    maps: &mut Vec<(u64, u32, Vec<u32>)>,
    ranges: &mut Vec<(u64, u64)>,
    address: u64,
    size: u32,
    fp_to_sp: u32,
    batch: Vec<(u32, Vec<u32>)>,
) {
    let end = address + u64::from(size);
    let mut batch: Vec<(u64, u32, Vec<u32>)> =
        batch.into_iter().map(|(ret, slots)| (address + u64::from(ret), fp_to_sp, slots)).collect();
    batch.sort_unstable_by_key(|(at, _, _)| *at);
    let at = maps.partition_point(|(entry, _, _)| *entry < address);
    debug_assert!(maps.get(at).is_none_or(|(entry, _, _)| *entry >= end), "code ranges overlap");
    maps.splice(at..at, batch);
    let at = ranges.partition_point(|range| range.0 < address);
    ranges.insert(at, (address, end));
}

fn report_compile(report: std::fmt::Arguments<'_>) {
    #[cfg(test)]
    profile_tests::REPORTS.with(|reports| reports.borrow_mut().push(report.to_string()));
    eprintln!("{report}");
}

/// #1527: a builder's length, capacity and buffer in machine registers. The builder's own length is behind until a
/// helper needs it.
#[derive(Clone, Copy)]
struct KeptBuilder {
    length: cranelift_frontend::Variable,
    capacity: cranelift_frontend::Variable,
    buffer: cranelift_frontend::Variable,
}

/// The general version of a function with a small-int one (#1113).
#[derive(Default)]
#[repr(C)]
struct General {
    /// Its code, 0 until a first restart.
    code: u64,
    /// #1527: the restarts after the entry, each of which repeated work.
    restarts: u64,
}

/// #1527: after this many restarts in the middle a small-int version with a loop is not entered any more.
const RESTARTS: i64 = 64;

/// An argument of a small-int version's entry, for its restart.
enum EntryArg {
    Value(Value),
    Kept(cranelift_frontend::Variable),
}

struct Emitter<'a, 'b> {
    builder: &'a mut FunctionBuilder<'b>,
    heap: &'a mut Heap,
    loaded: &'a crate::program::Loaded,
    jit: &'a mut Jit,
    invocations: &'a [runtime::Invocation],
    /// Reference dispatch for forced-old/plain/unoptimized callers.
    late_bound: bool,
    /// Emitted ready-static, lazy-static and dynamic sites (`--stats`).
    call_sites: [u64; 3],
    constants: &'a mut Vec<(Word, Repr)>,
    /// #1222: the runtime's literals by originating (function, pc) and engine texts by content.
    literals: &'a mut crate::literals::Literals,
    resources: &'a crate::failures::Resources,
    function: usize,
    kinds: &'a [Kind],
    vars: Vec<Variable>,
    /// The block of each instruction where control enters other than by
    /// falling through (`leaders`); straight-line instructions share one.
    blocks: Vec<Option<Block>>,
    /// Registers live before each instruction, when the function is large
    /// enough to need the compile-cost check (#73).
    live: Option<Vec<u32>>,
    /// Σ live registers × blocks emitted so far, and its limit.
    cost: u64,
    cost_limit: u64,
    /// Instructions with an inline fast path take the shared slow path
    /// (`SPARROW_CORE_PLAIN`).
    plain: bool,
    ctx: Option<Value>,
    /// The frame variable of an async body.
    frame: Option<Variable>,
    /// Budget polls at entry and on back-edges (`budget`).
    polled: bool,
    /// Count helper calls (`--stats`).
    count_helpers: bool,
    /// `SPARROW_CORE_CLOSURE_BRIDGE=reference`: every closure call goes through the helper.
    closure_reference: bool,
    /// Address of the runtime's fuel cell.
    fuel: i64,
    /// Allocation slow paths may refuse under a memory budget.
    refusable: bool,
    /// The instruction being emitted.
    pc: usize,
    /// Stack slot of `spill`, created on first use.
    spill_area: Option<cranelift_codegen::ir::StackSlot>,
    /// Registers live before each instruction, for explicit roots (#354);
    /// `None`: Cranelift's frontend keeps the stack maps.
    root_live: Option<std::sync::Arc<okkama_sparrow::LiveSets>>,
    /// Live registers at suspension, independently of the stack-map strategy.
    frame_live: Option<std::sync::Arc<okkama_sparrow::LiveSets>>,
    /// #552: every register lives in the heap frame (a big async body).
    resident: bool,
    roots: Option<Roots>,
    /// The callee being inlined, if any (#926).
    inline: Option<Inline>,
    /// Instructions inlined into this function so far (#927).
    inlined: usize,
    /// No inlining into this function (`SPARROW_CORE_NO_INLINE`, plain and late-bound callers).
    no_inline: bool,
    /// #1108: the shared failure exit of each (function, inlined activation, handler), entered with the pc. #1147:
    /// handlers with the same target and failure register share one (the first of them stands for all), and under
    /// polling so do only sites on the same side of the target (its backward edge polls).
    exits: BTreeMap<(usize, Option<Block>, Option<usize>, bool), Block>,
    /// #1147: the static callees whose calls stay lazy here (not compiled yet), for background compilation.
    lazy: Vec<usize>,
    /// #1147: the cold `return 0` the second and later failure and stop exits of this function share (`None`: no
    /// exit yet; `Some(None)`: one, which returned in place).
    fail_return: Option<Option<Block>>,
    /// Which entry of the function this is: what its prologue takes and where it starts.
    entry: Entry,
    /// #1515: where an OSR entry keeps the address of the interpreted activation's registers.
    osr_registers: Option<cranelift_codegen::ir::StackSlot>,
    /// #1113: compiling the small-int version: the slot of the general version's code, which its restart calls
    /// (compiling it the first time).
    small: Option<u64>,
    /// #1526: the checks of the small-int version that cannot fail.
    facts: range_facts::Facts,
    /// #1526: emitting a loop's test again at its back edge (`repeat_test`).
    repeating: bool,
    /// #1528: the compiled function's loops, as ranges of instructions, once `in_loop` was asked.
    loops: Option<Vec<std::ops::RangeInclusive<usize>>>,
    /// #1527: a small-int version that makes values: the collector may run in it.
    small_safepoints: bool,
    /// #1527: per register, the builder state it keeps (`small::kept_builders`).
    kept: Vec<Option<KeptBuilder>>,
    /// The entry's argument values, which a restart passes on unchanged; a reference that outlives a safepoint until
    /// then is in a variable with stack maps.
    entry_args: Vec<EntryArg>,
    restart: Option<Block>,
    /// #1519: the live references of an interpreted activation, by register: a restart reads them again.
    left: Vec<(usize, cranelift_frontend::Variable)>,
    /// #1527: the way to `restart` that counts, and whether there is one.
    counted_restart: Option<Block>,
    counts_restarts: bool,
    /// #1527: the function whose body this unit is, and its code: a call of it is direct. `function` names the callee
    /// inside an inline site, whose own code may not exist.
    own: Option<(usize, FuncId)>,
    /// #1182: blocks are sealed as their last predecessor is emitted (unless `SPARROW_CORE_SEAL=late`; synchronous only).
    seal_early: bool,
    /// #1182: when each block was sealed early, and where each instruction's CLIF starts (the end-of-emission check).
    seals: seal::Seals,
    /// #1182: blocks no sweep seals (leaders until the schedule does, the shared exits, restart, inline ok/fail).
    open: cranelift_codegen::entity::EntitySet<Block>,
    /// #1182: when the leaders of the function being emitted are sealed.
    seal_plan: seal::SealPlan,
    /// #1182: a jump to a sealed leader, refused: the compile fails after the instruction.
    seal_refused: Option<String>,
    /// #1184: the float group being emitted.
    float_group: Option<float_group::FloatGroup>,
}

/// An inlined callee's exits (#926): its `ret` jumps to `ok` with the result; a failure or a stop jumps to
/// `fail`, where the caller's own check after the call takes over, as after a real call.
#[derive(Clone, Copy)]
struct Inline {
    ok: Block,
    fail: Block,
    depth: u32,
}

/// #1151: when synchronous functions reload values live across safepoints (`SPARROW_CORE_RELOADS`).
#[derive(Clone, Copy)]
enum ReloadPolicy {
    Always,
    NotInLoops,
    Never,
}

/// The process's policy, read once by the first JIT ([`Jit::with_code_shift`], which refuses a value it cannot read).
static RELOADS: std::sync::OnceLock<ReloadPolicy> = std::sync::OnceLock::new();
/// #1185: `SPARROW_CORE_KEEP_UNIT_CONTEXT=1` keeps a compiled unit's whole Cranelift context until it is installed
/// (the A/B switch of `codegen_with`'s release; read when the first JIT is made).
static KEEP_UNIT_CONTEXT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

thread_local! {
    /// #1404 (item 3): the Cranelift context each compiling thread (the VM's, a worker) compiles units in.
    static COMPILER: std::cell::RefCell<cranelift_codegen::Context> = std::cell::RefCell::new(cranelift_codegen::Context::new());
}

fn reload_policy() -> ReloadPolicy {
    RELOADS.get().copied().unwrap_or(ReloadPolicy::NotInLoops)
}

/// Does `source` jump backwards (a loop)? Such a callee is not inlined: its loop amortizes the call, and moved into
/// a bigger caller it competes for the caller's registers (0.6.1 micro `float`: 9.4 -> 15.5 ns on Linux when
/// `Bench.run`'s loop was inlined into `main`).
pub(crate) fn has_loop(source: &okkama_sparrow::Function) -> bool {
    let mut backwards = false;
    for (pc, instruction) in source.code.iter().enumerate() {
        instruction.visit(&mut |access| {
            if let okkama_sparrow::Access::Target(target) = access
                && target.pc as usize <= pc
            {
                backwards = true;
            }
        });
    }
    backwards
}

/// The user trap after the float slow path's `check` (#1105): that helper always fails, so reaching the trap is a
/// broken invariant of `scalar::float_binary`, never a program's failure.
const FLOAT_SLOW_PATH_RETURNED: u8 = 1;

/// The user trap after a shared slow path that always fails on the inputs that reach it (#1106: a byte shift
/// count outside 0..7, sqrt of a negative float).
const GENERIC_SLOW_PATH_RETURNED: u8 = 2;

/// Array literals of at most this many elements are allocated inline (#1167); longer ones keep the helper.
const INLINE_ARRAY_LITERAL: usize = 16;

/// A shift or rotation count checked inline (#1106).
#[derive(Clone, Copy)]
struct Count {
    valid: Value,
    value: Value,
}

/// Largest callee inlined, in instructions, and the most instructions inlined into one function (#927).
const INLINE_CALLEE: usize = 24;
const INLINE_TOTAL: usize = 160;
/// #1528: the most implementers of a role method that is inlined at its call.
const ROLE_INLINES: usize = 4;

/// GC roots kept by the core instead of Cranelift's frontend (#354). The
/// heap does not move, so a pointer never has to be reloaded after a
/// collection; what a collection needs is to find it. Every traced register
/// has a word in one frame slot, written at each definition of the
/// register, and a call reports the words of the registers live before its
/// instruction or written by it. The frontend's scheme stores a value at
/// its definition too, but reloads it at every use after any call, which
/// made more than half of the code of large async bodies.
///
/// No reported word may hold a stale pointer: a live register was written
/// on every path in this activation; a register the instruction may write
/// but that is not live before it is cleared when the instruction starts;
/// an async body clears every word at entry, as a resumption enters an
/// instruction in the middle.
struct Roots {
    slot: cranelift_codegen::ir::StackSlot,
    /// The word of each traced register.
    word: Vec<Option<u32>>,
    /// The word of an async body's frame.
    frame: Option<u32>,
    /// The words a call reports now.
    reported: Vec<u32>,
}



const MEMORY: MemFlagsData = MemFlagsData::trusted();

/// #1526: an array's header in a small-int version. Nothing there changes what it says of an array (no safepoint
/// while the array is used), but for a trie that flattens itself as it is read, which `rt_trie_get` allows for. So
/// Cranelift may read it once, before a loop.
const ARRAY_HEADER: MemFlagsData = MemFlagsData::trusted().with_readonly().with_can_move();

/// A constant table index is not enough: only the bytecode's static call
/// instructions establish the ordinary entry ABI. Role targets stay dynamic.
enum CallTarget {
    Static(usize),
    Dynamic(Value),
    /// #1110: compiled code already known (a closure's entry word).
    Code(Value),
}

impl Emitter<'_, '_> {
    fn ctx(&self) -> Value {
        self.ctx.expect("context")
    }

    fn helper(&mut self, id: fn(&Helpers) -> FuncId, args: &[Value]) -> Option<Value> {
        let id = id(&self.jit.helpers);
        if self.count_helpers {
            let index = self.jit.helpers.ids().iter().position(|known| *known == id).expect("helper");
            let counter = self.iconst(&self.jit.helper_counts[index] as *const u64 as i64);
            let count = self.builder.ins().load(types::I64, MEMORY, counter, 0);
            let count = self.builder.ins().iadd_imm_s(count, 1);
            self.builder.ins().store(MEMORY, count, counter, 0);
        }
        let reference = self.jit.module.declare_func_in_func(id, self.builder.func);
        let call = self.builder.ins().call(reference, args);
        self.report_roots(call);
        self.builder.inst_results(call).first().copied()
    }

    /// The roots a collection in `call` finds: the words of [`Roots`].
    fn report_roots(&mut self, call: cranelift_codegen::ir::Inst) {
        if let Some(roots) = &self.roots {
            for &word in &roots.reported {
                self.builder.func.dfg.append_user_stack_map_entry(
                    call,
                    cranelift_codegen::ir::UserStackMapEntry { ty: types::I64, slot: roots.slot, offset: word * 8 },
                );
            }
        }
    }

    /// Instruction `pc` starts: what its calls report, and its written
    /// registers that are not live cleared, so that none holds a stale
    /// pointer.
    fn enter_roots(&mut self, pc: usize) {
        let (Some(roots), Some(live)) = (&self.roots, &self.root_live) else {
            return;
        };
        let source = &self.loaded.program.functions[self.function];
        let live_before = &live[pc];
        let is_live = |register: usize| live_before.get(register / 64).is_some_and(|word| word >> (register % 64) & 1 != 0);
        let mut reported: Vec<u32> = roots.frame.into_iter().collect();
        let mut cleared = Vec::new();
        for (register, word) in roots.word.iter().enumerate() {
            if let Some(word) = word
                && is_live(register)
            {
                reported.push(*word);
            }
        }
        for register in okkama_sparrow::written(source, pc) {
            if let Some(word) = roots.word[register.0 as usize]
                && !is_live(register.0 as usize)
            {
                reported.push(word);
                cleared.push(word);
            }
        }
        let slot = roots.slot;
        if !cleared.is_empty() {
            let zero = self.iconst(0);
            for word in cleared {
                self.builder.ins().stack_store(types::I64, zero, slot, (word * 8) as i32);
            }
        }
        if let Some(roots) = &mut self.roots {
            roots.reported = reported;
        }
    }

    fn iconst(&mut self, value: i64) -> Value {
        self.builder.ins().iconst(types::I64, value)
    }

    fn get(&mut self, register: &okkama_sparrow::Register) -> Value {
        if self.resident {
            let word = self.frame_register(register.0 as usize);
            return if self.kinds[register.0 as usize] == Kind::Float {
                self.builder.ins().bitcast(types::F64, MemFlagsData::new(), word)
            } else {
                word
            };
        }
        self.builder.use_var(self.vars[register.0 as usize])
    }

    fn set(&mut self, register: &okkama_sparrow::Register, value: Value) {
        if self.resident {
            // Stored when defined, the value is rooted by the frame from now on.
            let word = if self.kinds[register.0 as usize] == Kind::Float {
                self.builder.ins().bitcast(types::I64, MemFlagsData::new(), value)
            } else {
                value
            };
            let frame = self.builder.use_var(self.frame.expect("frame"));
            let offset = crate::tasks::REGISTERS as i32 + register.0 as i32 * 8;
            self.builder.ins().store(MEMORY, word, frame, offset);
            return;
        }
        self.builder.def_var(self.vars[register.0 as usize], value);
        // If liveness exceeds its analysis budget, keep the heap snapshot
        // current at every pointer definition instead. Saving an unrooted old
        // machine register at a later suspension could resurrect freed memory.
        if self.frame_live.is_none() && self.kinds[register.0 as usize].traced()
            && let Some(frame) = self.frame
        {
            let frame = self.builder.use_var(frame);
            let offset = crate::tasks::REGISTERS as i32 + register.0 as i32 * 8;
            self.builder.ins().store(MEMORY, value, frame, offset);
        }
        if let Some(roots) = &self.roots
            && let Some(word) = roots.word[register.0 as usize]
        {
            let slot = roots.slot;
            self.builder.ins().stack_store(types::I64, value, slot, (word * 8) as i32);
        }
    }

    /// A register as a word (floats as bits; a small-int version's ints tagged, as everything outside it keeps them).
    fn word(&mut self, register: &okkama_sparrow::Register) -> Value {
        if self.small.is_some() && self.kinds[register.0 as usize] == Kind::Int {
            let raw = self.get(register);
            let doubled = self.builder.ins().ishl_imm_u(raw, 1);
            return self.builder.ins().bor_imm_u(doubled, 1);
        }
        self.raw_word(register)
    }

    /// A register's machine word as it is (floats as bits).
    fn raw_word(&mut self, register: &okkama_sparrow::Register) -> Value {
        let value = self.get(register);
        if self.kinds[register.0 as usize] == Kind::Float {
            self.builder.ins().bitcast(types::I64, MemFlagsData::new(), value)
        } else {
            value
        }
    }

    /// Store a word into a register of its kind. An int enters a small-int version here: a big one restarts the call.
    fn set_word(&mut self, register: &okkama_sparrow::Register, value: Value) {
        if self.small.is_some() && self.kinds[register.0 as usize] == Kind::Int {
            let small = self.builder.ins().band_imm_u(value, 1);
            let next = self.builder.create_block();
            let restart = self.restart();
            self.builder.ins().brif(small, next, &[], restart, &[]);
            self.builder.switch_to_block(next);
            let raw = self.builder.ins().sshr_imm_u(value, 1);
            self.set(register, raw);
            return;
        }
        self.set_raw_word(register, value);
    }

    /// [`Self::raw_word`] back into a register of the same kind.
    fn set_raw_word(&mut self, register: &okkama_sparrow::Register, value: Value) {
        let value = if self.kinds[register.0 as usize] == Kind::Float {
            self.builder.ins().bitcast(types::F64, MemFlagsData::new(), value)
        } else {
            value
        };
        self.set(register, value);
    }

    fn status_offset() -> i32 {
        std::mem::offset_of!(Ctx, status) as i32
    }

    /// After anything that can fail: on a pending failure go to the handler
    /// covering `pc`, otherwise record this activation and return.
    fn check(&mut self, pc: usize) {
        // #1108: one shared exit per function, inlined activation and handler, entered with the pc from a two-
        // instruction cold trampoline; the hot path is the same load and branch. An async body with explicit roots
        // reports different words at each call, so it keeps an exit per call.
        if self.roots.is_none() {
            let handlers = &self.loaded.program.functions[self.function].handlers;
            let handler = handlers.iter().position(|h| (h.start as usize..h.end as usize).contains(&pc)).map(|index| {
                let (target, failure) = (&handlers[index].target, handlers[index].failure);
                handlers.iter().position(|h| h.target == *target && h.failure == failure).unwrap_or(index)
            });
            let backward = self.polled && handler.is_some_and(|index| handlers[index].target.pc as usize <= pc);
            let ctx = self.ctx();
            let status = self.builder.ins().load(types::I64, MEMORY, ctx, Self::status_offset());
            let trampoline = self.builder.create_block();
            let next = self.builder.create_block();
            self.builder.set_cold_block(trampoline);
            self.builder.ins().brif(status, trampoline, &[], next, &[]);
            self.builder.switch_to_block(trampoline);
            let key = (self.function, self.inline.map(|inline| inline.fail), handler, backward);
            let (exit, fresh) = match self.exits.get(&key) {
                Some(exit) => (*exit, false),
                None => {
                    let exit = self.builder.create_block();
                    self.builder.append_block_param(exit, types::I64);
                    self.builder.set_cold_block(exit);
                    self.exits.insert(key, exit);
                    self.hold_exit(exit);
                    (exit, true)
                }
            };
            let at = self.iconst(pc as i64);
            self.builder.ins().jump(exit, &[at.into()]);
            if fresh {
                self.builder.switch_to_block(exit);
                let at = self.builder.block_params(exit)[0];
                let status = self.builder.ins().load(types::I64, MEMORY, ctx, Self::status_offset());
                self.failure_exit(status, at, handler);
            }
            self.builder.switch_to_block(next);
            return;
        }
        let ctx = self.ctx();
        let status = self.builder.ins().load(types::I64, MEMORY, ctx, Self::status_offset());
        let failed = self.builder.create_block();
        let next = self.builder.create_block();
        self.builder.ins().brif(status, failed, &[], next, &[]);
        self.builder.switch_to_block(failed);
        let is_failure = self.builder.ins().icmp_imm_s(IntCC::Equal, status, FAILED as i64);
        let recorded = self.builder.create_block();
        let fatal = self.builder.create_block();
        // #1107: a failure is rare; its blocks leave the hot layout.
        for block in [failed, recorded, fatal] {
            self.builder.set_cold_block(block);
        }
        self.builder.ins().brif(is_failure, recorded, &[], fatal, &[]);
        self.builder.switch_to_block(fatal);
        self.exit_fail();
        self.builder.switch_to_block(recorded);
        let at = self.iconst(pc as i64);
        let handler = self.loaded.program.functions[self.function]
            .handlers
            .iter()
            .position(|h| (h.start as usize..h.end as usize).contains(&pc));
        self.record_and_handle(at, handler);
        self.builder.switch_to_block(next);
    }

    /// A pending status at `at` (#1108's shared exit): a failure is recorded and goes to `handler` or out of this
    /// activation; a fatal status or a stop leaves at once.
    fn failure_exit(&mut self, status: Value, at: Value, handler: Option<usize>) {
        let is_failure = self.builder.ins().icmp_imm_s(IntCC::Equal, status, FAILED as i64);
        let recorded = self.builder.create_block();
        let fatal = self.builder.create_block();
        self.builder.set_cold_block(recorded);
        self.builder.set_cold_block(fatal);
        self.builder.ins().brif(is_failure, recorded, &[], fatal, &[]);
        self.builder.switch_to_block(fatal);
        self.exit_fail();
        self.builder.switch_to_block(recorded);
        self.record_and_handle(at, handler);
    }

    /// Record this activation of the failure at `at`, then go to `handler` (its index in the function's handlers)
    /// with the failure, or out of this activation.
    fn record_and_handle(&mut self, at: Value, handler: Option<usize>) {
        let ctx = self.ctx();
        let function = self.iconst(self.function as i64);
        // #1122 (design #1079 §6.4): an async body is keyed by its heap frame, which stays where it is while the
        // body suspends and resumes on another stack depth; its machine frame pointer does not, and a failure that
        // unwound through a suspended settle recorded the body twice.
        let mut frame = match self.frame {
            Some(frame) if self.inline.is_none() => self.builder.use_var(frame),
            // #1515: an activation that came from the interpreter keeps the name it had there.
            None if self.inline.is_none() && self.osr_registers.is_some() => {
                self.builder.ins().stack_load(types::I64, types::I64, self.osr_registers.expect("an OSR entry"), 0)
            }
            _ => self.builder.ins().get_frame_pointer(types::I64),
        };
        if let Some(inline) = &self.inline {
            // An inlined activation shares its caller's frame: frame pointers are 16-aligned, so `fp - depth` keys
            // it apart for the trace's once-per-activation rule (#926).
            let depth = inline.depth;
            frame = self.builder.ins().iadd_imm_s(frame, -i64::from(depth));
        }
        self.helper(|h| h.trace, &[ctx, function, at, frame]);
        let handler = handler.map(|index| self.loaded.program.functions[self.function].handlers[index].clone());
        match handler {
            Some(handler) => {
                let failure = self.builder.ins().load(
                    types::I64,
                    MEMORY,
                    ctx,
                    std::mem::offset_of!(Ctx, failure) as i32,
                );
                let ok = self.iconst(OK as i64);
                self.builder.ins().store(MEMORY, ok, ctx, Self::status_offset());
                // Edge moves read the old registers; the failure is written last.
                self.jump_then(&handler.target, handler.failure, failure);
            }
            None => {
                self.exit_fail();
            }
        }
    }

    /// One budget step (`budget`): below zero fuel calls `rt_poll`, and a
    /// stopped run returns from this activation like a fatal status.
    fn poll(&mut self) {
        let ctx = self.ctx();
        let cell = self.iconst(self.fuel);
        let fuel = self.builder.ins().load(types::I64, MEMORY, cell, 0);
        let left = self.builder.ins().iadd_imm_s(fuel, -1);
        self.builder.ins().store(MEMORY, left, cell, 0);
        let empty = self.builder.ins().icmp_imm_s(IntCC::SignedLessThan, left, 0);
        let slow = self.builder.create_block();
        let next = self.builder.create_block();
        self.builder.set_cold_block(slow);
        self.builder.ins().brif(empty, slow, &[], next, &[]);
        self.builder.switch_to_block(slow);
        self.helper(|h| h.poll, &[ctx]);
        self.return_unless_ok(next);
    }

    /// Continue at `next` when the status is OK, otherwise return 0.
    fn return_unless_ok(&mut self, next: Block) {
        let ctx = self.ctx();
        let status = self.builder.ins().load(types::I64, MEMORY, ctx, Self::status_offset());
        let stop = self.builder.create_block();
        self.builder.set_cold_block(stop);
        self.builder.ins().brif(status, stop, &[], next, &[]);
        self.builder.switch_to_block(stop);
        self.exit_fail();
        self.builder.switch_to_block(next);
    }

    /// A refused allocation (0 under a memory budget) returns.
    fn refused(&mut self, cell: Value) {
        if !self.refusable {
            return;
        }
        let next = self.builder.create_block();
        let stop = self.builder.create_block();
        self.builder.set_cold_block(stop);
        self.builder.ins().brif(cell, next, &[], stop, &[]);
        self.builder.switch_to_block(stop);
        self.exit_fail();
        self.builder.switch_to_block(next);
    }

    /// Leave this activation with `value`: return it, or, inlined, continue the caller with it (#926).
    fn exit_ok(&mut self, value: Value) {
        match self.inline {
            Some(inline) => {
                self.builder.ins().jump(inline.ok, &[value.into()]);
            }
            None => {
                self.builder.ins().return_(&[value]);
            }
        }
    }

    /// Leave this activation on a failure or a stop (the status says which): return 0, or, inlined, go to the
    /// caller's check after the call (#926).
    fn exit_fail(&mut self) {
        match self.inline {
            Some(inline) => {
                self.builder.ins().jump(inline.fail, &[]);
            }
            None => {
                // #1147: every failure and stop of this function leaves through one cold block.
                // The block that jumps here is filled first; callers switch to their next block after this. A
                // function with one exit keeps it in place.
                match self.fail_return {
                    None => {
                        let zero = self.iconst(0);
                        self.builder.ins().return_(&[zero]);
                        self.fail_return = Some(None);
                    }
                    Some(Some(exit)) => {
                        self.builder.ins().jump(exit, &[]);
                    }
                    Some(None) => {
                        let exit = self.builder.create_block();
                        self.builder.set_cold_block(exit);
                        self.hold(exit);
                        self.builder.ins().jump(exit, &[]);
                        self.builder.switch_to_block(exit);
                        let zero = self.iconst(0);
                        self.builder.ins().return_(&[zero]);
                        self.fail_return = Some(Some(exit));
                    }
                }
            }
        }
    }

    /// The (parameter, field) an accessor reads when a call of it is that load (#541); a field a stub may reach is not.
    fn field_load(&self, callee: &okkama_sparrow::Function) -> Option<(usize, u32)> {
        accessor(callee).filter(|&(param, field)| !self.plain && !self.stub_field(callee, param, field))
    }

    /// A call at `pc` of the synchronous Okkama function `function`: its field load (#541), its body (#926) or the call.
    fn static_call(&mut self, pc: usize, function: usize, args: &[okkama_sparrow::Register]) -> Result<Value, Error> {
        let callee = &self.loaded.program.functions[function];
        if let Some((param, field)) = self.field_load(callee) {
            // #541: a field accessor is its load. Its entry stays a
            // step, and it cannot fail, allocate or reach a safepoint,
            // so no failure, trace or root differs from the call. A
            // field a stub may reach is checked, so it can fail: that
            // accessor stays a call (#1076).
            if self.polled {
                self.poll();
            }
            let pointer = self.get(&args[param]);
            return Ok(self.builder.ins().load(types::I64, MEMORY, pointer, ((field + 1) * 8) as i32));
        }
        if self.inlinable(function, args.len()) {
            return self.inline_call(pc, function, args);
        }
        let values: Vec<Value> = args.iter().map(|arg| self.word(arg)).collect();
        Ok(self.call(pc, CallTarget::Static(function), &values))
    }

    /// Can the static call of `callee` with `args` arguments be inlined here (#927)? A small synchronous Okkama
    /// function without handlers, into a synchronous caller that keeps Cranelift's stack maps, one level deep.
    fn inlinable(&self, callee: usize, args: usize) -> bool {
        if self.no_inline || self.inline.is_some() || self.frame.is_some() || self.roots.is_some() {
            return false;
        }
        let source = &self.loaded.program.functions[callee];
        !source.is_async
            && source.native.is_none()
            && source.intrinsic.is_none()
            && source.handlers.is_empty()
            && source.params.len() == args
            && source.code.len() <= INLINE_CALLEE
            && self.inlined + source.code.len() <= INLINE_TOTAL
            && !source.code.iter().any(|instruction| matches!(instruction, I::Catch { .. }) || suspends(instruction))
            && !has_loop(source)
    }

    /// #1528: the implementers of a role's slot, as (object, function), when there are at most `ROLE_INLINES` and the
    /// code of each can be inlined at its call; otherwise none. A tiered run compiles hot functions only, so it inlines
    /// any of them; else only short methods of arithmetic and field reads, called in a loop: the cursors of the
    /// collections cost a start more than their calls return (06-collections +12%, the CLI fixture +5%).
    fn role_inlines(&mut self, pc: usize, role: okkama_sparrow::RoleRef, slot: u32, args: usize) -> Vec<(usize, usize)> {
        let tiered = self.jit.cold.tiered;
        if self.inline.is_some() || !(tiered || self.in_loop(pc)) {
            return Vec::new();
        }
        let mut found = Vec::new();
        let mut instructions = 0;
        for (object, declaration) in self.loaded.program.objects.iter().enumerate() {
            let Some(witness) = declaration.does.iter().find(|witness| witness.role == role) else { continue };
            let function = witness.slots[slot as usize].0 as usize;
            instructions += self.loaded.program.functions[function].code.len();
            if found.len() == ROLE_INLINES || !(tiered || short_leaf(&self.loaded.program.functions[function])) || !self.inlinable(function, args) || self.inlined + instructions > INLINE_TOTAL {
                return Vec::new();
            }
            found.push((object, function));
        }
        found
    }

    /// Is instruction `pc` of the compiled function between a back edge's target and the back edge?
    fn in_loop(&mut self, pc: usize) -> bool {
        let source = &self.loaded.program.functions[self.function];
        let loops = self.loops.get_or_insert_with(|| {
            let mut loops = Vec::new();
            for (from, instruction) in source.code.iter().enumerate() {
                instruction.visit(&mut |access| {
                    if let okkama_sparrow::Access::Target(target) = access
                        && target.pc as usize <= from
                    {
                        loops.push(target.pc as usize..=from);
                    }
                });
            }
            loops
        });
        loops.iter().any(|turn| turn.contains(&pc))
    }

    /// A role call with the methods of its `implementers` inlined, each behind a test of the receiver's object. Any
    /// other receiver (an object loaded after this code) is dispatched through the role's table; a small-int version
    /// restarts instead.
    fn role_call_inline(
        &mut self,
        pc: usize,
        implementers: &[(usize, usize)],
        table: i64,
        descriptor: Value,
        receiver: okkama_sparrow::Register,
        args: &[okkama_sparrow::Register],
    ) -> Result<Value, Error> {
        let merge = self.builder.create_block();
        self.builder.append_block_param(merge, types::I64);
        self.hold(merge);
        let registers: Vec<_> = std::iter::once(receiver).chain(args.iter().copied()).collect();
        for (index, &(object, function)) in implementers.iter().enumerate() {
            let (own, next) = (self.builder.create_block(), self.builder.create_block());
            let same = self.builder.ins().icmp_imm_u(IntCC::Equal, descriptor, object as i64);
            self.builder.ins().brif(same, own, &[], next, &[]);
            self.builder.switch_to_block(own);
            let result = self.inline_call(pc, function, &registers)?;
            self.builder.ins().jump(merge, &[result.into()]);
            self.builder.switch_to_block(next);
            if index + 1 == implementers.len() {
                self.builder.set_cold_block(next);
            }
        }
        if self.small.is_some() {
            let restart = self.restart();
            self.builder.ins().jump(restart, &[]);
            if self.seal_early {
                self.seal(merge);
            }
            self.builder.switch_to_block(merge);
            return Ok(self.builder.block_params(merge)[0]);
        }
        let offset = self.builder.ins().ishl_imm_u(descriptor, 3);
        let base = self.iconst(table);
        let entry = self.builder.ins().iadd(base, offset);
        let function = self.builder.ins().load(types::I64, MEMORY, entry, 0);
        let values: Vec<Value> = registers.iter().map(|register| self.word(register)).collect();
        let result = self.call(pc, CallTarget::Dynamic(function), &values);
        self.builder.ins().jump(merge, &[result.into()]);
        if self.seal_early {
            self.seal(merge);
        }
        self.builder.switch_to_block(merge);
        Ok(self.builder.block_params(merge)[0])
    }

    /// The body of `callee` in place of its call at `pc` (#926, #927); its result is as [`Self::raw_word`] gives it. Its entry is a step; its registers are
    /// variables of this function (with stack maps where traced); a failure inside it records the callee's frame
    /// and then the caller's at `pc`, as the call would.
    fn inline_call(&mut self, pc: usize, callee: usize, args: &[okkama_sparrow::Register]) -> Result<Value, Error> {
        self.dev_call(callee, false);
        okkama_devtrace::count!("jit", "calls inlined");
        let values: Vec<Value> = args.iter().map(|arg| self.raw_word(arg)).collect();
        let ok = self.builder.create_block();
        self.builder.append_block_param(ok, types::I64);
        let fail = self.builder.create_block();
        self.builder.set_cold_block(fail);
        self.hold(ok);
        self.hold(fail);
        let loaded = self.loaded;
        let source = &loaded.program.functions[callee];
        let info = &loaded.functions[callee];
        let saved_function = std::mem::replace(&mut self.function, callee);
        let saved_kinds = std::mem::replace(&mut self.kinds, &info.kinds);
        let saved_vars = std::mem::take(&mut self.vars);
        let saved_blocks = std::mem::take(&mut self.blocks);
        let saved_live = self.live.take();
        let saved_plan = std::mem::take(&mut self.seal_plan);
        self.inline = Some(Inline { ok, fail, depth: 1 });
        self.inlined += source.code.len();
        for (register, kind) in info.kinds.iter().enumerate() {
            let var = self.builder.declare_var(if *kind == Kind::Float { types::F64 } else { types::I64 });
            if self.traced(callee, register, *kind) {
                self.builder.declare_var_needs_stack_map(var);
            }
            let initial = if *kind == Kind::Float {
                self.builder.ins().f64const(f64::from_bits(word::UNBOUND_RAW))
            } else {
                self.iconst(0)
            };
            self.builder.def_var(var, initial);
            self.vars.push(var);
        }
        for (register, value) in source.params.iter().zip(values) {
            self.set_raw_word(register, value);
        }
        // A function entry is a step.
        if self.polled {
            self.poll();
        }
        let leaders = leaders(source);
        let facts = if self.small.is_some() { range_facts::facts(source, &leaders) } else { range_facts::Facts::default() };
        let saved_facts = std::mem::replace(&mut self.facts, facts);
        let saved_kept = std::mem::take(&mut self.kept);
        self.blocks = leaders.iter().map(|&leader| leader.then(|| self.builder.create_block())).collect();
        // A callee that is inlined has no loop, so no header to look up.
        self.seal_plan = self.plan_leaders(source, &leaders, &[]);
        let first = self.block(0);
        self.builder.ins().jump(first, &[]);
        let emitted = self.emit_code();
        self.function = saved_function;
        self.kinds = saved_kinds;
        self.vars = saved_vars;
        self.blocks = saved_blocks;
        self.live = saved_live;
        self.seal_plan = saved_plan;
        self.facts = saved_facts;
        self.kept = saved_kept;
        self.inline = None;
        self.pc = pc;
        emitted?;
        // #1182: the callee's exits, then `fail`; `ok` after the blocks of `fail`'s body, which jump to it.
        if self.seal_early {
            let exits: Vec<Block> =
                self.exits.iter().filter(|((_, inline, _, _), _)| *inline == Some(fail)).map(|(_, exit)| *exit).collect();
            for exit in exits {
                self.seal(exit);
            }
            self.seal(fail);
        }
        // A failure or a stop in the callee: the caller's check, as after the call; it always leaves.
        self.builder.switch_to_block(fail);
        let body = self.builder.func.dfg.num_blocks();
        // #1182: sealed early, `fail` shows whether anything in the callee reaches it. When nothing does, it stays
        // empty and out of the layout: its zero registers would otherwise meet the callee's results at `ok` and keep
        // a parameter there for every register live across the call.
        if !(self.seal_early && self.builder.is_unreachable() && seal::skip_dead_fail()) {
            self.check(pc);
            let zero = self.iconst(0);
            self.builder.ins().jump(ok, &[zero.into()]);
        }
        if self.seal_early {
            self.seal_since(None, body);
            self.seal(ok);
        }
        self.builder.switch_to_block(ok);
        Ok(self.builder.block_params(ok)[0])
    }

    /// The block of a leader instruction.
    fn block(&self, pc: usize) -> Block {
        self.blocks[pc].expect("a jump, handler or resume target starts a block")
    }

    /// #1527: the builder state `register` keeps: length, capacity, buffer.
    fn kept_state(&mut self, register: &okkama_sparrow::Register) -> Option<[Value; 3]> {
        let kept = self.kept.get(register.0 as usize).copied().flatten()?;
        Some([kept.length, kept.capacity, kept.buffer].map(|var| self.builder.use_var(var)))
    }

    /// Keep a builder's state with the register that now holds it.
    fn keep_state(&mut self, register: &okkama_sparrow::Register, state: Option<[Value; 3]>) {
        let (Some(kept), Some(state)) = (self.kept.get(register.0 as usize).copied().flatten(), state) else { return };
        for (var, value) in [kept.length, kept.capacity, kept.buffer].into_iter().zip(state) {
            self.builder.def_var(var, value);
        }
    }

    /// A builder's state as its cell has it.
    fn builder_state(&mut self, builder: Value) -> [Value; 3] {
        [heap::BUILDER_LENGTH, heap::BUILDER_CAPACITY, heap::BUILDER_BUFFER]
            .map(|offset| self.builder.ins().load(types::I64, MEMORY, builder, offset))
    }

    /// `builder.push` with the builder's state in machine registers: compare, store, count. A full buffer goes to the
    /// helper, which reads the length from the cell and leaves the new state there.
    fn push_kept(&mut self, dst: &okkama_sparrow::Register, builder: Value, value: Value, [length, capacity, buffer]: [Value; 3]) {
        let room = self.builder.ins().icmp(IntCC::UnsignedLessThan, length, capacity);
        let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
        let state: Vec<Value> = (0..3).map(|_| self.builder.append_block_param(done, types::I64)).collect();
        self.builder.set_cold_block(slow);
        self.builder.ins().brif(room, fast, &[], slow, &[]);
        self.builder.switch_to_block(fast);
        let offset = self.builder.ins().ishl_imm_u(length, 3);
        let slot = self.builder.ins().iadd(buffer, offset);
        self.builder.ins().store(MEMORY, value, slot, 8);
        let longer = self.builder.ins().iadd_imm_s(length, 1);
        self.builder.ins().jump(done, &[longer.into(), capacity.into(), buffer.into()]);
        self.builder.switch_to_block(slow);
        self.builder.ins().store(MEMORY, length, builder, heap::BUILDER_LENGTH);
        let ctx = self.ctx();
        self.helper(|h| h.builder_push, &[ctx, builder, value]).expect("result");
        let grown = self.builder_state(builder);
        self.builder.ins().jump(done, &grown.map(Into::into));
        self.builder.switch_to_block(done);
        self.set(dst, builder);
        self.keep_state(dst, Some([state[0], state[1], state[2]]));
    }

    /// The register `dst` holds a new builder: keep its state if the register does that.
    fn keep_new_builder(&mut self, dst: &okkama_sparrow::Register, builder: Value) {
        if self.kept.get(dst.0 as usize).is_some_and(Option::is_some) {
            let state = self.builder_state(builder);
            self.keep_state(dst, Some(state));
        }
    }

    fn jump(&mut self, target: &Target) {
        if self.polled && target.pc as usize <= self.pc {
            self.poll();
        }
        let values: Vec<_> = target.moves.iter().map(|(_, source)| (self.get(source), self.kept_state(source))).collect();
        for ((dst, _), (value, kept)) in target.moves.iter().zip(values) {
            self.set(dst, value);
            self.keep_state(dst, kept);
        }
        if self.repeat_test(target.pc as usize) {
            return;
        }
        let block = self.block(target.pc as usize);
        if self.refuse_sealed_leader(target.pc as usize, block) {
            return;
        }
        self.builder.ins().jump(block, &[]);
    }

    /// #1526: at the back edge of a small-int version's loop, emit the loop's test again instead of a jump to it, so
    /// that a turn takes one branch and not two. The test is the header's block when that is a few pure instructions
    /// and an int comparison's branch. True when it is emitted (the block is ended).
    fn repeat_test(&mut self, header: usize) -> bool {
        if self.small.is_none() || self.repeating || header > self.pc {
            return false;
        }
        let code = &self.loaded.program.functions[self.function].code;
        let Some(end) = repeated_test(code, |pc| self.blocks[pc].is_some(), header) else { return false };
        let latch = std::mem::replace(&mut self.pc, header);
        self.repeating = true;
        for pc in header..=end {
            self.pc = pc;
            self.instruction(pc).expect("a loop's test was emitted at its header");
        }
        self.repeating = false;
        self.pc = latch;
        true
    }

    /// Inline allocation of `words` words from the free list of their class.
    fn allocate(&mut self, words: usize) -> Value {
        if self.count_helpers {
            self.count_allocation(words);
        }
        let ctx = self.ctx();
        let Some(class) = Heap::class_of(words) else {
            let size = self.iconst(words as i64);
            let cell = self.helper(|h| h.allocate, &[ctx, size]).expect("result");
            self.refused(cell);
            return cell;
        };
        let head = self.heap.free_head(class) as i64;
        let head = self.iconst(head);
        let cell = self.builder.ins().load(types::I64, MEMORY, head, 0);
        let fast = self.builder.create_block();
        let slow = self.builder.create_block();
        self.builder.set_cold_block(slow);
        let done = self.builder.create_block();
        self.builder.append_block_param(done, types::I64);
        self.builder.ins().brif(cell, fast, &[], slow, &[]);
        self.builder.switch_to_block(fast);
        let next = self.builder.ins().load(types::I64, MEMORY, cell, 8);
        self.builder.ins().store(MEMORY, next, head, 0);
        self.builder.ins().jump(done, &[cell.into()]);
        self.builder.switch_to_block(slow);
        let size = self.iconst(words as i64);
        let fresh = self.helper(|h| h.allocate, &[ctx, size]).expect("result");
        self.refused(fresh);
        self.builder.ins().jump(done, &[fresh.into()]);
        self.builder.switch_to_block(done);
        self.builder.block_params(done)[0]
    }

    /// Count an allocation of `words` words at this instruction (`--stats`):
    /// the site is the function, the instruction and, for objects, the type.
    fn count_allocation(&mut self, words: usize) {
        let program = &self.loaded.program;
        let source = &program.functions[self.function];
        let instruction = &source.code[self.pc];
        let what = match instruction {
            I::ObjNew { object, .. } => format!("{} {}", instruction.mnemonic(), program.objects[object.0 as usize].name),
            _ => instruction.mnemonic().to_string(),
        };
        let label = format!("{}:{} {what}", source.symbol, self.pc);
        let counts = Box::new([0u64; 2]);
        let address = counts.as_ptr() as i64;
        self.jit.alloc_sites.push((label, counts));
        let address = self.iconst(address);
        for (offset, step) in [(0, 1), (8, words as i64 * 8)] {
            let value = self.builder.ins().load(types::I64, MEMORY, address, offset);
            let value = self.builder.ins().iadd_imm_s(value, step);
            self.builder.ins().store(MEMORY, value, address, offset);
        }
    }

    /// #1076: `value`, just read from field `field` of an object of `descriptor`, when a stub of `undef` may
    /// reach that field (`Loaded::may_hold_stub`): the stub of a `bool` field reads as `true`, the contract of
    /// the compiler's construction check, which reads its unbound `$pending` as "still pending" (#271); any
    /// other stub fails the program. A field no stub reaches stays a bare load. Returns the value read.
    fn bound_field(&mut self, pc: usize, descriptor: usize, field: u32, value: Value) -> Value {
        if !self.loaded.may_hold_stub(descriptor, field as usize) {
            return value;
        }
        okkama_devtrace::count!("jit", "stub-checked field reads");
        let program = &self.loaded.program;
        let declared = &program.objects[descriptor];
        let (name, ty) = &declared.fields[field as usize];
        let stub = crate::word::unbound(Kind::of(program, *ty).repr());
        let unbound = self.builder.ins().icmp_imm_s(IntCC::Equal, value, stub as i64);
        if matches!(program.ty(*ty), Some(Type::Bool)) {
            let yes = self.iconst(1);
            return self.builder.ins().select(unbound, yes, value);
        }
        let message = crate::texts::unbound_field(name, &declared.name);
        let bound = self.builder.create_block();
        let stubbed = self.builder.create_block();
        self.builder.set_cold_block(stubbed);
        self.builder.ins().brif(unbound, stubbed, &[], bound, &[]);
        self.builder.switch_to_block(stubbed);
        let ctx = self.ctx();
        let message = self.constant_text(&message);
        self.helper(|h| h.trap, &[ctx, message]);
        self.check(pc);
        self.builder.ins().jump(bound, &[]);
        self.builder.switch_to_block(bound);
        value
    }

    /// Is the field an accessor `callee` returns, of its parameter `param`, one a stub may reach (#1076)?
    fn stub_field(&self, callee: &okkama_sparrow::Function, param: usize, field: u32) -> bool {
        let ty = callee.registers[callee.params[param].0 as usize];
        matches!(self.loaded.program.ty(ty), Some(Type::Object(declared)) if self.loaded.may_hold_stub(declared.0 as usize, field as usize))
    }

    /// An engine text (a failure path's message), made once per runtime and rooted (#1222).
    fn constant_text(&mut self, text: &str) -> Value {
        let word = self.literals.engine_text(self.heap, self.constants, text);
        self.iconst(word as i64)
    }

    /// #1222: the string literal at `pc` of the function being emitted (the callee, inside an inline site): one word
    /// per runtime for every site that emits it.
    fn literal_text(&mut self, pc: usize, text: &str) -> Value {
        let word = self.literals.text(self.heap, self.constants, self.function, pc, text);
        self.iconst(word as i64)
    }

    /// Use a published ordinary entry only for a proven static target.
    /// Addresses are immutable until this runtime's JIT is dropped; publication
    /// follows finalization and stack-map installation in `compile`.
    fn ready_static(&self, function: usize, params: usize) -> Option<u64> {
        if self.late_bound || function == self.function {
            return None;
        }
        let source = self.loaded.program.functions.get(function)?;
        if source.is_async || source.native.is_some() || source.intrinsic.is_some() || source.params.len() != params {
            return None;
        }
        self.invocations.get(function).map(|entry| entry.code).filter(|&address| address != 0)
    }

    /// Resolve the code address; both paths use the same call, roots and check.
    fn call(&mut self, pc: usize, target: CallTarget, args: &[Value]) -> Value {
        let ctx = self.ctx();
        // #1527: a function's own code has no address yet, but the module can call it.
        if let CallTarget::Static(function) = target
            && let Some((_, id)) = self.own.filter(|&(own, _)| own == function)
        {
            self.call_sites[0] += 1;
            let own = self.jit.module.declare_func_in_func(id, self.builder.func);
            let mut values = vec![ctx];
            values.extend_from_slice(args);
            let call = self.builder.ins().call(own, &values);
            self.report_roots(call);
            let result = self.builder.inst_results(call)[0];
            self.check(pc);
            return result;
        }
        let address = match target {
            CallTarget::Static(function) => self.ready_static(function, args.len()),
            CallTarget::Dynamic(_) | CallTarget::Code(_) => None,
        };
        let kind = match target {
            CallTarget::Static(_) => usize::from(address.is_none()),
            CallTarget::Dynamic(_) | CallTarget::Code(_) => 2,
        };
        self.call_sites[kind] += 1;
        if let (CallTarget::Static(function), None) = (&target, address) {
            self.lazy.push(*function);
        }
        let code = if let Some(address) = address {
            self.iconst(address as i64)
        } else if let CallTarget::Code(code) = target {
            code
        } else {
            let function = match target {
                CallTarget::Static(function) => self.iconst(function as i64),
                CallTarget::Dynamic(function) => function,
                CallTarget::Code(_) => unreachable!("handled above"),
            };
            let base = self.iconst(self.invocations.as_ptr() as i64);
            let offset = self.builder.ins().imul_imm_u(function, std::mem::size_of::<runtime::Invocation>() as i64);
            let entry = self.builder.ins().iadd(base, offset);
            let code = self.builder.ins().load(types::I64, MEMORY, entry, std::mem::offset_of!(runtime::Invocation, code) as i32);
            if self.jit.cold.tiered {
                // A callee without code goes through the helper, which interprets or compiles it.
                let (direct, cold, merge) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.set_cold_block(cold);
                self.builder.append_block_param(merge, types::I64);
                self.builder.ins().brif(code, direct, &[], cold, &[]);
                self.builder.switch_to_block(direct);
                let signature = self.jit.signature(args.len());
                let signature = self.builder.import_signature(signature);
                let mut values = vec![ctx];
                values.extend_from_slice(args);
                let call = self.builder.ins().call_indirect(signature, code, &values);
                self.report_roots(call);
                let result = self.builder.inst_results(call)[0];
                self.builder.ins().jump(merge, &[result.into()]);
                self.builder.switch_to_block(cold);
                let slot = self.builder.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, args.len().max(1) as u32 * 8, 3));
                for (i, value) in args.iter().enumerate() {
                    self.builder.ins().stack_store(types::I64, *value, slot, (i * 8) as i32);
                }
                let address = self.builder.ins().stack_addr(types::I64, slot, 0);
                let count = self.iconst(args.len() as i64);
                let result = self.helper(|h| h.call_cold, &[ctx, function, address, count]).expect("result");
                self.builder.ins().jump(merge, &[result.into()]);
                self.builder.switch_to_block(merge);
                let result = self.builder.block_params(merge)[0];
                self.check(pc);
                return result;
            }
            let ready = self.builder.create_block();
            let compile = self.builder.create_block();
            self.builder.set_cold_block(compile);
            self.builder.append_block_param(ready, types::I64);
            self.builder.ins().brif(code, ready, &[code.into()], compile, &[]);
            self.builder.switch_to_block(compile);
            let compiled = self.helper(|h| h.compile, &[ctx, function]).expect("result");
            self.check(pc);
            self.builder.ins().jump(ready, &[compiled.into()]);
            self.builder.switch_to_block(ready);
            self.builder.block_params(ready)[0]
        };
        let signature = self.jit.signature(args.len());
        let signature = self.builder.import_signature(signature);
        let mut values = vec![ctx];
        values.extend_from_slice(args);
        let call = self.builder.ins().call_indirect(signature, code, &values);
        self.report_roots(call);
        let result = self.builder.inst_results(call)[0];
        self.check(pc);
        result
    }

    /// A closure call through the runtime's helper: it reads the captures, compiles the function if needed and
    /// makes an async one's cold Future.
    fn closure_call_slow(&mut self, pc: usize, callee: &okkama_sparrow::Register, args: &[okkama_sparrow::Register]) -> Value {
        let ctx = self.ctx();
        let closure = self.get(callee);
        let address = self.spill(args);
        let count = self.iconst(args.len() as i64);
        let result = self.helper(|h| h.call_closure, &[ctx, closure, address, count]).expect("result");
        self.check(pc);
        result
    }

    /// A closure call (#928): a synchronous function whose captures fill the first parameters is called
    /// directly, the captures read from the closure's fields, for up to `CLOSURE_DIRECT_CAPTURES` captures; the
    /// rest (async functions, more captures) goes through the helper. The function comes from the closure's
    /// header, and an uncompiled one is compiled on its first call, as any dynamic call.
    fn closure_call(&mut self, pc: usize, callee: &okkama_sparrow::Register, args: &[okkama_sparrow::Register]) -> Value {
        const CLOSURE_DIRECT_CAPTURES: usize = 2;
        let closure = self.get(callee);
        let words: Vec<Value> = args.iter().map(|arg| self.word(arg)).collect();
        let merge = self.builder.create_block();
        self.builder.append_block_param(merge, types::I64);
        // #1110: a closure with an entry is called straight through it, the closure last (code compiled for the
        // arguments alone ignores a trailing argument under the C calling conventions).
        let entry = self.builder.ins().load(types::I64, MEMORY, closure, heap::CLOSURE_ENTRY);
        let (direct, resolve) = (self.builder.create_block(), self.builder.create_block());
        self.builder.ins().brif(entry, direct, &[], resolve, &[]);
        self.builder.switch_to_block(direct);
        let mut values = words.clone();
        values.push(closure);
        let result = self.call(pc, CallTarget::Code(entry), &values);
        self.builder.ins().jump(merge, &[result.into()]);
        self.builder.switch_to_block(resolve);
        if self.jit.cold.tiered {
            // #1517: the helper interprets or compiles the function and gives the closure its entry.
            let result = self.closure_call_slow(pc, callee, args);
            self.builder.ins().jump(merge, &[result.into()]);
            self.builder.switch_to_block(merge);
            return self.builder.block_params(merge)[0];
        }
        let header = self.builder.ins().load(types::I64, MEMORY, closure, 0);
        let function = self.builder.ins().ushr_imm_u(header, 32);
        let base = self.iconst(self.invocations.as_ptr() as i64);
        let offset = self.builder.ins().imul_imm_u(function, std::mem::size_of::<runtime::Invocation>() as i64);
        let invocation = self.builder.ins().iadd(base, offset);
        // uload32/uload8 zero-extend into an i64 themselves.
        let params = self.builder.ins().uload32(MEMORY, invocation, std::mem::offset_of!(runtime::Invocation, params) as i32);
        let asynchronous = self.builder.ins().uload8(types::I64, MEMORY, invocation, std::mem::offset_of!(runtime::Invocation, is_async) as i32);
        for captured in 0..=CLOSURE_DIRECT_CAPTURES {
            let arity = self.builder.ins().icmp_imm_u(IntCC::Equal, params, (args.len() + captured) as i64);
            let sync = self.builder.ins().icmp_imm_u(IntCC::Equal, asynchronous, 0);
            let direct = self.builder.ins().band(arity, sync);
            let call = self.builder.create_block();
            let next = self.builder.create_block();
            self.builder.ins().brif(direct, call, &[], next, &[]);
            self.builder.switch_to_block(call);
            let mut values = Vec::with_capacity(captured + words.len());
            for index in 0..captured {
                values.push(self.builder.ins().load(types::I64, MEMORY, closure, heap::CLOSURE_CAPTURES + (index * 8) as i32));
            }
            if captured == 0 {
                // #1110: a synchronous function that takes the arguments alone is its own closure entry: once it is
                // compiled, record its code in the closure for the next call.
                let code = self.builder.ins().load(types::I64, MEMORY, invocation, std::mem::offset_of!(runtime::Invocation, code) as i32);
                self.builder.ins().store(MEMORY, code, closure, heap::CLOSURE_ENTRY);
            }
            values.extend_from_slice(&words);
            let result = self.call(pc, CallTarget::Dynamic(function), &values);
            self.builder.ins().jump(merge, &[result.into()]);
            self.builder.switch_to_block(next);
        }
        let result = self.closure_call_slow(pc, callee, args);
        self.builder.ins().jump(merge, &[result.into()]);
        self.builder.switch_to_block(merge);
        self.builder.block_params(merge)[0]
    }

    /// Words of `registers` in the function's spill area; returns its address.
    /// One area serves every helper call (its contents are read before the
    /// call returns), sized for the widest: a slot per call site made the
    /// machine frame grow with the number of calls (#25).
    fn spill(&mut self, registers: &[okkama_sparrow::Register]) -> Value {
        let size = u32::try_from(registers.len().max(1).saturating_mul(8)).unwrap_or(u32::MAX);
        let slot = match self.spill_area {
            Some(slot) => {
                let data = &mut self.builder.func.sized_stack_slots[slot];
                data.size = data.size.max(size);
                slot
            }
            None => {
                let slot = self.builder.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, size, 3));
                self.spill_area = Some(slot);
                slot
            }
        };
        for (i, register) in registers.iter().enumerate() {
            let value = self.word(register);
            self.builder.ins().stack_store(types::I64, value, slot, (i * 8) as i32);
        }
        self.builder.ins().stack_addr(types::I64, slot, 0)
    }

    fn register_type(&self, register: &okkama_sparrow::Register) -> Option<&Type> {
        let source = &self.loaded.program.functions[self.function];
        self.loaded.program.ty(source.registers[register.0 as usize])
    }

    /// Does a register of `function`, compiled or inlined here, need a stack map? #1113: a small-int version's ints are
    /// never pointers. #1526: nor do its references need one where no safepoint follows while one is used (a trap or a
    /// restart leaves with the arguments).
    fn traced(&self, function: usize, register: usize, kind: Kind) -> bool {
        kind.traced()
            && !self.loaded.functions[function].pointer_free[register]
            && (self.small.is_none() || self.small_safepoints && kind == Kind::Ref)
    }

    fn body(&mut self, count_entry: bool) -> Result<(), Error> {
        let program = &self.loaded.program;
        let source = &program.functions[self.function];
        let entry = self.builder.create_block();
        self.builder.append_block_params_for_function_params(entry);
        self.builder.switch_to_block(entry);
        self.ctx = Some(self.builder.block_params(entry)[0]);
        if count_entry {
            // A small-int restart is still the same source call.
            self.dev_call(self.function, matches!(self.entry, Entry::Closure(_)));
        }
        let explicit = self.root_live.is_some();
        let mut words = Vec::with_capacity(self.kinds.len());
        // #1182: the registers with frontend stack maps, the ones a loop header is looked up for.
        let mut mapped = Vec::with_capacity(self.kinds.len());
        let mut next = 0u32;
        for (register, kind) in self.kinds.iter().enumerate() {
            let var = self.builder.declare_var(if *kind == Kind::Float { types::F64 } else { types::I64 });
            let traced = self.traced(self.function, register, *kind);
            mapped.push(traced && !explicit);
            if traced && explicit {
                words.push(Some(next));
                next += 1;
            } else {
                if traced {
                    self.builder.declare_var_needs_stack_map(var);
                }
                words.push(None);
            }
            self.vars.push(var);
        }
        if explicit {
            let frame = source.is_async.then_some(next);
            let count = next + u32::from(frame.is_some());
            let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                StackSlotKind::ExplicitSlot,
                count.max(1) * 8,
                3,
            ));
            if source.is_async {
                // A resumption enters an instruction in the middle: no word
                // may keep what an earlier activation left.
                let zero = self.iconst(0);
                for word in 0..count {
                    self.builder.ins().stack_store(types::I64, zero, slot, (word * 8) as i32);
                }
            }
            self.roots = Some(Roots { slot, word: words, frame, reported: frame.into_iter().collect() });
        }
        // Registers start unbound; the verifier proves defined use.
        let resident = self.resident;
        for (register, kind) in self.kinds.iter().enumerate().filter(|_| !resident) {
            let value = if *kind == Kind::Float {
                self.builder.ins().f64const(f64::from_bits(word::UNBOUND_RAW))
            } else {
                self.iconst(0)
            };
            self.builder.def_var(self.vars[register], value);
        }
        if self.small_safepoints {
            let zero = self.iconst(0);
            self.kept = small::kept_builders(self.loaded, self.function)
                .into_iter()
                .map(|kept| {
                    kept.then(|| {
                        let [length, capacity, buffer] = std::array::from_fn(|_| {
                            let var = self.builder.declare_var(types::I64);
                            self.builder.def_var(var, zero);
                            var
                        });
                        KeptBuilder { length, capacity, buffer }
                    })
                })
                .collect();
        }
        if source.native.is_some() || source.intrinsic.is_some() {
            // A trampoline, for calls through the code table (roles, closures).
            let params = self.builder.block_params(entry)[1..].to_vec();
            let slot = self.builder.create_sized_stack_slot(StackSlotData::new(
                StackSlotKind::ExplicitSlot,
                (params.len().max(1) * 8) as u32,
                3,
            ));
            for (i, value) in params.iter().enumerate() {
                self.builder.ins().stack_store(types::I64, *value, slot, (i * 8) as i32);
            }
            let address = self.builder.ins().stack_addr(types::I64, slot, 0);
            let ctx = self.ctx();
            let index = self.iconst(self.function as i64);
            let count = self.iconst(params.len() as i64);
            let result = if source.native.is_some() {
                self.helper(|h| h.native, &[ctx, index, address, count])
            } else {
                self.helper(|h| h.intrinsic, &[ctx, index, address, count])
            }
            .expect("result");
            self.builder.ins().return_(&[result]);
            return Ok(());
        }
        if source.is_async {
            let frame = self.builder.declare_var(types::I64);
            let value = self.builder.block_params(entry)[1];
            match &self.roots {
                Some(Roots { slot, frame: Some(word), .. }) => {
                    let (slot, word) = (*slot, *word);
                    self.builder.ins().stack_store(types::I64, value, slot, (word * 8) as i32);
                }
                _ => self.builder.declare_var_needs_stack_map(frame),
            }
            self.builder.def_var(frame, value);
            self.frame = Some(frame);
        } else if let Entry::Osr(header) = self.entry {
            let regs = self.builder.block_params(entry)[1];
            let slot = self.builder.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, 8, 3));
            self.builder.ins().stack_store(types::I64, regs, slot, 0);
            self.osr_registers = Some(slot);
            for register in 0..self.kinds.len() {
                let value = self.builder.ins().load(types::I64, MEMORY, regs, register as i32 * 8);
                self.set_raw_word(&okkama_sparrow::Register(register as u32), value);
            }
            if self.small.is_some() {
                self.enter_small_loop(header, entry);
            }
            self.enter_constants()?;
        } else {
            let (captured, closure) = match self.entry {
                Entry::Closure(captured) => (captured, Some(self.builder.block_params(entry)[1 + source.params.len() - captured])),
                _ => (0, None),
            };
            for (i, register) in source.params.iter().enumerate() {
                // #1110: a closure entry reads its captures from the closure, the remaining parameters as arguments.
                let value = match closure {
                    Some(closure) if i < captured => {
                        self.builder.ins().load(types::I64, MEMORY, closure, heap::CLOSURE_CAPTURES + (i * 8) as i32)
                    }
                    _ => self.builder.block_params(entry)[i + 1 - captured],
                };
                self.set_raw_word(register, value);
            }
            if self.small.is_some() {
                // #1113: the general version takes the same arguments on a restart; a big int parameter restarts
                // at once.
                self.entry_args.push(EntryArg::Value(self.builder.block_params(entry)[0]));
                for (i, register) in source.params.iter().enumerate() {
                    let value = self.builder.block_params(entry)[i + 1];
                    let kept = if self.traced(self.function, register.0 as usize, self.kinds[register.0 as usize]) {
                        let var = self.builder.declare_var(types::I64);
                        self.builder.declare_var_needs_stack_map(var);
                        self.builder.def_var(var, value);
                        EntryArg::Kept(var)
                    } else {
                        EntryArg::Value(value)
                    };
                    self.entry_args.push(kept);
                }
                let mut words: Option<Value> = None;
                for register in &source.params {
                    if self.kinds[register.0 as usize] == Kind::Int {
                        let value = self.raw_word(register);
                        words = Some(match words {
                            Some(all) => self.builder.ins().band(all, value),
                            None => value,
                        });
                    }
                }
                if let Some(all) = words {
                    let small = self.builder.ins().band_imm_u(all, 1);
                    let next = self.builder.create_block();
                    let restart = self.leave();
                    self.builder.ins().brif(small, next, &[], restart, &[]);
                    self.builder.switch_to_block(next);
                    // Inside, ints are untagged.
                    for register in &source.params {
                        if self.kinds[register.0 as usize] == Kind::Int {
                            let word = self.raw_word(register);
                            let raw = self.builder.ins().sshr_imm_u(word, 1);
                            self.set(register, raw);
                        }
                    }
                }
                if self.counts_restarts {
                    self.leave_when_worn();
                }
            }
            // The prologue's calls find the parameters.
            if let Some(roots) = &mut self.roots {
                roots.reported = source.params.iter().filter_map(|register| roots.word[register.0 as usize]).collect();
            }
        }
        let leaders = leaders(source);
        if self.small.is_some() {
            self.facts = range_facts::facts(source, &leaders);
        }
        self.blocks = leaders.iter().map(|&leader| leader.then(|| self.builder.create_block())).collect();
        self.seal_plan = self.plan_leaders(source, &leaders, &mapped);
        // R2: stack exhaustion is a typed failure.
        let ctx = self.ctx();
        let sp = self.builder.ins().get_stack_pointer(types::I64);
        let limit = self.builder.ins().load(
            types::I64,
            MEMORY,
            ctx,
            std::mem::offset_of!(Ctx, stack_limit) as i32,
        );
        let low = self.builder.ins().icmp(IntCC::UnsignedLessThan, sp, limit);
        let overflow = self.builder.create_block();
        let start = if source.is_async {
            self.builder.create_block()
        } else {
            self.block(match self.entry {
                Entry::Osr(header) => header,
                _ => 0,
            })
        };
        // A function entry is a step; the back edge an OSR entry comes from was one already.
        let polled = self.polled && !matches!(self.entry, Entry::Osr(_));
        let entered = if polled { self.builder.create_block() } else { start };
        self.builder.ins().brif(low, overflow, &[], entered, &[]);
        if polled {
            self.builder.switch_to_block(entered);
            self.poll();
            self.builder.ins().jump(start, &[]);
        }
        if source.is_async {
            self.resume_dispatch(start);
        }
        self.builder.switch_to_block(overflow);
        self.helper(|h| h.stack_overflow, &[ctx]);
        self.exit_fail();
        // #1182: the prologue's blocks are complete.
        self.seal_since(None, 0);
        self.emit_code()?;
        if let Some(block) = self.counted_restart {
            self.builder.switch_to_block(block);
            let counter = self.restarts_address();
            let restarts = self.builder.ins().load(types::I64, MEMORY, counter, 0);
            let restarts = self.builder.ins().iadd_imm_s(restarts, 1);
            self.builder.ins().store(MEMORY, restarts, counter, 0);
            let leave = self.leave();
            self.builder.ins().jump(leave, &[]);
        }
        if let (Some(slot), Some(restart)) = (self.small, self.restart) {
            // #1113: the general version from the entry, with the entry's arguments; its result and status are
            // this call's (a failure there records its own frame, as this one would have).
            self.builder.switch_to_block(restart);
            let slot = self.iconst(slot as i64);
            let code = self.builder.ins().load(types::I64, MEMORY, slot, 0);
            let ready = self.builder.create_block();
            self.builder.append_block_param(ready, types::I64);
            let compile = self.builder.create_block();
            self.builder.set_cold_block(compile);
            self.builder.ins().brif(code, ready, &[code.into()], compile, &[]);
            self.builder.switch_to_block(compile);
            let ctx = self.ctx();
            let request = self.iconst(general_request(self.function, self.entry) as i64);
            let compiled = self.helper(|h| h.compile, &[ctx, request]).expect("result");
            let compiled_ok = self.builder.create_block();
            self.return_unless_ok(compiled_ok);
            self.builder.ins().jump(ready, &[compiled.into()]);
            self.builder.switch_to_block(ready);
            let code = self.builder.block_params(ready)[0];
            let signature = self.jit.signature(self.entry_args.len() - 1);
            let signature = self.builder.import_signature(signature);
            // #1519: the references an interpreted activation left stay alive up to here: the general code reads them.
            if let Entry::Osr(_) = self.entry {
                let regs = self.entry_regs();
                for (register, var) in std::mem::take(&mut self.left) {
                    let value = self.builder.use_var(var);
                    self.builder.ins().store(MEMORY, value, regs, register as i32 * 8);
                }
            }
            let args: Vec<Value> = std::mem::take(&mut self.entry_args)
                .into_iter()
                .map(|arg| match arg {
                    EntryArg::Value(value) => value,
                    EntryArg::Kept(var) => self.builder.use_var(var),
                })
                .collect();
            let call = self.builder.ins().call_indirect(signature, code, &args);
            let result = self.builder.inst_results(call)[0];
            self.builder.ins().return_(&[result]);
        }
        Ok(())
    }

    /// The value the `const` at `pc` gives its register.
    fn constant(&mut self, pc: usize, value: &Constant) -> Result<Value, Error> {
        Ok(match value {
            // #1113: the small-int version's ints are untagged (eligibility saw that it fits).
            Constant::Int(text) if self.small.is_some() => {
                let n: i64 = text.parse().map_err(|_| Error("invalid integer constant".into()))?;
                self.iconst(n)
            }
            Constant::Int(text) => {
                let n: num_bigint::BigInt = text.parse().map_err(|_| Error("invalid integer constant".into()))?;
                let word = self.literals.int(self.heap, self.constants, self.function, pc, n);
                self.iconst(word as i64)
            }
            Constant::Bool(b) => self.iconst(i64::from(*b)),
            Constant::Byte(b) => self.iconst(i64::from(*b)),
            Constant::Char(c) => self.iconst(i64::from(u32::from(*c))),
            Constant::Float(bits) => self.builder.ins().f64const(f64::from_bits(*bits)),
            Constant::Str(text) => self.literal_text(pc, text),
        })
    }

    /// #1519: a loop entered from the interpreter knows the constants set before it, as code compiled from the call
    /// does: a division by 7 is a multiplication, not a division by a register.
    fn enter_constants(&mut self) -> Result<(), Error> {
        let source = &self.loaded.program.functions[self.function];
        for (register, pc) in constant_registers(source) {
            let I::Const { value, .. } = &source.code[pc] else { continue };
            let value = self.constant(pc, value)?;
            self.set(&register, value);
        }
        Ok(())
    }

    /// The address of the registers an interpreted activation left.
    fn entry_regs(&mut self) -> Value {
        let slot = self.osr_registers.expect("a loop entry");
        self.builder.ins().stack_load(types::I64, types::I64, slot, 0)
    }

    /// #1519: enter a small-int version at loop `header` with the registers of an interpreted activation, loaded as
    /// words. Its live ints are untagged; with a big one among them the general code is entered instead. A restart
    /// begins again at `header` from the same registers, so what they hold stays as it was: the references are kept
    /// alive, and the builders, the only values changed in place, go on as copies.
    fn enter_small_loop(&mut self, header: usize, entry: Block) {
        let source = &self.loaded.program.functions[self.function];
        let live = small::live_at(source, header).expect("live sets of a small-int loop entry");
        let (ctx, regs) = (self.builder.block_params(entry)[0], self.builder.block_params(entry)[1]);
        self.entry_args = vec![EntryArg::Value(ctx), EntryArg::Value(regs)];
        let registers: Vec<okkama_sparrow::Register> = (0..self.kinds.len() as u32).map(okkama_sparrow::Register).collect();
        let mut words: Option<Value> = None;
        for register in &registers {
            let index = register.0 as usize;
            if live[index] && self.traced(self.function, index, self.kinds[index]) {
                let var = self.builder.declare_var(types::I64);
                self.builder.declare_var_needs_stack_map(var);
                let value = self.get(register);
                self.builder.def_var(var, value);
                self.left.push((index, var));
            }
            if live[index] && self.kinds[index] == Kind::Int {
                let value = self.raw_word(register);
                words = Some(match words {
                    Some(all) => self.builder.ins().band(all, value),
                    None => value,
                });
            }
        }
        if let Some(all) = words {
            let small = self.builder.ins().band_imm_u(all, 1);
            let next = self.builder.create_block();
            let leave = self.leave();
            self.builder.ins().brif(small, next, &[], leave, &[]);
            self.builder.switch_to_block(next);
        }
        self.leave_when_worn();
        for register in &registers {
            if self.kinds[register.0 as usize] == Kind::Int {
                let word = self.raw_word(register);
                let raw = self.builder.ins().sshr_imm_u(word, 1);
                self.set(register, raw);
            }
        }
        for register in registers.iter().filter(|register| live[register.0 as usize]) {
            if let Some(Type::Builder(_)) = self.register_type(register) {
                let builder = self.get(register);
                let copy = self.helper(|h| h.builder_copy, &[ctx, builder]).expect("result");
                self.check(header);
                self.set(register, copy);
                self.keep_new_builder(register, copy);
            }
        }
    }

    /// #1113: the small-int version's restart in the general version (cold, made once). #1527: in a function with a
    /// loop it is counted, since the work done so far is done again: after `RESTARTS` of them every call goes to the
    /// general version at once (`leave_when_worn`).
    fn restart(&mut self) -> Block {
        if !self.counts_restarts {
            return self.leave();
        }
        if let Some(block) = self.counted_restart {
            return block;
        }
        let block = self.builder.create_block();
        self.builder.set_cold_block(block);
        self.hold(block);
        self.counted_restart = Some(block);
        block
    }

    /// #1527: at the entry of a small-int version with a loop: has it restarted too often?
    fn leave_when_worn(&mut self) {
        let counter = self.restarts_address();
        let restarts = self.builder.ins().load(types::I64, MEMORY, counter, 0);
        let worn = self.builder.ins().icmp_imm_u(IntCC::UnsignedGreaterThanOrEqual, restarts, RESTARTS);
        let next = self.builder.create_block();
        let leave = self.leave();
        self.builder.ins().brif(worn, leave, &[], next, &[]);
        self.builder.switch_to_block(next);
    }

    /// The restart counter of this function's small-int version.
    fn restarts_address(&mut self) -> Value {
        let slot = self.small.expect("a small-int version");
        self.iconst(slot as i64 + std::mem::offset_of!(General, restarts) as i64)
    }

    /// The way from a small-int version into the general one, with the entry's arguments.
    fn leave(&mut self) -> Block {
        if let Some(block) = self.restart {
            return block;
        }
        let block = self.builder.create_block();
        self.builder.set_cold_block(block);
        self.hold(block);
        self.restart = Some(block);
        block
    }

    /// Emit the instructions of the current function (the compiled one, or an inlined callee).
    fn emit_code(&mut self) -> Result<(), Error> {
        let source = &self.loaded.program.functions[self.function];
        // Open: the previous instruction falls through into this one.
        let mut open = false;
        for pc in 0..source.code.len() {
            match self.blocks[pc] {
                Some(block) => {
                    if open {
                        self.builder.ins().jump(block, &[]);
                    }
                    self.seal_on_arrival(pc, block);
                    self.builder.switch_to_block(block);
                    self.touch_header(pc);
                }
                // Unreachable: nothing jumps here and nothing falls through.
                None if !open => {
                    let block = self.builder.create_block();
                    if self.seal_early {
                        self.seal(block);
                    }
                    self.builder.switch_to_block(block);
                }
                None => {}
            }
            self.pc = pc;
            self.enter_roots(pc);
            let before = self.builder.func.dfg.num_blocks();
            let start = self.builder.current_block();
            if self.seal_early {
                self.seals.starts.push((self.builder.func.dfg.num_insts() as u32, self.function, pc));
            }
            open = !self.instruction(pc)?;
            if let Some(refused) = self.seal_refused.take() {
                return Err(Error(refused));
            }
            self.seal_instruction(pc, start, before);
            if let Some(live) = &self.live {
                let blocks = self.builder.func.dfg.num_blocks() - before + usize::from(self.blocks[pc].is_some());
                self.cost = self.cost.saturating_add(u64::from(live[pc]) * blocks as u64);
                if self.cost > self.cost_limit {
                    return Err(Error(format!(
                        "{}: compiling it would take more than {} (registers live across its blocks, at instruction {pc}); \
                         keep fewer values alive at once or split the function",
                        source.symbol,
                        compile_limit_text(self.cost_limit * BYTES_PER_LIVE_BLOCK)
                    )));
                }
            }
        }
        if open {
            return Err(Error(format!("{}: falls off the end", source.symbol)));
        }
        Ok(())
    }

    /// Entry of an async body: start with the parameters from the frame, or
    /// re-enter a suspended `await` with every register reloaded.
    fn resume_dispatch(&mut self, dispatch: Block) {
        let source = &self.loaded.program.functions[self.function];
        self.builder.switch_to_block(dispatch);
        let frame = self.builder.use_var(self.frame.expect("frame"));
        let resume = self.builder.ins().load(types::I64, MEMORY, frame, crate::tasks::RESUME as i32);
        let start = self.builder.create_block();
        let mut switch = cranelift_frontend::Switch::new();
        let mut reloads = Vec::new();
        for (pc, instruction) in source.code.iter().enumerate() {
            if suspends(instruction) {
                let block = self.builder.create_block();
                switch.set_entry(pc as u128 + 1, block);
                reloads.push((pc, block));
            }
        }
        switch.emit(self.builder, resume, start);
        self.builder.switch_to_block(start);
        let resident = self.resident;
        for register in source.params.iter().filter(|_| !resident) {
            let value = self.frame_register(register.0 as usize);
            self.set_word(register, value);
        }
        let first = self.block(0);
        self.builder.ins().jump(first, &[]);
        for (pc, block) in reloads {
            self.builder.switch_to_block(block);
            for register in (0..self.kinds.len()).filter(|_| !resident) {
                let value = self.frame_register(register);
                self.set_word(&okkama_sparrow::Register(register as u32), value);
            }
            let resumed = self.block(pc);
            self.builder.ins().jump(resumed, &[]);
        }
    }

    fn frame_register(&mut self, register: usize) -> Value {
        let frame = self.builder.use_var(self.frame.expect("frame"));
        let offset = crate::tasks::REGISTERS as i32 + register as i32 * 8;
        self.builder.ins().load(types::I64, MEMORY, frame, offset)
    }

    /// Emit one instruction; true when it ends its block.
    /// After an await-like helper: continue when ready (its value, if any, in
    /// `scratch`), or save every register and return pending; the resumed
    /// frame re-enters the instruction at `pc`.
    fn suspend_unless_ready(&mut self, pc: usize, outcome: Value, dst: Option<okkama_sparrow::Dst>) {
        let ctx = self.ctx();
        let suspend = self.builder.create_block();
        let ready = self.builder.create_block();
        let pending = self.builder.ins().icmp_imm_u(IntCC::Equal, outcome, crate::tasks::AWAIT_PENDING as i64);
        self.builder.ins().brif(pending, suspend, &[], ready, &[]);
        // Save the live continuation and re-enter this await when resumed.
        // Dead machine registers may already point to reclaimed cells. They
        // must never be published back into a precisely traced heap frame.
        self.builder.switch_to_block(suspend);
        let frame = self.builder.use_var(self.frame.expect("frame"));
        let resident = self.resident;
        for register in (0..self.kinds.len()).filter(|_| !resident) {
            let live = self.frame_live.as_ref().is_none_or(|sets|
                sets[pc].get(register / 64).is_some_and(|word| word >> (register % 64) & 1 != 0));
            let value = if live { self.word(&okkama_sparrow::Register(register as u32)) } else { self.iconst(0) };
            let offset = crate::tasks::REGISTERS as i32 + register as i32 * 8;
            self.builder.ins().store(MEMORY, value, frame, offset);
        }
        let resume = self.iconst(pc as i64 + 1);
        self.builder.ins().store(MEMORY, resume, frame, crate::tasks::RESUME as i32);
        let one = self.iconst(1);
        self.builder.ins().return_(&[one]);
        self.builder.switch_to_block(ready);
        if let Some(dst) = dst {
            let value = self.builder.ins().load(
                types::I64,
                MEMORY,
                ctx,
                std::mem::offset_of!(Ctx, scratch) as i32,
            );
            self.set_word(&dst.0, value);
        }
    }

    fn instruction(&mut self, pc: usize) -> Result<bool, Error> {
        let program = &self.loaded.program;
        let source = &program.functions[self.function];
        let instruction = &source.code[pc];
        let ctx = self.ctx();
        let unsupported = || {
            Error(format!(
                "{}:{pc}: {} is not supported by sparrow-core yet",
                source.symbol,
                instruction.mnemonic()
            ))
        };
        if self.plain && generic(instruction) {
            self.generic_instruction(pc, instruction);
            return Ok(false);
        }
        match instruction {
            I::Const { dst, value } => {
                let value = self.constant(pc, value)?;
                self.set(&dst.0, value);
            }
            I::Move { dst, source } => {
                let value = self.get(source);
                let kept = self.kept_state(source);
                self.set(&dst.0, value);
                self.keep_state(&dst.0, kept);
            }
            I::IntAdd { dst, left, right }
            | I::IntSub { dst, left, right }
            | I::IntMul { dst, left, right }
            | I::IntMod { dst, left, right }
                if self.small.is_some() =>
            {
                // #1113: the small-int version's ints are untagged machine words in −2^62..2^62−1; a result
                // outside it, a divisor 0 or −1, restarts the call in the general version.
                let (l, r) = (self.get(left), self.get(right));
                let restart = self.restart();
                let proven = self.facts.stays_small(pc);
                let value = match instruction {
                    I::IntAdd { .. } => self.builder.ins().iadd(l, r),
                    I::IntSub { .. } => self.builder.ins().isub(l, r),
                    I::IntMul { .. } => {
                        let (product, overflow) = self.builder.ins().smul_overflow(l, r);
                        let next = self.builder.create_block();
                        self.builder.ins().brif(overflow, restart, &[], next, &[]);
                        self.builder.switch_to_block(next);
                        product
                    }
                    _ => {
                        let shifted = self.builder.ins().iadd_imm_s(r, 1);
                        let special = self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThanOrEqual, shifted, 1);
                        let next = self.builder.create_block();
                        self.builder.ins().brif(special, restart, &[], next, &[]);
                        self.builder.switch_to_block(next);
                        self.builder.ins().srem(l, r)
                    }
                };
                if !proven && !matches!(instruction, I::IntMod { .. }) {
                    // In range when dropping the top bit keeps the value. (#1525: `value ^ value << 1 < 0` is as many
                    // instructions and 40% slower in a bare loop on Apple M2.)
                    let doubled = self.builder.ins().ishl_imm_u(value, 1);
                    let back = self.builder.ins().sshr_imm_u(doubled, 1);
                    let outside = self.builder.ins().icmp(IntCC::NotEqual, back, value);
                    let next = self.builder.create_block();
                    self.builder.ins().brif(outside, restart, &[], next, &[]);
                    self.builder.switch_to_block(next);
                }
                self.set(&dst.0, value);
            }
            I::IntAdd { dst, left, right }
            | I::IntSub { dst, left, right }
            | I::IntMul { dst, left, right }
            | I::IntMod { dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let both = self.builder.ins().band(l, r);
                let small = self.builder.ins().band_imm_u(both, 1);
                let fast = self.builder.create_block();
                let slow = self.builder.create_block();
                self.builder.set_cold_block(slow);
                let done = self.builder.create_block();
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let op = match instruction {
                    I::IntAdd { .. } => runtime::INT_ADD,
                    I::IntSub { .. } => runtime::INT_SUB,
                    I::IntMul { .. } => runtime::INT_MUL,
                    _ => runtime::INT_MOD,
                };
                if op == runtime::INT_MOD {
                    // Divisors 0 and -1 go to the exact path.
                    let divisor = self.builder.ins().sshr_imm_u(r, 1);
                    let shifted = self.builder.ins().iadd_imm_s(divisor, 1);
                    let special = self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThanOrEqual, shifted, 1);
                    let commit = self.builder.create_block();
                    self.builder.ins().brif(special, slow, &[], commit, &[]);
                    self.builder.switch_to_block(commit);
                    let dividend = self.builder.ins().sshr_imm_u(l, 1);
                    let remainder = self.builder.ins().srem(dividend, divisor);
                    let doubled = self.builder.ins().ishl_imm_u(remainder, 1);
                    let tagged = self.builder.ins().bor_imm_u(doubled, 1);
                    self.builder.ins().jump(done, &[tagged.into()]);
                } else {
                    let even = self.builder.ins().iadd_imm_s(r, -1);
                    let (value, overflow) = match op {
                        runtime::INT_ADD => self.builder.ins().sadd_overflow(l, even),
                        runtime::INT_SUB => self.builder.ins().ssub_overflow(l, even),
                        _ => {
                            let half = self.builder.ins().sshr_imm_u(l, 1);
                            let (product, overflow) = self.builder.ins().smul_overflow(half, even);
                            (self.builder.ins().bor_imm_u(product, 1), overflow)
                        }
                    };
                    let commit = self.builder.create_block();
                    self.builder.ins().brif(overflow, slow, &[], commit, &[]);
                    self.builder.switch_to_block(commit);
                    self.builder.ins().jump(done, &[value.into()]);
                }
                self.builder.switch_to_block(slow);
                let fails = op == runtime::INT_MOD || self.refusable || self.polled;
                let op = self.iconst(op as i64);
                let result = self.helper(|h| h.int, &[ctx, op, l, r]).expect("result");
                // #1147 (A4): add, subtract and multiply fail only by a memory budget or a stop.
                if fails {
                    self.check(pc);
                }
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::IntCmp { op, dst, left, right } if self.small.is_some() => {
                // #1113: untagged small ints order as machine words.
                let (l, r) = (self.get(left), self.get(right));
                let flag = self.builder.ins().icmp(int_condition(*op), l, r);
                let flag = self.builder.ins().uextend(types::I64, flag);
                self.set(&dst.0, flag);
            }
            I::IntCmp { op, dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let both = self.builder.ins().band(l, r);
                let small = self.builder.ins().band_imm_u(both, 1);
                let fast = self.builder.create_block();
                let slow = self.builder.create_block();
                self.builder.set_cold_block(slow);
                let done = self.builder.create_block();
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                let condition = int_condition(*op);
                self.builder.switch_to_block(fast);
                let flag = self.builder.ins().icmp(condition, l, r);
                let flag = self.builder.ins().uextend(types::I64, flag);
                self.builder.ins().jump(done, &[flag.into()]);
                self.builder.switch_to_block(slow);
                let order = self.helper(|h| h.int_order, &[ctx, l, r]).expect("result");
                let flag = self.builder.ins().icmp_imm_s(condition, order, 0);
                let flag = self.builder.ins().uextend(types::I64, flag);
                self.builder.ins().jump(done, &[flag.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::BoolNot { dst, operand } => {
                let value = self.get(operand);
                let value = self.builder.ins().bxor_imm_u(value, 1);
                self.set(&dst.0, value);
            }
            I::BoolCmp { op, dst, left, right }
            | I::ByteCmp { op, dst, left, right }
            | I::CharCmp { op, dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let flag = self.builder.ins().icmp(int_condition(*op), l, r);
                let flag = self.builder.ins().uextend(types::I64, flag);
                self.set(&dst.0, flag);
            }
            I::FloatAdd { dst, left, right }
            | I::FloatSub { dst, left, right }
            | I::FloatMul { dst, left, right }
            | I::FloatDiv { dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let (value, op) = match instruction {
                    I::FloatAdd { .. } => (self.builder.ins().fadd(l, r), crate::scalar::FLOAT_ADD),
                    I::FloatSub { .. } => (self.builder.ins().fsub(l, r), crate::scalar::FLOAT_SUB),
                    I::FloatMul { .. } => (self.builder.ins().fmul(l, r), crate::scalar::FLOAT_MUL),
                    _ => (self.builder.ins().fdiv(l, r), crate::scalar::FLOAT_DIV),
                };
                // #1184: in a group, the group's one test after its last operation stands for this check.
                if self.float_grouped(pc, op, l, r, value) {
                    self.set(&dst.0, value);
                    return Ok(false);
                }
                // #1105: `x - x` is 0 for a finite x and NaN for an infinity or NaN, so one subtraction and an
                // ordered self-comparison check finiteness (no `fabs`, no constant load). `Ordered` is one
                // condition on x86-64, where `Equal` is two (Z and NP).
                let difference = self.builder.ins().fsub(value, value);
                let finite = self.builder.ins().fcmp(FloatCC::Ordered, difference, difference);
                let slow = self.builder.create_block();
                let done = self.builder.create_block();
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(finite, done, &[], slow, &[]);
                // The operands are finite floats, so a non-finite result of + - * / always fails
                // (`scalar::float_binary`): the slow path never comes back, and `done` has the fast path as its only
                // predecessor, so the result stays in a float register.
                self.builder.switch_to_block(slow);
                let op = self.iconst(op as i64);
                let lw = self.builder.ins().bitcast(types::I64, MemFlagsData::new(), l);
                let rw = self.builder.ins().bitcast(types::I64, MemFlagsData::new(), r);
                self.helper(|h| h.float, &[ctx, op, lw, rw]).expect("result");
                self.check(pc);
                self.builder.ins().trap(TrapCode::unwrap_user(FLOAT_SLOW_PATH_RETURNED));
                self.builder.switch_to_block(done);
                self.set(&dst.0, value);
            }
            I::FloatNeg { dst, operand } | I::FloatAbs { dst, operand } => {
                let operand = self.get(operand);
                let neg = matches!(instruction, I::FloatNeg { .. });
                let value = if neg { self.builder.ins().fneg(operand) } else { self.builder.ins().fabs(operand) };
                self.float_carried(pc, neg, operand, value);
                self.set(&dst.0, value);
            }
            I::FloatCmp { op, dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let condition = match op {
                    Cmp::Eq => FloatCC::Equal,
                    Cmp::Ne => FloatCC::NotEqual,
                    Cmp::Lt => FloatCC::LessThan,
                    Cmp::Le => FloatCC::LessThanOrEqual,
                    Cmp::Gt => FloatCC::GreaterThan,
                    Cmp::Ge => FloatCC::GreaterThanOrEqual,
                };
                let flag = self.builder.ins().fcmp(condition, l, r);
                let flag = self.builder.ins().uextend(types::I64, flag);
                self.set(&dst.0, flag);
            }
            I::StrConcat { dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let text = self.helper(|h| h.concat, &[ctx, l, r]).expect("result");
                self.check(pc);
                self.set(&dst.0, text);
            }
            I::StrConcatN { dst, parts } => {
                let address = self.spill(parts);
                let count = self.iconst(parts.len() as i64);
                let text = self.helper(|h| h.concat_n, &[ctx, address, count]).expect("result");
                self.check(pc);
                self.set(&dst.0, text);
            }
            I::ArrayNew { dst, elements } => {
                let repr = match self.register_type(&dst.0) {
                    Some(Type::Array(element)) if Kind::of(program, *element) == Kind::Byte => runtime::ARRAY_BYTES,
                    Some(Type::Array(element)) => Kind::of(program, *element).repr() as u64,
                    _ => return Err(unsupported()),
                };
                if elements.is_empty() {
                    // #1168: one shared empty array per representation, a constant of the code.
                    let shared = self.heap.empty_array(repr);
                    let shared = self.iconst(shared as i64);
                    self.set(&dst.0, shared);
                    return Ok(false);
                }
                if elements.len() <= INLINE_ARRAY_LITERAL {
                    let array = self.array_literal(repr, elements);
                    self.set(&dst.0, array);
                    return Ok(false);
                }
                let address = self.spill(elements);
                let repr = self.iconst(repr as i64);
                let count = self.iconst(elements.len() as i64);
                let array = self.helper(|h| h.array, &[ctx, repr, address, count]).expect("result");
                self.set(&dst.0, array);
            }
            I::MapNew { dst, entries } if entries.is_empty() && !self.plain => {
                // #1168: one shared empty map per key and value representation, a constant of the code.
                let (key, value) = match self.register_type(&dst.0) {
                    Some(Type::Map(key, value)) => (Kind::of(program, *key).repr(), Kind::of(program, *value).repr()),
                    _ => return Err(unsupported()),
                };
                let shared = self.heap.empty_map(key, value);
                let shared = self.iconst(shared as i64);
                self.set(&dst.0, shared);
            }
            I::ArrayLen { dst, array } => {
                let array = self.get(array);
                let flags = if self.small.is_some() { ARRAY_HEADER } else { MEMORY };
                let header = self.builder.ins().load(types::I64, flags, array, 0);
                let length = self.builder.ins().ushr_imm_u(header, 32);
                if self.small.is_some() {
                    self.set(&dst.0, length);
                    return Ok(false);
                }
                let doubled = self.builder.ins().ishl_imm_u(length, 1);
                let tagged = self.builder.ins().bor_imm_u(doubled, 1);
                self.set(&dst.0, tagged);
            }
            I::ArrayGet { dst, array, index } if self.small.is_some() => {
                let array_register = *array;
                let (array, position) = (self.get(array), self.get(index));
                let header = self.builder.ins().load(types::I64, ARRAY_HEADER, array, 0);
                if !self.facts.stays_inside(pc) {
                    let length = self.builder.ins().ushr_imm_u(header, 32);
                    let inside = self.builder.ins().icmp(IntCC::UnsignedLessThan, position, length);
                    let load = self.builder.create_block();
                    let outside = self.builder.create_block();
                    self.builder.set_cold_block(outside);
                    self.builder.ins().brif(inside, load, &[], outside, &[]);
                    self.builder.switch_to_block(outside);
                    let doubled = self.builder.ins().ishl_imm_u(position, 1);
                    let tagged = self.builder.ins().bor_imm_u(doubled, 1);
                    self.helper(|h| h.index_trap, &[ctx, tagged, length]);
                    self.check(pc);
                    self.exit_fail();
                    self.builder.switch_to_block(load);
                }
                let value = self.element(array, header, position, self.bytes_array(array_register));
                self.set_word(&dst.0, value);
            }
            I::ArrayGet { dst, array, index } => {
                let array_register = *array;
                let (array, index) = (self.get(array), self.get(index));
                let header = self.builder.ins().load(types::I64, MEMORY, array, 0);
                let length = self.builder.ins().ushr_imm_u(header, 32);
                let small = self.builder.ins().band_imm_u(index, 1);
                let position = self.builder.ins().sshr_imm_u(index, 1);
                // Unsigned compare also rejects negative positions.
                let inside = self.builder.ins().icmp(IntCC::UnsignedLessThan, position, length);
                let inside = self.builder.ins().uextend(types::I64, inside);
                let valid = self.builder.ins().band(small, inside);
                let load = self.builder.create_block();
                let outside = self.builder.create_block();
                self.builder.set_cold_block(outside);
                self.builder.ins().brif(valid, load, &[], outside, &[]);
                self.builder.switch_to_block(outside);
                self.helper(|h| h.index_trap, &[ctx, index, length]);
                self.check(pc);
                self.builder.ins().jump(load, &[]);
                self.builder.switch_to_block(load);
                let value = self.element(array, header, position, self.bytes_array(array_register));
                self.set_word(&dst.0, value);
            }
            // #1168: a fieldless value of a shareable type is its one shared instance, a constant of the code.
            I::ObjNew { dst, object, fields } if fields.is_empty() && self.heap.shared_object(object.0).is_some() => {
                let shared = self.heap.shared_object(object.0).expect("shareable");
                let shared = self.iconst(shared as i64);
                self.set(&dst.0, shared);
            }
            I::ObjNew { dst, object, fields } => {
                let pointer = {
                    let words = self.object_words(object.0 as usize, fields.len());
                    let pointer = self.allocate(words);
                    let header = self.iconst(heap::header(heap::OBJECT, Repr::Raw, object.0) as i64);
                    self.builder.ins().store(MEMORY, header, pointer, 0);
                    pointer
                };
                for (i, field) in fields.iter().enumerate() {
                    let value = self.word(field);
                    self.builder.ins().store(MEMORY, value, pointer, ((i + 1) * 8) as i32);
                }
                self.set(&dst.0, pointer);
                self.created(object.0 as usize, pointer);
            }
            I::ObjGet { dst, object, field } => {
                let pointer = self.get(object);
                let mut value = self.builder.ins().load(types::I64, MEMORY, pointer, ((*field + 1) * 8) as i32);
                if let Some(Type::Object(declared)) = self.register_type(object) {
                    let declared = declared.0 as usize;
                    value = self.bound_field(pc, declared, *field, value);
                }
                self.set_word(&dst.0, value);
            }
            I::ObjInit { object, field, value } => {
                let pointer = self.get(object);
                let value = self.word(value);
                self.builder.ins().store(MEMORY, value, pointer, ((*field + 1) * 8) as i32);
            }
            I::ObjNext { dst, object, updates } => {
                let declared = match self.register_type(object) {
                    Some(Type::Object(o) | Type::Successor(o)) => o.0 as usize,
                    _ => return Err(unsupported()),
                };
                let pointer = {
                    let count = program.objects[declared].fields.len();
                    let pointer = self.allocate(self.object_words(declared, count));
                    let source_object = self.get(object);
                    for word_index in 0..=count {
                        let value = match updates.iter().find(|(f, _)| *f as usize + 1 == word_index) {
                            Some((_, register)) => self.word(register),
                            None => self.builder.ins().load(types::I64, MEMORY, source_object, (word_index * 8) as i32),
                        };
                        self.builder.ins().store(MEMORY, value, pointer, (word_index * 8) as i32);
                    }
                    pointer
                };
                self.set(&dst.0, pointer);
                self.created(declared, pointer);
            }
            I::RoleWrap { dst, source: value, .. } => {
                let value = self.get(value);
                self.set(&dst.0, value);
            }
            // Вариант (#290): значение — объект своего случая, только с полями
            // payload. Случаи идут подряд (это проверяет загрузка), поэтому
            // номер случая — разность дескрипторов.
            I::VariantNew { dst, variant, case, fields } => {
                let object = program.variants[variant.0 as usize].cases[*case as usize].1;
                if fields.is_empty()
                    && let Some(shared) = self.heap.shared_object(object.0)
                {
                    let shared = self.iconst(shared as i64);
                    self.set(&dst.0, shared);
                    return Ok(false);
                }
                let pointer = {
                    let words = self.object_words(object.0 as usize, fields.len());
                    let pointer = self.allocate(words);
                    let header = self.iconst(heap::header(heap::OBJECT, Repr::Raw, object.0) as i64);
                    self.builder.ins().store(MEMORY, header, pointer, 0);
                    pointer
                };
                for (i, field) in fields.iter().enumerate() {
                    let value = self.word(field);
                    self.builder.ins().store(MEMORY, value, pointer, ((i + 1) * 8) as i32);
                }
                self.set(&dst.0, pointer);
                self.created(object.0 as usize, pointer);
            }
            I::VariantTag { dst, value } => {
                let first = match self.register_type(value) {
                    Some(Type::Variant(v)) => program.variants[v.0 as usize].cases[0].1.0,
                    _ => return Err(unsupported()),
                };
                let pointer = self.get(value);
                let header = self.builder.ins().load(types::I64, MEMORY, pointer, 0);
                let descriptor = self.builder.ins().ushr_imm_u(header, 32);
                let tag = self.builder.ins().iadd_imm_s(descriptor, -i64::from(first));
                let doubled = self.builder.ins().ishl_imm_u(tag, 1);
                let tagged = self.builder.ins().bor_imm_u(doubled, 1);
                self.set(&dst.0, tagged);
            }
            I::VariantGet { dst, value, case, field } => {
                let object = match self.register_type(value) {
                    Some(Type::Variant(v)) => program.variants[v.0 as usize].cases[*case as usize].1.0,
                    _ => return Err(unsupported()),
                };
                let pointer = self.get(value);
                let header = self.builder.ins().load(types::I64, MEMORY, pointer, 0);
                let descriptor = self.builder.ins().ushr_imm_u(header, 32);
                let active = self.builder.ins().icmp_imm_s(IntCC::Equal, descriptor, i64::from(object));
                let load = self.builder.create_block();
                let inactive = self.builder.create_block();
                self.builder.ins().brif(active, load, &[], inactive, &[]);
                self.builder.switch_to_block(inactive);
                let message = self.constant_text(crate::texts::INACTIVE_CASE);
                self.helper(|h| h.trap, &[ctx, message]);
                self.check(pc);
                self.builder.ins().jump(load, &[]);
                self.builder.switch_to_block(load);
                let value = self.builder.ins().load(types::I64, MEMORY, pointer, ((*field + 1) * 8) as i32);
                let value = self.bound_field(pc, object as usize, *field, value);
                self.set_word(&dst.0, value);
            }
            I::VariantOf { dst, source, .. } => {
                let value = self.get(source);
                self.set(&dst.0, value);
            }
            I::CallRole { dst, receiver, role, slot, args } => {
                let objects = program.objects.len().max(self.jit.cold.object_capacity);
                let table = self.jit.dispatch.entry((role.0, *slot)).or_insert_with(|| dispatch_table(program, role.0, *slot, objects));
                debug_assert_eq!(table.len(), objects);
                let table = table.as_ptr() as i64;
                let object = self.get(receiver);
                let header = self.builder.ins().load(types::I64, MEMORY, object, 0);
                let descriptor = self.builder.ins().ushr_imm_u(header, 32);
                let implementers = if self.small.is_some() {
                    small::Admission { loaded: self.loaded, resources: self.resources, values: true, calls: true }
                        .implementers(*role, *slot)
                        .ok_or_else(unsupported)?
                } else {
                    self.role_inlines(pc, *role, *slot, args.len() + 1)
                };
                if !implementers.is_empty() {
                    let result = self.role_call_inline(pc, &implementers, table, descriptor, *receiver, args)?;
                    if let Some(dst) = dst {
                        self.set_raw_word(&dst.0, result);
                    }
                    return Ok(false);
                }
                let offset = self.builder.ins().ishl_imm_u(descriptor, 3);
                let base = self.iconst(table);
                let entry = self.builder.ins().iadd(base, offset);
                let function = self.builder.ins().load(types::I64, MEMORY, entry, 0);
                // Async witnesses: the call makes a cold Future of the method.
                let asynchronous = crate::program::role_slot_is_async(program, *role, *slot);
                let result = if asynchronous {
                    let mut registers = vec![*receiver];
                    registers.extend(args.iter().copied());
                    let address = self.spill(&registers);
                    let count = self.iconst(registers.len() as i64);
                    let future = self.helper(|h| h.future_new, &[ctx, function, address, count]).expect("result");
                    self.check(pc);
                    future
                } else {
                    let mut values = vec![object];
                    for arg in args {
                        let value = self.word(arg);
                        values.push(value);
                    }
                    self.call(pc, CallTarget::Dynamic(function), &values)
                };
                if let Some(dst) = dst {
                    self.set_word(&dst.0, result);
                }
            }
            I::Call { dst, function, args } => {
                let callee = &program.functions[function.0 as usize];
                // FutureCompletions.completion reads its origins at the call.
                let eager = callee.intrinsic.as_ref().is_some_and(|i| i.name == "okkama.collect.FutureCompletions.completion");
                let result = if callee.is_async && !eager {
                    // Async functions (natives and intrinsics too) make a cold Future.
                    let address = self.spill(args);
                    let index = self.iconst(i64::from(function.0));
                    let count = self.iconst(args.len() as i64);
                    let future = self.helper(|h| h.future_new, &[ctx, index, address, count]).expect("result");
                    self.check(pc);
                    future
                } else if let Some(atomic) = atomic_access(callee) {
                    self.atomic(pc, function.0, atomic, args)
                } else if callee.native.is_some() || callee.intrinsic.is_some() {
                    let address = self.spill(args);
                    let index = self.iconst(i64::from(function.0));
                    let count = self.iconst(args.len() as i64);
                    let result = if callee.native.is_some() {
                        self.helper(|h| h.native, &[ctx, index, address, count])
                    } else {
                        self.helper(|h| h.intrinsic, &[ctx, index, address, count])
                    }
                    .expect("result");
                    self.check(pc);
                    result
                } else if self.small.is_some() && self.field_load(callee).is_none() {
                    // #1527: a small-int version was admitted with every callee inlined.
                    let result = self.inline_call(pc, function.0 as usize, args)?;
                    if let Some(dst) = dst {
                        self.set_raw_word(&dst.0, result);
                    }
                    return Ok(false);
                } else {
                    self.static_call(pc, function.0 as usize, args)?
                };
                if let Some(dst) = dst {
                    self.set_word(&dst.0, result);
                }
            }
            I::CallCap { dst, cap, ty, field } => {
                let function = program.caps[ty.0 as usize]
                    .fields
                    .get(*field as usize)
                    .ok_or_else(unsupported)?
                    .1
                    .0;
                let result = if program.functions[function as usize].is_async {
                    let index = self.iconst(i64::from(function));
                    let address = self.spill(std::slice::from_ref(cap));
                    let count = self.iconst(1);
                    let future = self.helper(|h| h.future_new, &[ctx, index, address, count]).expect("result");
                    self.check(pc);
                    future
                } else {
                    // #1514: a cap is its owner's word, so reading one is a call of an ordinary action on the owner.
                    self.static_call(pc, function as usize, std::slice::from_ref(cap))?
                };
                self.set_word(&dst.0, result);
            }
            I::Throw { value } => {
                let value = self.get(value);
                self.helper(|h| h.throw, &[ctx, value]);
                self.check(pc);
                self.exit_fail();
                return Ok(true);
            }
            I::Trap { message, .. } => {
                let message = self.literal_text(pc, message);
                self.helper(|h| h.trap, &[ctx, message]);
                self.check(pc);
                self.exit_fail();
                return Ok(true);
            }
            // #1072: the producer claims control never gets here; if it does, the program fails as at
            // `trap unreachable`, so a verified function with it compiles and runs.
            I::Unreachable {} => {
                let message = self.constant_text(UNREACHABLE);
                self.helper(|h| h.trap, &[ctx, message]);
                self.check(pc);
                self.exit_fail();
                return Ok(true);
            }
            I::Jump { target } => {
                self.jump(target);
                return Ok(true);
            }
            I::Branch { condition, then_target, else_target } => {
                let condition = self.get(condition);
                let (yes, no) = (self.builder.create_block(), self.builder.create_block());
                self.builder.ins().brif(condition, yes, &[], no, &[]);
                self.builder.switch_to_block(yes);
                self.jump(then_target);
                self.builder.switch_to_block(no);
                self.jump(else_target);
                return Ok(true);
            }
            I::Return { value } => {
                let value = match value {
                    // #1527: a method inlined in a small-int version hands its int over untagged.
                    Some(register) if self.inline.is_some() => self.raw_word(register),
                    Some(register) => self.word(register),
                    None => self.iconst(0),
                };
                if let Some(frame) = self.frame {
                    let frame = self.builder.use_var(frame);
                    self.helper(|h| h.complete, &[ctx, frame, value]);
                    let done = self.iconst(0);
                    self.builder.ins().return_(&[done]);
                } else {
                    self.exit_ok(value);
                }
                return Ok(true);
            }
            I::RegionSettle { .. } | I::RegionSettleUnwind { .. } if self.frame.is_some() => {
                let this = self.builder.use_var(self.frame.expect("frame"));
                let unbound = self.iconst(word::UNBOUND as i64);
                let (region, keep, failure, dst) = match instruction {
                    I::RegionSettle { region, keep } => {
                        let keep = keep.map(|keep| self.word(&keep)).unwrap_or(unbound);
                        (self.get(region), keep, unbound, None)
                    }
                    I::RegionSettleUnwind { dst, region, failure } => (self.get(region), unbound, self.get(failure), Some(*dst)),
                    _ => unreachable!("matched above"),
                };
                let outcome = self.helper(|h| h.region_settle, &[ctx, this, region, keep, failure]).expect("result");
                self.check(pc);
                self.suspend_unless_ready(pc, outcome, dst);
            }
            I::ResourceSettle { .. } | I::ResourceSettleUnwind { .. } if self.frame.is_some() => {
                let this = self.builder.use_var(self.frame.expect("frame"));
                let unbound = self.iconst(word::UNBOUND as i64);
                let (value, failure, dst) = match instruction {
                    I::ResourceSettle { value } => (*value, unbound, None),
                    I::ResourceSettleUnwind { dst, value, failure } => (*value, self.get(failure), Some(*dst)),
                    _ => unreachable!("matched above"),
                };
                let object = self.word(&value);
                let outcome = self.helper(|h| h.resource_settle, &[ctx, this, object, failure]).expect("result");
                self.check(pc);
                self.suspend_unless_ready(pc, outcome, dst);
            }
            I::Await { dst, future } | I::AwaitTake { dst, future } if self.frame.is_some() => {
                let this = self.builder.use_var(self.frame.expect("frame"));
                let future = self.get(future);
                let helper: fn(&Helpers) -> FuncId = if matches!(instruction, I::AwaitTake { .. }) {
                    |h| h.await_take
                } else {
                    |h| h.await_
                };
                let outcome = self.helper(helper, &[ctx, this, future]).expect("result");
                self.check(pc);
                self.suspend_unless_ready(pc, outcome, *dst);
            }
            I::FutSpawn { dst, future } => {
                let future = self.get(future);
                let spawned = self.helper(|h| h.spawn, &[ctx, future]).expect("result");
                self.check(pc);
                self.set(&dst.0, spawned);
            }
            I::Fut { op, dst, future } => {
                let future = self.get(future);
                let op = self.iconst(*op as i64);
                let result = self.helper(|h| h.fut, &[ctx, op, future]).expect("result");
                self.check(pc);
                if let Some(dst) = dst {
                    self.set_word(&dst.0, result);
                }
            }
            I::ArrayLookup { array, index, value, found, missing } => {
                let array_register = *array;
                let (array, index) = (self.get(array), self.get(index));
                let header = self.builder.ins().load(types::I64, MEMORY, array, 0);
                let length = self.builder.ins().ushr_imm_u(header, 32);
                let small = self.builder.ins().band_imm_u(index, 1);
                let position = self.builder.ins().sshr_imm_u(index, 1);
                let inside = self.builder.ins().icmp(IntCC::UnsignedLessThan, position, length);
                let inside = self.builder.ins().uextend(types::I64, inside);
                let valid = self.builder.ins().band(small, inside);
                let hit = self.builder.create_block();
                let miss = self.builder.create_block();
                self.builder.ins().brif(valid, hit, &[], miss, &[]);
                self.builder.switch_to_block(hit);
                let item = self.element(array, header, position, self.bytes_array(array_register));
                // Edge moves read the old registers; the found value is written last.
                self.jump_then(found, value.0, item);
                self.builder.switch_to_block(miss);
                self.jump(missing);
                return Ok(true);
            }
            I::MapLookup { map, key, value, found, missing } => {
                let (map, key) = (self.get(map), self.word(key));
                let function = self.iconst(self.function as i64);
                let at = self.iconst(pc as i64);
                let present = self.helper(|h| h.map_find, &[ctx, function, at, map, key]).expect("result");
                let hit = self.builder.create_block();
                let miss = self.builder.create_block();
                self.builder.ins().brif(present, hit, &[], miss, &[]);
                self.builder.switch_to_block(hit);
                let item = self.builder.ins().load(
                    types::I64,
                    MEMORY,
                    ctx,
                    std::mem::offset_of!(Ctx, scratch) as i32,
                );
                self.jump_then(found, value.0, item);
                self.builder.switch_to_block(miss);
                self.jump(missing);
                return Ok(true);
            }
            I::Closure { dst, function, captures } => {
                // #1167: the layout `Heap::closure_new` writes, allocated inline: the header, the captures, then
                // unbound words up to the function's layout. rt_closure's checks are static facts of verified code,
                // so the JIT has no helper call for a closure (the interpreter keeps rt_closure).
                let words = self.heap.closure_words(function.0);
                if words < captures.len() || captures.len() > self.loaded.program.functions[function.0 as usize].params.len() {
                    return Err(Error(format!("{}:{pc}: closure capture count exceeds parameter count", source.symbol)));
                }
                let pointer = self.allocate(words + 2);
                let header = self.iconst(heap::header(heap::CLOSURE, Repr::Raw, function.0) as i64);
                self.builder.ins().store(MEMORY, header, pointer, 0);
                // #1110: the closure's entry: its function's code when it takes the arguments alone, its closure entry
                // for this many captures otherwise (compiled after this function), or 0 (the general path).
                let unbound = self.iconst(0);
                let entry = self.closure_entry(function.0 as usize, captures.len());
                self.builder.ins().store(MEMORY, entry, pointer, heap::CLOSURE_ENTRY);
                for (i, capture) in captures.iter().enumerate() {
                    let value = self.word(capture);
                    self.builder.ins().store(MEMORY, value, pointer, heap::CLOSURE_CAPTURES + (i * 8) as i32);
                }
                for i in captures.len()..words {
                    self.builder.ins().store(MEMORY, unbound, pointer, heap::CLOSURE_CAPTURES + (i * 8) as i32);
                }
                self.set(&dst.0, pointer);
            }
            I::CallFn { dst, callee, args } => {
                let result = if self.plain || self.count_helpers || self.closure_reference {
                    self.closure_call_slow(pc, callee, args)
                } else {
                    self.closure_call(pc, callee, args)
                };
                if let Some(dst) = dst {
                    self.set_word(&dst.0, result);
                }
            }
            I::Catch { failure, value, handler, next, .. } => {
                let failure = self.get(failure);
                let function = self.iconst(self.function as i64);
                let at = self.iconst(pc as i64);
                let matched = self.helper(|h| h.catch, &[ctx, function, at, failure]).expect("result");
                let hit = self.builder.create_block();
                let miss = self.builder.create_block();
                self.builder.ins().brif(matched, hit, &[], miss, &[]);
                self.builder.switch_to_block(hit);
                let payload = self.builder.ins().load(
                    types::I64,
                    MEMORY,
                    ctx,
                    std::mem::offset_of!(Ctx, scratch) as i32,
                );
                self.jump_then(handler, value.0, payload);
                self.builder.switch_to_block(miss);
                self.jump(next);
                return Ok(true);
            }
            I::RegionEnter { dst } if !self.plain => {
                // #530: a region is made at its first add that holds something (`rt_region_add`); most stay empty.
                let none = self.iconst(0);
                self.set(&dst.0, none);
            }
            I::RegionEnter { dst } => {
                // `[overflow, slots…]`, all unbound (see `failures::REGION_SLOTS`).
                let length = 1 + crate::failures::REGION_SLOTS;
                let cell = self.allocate(1 + length);
                let header = self.iconst(heap::header(heap::ARRAY, Repr::Ref, length as u32) as i64);
                self.builder.ins().store(MEMORY, header, cell, 0);
                let unbound = self.iconst(0);
                for index in 0..length {
                    self.builder.ins().store(MEMORY, unbound, cell, (8 + index * 8) as i32);
                }
                self.set(&dst.0, cell);
            }
            I::RegionAdopt { region: region_register, value: register } | I::RegionTrack { region: region_register, value: register } => {
                let region_register = *region_register;
                // A scalar never reaches an identity.
                if !self.kinds[register.0 as usize].traced() && !self.plain {
                    return Ok(false);
                }
                let (region, value) = (self.get(&region_register), self.word(register));
                let own = self.iconst(i64::from(matches!(instruction, I::RegionAdopt { .. })));
                self.dev_site(1);
                if self.plain {
                    let made = self.helper(|h| h.region_add, &[ctx, region, value, own]).expect("result");
                    self.set(&region_register, made);
                } else {
                    // #529: `region_add` returns at once unless the value may reach a free identity
                    // (`Runtime::may_reach_free`); most adds are objects without an identity, decided here.
                    let call = self.builder.create_block();
                    let done = self.builder.create_block();
                    self.may_reach_identity(value, call, done);
                    self.builder.switch_to_block(call);
                    let made = self.helper(|h| h.region_add, &[ctx, region, value, own]).expect("result");
                    self.set(&region_register, made);
                    self.builder.ins().jump(done, &[]);
                    self.builder.switch_to_block(done);
                }
            }
            I::ResourcePin { value: register } => {
                let offset = self.static_identity(register);
                let value = self.word(register);
                match offset {
                    // #909: pin in machine code: a free owner word becomes static (`Runtime::resource_pin`).
                    // #1250: a packet member's word (bit 2 set) is free when its packet is; the helper decides.
                    Some(offset) => {
                        let owner = self.builder.ins().load(types::I64, MEMORY, value, offset + 8);
                        let free = self.builder.ins().icmp_imm_u(IntCC::Equal, owner, 0);
                        let (pin, other, packet, done) = (self.builder.create_block(), self.builder.create_block(),
                            self.builder.create_block(), self.builder.create_block());
                        self.builder.ins().brif(free, pin, &[], other, &[]);
                        self.builder.switch_to_block(pin);
                        let pinned = self.iconst(2);
                        self.builder.ins().store(MEMORY, pinned, value, offset + 8);
                        self.builder.ins().jump(done, &[]);
                        self.builder.switch_to_block(other);
                        let tag = self.builder.ins().band_imm_u(owner, 7);
                        let member = self.builder.ins().icmp_imm_u(IntCC::Equal, tag, 4);
                        self.builder.ins().brif(member, packet, &[], done, &[]);
                        self.builder.switch_to_block(packet);
                        self.helper(|h| h.resource_pin, &[ctx, value]);
                        self.builder.ins().jump(done, &[]);
                        self.builder.switch_to_block(done);
                    }
                    None => {
                        self.helper(|h| h.resource_pin, &[ctx, value]);
                    }
                }
            }
            I::ResourceLeave { value: register } => {
                let offset = self.static_identity(register);
                let destroy = match self.register_type(register) {
                    Some(Type::Object(object)) => program.objects[object.0 as usize].destroy.map(|f| f.0 as usize),
                    _ => None,
                };
                let value = self.word(register);
                match (offset, destroy) {
                    // #909: a static resource still static dies here: mark it dead, then call its destroy directly
                    // (`Runtime::resource_close`); a destroy failure fails this instruction like any call.
                    (Some(offset), Some(destroy)) if !program.functions[destroy].is_async => {
                        let owner = self.builder.ins().load(types::I64, MEMORY, value, offset + 8);
                        let pinned = self.builder.ins().icmp_imm_u(IntCC::Equal, owner, 2);
                        let (close, done) = (self.builder.create_block(), self.builder.create_block());
                        self.builder.ins().brif(pinned, close, &[], done, &[]);
                        self.builder.switch_to_block(close);
                        let dead = self.iconst(1);
                        self.builder.ins().store(MEMORY, dead, value, offset + 8);
                        self.call(pc, CallTarget::Static(destroy), &[value]);
                        self.builder.ins().jump(done, &[]);
                        self.builder.switch_to_block(done);
                    }
                    _ => {
                        self.helper(|h| h.resource_leave, &[ctx, value]);
                        self.check(pc);
                    }
                }
            }
            I::RegionLeave { region, .. } => {
                // A region never made (#530) or that tracked nothing closes without a call.
                let cell = self.get(region);
                let (made, close, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.ins().brif(cell, made, &[], done, &[]);
                self.builder.switch_to_block(made);
                let entries = self.builder.ins().load(types::I64, MEMORY, cell, 16);
                self.builder.ins().brif(entries, close, &[], done, &[]);
                self.builder.switch_to_block(close);
                let I::RegionLeave { keep, .. } = instruction else { unreachable!() };
                let keep: Vec<_> = keep.iter().cloned().collect();
                let count = self.iconst(keep.len() as i64);
                let address = self.spill(&keep);
                self.helper(|h| h.region_leave, &[ctx, cell, address, count]);
                self.check(pc);
                self.builder.ins().jump(done, &[]);
                self.builder.switch_to_block(done);
            }
            I::RegionTransfer { from, to, .. } if !self.plain => {
                // #530: a region never made holds nothing to transfer (the helper would skip it too), so nothing
                // is made or called (#1243: every nested rebind transfers). A transfer into a region not made yet
                // makes it first, then runs as before.
                let source = self.get(from);
                let (transfer, done) = (self.builder.create_block(), self.builder.create_block());
                self.builder.ins().brif(source, transfer, &[], done, &[]);
                self.builder.switch_to_block(transfer);
                let target = self.get(to);
                let (make, ready) = (self.builder.create_block(), self.builder.create_block());
                self.builder.ins().brif(target, ready, &[], make, &[]);
                self.builder.switch_to_block(make);
                let made = self.helper(|h| h.region_new, &[ctx]).expect("result");
                self.set(to, made);
                self.builder.ins().jump(ready, &[]);
                self.builder.switch_to_block(ready);
                let mut uses = Vec::new();
                instruction.visit(&mut |access| {
                    if let okkama_sparrow::Access::Use(register) = access {
                        uses.push(register);
                    }
                });
                let address = self.spill(&uses);
                let function = self.iconst(self.function as i64);
                let at = self.iconst(pc as i64);
                self.helper(|h| h.failure_op, &[ctx, function, at, address]);
                self.check(pc);
                self.builder.ins().jump(done, &[]);
                self.builder.switch_to_block(done);
            }
            other if failure_or_region(other) => {
                let mut uses = Vec::new();
                let mut def = None;
                other.visit(&mut |access| match access {
                    okkama_sparrow::Access::Use(register) => uses.push(register),
                    okkama_sparrow::Access::Def(register) => def = Some(register),
                    _ => {}
                });
                let address = self.spill(&uses);
                let function = self.iconst(self.function as i64);
                let at = self.iconst(pc as i64);
                let result = self.helper(|h| h.failure_op, &[ctx, function, at, address]).expect("result");
                self.check(pc);
                if matches!(other, I::Raise { .. } | I::Panic { .. }) {
                    self.exit_fail();
                    return Ok(true);
                }
                if let Some(def) = def {
                    self.set_word(&def, result);
                }
            }
            I::IntAnd { dst, left, right }
            | I::IntOr { dst, left, right }
            | I::IntXor { dst, left, right }
            | I::IntShl { dst, left, right }
            | I::IntShr { dst, left, right } => {
                // Two inline integers stay inline; the rest goes the exact way.
                let (l, r) = (self.get(left), self.get(right));
                let both = self.builder.ins().band(l, r);
                let small = self.builder.ins().band_imm_u(both, 1);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.set_cold_block(slow);
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                match instruction {
                    I::IntAnd { .. } => {
                        let value = self.builder.ins().band(l, r);
                        self.builder.ins().jump(done, &[value.into()]);
                    }
                    I::IntOr { .. } => {
                        let value = self.builder.ins().bor(l, r);
                        self.builder.ins().jump(done, &[value.into()]);
                    }
                    I::IntXor { .. } => {
                        let x = self.builder.ins().bxor(l, r);
                        let value = self.builder.ins().bor_imm_u(x, 1);
                        self.builder.ins().jump(done, &[value.into()]);
                    }
                    _ => {
                        let left_shift = matches!(instruction, I::IntShl { .. });
                        let v = self.builder.ins().sshr_imm_u(l, 1);
                        let n = self.builder.ins().sshr_imm_u(r, 1);
                        let in_range = self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThan, n, 62);
                        let commit = self.builder.create_block();
                        self.builder.ins().brif(in_range, commit, &[], slow, &[]);
                        self.builder.switch_to_block(commit);
                        if left_shift {
                            // No bit may be lost: shifting back gives the value,
                            // and the result still fits an inline integer.
                            let shifted = self.builder.ins().ishl(v, n);
                            let tagged = self.builder.ins().ishl_imm_u(shifted, 1);
                            let tagged = self.builder.ins().bor_imm_u(tagged, 1);
                            let back = self.builder.ins().sshr(shifted, n);
                            let same = self.builder.ins().icmp(IntCC::Equal, back, v);
                            let untagged = self.builder.ins().sshr_imm_u(tagged, 1);
                            let fits = self.builder.ins().icmp(IntCC::Equal, untagged, shifted);
                            let ok = self.builder.ins().band(same, fits);
                            let exact = self.builder.create_block();
                            self.builder.ins().brif(ok, exact, &[], slow, &[]);
                            self.builder.switch_to_block(exact);
                            self.builder.ins().jump(done, &[tagged.into()]);
                        } else {
                            let shifted = self.builder.ins().sshr(v, n);
                            let tagged = self.builder.ins().ishl_imm_u(shifted, 1);
                            let tagged = self.builder.ins().bor_imm_u(tagged, 1);
                            self.builder.ins().jump(done, &[tagged.into()]);
                        }
                    }
                }
                self.builder.switch_to_block(slow);
                let result = self.exec_generic(pc, instruction);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::IntNot { dst, operand } | I::IntNeg { dst, operand } => {
                let v = self.get(operand);
                let small = self.builder.ins().band_imm_u(v, 1);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.set_cold_block(slow);
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                if matches!(instruction, I::IntNot { .. }) {
                    // !(2v+1) | 1 == 2(!v)+1
                    let x = self.builder.ins().bnot(v);
                    let value = self.builder.ins().bor_imm_u(x, 1);
                    self.builder.ins().jump(done, &[value.into()]);
                } else {
                    // 2(-v)+1 == 2 - (2v+1)
                    let two = self.iconst(2);
                    let (value, overflow) = self.builder.ins().ssub_overflow(two, v);
                    let commit = self.builder.create_block();
                    self.builder.ins().brif(overflow, slow, &[], commit, &[]);
                    self.builder.switch_to_block(commit);
                    self.builder.ins().jump(done, &[value.into()]);
                }
                self.builder.switch_to_block(slow);
                let result = self.exec_generic(pc, instruction);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            // #1106: byte bit operations inline. A byte is a raw u8 word, so `& | ^ ~` need no check; a shift's
            // count is an int that must be in 0..7, and any other count fails on the shared path.
            I::ByteAnd { dst, left, right } | I::ByteOr { dst, left, right } | I::ByteXor { dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let value = match instruction {
                    I::ByteAnd { .. } => self.builder.ins().band(l, r),
                    I::ByteOr { .. } => self.builder.ins().bor(l, r),
                    _ => self.builder.ins().bxor(l, r),
                };
                self.set(&dst.0, value);
            }
            I::ByteNot { dst, operand } => {
                let value = self.get(operand);
                let value = self.builder.ins().bxor_imm_u(value, 0xFF);
                self.set(&dst.0, value);
            }
            I::ByteShl { dst, left, right } | I::ByteShr { dst, left, right } | I::ByteUshr { dst, left, right } => {
                let (l, r) = (self.get(left), self.get(right));
                let count = self.small_count(r, 8);
                let fast = self.builder.create_block();
                let slow = self.builder.create_block();
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(count.valid, fast, &[], slow, &[]);
                self.fail_generic(slow, pc, instruction);
                self.builder.switch_to_block(fast);
                let value = if matches!(instruction, I::ByteShl { .. }) {
                    let shifted = self.builder.ins().ishl(l, count.value);
                    self.builder.ins().band_imm_u(shifted, 0xFF)
                } else {
                    // A byte has no sign: `>>>` shifts as `>>` does.
                    self.builder.ins().ushr(l, count.value)
                };
                self.set(&dst.0, value);
            }
            I::IntUshr { dst, left, right } => {
                // Inline for tagged-small operands, a count in 0..63 and a result that is tagged-small again; the
                // rest (BigInt operands, large results, bad counts) goes the exact way.
                let (l, r) = (self.get(left), self.get(right));
                let both = self.builder.ins().band(l, r);
                let small = self.builder.ins().band_imm_u(both, 1);
                let (fast, commit, slow, done) = (
                    self.builder.create_block(),
                    self.builder.create_block(),
                    self.builder.create_block(),
                    self.builder.create_block(),
                );
                self.builder.append_block_param(done, types::I64);
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let v = self.builder.ins().sshr_imm_u(l, 1);
                let n = self.builder.ins().sshr_imm_u(r, 1);
                let in_range = self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThan, n, 64);
                self.builder.ins().brif(in_range, commit, &[], slow, &[]);
                self.builder.switch_to_block(commit);
                let shifted = self.builder.ins().ushr(v, n);
                self.tag_if_small(shifted, done, slow);
                self.slow_generic(slow, done, pc, instruction);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::IntAbs { dst, operand } => {
                // |2v+1| for v < 0 is 2 - (2v+1); only SMALL_MIN overflows (its absolute value needs a BigInt).
                let v = self.get(operand);
                let small = self.builder.ins().band_imm_u(v, 1);
                let (fast, negative, slow, done) = (
                    self.builder.create_block(),
                    self.builder.create_block(),
                    self.builder.create_block(),
                    self.builder.create_block(),
                );
                self.builder.append_block_param(done, types::I64);
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let below = self.builder.ins().icmp_imm_s(IntCC::SignedLessThan, v, 0);
                self.builder.ins().brif(below, negative, &[], done, &[v.into()]);
                self.builder.switch_to_block(negative);
                let two = self.iconst(2);
                let (value, overflow) = self.builder.ins().ssub_overflow(two, v);
                let commit = self.builder.create_block();
                self.builder.ins().brif(overflow, slow, &[], commit, &[]);
                self.builder.switch_to_block(commit);
                self.builder.ins().jump(done, &[value.into()]);
                self.slow_generic(slow, done, pc, instruction);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::Sign { dst, operand } if matches!(self.register_type(operand), Some(Type::Int)) => {
                // A tagged-small w = 2v+1: v > 0 iff w > 1, v < 0 iff w < 0. BigInts go the exact way.
                let v = self.get(operand);
                let small = self.builder.ins().band_imm_u(v, 1);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.append_block_param(done, types::I64);
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let above = self.builder.ins().icmp_imm_s(IntCC::SignedGreaterThan, v, 1);
                let below = self.builder.ins().icmp_imm_s(IntCC::SignedLessThan, v, 0);
                let tagged = self.tagged_sign(above, below);
                self.builder.ins().jump(done, &[tagged.into()]);
                self.slow_generic(slow, done, pc, instruction);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::Sign { dst, operand } if matches!(self.register_type(operand), Some(Type::Float)) => {
                // Both zeros have sign 0; a float is never NaN.
                let x = self.get(operand);
                let zero = self.builder.ins().f64const(0.0);
                let above = self.builder.ins().fcmp(FloatCC::GreaterThan, x, zero);
                let below = self.builder.ins().fcmp(FloatCC::LessThan, x, zero);
                let tagged = self.tagged_sign(above, below);
                self.set(&dst.0, tagged);
            }
            I::FloatSqrt { dst, operand } => {
                // A negative operand fails (its slow path never returns); sqrt of a finite x >= 0, -0 included, is
                // finite and exact in hardware.
                let x = self.get(operand);
                let zero = self.builder.ins().f64const(0.0);
                let negative = self.builder.ins().fcmp(FloatCC::LessThan, x, zero);
                let (fast, slow) = (self.builder.create_block(), self.builder.create_block());
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(negative, slow, &[], fast, &[]);
                self.fail_generic(slow, pc, instruction);
                self.builder.switch_to_block(fast);
                let value = self.builder.ins().sqrt(x);
                self.set(&dst.0, value);
            }
            I::Bits { op, byte, dst, value: source, count } => {
                self.bits(pc, instruction, *op, *byte, &dst.0, source, count.as_ref())?;
            }
            I::StrCmp { op: op @ (Cmp::Eq | Cmp::Ne), dst, left, right } => {
                // The same string, or strings of different byte lengths, decide
                // equality inline; the rest compares bytes in the slow path.
                let (l, r) = (self.get(left), self.get(right));
                let equal = u64::from(*op == Cmp::Eq) as i64;
                let (decided, compare, slow, done) = (
                    self.builder.create_block(),
                    self.builder.create_block(),
                    self.builder.create_block(),
                    self.builder.create_block(),
                );
                self.builder.append_block_param(decided, types::I64);
                self.builder.append_block_param(done, types::I64);
                let same = self.builder.ins().icmp(IntCC::Equal, l, r);
                let yes = self.iconst(equal);
                self.builder.ins().brif(same, decided, &[yes.into()], compare, &[]);
                self.builder.switch_to_block(compare);
                let (hl, hr) = (
                    self.builder.ins().load(types::I64, MEMORY, l, 0),
                    self.builder.ins().load(types::I64, MEMORY, r, 0),
                );
                let (nl, nr) = (self.builder.ins().ushr_imm_u(hl, 32), self.builder.ins().ushr_imm_u(hr, 32));
                let differ = self.builder.ins().icmp(IntCC::NotEqual, nl, nr);
                let no = self.iconst(1 - equal);
                self.builder.ins().brif(differ, decided, &[no.into()], slow, &[]);
                self.builder.switch_to_block(decided);
                let flag = self.builder.block_params(decided)[0];
                self.builder.ins().jump(done, &[flag.into()]);
                self.builder.switch_to_block(slow);
                let result = self.exec_generic(pc, instruction);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::ValCmp { op: op @ (Cmp::Eq | Cmp::Ne), dst, left, right }
                if matches!(self.kinds[left.0 as usize], Kind::Int | Kind::Raw | Kind::Byte | Kind::Float) =>
            {
                // Scalars compare by word (exact ints: two inline integers),
                // floats numerically (#314); anything else takes the
                // structural slow path.
                let int = self.kinds[left.0 as usize] == Kind::Int;
                let (l, r) = (self.get(left), self.get(right));
                let flag = if self.kinds[left.0 as usize] == Kind::Float {
                    let condition = if *op == Cmp::Eq { FloatCC::Equal } else { FloatCC::NotEqual };
                    self.builder.ins().fcmp(condition, l, r)
                } else {
                    let condition = if *op == Cmp::Eq { IntCC::Equal } else { IntCC::NotEqual };
                    self.builder.ins().icmp(condition, l, r)
                };
                let flag = self.builder.ins().uextend(types::I64, flag);
                if int {
                    let both = self.builder.ins().band(l, r);
                    let small = self.builder.ins().band_imm_u(both, 1);
                    let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                    self.builder.append_block_param(done, types::I64);
                    self.builder.ins().brif(small, fast, &[], slow, &[]);
                    self.builder.switch_to_block(fast);
                    self.builder.ins().jump(done, &[flag.into()]);
                    self.builder.switch_to_block(slow);
                    let result = self.exec_generic(pc, instruction);
                    self.builder.ins().jump(done, &[result.into()]);
                    self.builder.switch_to_block(done);
                    let value = self.builder.block_params(done)[0];
                    self.set(&dst.0, value);
                } else {
                    self.set(&dst.0, flag);
                }
            }
            I::BuilderNew { dst } => {
                let Some(Type::Builder(element)) = self.register_type(&dst.0) else {
                    self.generic_instruction(pc, instruction);
                    return Ok(false);
                };
                let repr = Kind::of(program, *element).repr();
                let repr = self.iconst(repr as i64);
                // #1186: a builder of a numbered site starts with the room its site's last builder finished with.
                let result = if self.jit.cold.builder_hints {
                    let site = self.jit.cold.builder_site(self.function, pc);
                    let site = self.iconst(i64::from(site));
                    self.helper(|h| h.builder_learned, &[ctx, repr, site]).expect("result")
                } else {
                    self.helper(|h| h.builder_new, &[ctx, repr]).expect("result")
                };
                self.check(pc);
                self.set(&dst.0, result);
                self.keep_new_builder(&dst.0, result);
            }
            I::BuilderSized { dst, count } => {
                let Some(Type::Builder(element)) = self.register_type(&dst.0) else {
                    self.generic_instruction(pc, instruction);
                    return Ok(false);
                };
                let repr = Kind::of(program, *element).repr();
                let repr = self.iconst(repr as i64);
                let count = self.word(count);
                let result = self.helper(|h| h.builder_sized, &[ctx, repr, count]).expect("result");
                self.check(pc);
                self.set(&dst.0, result);
                self.keep_new_builder(&dst.0, result);
            }
            I::BuilderFinish { dst, builder } => {
                let Some(Type::Array(element)) = self.register_type(&dst.0) else {
                    self.generic_instruction(pc, instruction);
                    return Ok(false);
                };
                let packed = Kind::of(program, *element) == Kind::Byte;
                let packed = self.iconst(i64::from(packed));
                let kept = self.kept_state(builder);
                let builder = self.get(builder);
                if let Some([length, ..]) = kept {
                    self.builder.ins().store(MEMORY, length, builder, heap::BUILDER_LENGTH);
                }
                let result = self.helper(|h| h.builder_finish, &[ctx, builder, packed]).expect("result");
                self.check(pc);
                self.set(&dst.0, result);
            }
            I::RatNew { dst, left, right } => {
                let (left, right) = (self.get(left), self.get(right));
                let result = self.helper(|h| h.rat_new, &[ctx, left, right]).expect("result");
                self.check(pc);
                self.set(&dst.0, result);
            }
            I::MapLen { dst, map } if matches!(self.register_type(map), Some(Type::Map(..))) => {
                let map = self.get(map);
                let result = self.helper(|h| h.map_len, &[ctx, map]).expect("result");
                self.check(pc);
                self.set(&dst.0, result);
            }
            I::BuilderPush { dst, builder, value } => {
                // #1171: below the capacity, a push stores into the buffer and bumps the length; a full buffer goes
                // to the helper, which moves the elements to one twice as big.
                let kept = self.kept_state(builder);
                let (builder, value) = (self.get(builder), self.word(value));
                if let Some([length, capacity, buffer]) = kept {
                    self.push_kept(&dst.0, builder, value, [length, capacity, buffer]);
                    return Ok(false);
                }
                let length = self.builder.ins().load(types::I64, MEMORY, builder, heap::BUILDER_LENGTH);
                let capacity = self.builder.ins().load(types::I64, MEMORY, builder, heap::BUILDER_CAPACITY);
                let room = self.builder.ins().icmp(IntCC::UnsignedLessThan, length, capacity);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(room, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let buffer = self.builder.ins().load(types::I64, MEMORY, builder, heap::BUILDER_BUFFER);
                let offset = self.builder.ins().ishl_imm_u(length, 3);
                let slot = self.builder.ins().iadd(buffer, offset);
                self.builder.ins().store(MEMORY, value, slot, 8);
                let longer = self.builder.ins().iadd_imm_s(length, 1);
                self.builder.ins().store(MEMORY, longer, builder, heap::BUILDER_LENGTH);
                self.builder.ins().jump(done, &[]);
                self.builder.switch_to_block(slow);
                self.helper(|h| h.builder_push, &[ctx, builder, value]).expect("result");
                self.builder.ins().jump(done, &[]);
                self.builder.switch_to_block(done);
                self.set(&dst.0, builder);
            }
            I::Convert { dst, source }
                if matches!(self.register_type(source), Some(Type::Int)) && matches!(self.register_type(&dst.0), Some(Type::Float)) =>
            {
                let value = self.get(source);
                let small = self.builder.ins().band_imm_u(value, 1);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.append_block_param(done, types::F64);
                // #1105: no safepoint on the fast conversions (#537 had kept rt_exec's opportunity). A conversion adds
                // nothing to the collection counter, so its safepoint only ever collected for its neighbours' work;
                // the same code without a conversion never had that safepoint either.
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let integer = self.builder.ins().sshr_imm_u(value, 1);
                let result = self.builder.ins().fcvt_from_sint(types::F64, integer);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(slow);
                let bits = self.exec_generic(pc, instruction);
                let result = self.builder.ins().bitcast(types::F64, MemFlagsData::new(), bits);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let result = self.builder.block_params(done)[0];
                self.set(&dst.0, result);
            }
            I::Convert { dst, source }
                if matches!(self.register_type(source), Some(Type::Float)) && matches!(self.register_type(&dst.0), Some(Type::Int)) =>
            {
                let value = self.get(source);
                let truncated = self.builder.ins().trunc(value);
                // Ordered comparisons reject NaN and infinities. Both bounds
                // are exact binary64 powers of two; SMALL_MAX as f64 would
                // round UP and incorrectly allow 2^62, which needs a BigInt.
                let lower = self.builder.ins().f64const(word::SMALL_MIN as f64);
                let upper = self.builder.ins().f64const(-(word::SMALL_MIN as f64));
                let above = self.builder.ins().fcmp(FloatCC::GreaterThanOrEqual, truncated, lower);
                let below = self.builder.ins().fcmp(FloatCC::LessThan, truncated, upper);
                let small = self.builder.ins().band(above, below);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.append_block_param(done, types::I64);
                self.builder.set_cold_block(slow);
                self.builder.ins().brif(small, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                // The conversion is reached only after the range proof, so the
                // saturating form (a bare `fcvtzs` on aarch64, no trap checks)
                // converts exactly; tagging cannot overflow the tagged-small domain.
                let integer = self.builder.ins().fcvt_to_sint_sat(types::I64, truncated);
                let doubled = self.builder.ins().ishl_imm_u(integer, 1);
                let result = self.builder.ins().bor_imm_u(doubled, 1);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(slow);
                let result = self.exec_generic(pc, instruction);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let result = self.builder.block_params(done)[0];
                self.set(&dst.0, result);
            }
            I::Convert { dst, source }
                if matches!(self.register_type(source), Some(Type::Int)) && matches!(self.register_type(&dst.0), Some(Type::Str)) =>
            {
                let value = self.get(source);
                let text = self.helper(|h| h.int_text, &[ctx, value]).expect("result");
                self.check(pc);
                self.set(&dst.0, text);
            }
            // A code point or a byte is always a small int: tag it inline
            // (`character.code()` ran through the generic helper, #503).
            I::Convert { dst, source }
                if matches!(self.register_type(source), Some(Type::Char) | Some(Type::Byte))
                    && matches!(self.register_type(&dst.0), Some(Type::Int)) =>
            {
                let value = self.get(source);
                let doubled = self.builder.ins().ishl_imm_u(value, 1);
                let tagged = self.builder.ins().bor_imm_u(doubled, 1);
                self.set(&dst.0, tagged);
            }
            I::StrLen { dst, text } => {
                // ASCII strings know their length in characters: the byte length.
                let string = self.get(text);
                let header = self.builder.ins().load(types::I64, MEMORY, string, 0);
                let ascii = self.builder.ins().band_imm_u(header, heap::ASCII as i64);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(ascii, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                let length = self.builder.ins().ushr_imm_u(header, 32);
                let doubled = self.builder.ins().ishl_imm_u(length, 1);
                let tagged = self.builder.ins().bor_imm_u(doubled, 1);
                self.builder.ins().jump(done, &[tagged.into()]);
                self.builder.switch_to_block(slow);
                let result = self.exec_generic(pc, instruction);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            I::EnumCase { dst, ty, case } => {
                let value = self.iconst(((u64::from(ty.0) << 32) | u64::from(*case)) as i64);
                self.set_word(&dst.0, value);
            }
            I::EnumCmp { op, dst, left, right } => {
                // Enum words compare as unsigned integers (see `ops`).
                let (l, r) = (self.word(left), self.word(right));
                let condition = match op {
                    Cmp::Eq => IntCC::Equal,
                    Cmp::Ne => IntCC::NotEqual,
                    Cmp::Lt => IntCC::UnsignedLessThan,
                    Cmp::Le => IntCC::UnsignedLessThanOrEqual,
                    Cmp::Gt => IntCC::UnsignedGreaterThan,
                    Cmp::Ge => IntCC::UnsignedGreaterThanOrEqual,
                };
                let flag = self.builder.ins().icmp(condition, l, r);
                let flag = self.builder.ins().uextend(types::I64, flag);
                self.set(&dst.0, flag);
            }
            I::ByteFrom { dst, source, .. } if self.kinds[source.0 as usize] == Kind::Int => {
                let v = self.get(source);
                let n = self.builder.ins().sshr_imm_u(v, 1);
                let small = self.builder.ins().band_imm_u(v, 1);
                let in_range = self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThanOrEqual, n, 255);
                let in_range = self.builder.ins().uextend(types::I64, in_range);
                let ok = self.builder.ins().band(small, in_range);
                let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(ok, fast, &[], slow, &[]);
                self.builder.switch_to_block(fast);
                self.builder.ins().jump(done, &[n.into()]);
                self.builder.switch_to_block(slow);
                let result = self.exec_generic(pc, instruction);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                let value = self.builder.block_params(done)[0];
                self.set(&dst.0, value);
            }
            other if generic(other) => self.generic_instruction(pc, other),
            _ => return Err(unsupported()),
        }
        Ok(false)
    }

    /// Is `register` statically a byte array (packed, one byte per element)?
    fn bytes_array(&self, register: okkama_sparrow::Register) -> bool {
        matches!(self.register_type(&register), Some(Type::Array(element)) if Kind::of(&self.loaded.program, *element) == Kind::Byte)
    }

    /// Element `position` (in bounds) of an array whose header is `header`: a
    /// word, or a byte of a packed array. One branch on two header bits keeps
    /// flat arrays on the plain load; a shared version (`heap::SHARED`, #246)
    /// reads from the address of its first element (one load more), a trie (`heap::TRIE`,
    /// #250) calls a helper. Byte arrays are never either.
    fn element(&mut self, array: Value, header: Value, position: Value, bytes: bool) -> Value {
        if bytes {
            let address = self.builder.ins().iadd(array, position);
            return self.builder.ins().uload8(types::I64, MEMORY, address, 8);
        }
        let special = self.builder.ins().band_imm_u(header, (heap::SHARED | heap::TRIE) as i64);
        let (flat, other, view, trie, done) = (
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
            self.builder.create_block(),
        );
        // #1525: a flat array's read falls through; a view or a trie is the rare layout.
        for block in [other, view, trie] {
            self.builder.set_cold_block(block);
        }
        self.builder.append_block_param(done, types::I64);
        self.builder.ins().brif(special, other, &[], flat, &[]);
        self.builder.switch_to_block(flat);
        let offset = self.builder.ins().ishl_imm_u(position, 3);
        let address = self.builder.ins().iadd(array, offset);
        let value = self.builder.ins().load(types::I64, MEMORY, address, 8);
        self.builder.ins().jump(done, &[value.into()]);
        self.builder.switch_to_block(other);
        let shared = self.builder.ins().band_imm_u(header, heap::SHARED as i64);
        self.builder.ins().brif(shared, view, &[], trie, &[]);
        self.builder.switch_to_block(view);
        let first = self.builder.ins().load(types::I64, MEMORY, array, 8);
        let offset = self.builder.ins().ishl_imm_u(position, 3);
        let address = self.builder.ins().iadd(first, offset);
        let value = self.builder.ins().load(types::I64, MEMORY, address, 0);
        self.builder.ins().jump(done, &[value.into()]);
        self.builder.switch_to_block(trie);
        let ctx = self.ctx();
        let value = self.helper(|h| h.trie_get, &[ctx, array, position]).expect("result");
        self.builder.ins().jump(done, &[value.into()]);
        self.builder.switch_to_block(done);
        self.builder.block_params(done)[0]
    }

    /// Inline access to an Atomic cell (`[header, value, closed]`; a closed
    /// cell takes the intrinsic call, which throws AtomicClosed) and to the
    /// set flag of an Event cell (`[header, initial, set, waiters]`).
    fn atomic(&mut self, pc: usize, function: u32, access: Intrinsic, args: &[okkama_sparrow::Register]) -> Value {
        let cell = self.get(&args[0]);
        let ctx = self.ctx();
        match access {
            Intrinsic::AtomicClosed | Intrinsic::EventReady => self.builder.ins().load(types::I64, MEMORY, cell, 16),
            Intrinsic::AtomicClose => {
                let one = self.iconst(1);
                self.builder.ins().store(MEMORY, one, cell, 16);
                let unbound = self.iconst(0);
                self.builder.ins().store(MEMORY, unbound, cell, 8);
                self.iconst(0)
            }
            _ => {
                let closed = self.builder.ins().load(types::I64, MEMORY, cell, 16);
                let (open, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
                self.builder.append_block_param(done, types::I64);
                self.builder.ins().brif(closed, slow, &[], open, &[]);
                self.builder.switch_to_block(open);
                let result = if access == Intrinsic::AtomicValue {
                    self.builder.ins().load(types::I64, MEMORY, cell, 8)
                } else {
                    let value = self.word(&args[1]);
                    self.builder.ins().store(MEMORY, value, cell, 8);
                    self.iconst(0)
                };
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(slow);
                let address = self.spill(args);
                let index = self.iconst(i64::from(function));
                let count = self.iconst(args.len() as i64);
                let result = self.helper(|h| h.intrinsic, &[ctx, index, address, count]).expect("result");
                self.check(pc);
                self.builder.ins().jump(done, &[result.into()]);
                self.builder.switch_to_block(done);
                self.builder.block_params(done)[0]
            }
        }
    }


    /// The entry word of a new closure of `function` with `captures` captures (#1110), read when the closure is made:
    /// the ordinary code for none, the closure entry's slot otherwise (requested for compilation after this
    /// function); 0 for an async function, or one too large for a second compilation.
    fn closure_entry(&mut self, function: usize, captures: usize) -> Value {
        let source = &self.loaded.program.functions[function];
        if source.is_async {
            return self.iconst(0);
        }
        let cell = if captures == 0 {
            let entry = &self.invocations[function] as *const runtime::Invocation as i64;
            entry + std::mem::offset_of!(runtime::Invocation, code) as i64
        } else {
            if !has_closure_entry(source) {
                return self.iconst(0);
            }
            let slot = self.jit.entries.entry((function, Entry::Closure(captures))).or_insert_with(|| Box::new(0));
            if **slot != 0 {
                let code = **slot;
                return self.iconst(code as i64);
            }
            let cell = &**slot as *const u64 as i64;
            // #1517: a tiered run compiles it when calls of these closures make it hot.
            if !self.jit.cold.tiered {
                okkama_devtrace::event!("jit", "closure entry requested", source = self.function, function = function, captures = captures);
                self.jit.closure_requests.push((function, captures));
            }
            cell
        };
        let cell = self.iconst(cell);
        self.builder.ins().load(types::I64, MEMORY, cell, 0)
    }

    /// An array literal of at most [`INLINE_ARRAY_LITERAL`] elements, allocated inline in the layouts the
    /// `array` helper writes (#1167): a header and one word per element, or for a byte array the PACKED header and
    /// its bytes packed eight to a word. Every word is written before the array is published.
    fn array_literal(&mut self, repr: u64, elements: &[okkama_sparrow::Register]) -> Value {
        if repr == runtime::ARRAY_BYTES {
            let words = elements.len().div_ceil(8);
            let pointer = self.allocate(1 + words);
            let header = heap::header(heap::ARRAY, Repr::Raw, heap::length(elements.len())) | heap::PACKED;
            let header = self.iconst(header as i64);
            self.builder.ins().store(MEMORY, header, pointer, 0);
            for (index, chunk) in elements.chunks(8).enumerate() {
                let mut packed = self.iconst(0);
                for (position, element) in chunk.iter().enumerate() {
                    let byte = self.get(element);
                    let byte = self.builder.ins().band_imm_u(byte, 0xFF);
                    let byte = self.builder.ins().ishl_imm_u(byte, (position * 8) as i64);
                    packed = self.builder.ins().bor(packed, byte);
                }
                self.builder.ins().store(MEMORY, packed, pointer, ((index + 1) * 8) as i32);
            }
            return pointer;
        }
        let pointer = self.allocate(elements.len() + 1);
        let header = heap::header(heap::ARRAY, Repr::from_bits(repr), heap::length(elements.len()));
        let header = self.iconst(header as i64);
        self.builder.ins().store(MEMORY, header, pointer, 0);
        for (i, element) in elements.iter().enumerate() {
            let value = self.word(element);
            self.builder.ins().store(MEMORY, value, pointer, ((i + 1) * 8) as i32);
        }
        pointer
    }

    /// A shift or rotation count (#1106): `valid` when the int word is tagged-small and in 0..limit, `value` the
    /// untagged count (meaningful only when valid).
    fn small_count(&mut self, word: Value, limit: i64) -> Count {
        let small = self.builder.ins().band_imm_u(word, 1);
        let value = self.builder.ins().sshr_imm_u(word, 1);
        let inside = self.builder.ins().icmp_imm_u(IntCC::UnsignedLessThan, value, limit);
        let inside = self.builder.ins().uextend(types::I64, inside);
        let valid = self.builder.ins().band(small, inside);
        Count { valid, value }
    }

    /// Jump to `done` with `value` tagged when it is tagged-small, otherwise to `slow` (#1106).
    fn tag_if_small(&mut self, value: Value, done: Block, slow: Block) {
        let doubled = self.builder.ins().ishl_imm_u(value, 1);
        let back = self.builder.ins().sshr_imm_u(doubled, 1);
        let fits = self.builder.ins().icmp(IntCC::Equal, back, value);
        let tagged = self.builder.ins().bor_imm_u(doubled, 1);
        self.builder.ins().brif(fits, done, &[tagged.into()], slow, &[]);
    }

    /// The tagged int -1, 0 or 1 from the two comparison flags of a sign (#1106).
    fn tagged_sign(&mut self, above: Value, below: Value) -> Value {
        let above = self.builder.ins().uextend(types::I64, above);
        let below = self.builder.ins().uextend(types::I64, below);
        let sign = self.builder.ins().isub(above, below);
        let doubled = self.builder.ins().ishl_imm_u(sign, 1);
        self.builder.ins().bor_imm_u(doubled, 1)
    }

    /// In the cold block `slow`: the shared path of `instruction`, whose result joins `done` (#1106).
    fn slow_generic(&mut self, slow: Block, done: Block, pc: usize, instruction: &I) {
        self.builder.switch_to_block(slow);
        let result = self.exec_generic(pc, instruction);
        self.builder.ins().jump(done, &[result.into()]);
    }

    /// In the cold block `slow`: the shared path of `instruction` on inputs it always refuses, so it never returns
    /// (#1106; the trap is a broken invariant, as after the float slow path of #1105).
    fn fail_generic(&mut self, slow: Block, pc: usize, instruction: &I) {
        self.builder.switch_to_block(slow);
        self.exec_generic(pc, instruction);
        self.builder.ins().trap(TrapCode::unwrap_user(GENERIC_SLOW_PATH_RETURNED));
    }

    /// `bits` actions inline (#1106): counts, rotations, bit reversal and byte swap of a byte or a tagged-small
    /// int; a BigInt operand, a bad rotation count or an int result outside tagged-small goes the exact way.
    #[allow(clippy::too_many_arguments)]
    fn bits(
        &mut self,
        pc: usize,
        instruction: &I,
        op: okkama_sparrow::BitOp,
        byte: bool,
        dst: &okkama_sparrow::Register,
        source: &okkama_sparrow::Register,
        count: Option<&okkama_sparrow::Register>,
    ) -> Result<(), Error> {
        use okkama_sparrow::BitOp;
        let word = self.get(source);
        let rotates = matches!(op, BitOp::RotateLeft | BitOp::RotateRight);
        let width: i64 = if byte { 8 } else { 64 };
        let (fast, slow, done) = (self.builder.create_block(), self.builder.create_block(), self.builder.create_block());
        self.builder.append_block_param(done, types::I64);
        self.builder.set_cold_block(slow);
        let mut valid = if byte { self.iconst(1) } else { self.builder.ins().band_imm_u(word, 1) };
        let mut amount = None;
        if rotates {
            let Some(count) = count else { return Err(Error(format!("bits {op:?} without a count"))) };
            let count = self.get(count);
            let count = self.small_count(count, width);
            valid = self.builder.ins().band(valid, count.valid);
            amount = Some(count.value);
        }
        self.builder.ins().brif(valid, fast, &[], slow, &[]);
        self.builder.switch_to_block(fast);
        let tag = |emit: &mut Self, value: Value| {
            let doubled = emit.builder.ins().ishl_imm_u(value, 1);
            emit.builder.ins().bor_imm_u(doubled, 1)
        };
        if byte {
            let w = word;
            let value = match op {
                BitOp::BitCount => {
                    let n = self.builder.ins().popcnt(w);
                    tag(self, n)
                }
                BitOp::LeadingZeros => {
                    let n = self.builder.ins().clz(w);
                    let n = self.builder.ins().iadd_imm_s(n, -56);
                    tag(self, n)
                }
                BitOp::TrailingZeros => {
                    // A zero byte has eight trailing zeros: bit 8 stops the count there.
                    let guarded = self.builder.ins().bor_imm_u(w, 0x100);
                    let n = self.builder.ins().ctz(guarded);
                    tag(self, n)
                }
                BitOp::RotateLeft | BitOp::RotateRight => {
                    let n = amount.expect("count");
                    let eight = self.iconst(8);
                    let back = self.builder.ins().isub(eight, n);
                    let (first, second) = if op == BitOp::RotateLeft {
                        (self.builder.ins().ishl(w, n), self.builder.ins().ushr(w, back))
                    } else {
                        (self.builder.ins().ushr(w, n), self.builder.ins().ishl(w, back))
                    };
                    let both = self.builder.ins().bor(first, second);
                    self.builder.ins().band_imm_u(both, 0xFF)
                }
                BitOp::ReverseBits => {
                    let reversed = self.builder.ins().bitrev(w);
                    self.builder.ins().ushr_imm_u(reversed, 56)
                }
                BitOp::SwapBytes => w,
            };
            self.builder.ins().jump(done, &[value.into()]);
        } else {
            let v = self.builder.ins().sshr_imm_u(word, 1);
            match op {
                BitOp::BitCount | BitOp::LeadingZeros | BitOp::TrailingZeros => {
                    let n = match op {
                        BitOp::BitCount => self.builder.ins().popcnt(v),
                        BitOp::LeadingZeros => self.builder.ins().clz(v),
                        _ => self.builder.ins().ctz(v),
                    };
                    let tagged = tag(self, n);
                    self.builder.ins().jump(done, &[tagged.into()]);
                }
                _ => {
                    let value = match op {
                        BitOp::RotateLeft => self.builder.ins().rotl(v, amount.expect("count")),
                        BitOp::RotateRight => self.builder.ins().rotr(v, amount.expect("count")),
                        BitOp::ReverseBits => self.builder.ins().bitrev(v),
                        _ => self.builder.ins().bswap(v),
                    };
                    self.tag_if_small(value, done, slow);
                }
            }
        }
        self.slow_generic(slow, done, pc, instruction);
        self.builder.switch_to_block(done);
        let value = self.builder.block_params(done)[0];
        self.set(dst, value);
        Ok(())
    }

    /// Compile `instruction` as a call of the shared slow path, defining its result.
    fn generic_instruction(&mut self, pc: usize, instruction: &I) {
        let mut def = None;
        instruction.visit(&mut |access| {
            if let okkama_sparrow::Access::Def(register) = access {
                def = Some(register);
            }
        });
        let result = self.exec_generic(pc, instruction);
        if let Some(def) = def {
            self.set_word(&def, result);
        }
    }

    /// Run `instruction` through the shared slow path (`rt_exec`); its result word.
    fn exec_generic(&mut self, pc: usize, instruction: &I) -> Value {
        let mut uses = Vec::new();
        instruction.visit(&mut |access| {
            if let okkama_sparrow::Access::Use(register) = access {
                uses.push(register);
            }
        });
        let ctx = self.ctx();
        let address = self.spill(&uses);
        let function = self.iconst(self.function as i64);
        let at = self.iconst(pc as i64);
        let count = self.iconst(uses.len() as i64);
        let registers: Box<[okkama_sparrow::Register]> = uses.into_boxed_slice();
        let table = self.iconst(registers.as_ptr() as i64);
        self.jit.operands.push(registers);
        let result = self.helper(|h| h.exec, &[ctx, function, at, address, table, count]).expect("result");
        self.check(pc);
        result
    }



    /// #1404: count function entries under `OKKAMA_DEV=jit-calls`, in a separate diagnostic run.
    /// No entry calls are emitted in attribution or ordinary code.
    fn dev_call(&mut self, function: usize, closure: bool) {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("jit-calls");
        if GATE.on() {
            let function = self.iconst(function as i64);
            let closure = self.iconst(i64::from(closure));
            let ctx = self.ctx();
            self.helper(|h| h.dev_call, &[ctx, function, closure]);
        }
    }

    /// #912: count this site under `OKKAMA_DEV=runtime` (0: identity request, 1: region add).
    /// Nothing is emitted otherwise, or in a packaged release build.
    fn dev_site(&mut self, kind: u64) {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        if !GATE.on() {
            return;
        }
        let ctx = self.ctx();
        let (kind, function, pc) = (self.iconst(kind as i64), self.iconst(self.function as i64), self.iconst(self.pc as i64));
        self.helper(|h| h.dev_site, &[ctx, kind, function, pc]);
    }

    /// #909: the offset of the hidden identity words of `descriptor` when machine code may handle them itself: an
    /// inline identity (#528) and nothing that observes each step (no stats, no devtrace, no destroy trace).
    fn inline_identity(&self, descriptor: usize) -> Option<i32> {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        if self.count_helpers || self.plain || GATE.on() || !self.resources.inline_ownership() {
            return None;
        }
        self.resources.inline[descriptor].map(|offset| offset as i32)
    }

    /// `inline_identity` of a static resource register's object type.
    fn static_identity(&self, register: &okkama_sparrow::Register) -> Option<i32> {
        match self.register_type(register) {
            Some(Type::Object(object)) => self.inline_identity(object.0 as usize),
            _ => None,
        }
    }

    /// The words of a new object (#528: the heap adds its identity words).
    fn object_words(&self, descriptor: usize, fields: usize) -> usize {
        self.heap.object_words(descriptor as u32, fields)
    }

    /// Branch to `maybe` when `value` may reach a free identity, else to `never`: the header test of
    /// `Runtime::may_reach_free` without the owner lookup (an object with an identity goes to `maybe`).
    fn may_reach_identity(&mut self, value: Value, maybe: Block, never: Block) {
        // UNBOUND (0) and tagged immediates hold no pointer.
        let pointer = self.builder.create_block();
        let tag = self.builder.ins().band_imm_u(value, 1);
        let low = self.builder.ins().icmp_imm_u(IntCC::NotEqual, tag, 0);
        let zero = self.builder.ins().icmp_imm_u(IntCC::Equal, value, 0);
        let none = self.builder.ins().bor(low, zero);
        self.builder.ins().brif(none, never, &[], pointer, &[]);
        self.builder.switch_to_block(pointer);
        self.pointer_may_reach_identity(value, maybe, never, true);
    }

    /// The header part of the test above, for a word known to be a heap pointer: an inert container goes to `never`
    /// (#1183: it reaches no identity at all; #1444: `created`'s field test too, as `fields_may_reach_identity`
    /// decides it in Rust). With `summaries`, so does a summarized container: it reaches no free identity (a walk
    /// from no region stops at it).
    fn pointer_may_reach_identity(&mut self, value: Value, maybe: Block, never: Block, summaries: bool) {
        let header = self.builder.ins().load(types::I64, MEMORY, value, 0);
        let kind = self.builder.ins().band_imm_u(header, 0xff);
        let is_object = self.builder.ins().icmp_imm_u(IntCC::Equal, kind, heap::OBJECT as i64);
        let (object, rest) = (self.builder.create_block(), self.builder.create_block());
        self.builder.ins().brif(is_object, object, &[], rest, &[]);
        self.builder.switch_to_block(object);
        let identity = self.builder.ins().band_imm_u(header, heap::IDENTITY as i64);
        self.builder.ins().brif(identity, maybe, &[], never, &[]);
        self.builder.switch_to_block(rest);
        // #1183/#1444: an inert container reaches no identity at all; with `summaries`, neither does a summarized one
        // reach a free identity.
        let skip = if summaries { heap::SUMMARY | heap::INERT } else { heap::INERT };
        let skipped = self.builder.ins().band_imm_u(header, skip as i64);
        let open = self.builder.create_block();
        self.builder.ins().brif(skipped, never, &[], open, &[]);
        self.builder.switch_to_block(open);
        // A reference array (not packed) or a closure, payload, builder or frame may reach one; nothing else can.
        let is_array = self.builder.ins().icmp_imm_u(IntCC::Equal, kind, heap::ARRAY as i64);
        let (array, other) = (self.builder.create_block(), self.builder.create_block());
        self.builder.ins().brif(is_array, array, &[], other, &[]);
        self.builder.switch_to_block(array);
        // Repr bits 9–10: 2 and 3 are Ref (`Repr::from_bits`); a packed array holds bytes.
        let bits = self.builder.ins().band_imm_u(header, (heap::PACKED | (2 << 9)) as i64);
        let reference = self.builder.ins().icmp_imm_u(IntCC::Equal, bits, (2 << 9) as i64);
        self.builder.ins().brif(reference, maybe, &[], never, &[]);
        self.builder.switch_to_block(other);
        let closure = self.builder.ins().icmp_imm_u(IntCC::Equal, kind, heap::CLOSURE as i64);
        let payload = self.builder.ins().icmp_imm_u(IntCC::Equal, kind, heap::PAYLOAD as i64);
        let frame = self.builder.ins().icmp_imm_u(IntCC::Equal, kind, heap::FRAME as i64);
        // #1171: a builder, as the payload it replaced.
        let building = self.builder.ins().icmp_imm_u(IntCC::Equal, kind, heap::BUILDER as i64);
        let either = self.builder.ins().bor(closure, payload);
        let some = self.builder.ins().bor(either, building);
        let any = self.builder.ins().bor(some, frame);
        self.builder.ins().brif(any, maybe, &[], never, &[]);
    }

    /// Branch to `maybe` when field `word` of representation `repr` may reach an identity, as
    /// `Runtime::fields_may_reach_identity` decides it (an unbound reference field may: it is set later).
    fn field_may_reach_identity(&mut self, word: Value, repr: Repr, maybe: Block, never: Block) {
        let pointer = self.builder.create_block();
        match repr {
            Repr::Raw => {
                self.builder.ins().jump(never, &[]);
                return;
            }
            Repr::Int => {
                let tag = self.builder.ins().band_imm_u(word, 1);
                let low = self.builder.ins().icmp_imm_u(IntCC::NotEqual, tag, 0);
                let zero = self.builder.ins().icmp_imm_u(IntCC::Equal, word, 0);
                let none = self.builder.ins().bor(low, zero);
                self.builder.ins().brif(none, never, &[], pointer, &[]);
            }
            Repr::Ref => {
                let zero = self.builder.ins().icmp_imm_u(IntCC::Equal, word, 0);
                self.builder.ins().brif(zero, maybe, &[], pointer, &[]);
            }
        }
        self.builder.switch_to_block(pointer);
        // Here any identity counts, owned or not (`created_built`): summaries do not answer that.
        self.pointer_may_reach_identity(word, maybe, never, false);
    }

    /// Give a new object a resource identity when its type can reach a destroy.
    fn created(&mut self, descriptor: usize, object: Value) {
        let resources = &self.resources;
        if !resources.enabled || !resources.flags[descriptor] {
            return;
        }
        self.dev_site(0);
        if let Some(offset) = self.inline_identity(descriptor) {
            // #909: an object with a destroy of its own numbers its identity in machine code: serial + 1, the
            // serial and a free owner in its hidden words, the identity bit in its header (`Runtime::created`).
            let counter = self.iconst(self.resources.serial_address() as i64);
            let serial = self.builder.ins().load(types::I64, MEMORY, counter, 0);
            let serial = self.builder.ins().iadd_imm_u(serial, 1);
            self.builder.ins().store(MEMORY, serial, counter, 0);
            self.builder.ins().store(MEMORY, serial, object, offset);
            let free = self.iconst(0);
            self.builder.ins().store(MEMORY, free, object, offset + 8);
            let header = self.builder.ins().load(types::I64, MEMORY, object, 0);
            let header = self.builder.ins().bor_imm_u(header, heap::IDENTITY as i64);
            self.builder.ins().store(MEMORY, header, object, 0);
            return;
        }
        let resources = &self.resources;
        let layout = self.heap.layouts().objects[descriptor].clone();
        // #529: an object without its own destroy gets an identity only when a field reaches one
        // (`Runtime::created_built`); with few fields that is decided here, without the call.
        let inline = resources.leaf_capable[descriptor] && layout.len() <= 8 && !self.plain;
        let ctx = self.ctx();
        let descriptor_value = self.iconst(descriptor as i64);
        if !inline {
            self.helper(|h| h.created, &[ctx, descriptor_value, object]);
            return;
        }
        let (call, done) = (self.builder.create_block(), self.builder.create_block());
        for (index, repr) in layout.into_iter().enumerate() {
            let next = self.builder.create_block();
            let word = self.builder.ins().load(types::I64, MEMORY, object, ((index + 1) * 8) as i32);
            self.field_may_reach_identity(word, repr, call, next);
            self.builder.switch_to_block(next);
        }
        self.builder.ins().jump(done, &[]);
        self.builder.switch_to_block(call);
        self.helper(|h| h.created, &[ctx, descriptor_value, object]);
        self.builder.ins().jump(done, &[]);
        self.builder.switch_to_block(done);
    }

    /// Jump to `target` after its edge moves, then define `register` as `word`.
    fn jump_then(&mut self, target: &Target, register: okkama_sparrow::Register, word: Value) {
        if self.polled && target.pc as usize <= self.pc {
            self.poll();
        }
        let values: Vec<_> = target.moves.iter().map(|(_, source)| self.get(source)).collect();
        for ((dst, _), value) in target.moves.iter().zip(values) {
            self.set(dst, value);
        }
        self.set_word(&register, word);
        let block = self.block(target.pc as usize);
        if self.refuse_sealed_leader(target.pc as usize, block) {
            return;
        }
        self.builder.ins().jump(block, &[]);
    }
}

/// #552: above this many (suspensions × registers), an async body keeps its registers in its frame.
const RESIDENT_LIMIT: usize = 40_000;

/// #552: does an async body keep its registers in its frame? Only a big one: a small body is faster with machine
/// registers saved at its few suspensions. `SPARROW_CORE_PLAIN` keeps the classic path.
fn frame_resident(is_async: bool, suspensions: usize, registers: usize, plain: bool) -> bool {
    is_async && !plain && suspensions.saturating_mul(registers) > RESIDENT_LIMIT
}

pub(crate) use crate::texts::UNREACHABLE;

#[cfg(test)]
mod frame_resident_tests {
    /// The fixture of #552 (300 awaits, about 600 registers) goes to the frame; a usual async action does not,
    /// nor a synchronous one, nor a plain compile.
    #[test]
    fn only_a_big_async_body_keeps_its_registers_in_its_frame() {
        assert!(super::frame_resident(true, 300, 600, false));
        assert!(!super::frame_resident(true, 5, 60, false));
        assert!(!super::frame_resident(false, 300, 600, false));
        assert!(!super::frame_resident(true, 300, 600, true));
        assert!(!super::frame_resident(true, 200, 200, false), "exactly the limit stays classic");
    }
}

/// The parameter and field of a function whose whole body is `obj.get` of a
/// parameter and `ret` of it (#541): a synchronous Okkama function without
/// handlers, so inlining it changes nothing a program can observe.
fn accessor(function: &okkama_sparrow::Function) -> Option<(usize, u32)> {
    use okkama_sparrow::Instruction as I;
    if function.is_async || function.native.is_some() || function.intrinsic.is_some() || !function.handlers.is_empty() {
        return None;
    }
    match function.code.as_slice() {
        [I::ObjGet { dst, object, field }, I::Return { value: Some(returned) }] if dst.0 == *returned => {
            function.params.iter().position(|param| param == object).map(|param| (param, *field))
        }
        _ => None,
    }
}

/// #1526: the branch that ends the test of the loop at `header`, when a small-int version emits that test again at the
/// loop's back edges: a few pure instructions of the header's own block and an int comparison.
fn repeated_test(code: &[I], leader: impl Fn(usize) -> bool, header: usize) -> Option<usize> {
    const LONGEST: usize = 4;
    let mut end = header;
    loop {
        match &code[end] {
            I::Branch { .. } if end > header => return Some(end),
            I::Const { value: Constant::Int(_), .. } | I::Move { .. } | I::ArrayLen { .. } | I::IntCmp { .. } | I::BoolNot { .. }
                if end - header < LONGEST && !leader(end + 1) => end += 1,
            _ => return None,
        }
    }
}

/// #1528: a few instructions of arithmetic, comparisons and field reads: code not much larger than a call of it.
fn short_leaf(function: &okkama_sparrow::Function) -> bool {
    const SHORT: usize = 12;
    function.code.len() <= SHORT
        && function.code.iter().all(|instruction| {
            matches!(
                instruction,
                I::Const { .. } | I::Move { .. } | I::ObjGet { .. }
                    | I::IntAdd { .. } | I::IntSub { .. } | I::IntMul { .. } | I::IntMod { .. } | I::IntCmp { .. }
                    | I::FloatAdd { .. } | I::FloatSub { .. } | I::FloatMul { .. } | I::FloatDiv { .. } | I::FloatCmp { .. }
                    | I::BoolNot { .. } | I::BoolCmp { .. } | I::Jump { .. } | I::Branch { .. } | I::Return { .. }
            )
        })
}

/// Atomic operations compiled inline (see `Emitter::atomic`).
fn atomic_access(callee: &okkama_sparrow::Function) -> Option<Intrinsic> {
    let intrinsic = Intrinsic::resolve(&callee.intrinsic.as_ref()?.name)?;
    matches!(
        intrinsic,
        Intrinsic::AtomicValue
            | Intrinsic::AtomicReplace
            | Intrinsic::AtomicClosed
            | Intrinsic::AtomicClose
            | Intrinsic::EventReady
    )
    .then_some(intrinsic)
}

fn int_condition(op: Cmp) -> IntCC {
    match op {
        Cmp::Eq => IntCC::Equal,
        Cmp::Ne => IntCC::NotEqual,
        Cmp::Lt => IntCC::SignedLessThan,
        Cmp::Le => IntCC::SignedLessThanOrEqual,
        Cmp::Gt => IntCC::SignedGreaterThan,
        Cmp::Ge => IntCC::SignedGreaterThanOrEqual,
    }
}

#[cfg(test)]
mod compile_limit_tests {
    use super::compile_limit_text;

    /// #1066: the limit is never printed as 0 of its unit.
    #[test]
    fn the_compile_cost_limit_prints_in_a_unit_it_fills() {
        assert_eq!(compile_limit_text(256 << 20), "256 MiB");
        assert_eq!(compile_limit_text(4 << 20), "4 MiB");
        assert_eq!(compile_limit_text(1 << 20), "1 MiB");
        assert_eq!(compile_limit_text((1 << 20) - 64), "1023 KiB");
        assert_eq!(compile_limit_text(256 << 10), "256 KiB");
        assert_eq!(compile_limit_text(1024), "1 KiB");
        assert_eq!(compile_limit_text(960), "960 bytes");
        assert_eq!(compile_limit_text(0), "0 bytes");
    }
}

#[cfg(test)]
#[path = "jit_pointer_free_tests.rs"]
mod pointer_free_tests;

#[cfg(test)]
#[path = "dispatch_537_tests.rs"]
mod dispatch_537_tests;
#[cfg(test)]
#[path = "range_1233_tests.rs"]
mod range_1233_tests;
#[cfg(test)]
#[path = "scalar_inline_tests.rs"]
mod scalar_inline_tests;

#[cfg(test)]
mod profile_tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    thread_local! {
        pub(super) static SAMPLES: Cell<usize> = const { Cell::new(0) };
        pub(super) static REPORTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }

    #[test]
    fn compile_profile_preserves_diagnostics_and_code_characteristics() {
        assert_eq!(COMPILE_HEADER.split('\t').collect::<Vec<_>>(), [
            "; compile", "function", "instructions", "registers", "suspensions",
            "clif blocks", "clif instructions", "safepoints", "code bytes", "frame bytes",
            "declare", "liveness", "emit", "finalize", "codegen", "maps", "definitions", "tables (microseconds)",
        ]);
        crate::on_vm_thread(|| {
            let program = okkama_sparrow::assemble(
                "sparrow 20\nmodule \"profile\" \"v1.0.0\"\ntype t0 int\n\
                 function f0 \"main\" {\n registers [t0]\n params []\n result t0\n\
                 0: const r0, int 7\n 1: ret r0\n}\nentry f0\n"
            ).unwrap();
            let mut characteristics = Vec::new();
            for enabled in [false, true] {
                SAMPLES.set(0);
                REPORTS.with(|reports| reports.borrow_mut().clear());
                let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program.clone()))?);
                runtime.jit.profile = enabled.then(Default::default);
                assert_eq!(runtime.run_entry(crate::STACK_BYTES)?, 7);
                assert_eq!(SAMPLES.get(), usize::from(enabled));
                REPORTS.with(|reports| {
                    let reports = reports.borrow();
                    assert_eq!(reports.len(), usize::from(enabled));
                    if enabled {
                        let columns: Vec<_> = reports[0].split('\t').collect();
                        assert_eq!(columns.len(), 18);
                        // Pre-codegen CLIF includes entry/limit/failure blocks.
                        let expected = ["; compile", "main", "2", "1", "0", "3", "10", "0"];
                        assert_eq!(&columns[..8], &expected);
                        for column in &columns[8..] {
                            column.parse::<u64>().unwrap();
                        }
                    }
                });
                characteristics.push((runtime.jit.ranges[0].1 - runtime.jit.ranges[0].0,
                    runtime.jit.largest_frame, runtime.jit.maps.len()));
            }
            assert_eq!(characteristics[0], characteristics[1]);
            Ok(())
        }).unwrap();
    }
}

#[cfg(test)]
mod ready_callees_tests;

#[cfg(all(test, target_arch = "aarch64"))]
mod frame_tests;
#[cfg(test)]
mod accessor_inline_tests;
#[cfg(test)]
mod frame_roots_tests;
#[cfg(test)]
mod inline_tests;
#[cfg(test)]
mod small_tests;
#[cfg(test)]
mod closure_call_tests;
#[cfg(test)]
mod unreachable_tests;
#[cfg(test)]
mod wide_closure_tests;
#[cfg(test)]
mod stub_field_tests;

#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod batch_tests;
#[cfg(test)]
mod shared_constants_tests;
#[cfg(test)]
mod startup_tests;
#[cfg(test)]
mod seal_tests;
#[cfg(test)]
mod float_group_tests;

/// #1108: registering functions' maps by splicing gives what the old full sort gave, whatever the order in which
/// code addresses come, and the code ranges stay ordered for `in_code`.
#[cfg(test)]
mod register_code_tests {
    use super::register_code;

    #[test]
    fn spliced_maps_equal_a_full_sort_for_any_address_order() {
        // (address, size, return offsets in the order the compiler reports them)
        let functions: [(u64, u32, &[u32]); 6] = [
            (0x5000, 0x100, &[0x10, 0x40, 0x80]),
            (0x1000, 0x80, &[0x8, 0x20]),
            (0x9000, 0x40, &[]),
            (0x3000, 0x200, &[0x1f0, 0x30, 0x100]),
            (0x2000, 0x10, &[0x4]),
            (0x7000, 0x300, &[0x2, 0x2fe]),
        ];
        let (mut maps, mut ranges) = (Vec::new(), Vec::new());
        let (mut reference, mut reference_ranges) = (Vec::new(), Vec::new());
        for (index, (address, size, rets)) in functions.iter().enumerate() {
            let batch: Vec<(u32, Vec<u32>)> = rets.iter().map(|&ret| (ret, vec![index as u32, ret])).collect();
            for (ret, slots) in &batch {
                reference.push((address + u64::from(*ret), index as u32, slots.clone()));
            }
            reference.sort_by_key(|(at, _, _)| *at);
            reference_ranges.push((*address, address + u64::from(*size)));
            reference_ranges.sort_unstable();
            register_code(&mut maps, &mut ranges, *address, *size, index as u32, batch);
            assert_eq!(maps, reference, "after function {index}");
            assert_eq!(ranges, reference_ranges, "after function {index}");
        }
    }
}
