//! #1404 (Part B): first compiles without the work a short run never uses, each behind its switch. Results are the
//! same with each switch on and off; what changes is what is compiled, and when.
use super::*;

fn runtime(text: &str) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(text).unwrap_or_else(|e| panic!("{e:?}"));
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    // Calls that stay calls: a callee inlined is not compiled ahead.
    runtime.jit.no_inline = Chosen { all: true, ..Chosen::default() };
    runtime
}

/// `main` calls `make`, which makes a closure of `add` over one capture and calls it.
const CLOSURE: &str = r#"
sparrow 20
module "held" "1.0.0"
type t0 int
type t1 fn [t0] -> t0
function f0 "add" {
 registers [t0, t0, t0]
 params [r0, r1]
 result t0
 0: int.add r2, r0, r1
 1: ret r2
}
function f1 "make" {
 registers [t0, t1, t0]
 params [r0]
 result t0
 0: fn.closure r1, f0, [r0]
 1: call.fn r2, r1, [r0]
 2: ret r2
}
function f2 "main" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f1, [r0]
 1: ret r1
}
"#;

/// F2: compiling `main` speculates `make`, whose emission asks for `add`'s closure entry. Held, the entry waits for
/// `make` to be installed; otherwise the compile of `main` compiles it at once.
#[test]
fn a_speculated_unit_asks_for_its_closure_entries_only_when_installed() {
    for held in [true, false] {
        let mut runtime = runtime(CLOSURE);
        runtime.jit.compile_threads = 1;
        runtime.jit.cold.batching = Batching::Off;
        runtime.jit.cold.startup.held_closures = held;
        compile(&mut runtime, 2).unwrap();
        assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), vec![1], "make emitted ahead");
        let entry = runtime.jit.entries.get(&(0, Entry::Closure(1))).map_or(0, |slot| **slot);
        assert_eq!(entry == 0, held, "held {held}");
        assert!(runtime.jit.closure_requests.is_empty());
        assert_eq!(runtime.run_function_with(2, &[word::small(21).unwrap()], 2 << 20).unwrap(), word::small(42).unwrap());
        assert!(runtime.jit.entries[&(0, Entry::Closure(1))].ne(&Box::new(0)), "installed, make's request is compiled, held {held}");
    }
}

/// A unit compiled on the VM thread releases its requests at once: the closure entry exists after its compile.
#[test]
fn a_synchronous_compile_still_compiles_its_closure_entries() {
    let mut runtime = runtime(CLOSURE);
    runtime.jit.compile_threads = 0;
    compile(&mut runtime, 1).unwrap();
    assert!(runtime.jit.entries[&(0, Entry::Closure(1))].ne(&Box::new(0)));
    assert!(runtime.jit.closure_requests.is_empty());
}

/// Item 3: codegen in the thread's context gives the bytes a fresh context gives for the same function, whichever
/// function the thread compiled before; the context is left cleared, and the unit keeps the names its relocations use.
#[test]
fn reused_contexts_compile_the_same_code() {
    let mut runtime = runtime(CLOSURE);
    runtime.jit.compile_threads = 0;
    runtime.jit.cold.startup.reuse_contexts = true;
    for function in [1, 2, 0, 1] {
        let Emitted::Unit(mut unit) = emit_unit(&mut runtime, function, Entry::Body, Version::Ordinary).unwrap() else { panic!("published") };
        assert!(unit.reuse);
        let mut fresh = cranelift_codegen::Context::for_function(unit.context.func.clone());
        let isa = runtime.jit.module.isa();
        let expected = fresh.compile(isa, &mut Default::default()).unwrap().code_buffer().to_vec();
        let symbol = unit.symbol.clone();
        codegen(&runtime.jit, &mut unit, &symbol).unwrap();
        assert_eq!(unit.compiled().code_buffer(), &expected[..], "function {function}");
        assert_eq!(unit.context.func.params.user_named_funcs().len(), fresh.func.params.user_named_funcs().len());
        assert_eq!(COMPILER.with(|compiler| compiler.borrow().func.dfg.num_insts()), 0);
    }
    assert!(runtime.jit.cold.startup.frontend.is_some(), "the builder's context is kept");
    assert_eq!(runtime.run_function_with(2, &[word::small(4).unwrap()], 2 << 20).unwrap(), word::small(8).unwrap());
}

/// `main` calls `warm` always, `cold` only on its way to a trap, and `both` on either way.
const COLD: &str = r#"
sparrow 20
module "cold" "1.0.0"
type t0 int
type t1 bool
function f0 "warm" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f1 "cold" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f2 "both" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f3 "main" {
 registers [t0, t0, t1]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: int.cmp lt, r2, r0, r1
 2: br r2, @3, @6
 3: call r1, f1, [r0]
 4: call r1, f2, [r1]
 5: jmp @8
 6: call r1, f2, [r0]
 7: ret r1
 8: trap confirm, "never"
}
"#;

#[test]
fn a_callee_called_only_on_the_way_to_a_failure_is_cold() {
    let program = okkama_sparrow::assemble(COLD).unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(cold_callees(&program.functions[3]), vec![1]);
    assert!(cold_callees(&program.functions[0]).is_empty());
}

#[test]
fn speculation_passes_over_cold_callees() {
    for skip in [true, false] {
        let mut runtime = runtime(COLD);
        runtime.jit.compile_threads = 1;
        runtime.jit.cold.batching = Batching::Off;
        runtime.jit.cold.startup.skip_cold = skip;
        compile(&mut runtime, 3).unwrap();
        let expected = if skip { vec![0, 2] } else { vec![0, 1, 2] };
        assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), expected, "skip {skip}");
        assert_eq!(runtime.run_function_with(3, &[word::small(7).unwrap()], 2 << 20).unwrap(), word::small(7).unwrap());
    }
}

/// `p` calls `g`, then `f`, which calls `g`: `g` is published before `f` is called, so `f` emitted ahead is stale.
const STALE: &str = r#"
sparrow 20
module "stale" "1.0.0"
type t0 int
function f0 "g" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f1 "f" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
function f2 "p" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: call r1, f1, [r1]
 2: ret r1
}
"#;

#[test]
fn speculation_drops_a_unit_that_calls_one_emitted_ahead() {
    for skip in [true, false] {
        let mut runtime = runtime(STALE);
        runtime.jit.compile_threads = 1;
        runtime.jit.cold.batching = Batching::Off;
        runtime.jit.cold.startup.skip_stale = skip;
        compile(&mut runtime, 2).unwrap();
        let expected = if skip { vec![0] } else { vec![0, 1] };
        assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), expected, "skip {skip}");
        assert_eq!(runtime.run_function_with(2, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
        assert!(runtime.jit.pending.is_empty());
    }
}

/// `p` calls `x` (which calls `y`, which calls `z`) and then `w`, which calls `z`. Speculation from `p` reaches `x`,
/// `y` and `w`, never `z` (its small-int version is compiled at its call); when `z` is published, `y` and `w` are
/// stale and leave the pool.
const CHAIN: &str = r#"
sparrow 20
module "chain" "1.0.0"
type t0 int
function f0 "z" {
 registers [t0, t0]
 params [r0]
 result t0
 0: int.add r1, r0, r0
 1: ret r1
}
function f1 "y" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
function f2 "x" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f1, [r0]
 1: ret r1
}
function f3 "w" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
function f4 "p" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f2, [r0]
 1: call r1, f3, [r1]
 2: ret r1
}
"#;

#[test]
fn a_unit_emitted_ahead_leaves_the_pool_when_a_callee_it_calls_lazily_is_published() {
    for skip in [true, false] {
        let mut runtime = runtime(CHAIN);
        runtime.jit.compile_threads = 1;
        runtime.jit.cold.batching = Batching::Off;
        runtime.jit.cold.startup.skip_stale = skip;
        compile(&mut runtime, 4).unwrap();
        assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), vec![1, 2, 3], "skip {skip}");
        runtime.jit.pool.as_ref().unwrap().settle();
        compile(&mut runtime, 0).unwrap();
        let expected = if skip { vec![2] } else { vec![1, 2, 3] };
        assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), expected, "skip {skip}");
        assert_eq!(runtime.run_function_with(4, &[word::small(3).unwrap()], 2 << 20).unwrap(), word::small(12).unwrap());
    }
}

/// `sum` adds its argument to itself eight times over, with repeats Cranelift's optimizations fold; `count` loops.
const CHEAP: &str = r#"
sparrow 20
module "cheap" "1.0.0"
type t0 int
type t1 bool
function f0 "sum" {
 registers [t0, t0, t0, t0, t0]
 params [r0]
 result t0
 0: int.add r1, r0, r0
 1: int.add r2, r0, r0
 2: int.add r3, r1, r2
 3: int.add r1, r0, r0
 4: int.add r2, r0, r0
 5: int.add r4, r1, r2
 6: int.add r4, r3, r4
 7: ret r4
}
function f1 "count" {
 registers [t0, t0, t0, t1]
 params [r0]
 result t0
 0: const r1, int 0
 1: const r2, int 1
 2: int.cmp lt, r3, r1, r0
 3: br r3, @4, @6
 4: int.add r1, r1, r2
 5: jmp @2
 6: ret r1
}
"#;

/// Item 5 (off by default): with the switch, a unit without a loop and at least `n` CLIF instructions is compiled
/// without optimizations, one with a loop never; answers are the same.
#[test]
fn cheap_codegen_takes_only_loop_free_units() {
    let sizes = |cheap: Option<usize>| {
        let mut runtime = runtime(CHEAP);
        runtime.jit.compile_threads = 0;
        runtime.jit.small_ints = false;
        runtime.jit.cold.startup.cheap_isa = cheap.map(|_| cheap_target().unwrap());
        runtime.jit.cold.startup.cheap_codegen = cheap;
        assert_eq!(runtime.run_function_with(0, &[word::small(3).unwrap()], 2 << 20).unwrap(), word::small(24).unwrap());
        assert_eq!(runtime.run_function_with(1, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
        [0, 1].map(|function| {
            let address = runtime.invocations[function].code;
            let range = runtime.jit.ranges.iter().find(|(start, _)| *start == address).expect("registered");
            range.1 - range.0
        })
    };
    let (normal, cheap) = (sizes(None), sizes(Some(1)));
    assert_ne!(normal[0], cheap[0], "the loop-free unit is compiled cheaply");
    assert_eq!(normal[1], cheap[1], "the loop keeps the optimizing codegen");
    assert_eq!(sizes(Some(100_000)), normal, "below the size, nothing changes");
}

/// As `STALE`, with a `g` no call inlines (it loops): `f`'s call of the waiting `g` is lazy for sure, so `f` is not even
/// emitted ahead.
const STALE_LOOP: &str = r#"
sparrow 20
module "stale-loop" "1.0.0"
type t0 int
type t1 bool
function f0 "g" {
 registers [t0, t0, t1]
 params [r0]
 result t0
 0: const r1, int 0
 1: int.cmp lt, r2, r1, r0
 2: br r2, @3, @5
 3: move r1, r0
 4: jmp @1
 5: ret r1
}
function f1 "f" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
function f2 "p" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: call r1, f1, [r1]
 2: ret r1
}
"#;

#[test]
fn a_unit_known_stale_from_its_bytecode_is_not_emitted_ahead() {
    for skip in [true, false] {
        let mut runtime = runtime(STALE_LOOP);
        // `p` keeps its calls (or `f` would be inlined into it); `f` may inline, but not `g`, which loops.
        runtime.jit.no_inline = Chosen { all: false, symbols: ["p".to_string()].into() };
        runtime.jit.compile_threads = 1;
        // `g` waits as an ordinary unit, not as a small-int version compiled at its call.
        runtime.jit.small_ints = false;
        runtime.jit.cold.batching = Batching::Off;
        runtime.jit.cold.startup.skip_stale = skip;
        compile(&mut runtime, 2).unwrap();
        assert_eq!(runtime.jit.emitted.contains_key(&1), !skip, "skip {skip}");
        assert_eq!(runtime.run_function_with(2, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
    }
}

/// #457 with F2 (`SPARROW_CORE_CODE_BATCH=page`): `make` rides with `main`'s batch, placed but not published. Its
/// closure entry is asked for when it is published at its first call, not when its batch is installed.
#[test]
fn a_parked_rider_asks_for_its_closure_entries_when_it_is_published() {
    let mut runtime = runtime(CLOSURE);
    runtime.jit.compile_threads = 1;
    runtime.jit.cold.batching = Batching::Page;
    compile(&mut runtime, 2).unwrap();
    assert_eq!(runtime.jit.cold.parked.keys().copied().collect::<Vec<_>>(), vec![1], "make rides, parked");
    assert_eq!(runtime.jit.entries.get(&(0, Entry::Closure(1))).map_or(0, |slot| **slot), 0, "not asked for while parked");
    assert_eq!(runtime.run_function_with(2, &[word::small(21).unwrap()], 2 << 20).unwrap(), word::small(42).unwrap());
    assert!(runtime.jit.cold.parked.is_empty());
    assert!(runtime.jit.entries[&(0, Entry::Closure(1))].ne(&Box::new(0)), "published, make's closure entry is compiled");
}

/// Calls of the lazy-compile helper in `function`'s last emitted code.
fn lazy_sites(runtime: &Runtime, function: usize) -> usize {
    use cranelift_codegen::ir::{ExternalName, InstructionData};
    let func = &runtime.jit.emitted[&function];
    let compile = runtime.jit.helpers.compile.as_u32();
    func.layout.blocks().flat_map(|block| func.layout.block_insts(block)).filter(|&inst| {
        let InstructionData::Call { func_ref, .. } = func.dfg.insts[inst] else { return false };
        let ExternalName::User(name) = func.dfg.ext_funcs[func_ref].name else { return false };
        func.params.user_named_funcs()[name].index == compile
    }).count()
}

/// `p` calls `g` through a closure (a call no bytecode rule sees), then `f`, which calls `g`.
const HIDDEN: &str = r#"
sparrow 20
module "hidden" "1.0.0"
type t0 int
type t1 fn [t0] -> t0
function f0 "g" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f1 "f" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
function f2 "p" {
 registers [t0, t1, t0]
 params [r0]
 result t0
 0: fn.closure r1, f0, []
 1: call.fn r2, r1, [r0]
 2: call r2, f1, [r2]
 3: ret r2
}
"#;

/// The default switches still reach #1147's stale path: `f` is emitted ahead (its lazy call of `g` is no call the
/// rules can see coming), and `g` is published while the worker compiles `f` (a running unit cannot leave the pool;
/// the test publishes `g` with `skip_stale` off for that one compile, which is that case). At its call `f` is stale,
/// compiled again, and its code is the synchronous run's: a direct call of `g`.
#[test]
fn a_finished_unit_stale_at_its_first_call_is_compiled_again_as_a_synchronous_run_compiles_it() {
    let mut synchronous = runtime(HIDDEN);
    synchronous.jit.compile_threads = 0;
    assert_eq!(synchronous.run_function_with(2, &[word::small(6).unwrap()], 2 << 20).unwrap(), word::small(6).unwrap());
    let mut runtime = runtime(HIDDEN);
    runtime.jit.compile_threads = 1;
    runtime.jit.cold.batching = Batching::Off;
    assert!(runtime.jit.cold.startup.skip_stale && runtime.jit.cold.startup.skip_cold, "the default switches");
    compile(&mut runtime, 2).unwrap();
    assert!(runtime.jit.pending.contains_key(&1), "f emitted ahead");
    runtime.jit.pool.as_ref().unwrap().settle();
    runtime.jit.cold.startup.skip_stale = false;
    compile(&mut runtime, 0).unwrap();
    runtime.jit.cold.startup.skip_stale = true;
    assert!(runtime.jit.pending.contains_key(&1), "f, finished, still waits");
    assert_eq!(runtime.run_function_with(2, &[word::small(6).unwrap()], 2 << 20).unwrap(), word::small(6).unwrap());
    assert!(runtime.jit.pending.is_empty());
    assert_eq!(lazy_sites(&runtime, 1), 0, "f compiled again calls g directly");
    assert_eq!(lazy_sites(&synchronous, 1), 0);
    assert_eq!(runtime.jit.emitted[&1].dfg.num_insts(), synchronous.jit.emitted[&1].dfg.num_insts());
}

/// The same for a parked rider (#457) under the default switches: `g` and `f` ride with `p`; `g` is published first,
/// so `f`'s placed code is stale at its call and `f` is compiled again as a synchronous run compiles it.
#[test]
fn a_parked_rider_stale_at_its_first_call_is_compiled_again_as_a_synchronous_run_compiles_it() {
    let mut synchronous = runtime(STALE);
    synchronous.jit.compile_threads = 0;
    assert_eq!(synchronous.run_function_with(2, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
    let mut runtime = runtime(STALE);
    runtime.jit.compile_threads = 1;
    runtime.jit.cold.batching = Batching::Page;
    assert!(runtime.jit.cold.startup.skip_stale && runtime.jit.cold.startup.skip_cold, "the default switches");
    compile(&mut runtime, 2).unwrap();
    assert_eq!(runtime.jit.cold.parked.keys().copied().collect::<Vec<_>>(), vec![0, 1]);
    let placed = runtime.jit.cold.parked[&1].address;
    assert_eq!(runtime.run_function_with(2, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
    assert_ne!(runtime.invocations[1].code, placed, "the stale placed code was not published");
    assert_eq!(lazy_sites(&runtime, 1), 0);
    assert_eq!(runtime.jit.emitted[&1].dfg.num_insts(), synchronous.jit.emitted[&1].dfg.num_insts());
}
