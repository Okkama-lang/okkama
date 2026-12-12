//! #457: code batches. A first compile is finalized with the static callees whose code fits in the room left on
//! its last page; they are placed, not published, until their first call. What must hold: placed code shares the
//! caller's page and commits none; a placed function is published only at its first call, and one never called
//! stays unpublished; a callee's compile failure comes at its own call, never at its caller's compile; a placed
//! function stale at its call (a callee it left lazy was published since) is compiled again; results and call
//! dispatch are those of unbatched compiles, under GC stress too, and the interpreter gives the same results.
use super::*;

/// `main(n)` calls `one`, which calls `two`, which calls `text`; `text` holds a string across a call of
/// `identity`. `never` is called only when `n` is over 1000. Expected: `main(n)` = 2 × digits(n) + n + 3, plus 100
/// over 1000.
const BATCH: &str = r#"
sparrow 20
module "batch" "1.0.0"
type t0 int
type t1 str
type t2 bool
function f0 "main" {
 registers [t0, t0, t2, t0]
 params [r0]
 result t0
 0: call r1, f1, [r0]
 1: const r3, int 1000
 2: int.cmp gt, r2, r0, r3
 3: br r2, @4, @5
 4: call r1, f4, [r1]
 5: ret r1
}
function f1 "one" {
 registers [t0, t0, t0]
 params [r0]
 result t0
 0: call r1, f2, [r0]
 1: const r2, int 1
 2: int.add r1, r1, r2
 3: ret r1
}
function f2 "two" {
 registers [t0, t0, t0]
 params [r0]
 result t0
 0: call r1, f3, [r0]
 1: const r2, int 2
 2: int.add r1, r1, r2
 3: ret r1
}
function f3 "text" {
 registers [t0, t1, t0, t1, t0]
 params [r0]
 result t0
 0: cvt r1, r0
 1: call r2, f5, [r0]
 2: str.concat r3, r1, r1
 3: str.len r4, r3
 4: int.add r4, r4, r2
 5: ret r4
}
function f4 "never" {
 registers [t0, t0, t0]
 params [r0]
 result t0
 0: call r1, f5, [r0]
 1: const r2, int 100
 2: int.add r1, r1, r2
 3: ret r1
}
function f5 "identity" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
"#;

fn expected(n: i64) -> i64 {
    2 * n.to_string().len() as i64 + n + 3 + if n > 1000 { 100 } else { 0 }
}

fn runtime(text: &str, threads: u8, batching: Batching) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(text).unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::verified(program).unwrap()).unwrap());
    runtime.jit.compile_threads = threads;
    runtime.jit.cold.batching = batching;
    // Calls stay calls: inlining would fold the callees into their callers.
    runtime.jit.no_inline = Chosen { all: true, ..Chosen::default() };
    runtime
}

fn run(runtime: &mut Box<Runtime>, n: i64) -> Result<i64, Error> {
    runtime.run_function_with(0, &[word::small(n).unwrap()], 2 << 20).map(|result| word::small_value(result).unwrap())
}

fn page_of(address: u64) -> u64 {
    address / crate::code_memory::page() as u64
}

fn parked(runtime: &Runtime) -> Vec<usize> {
    runtime.jit.cold.parked.keys().copied().collect()
}

/// Calls of the lazy-compile helper in `function`'s emitted code: its call sites that dispatch through the table.
fn lazy_sites(runtime: &Runtime, function: usize) -> usize {
    use cranelift_codegen::ir::{ExternalName, InstructionData};
    let func = &runtime.jit.emitted[&function];
    let compile = runtime.jit.helpers.compile.as_u32();
    func.layout
        .blocks()
        .flat_map(|block| func.layout.block_insts(block))
        .filter(|&inst| {
            let InstructionData::Call { func_ref, .. } = func.dfg.insts[inst] else { return false };
            let ExternalName::User(name) = func.dfg.ext_funcs[func_ref].name else { return false };
            func.params.user_named_funcs()[name].index == compile
        })
        .count()
}

#[test]
fn a_first_call_places_its_callees_on_its_page_and_publishes_only_itself() {
    for threads in [1, 2] {
        let mut runtime = runtime(BATCH, threads, Batching::Page);
        let main = compile(&mut runtime, 0).unwrap();
        assert_eq!(runtime.invocations[0].code, main);
        assert_eq!(parked(&runtime), vec![1, 2, 3, 4, 5], "threads {threads}: every callee fits");
        for (function, entry) in &runtime.jit.cold.parked {
            assert_eq!(runtime.invocations[*function].code, 0, "f{function} published before its first call");
            assert_eq!(page_of(entry.address), page_of(main), "f{function} is not on its caller's page");
        }
        // One range per function, none overlapping.
        assert_eq!(runtime.jit.ranges.len(), 6);
        assert!(runtime.jit.ranges.windows(2).all(|pair| pair[0].1 <= pair[1].0), "{:x?}", runtime.jit.ranges);
        assert!(runtime.jit.pending.is_empty(), "every unit speculation emitted was placed");
    }
}

#[test]
fn a_rider_is_published_at_its_first_call_and_one_never_called_stays_placed() {
    let mut runtime = runtime(BATCH, 1, Batching::Page);
    compile(&mut runtime, 0).unwrap();
    let placed: BTreeMap<usize, u64> = runtime.jit.cold.parked.iter().map(|(&function, entry)| (function, entry.address)).collect();
    assert_eq!(run(&mut runtime, 7).unwrap(), expected(7));
    for function in [1, 2, 3, 5] {
        assert_eq!(runtime.invocations[function].code, placed[&function], "f{function} runs its placed code");
    }
    assert_eq!(runtime.invocations[4].code, 0, "`never` was not called");
    assert_eq!(parked(&runtime), vec![4]);
    // `never` left its call of `identity` lazy, and `identity` has been published since: placed code stale at its
    // first call is not published; `never` is compiled again, calling `identity` directly.
    assert_eq!(run(&mut runtime, 12345).unwrap(), expected(12345));
    assert_ne!(runtime.invocations[4].code, 0);
    assert_ne!(runtime.invocations[4].code, placed[&4]);
    assert_eq!(lazy_sites(&runtime, 4), 0);
    assert!(runtime.jit.cold.parked.is_empty());
}

/// Every mode, with and without a worker and under GC stress: the results, and each function's dispatch (its call
/// sites through the table), are those of compiles without batches.
#[test]
fn batches_keep_the_results_and_the_dispatch_of_unbatched_compiles() {
    let sites = |runtime: &Runtime| (0..6).map(|function| lazy_sites(runtime, function)).collect::<Vec<_>>();
    let mut reference = runtime(BATCH, 0, Batching::Off);
    for n in [7, 12345] {
        assert_eq!(run(&mut reference, n).unwrap(), expected(n));
    }
    let reference = sites(&reference);
    for batching in [Batching::Off, Batching::Callees, Batching::Page] {
        for threads in [0, 1] {
            for stress in [false, true] {
                let mut runtime = runtime(BATCH, threads, batching);
                runtime.heap.set_stress(stress);
                for n in [7, 12345] {
                    assert_eq!(run(&mut runtime, n).unwrap(), expected(n), "{batching:?}, threads {threads}, stress {stress}");
                }
                assert_eq!(sites(&runtime), reference, "{batching:?}, threads {threads}, stress {stress}");
                let pages: std::collections::BTreeSet<u64> = (0..6).map(|f| page_of(runtime.invocations[f].code)).collect();
                if batching == Batching::Off || threads == 0 {
                    assert_eq!(pages.len(), 6, "{batching:?}, threads {threads}: a page per function without batches");
                } else {
                    assert!(pages.len() < 6, "{batching:?}: no function shared a page");
                }
            }
        }
    }
}

#[test]
fn the_interpreter_gives_the_batched_results() {
    for n in [7, 12345] {
        let mut interpreter = runtime(BATCH, 1, Batching::Page);
        interpreter.use_engine(crate::Engine::Interpreter);
        assert_eq!(run(&mut interpreter, n).unwrap(), expected(n));
        assert!(interpreter.invocations.iter().all(|entry| entry.code == 0) && interpreter.jit.cold.parked.is_empty());
        let mut jit = runtime(BATCH, 1, Batching::Page);
        jit.use_engine(crate::Engine::Jit);
        assert_eq!(run(&mut jit, n).unwrap(), expected(n));
    }
}

/// A callee whose compile fails is not placed: its caller compiles and runs, and the error comes at the callee's
/// first call, as without batches; never, when it is not called.
#[test]
fn a_callee_that_fails_to_compile_fails_at_its_first_call_not_at_its_callers_compile() {
    for (refused, symbol) in [(4, "never"), (3, "text")] {
        for batching in [Batching::Off, Batching::Callees, Batching::Page] {
            let mut runtime = runtime(BATCH, 1, batching);
            runtime.jit.cold.refused.insert(refused);
            compile(&mut runtime, 0).unwrap();
            assert!(!runtime.jit.cold.parked.contains_key(&refused), "{batching:?}: the refused f{refused} was placed");
            if refused == 4 {
                assert_eq!(run(&mut runtime, 7).unwrap(), expected(7), "{batching:?}");
            }
            let error = run(&mut runtime, 12345).unwrap_err();
            assert!(error.0.contains(&format!("{symbol}: refused by the test")), "{batching:?}: {}", error.0);
            assert_eq!(runtime.invocations[refused].code, 0);
        }
    }
}

/// `even` and `odd` call each other: `odd`'s code, emitted before `even` is published, calls it lazily, so placed
/// it would be stale at its first call. It waits for its call instead, as a speculation's unit does.
#[test]
fn a_callee_that_calls_its_caller_back_waits_for_its_own_call() {
    const MUTUAL: &str = r#"
sparrow 20
module "mutual" "1.0.0"
type t0 int
type t1 bool
function f0 "even" {
 registers [t0, t1, t0, t0]
 params [r0]
 result t0
 0: const r2, int 0
 1: int.cmp eq, r1, r0, r2
 2: br r1, @3, @5
 3: const r3, int 1
 4: ret r3
 5: const r3, int 1
 6: int.sub r3, r0, r3
 7: call r3, f1, [r3]
 8: ret r3
}
function f1 "odd" {
 registers [t0, t1, t0, t0]
 params [r0]
 result t0
 0: const r2, int 0
 1: int.cmp eq, r1, r0, r2
 2: br r1, @3, @5
 3: const r3, int 0
 4: ret r3
 5: const r3, int 1
 6: int.sub r3, r0, r3
 7: call r3, f0, [r3]
 8: ret r3
}
"#;
    let mut runtime = runtime(MUTUAL, 1, Batching::Page);
    // #1404's `skip_stale` would not emit this stale unit ahead at all (`startup_tests`); here the path it takes when
    // it is emitted ahead.
    runtime.jit.cold.startup.skip_stale = false;
    compile(&mut runtime, 0).unwrap();
    assert!(runtime.jit.cold.parked.is_empty());
    assert!(runtime.jit.pending.contains_key(&1), "`odd` waits for its call");
    for (n, parity) in [(10, 1), (7, 0)] {
        assert_eq!(runtime.run_function_with(0, &[word::small(n).unwrap()], 2 << 20).unwrap(), word::small(parity).unwrap());
    }
    // `odd` was compiled at its call, with a direct call of the published `even`.
    assert_eq!(lazy_sites(&runtime, 1), 0);
}

/// `p` calls `g`, then `f`, and `f` calls `g` (`ready_callees_tests::STALE`). Both are placed with `p`; `g` is
/// published first, so `f`'s placed code, which calls `g` lazily, is stale at `f`'s first call: `f` is compiled
/// again, with a direct call, under a definition of its own.
#[test]
fn a_placed_function_stale_at_its_first_call_is_compiled_again() {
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
    let mut runtime = runtime(STALE, 1, Batching::Page);
    compile(&mut runtime, 2).unwrap();
    assert_eq!(parked(&runtime), vec![0, 1]);
    let placed = runtime.jit.cold.parked[&1].address;
    assert_eq!(runtime.run_function_with(2, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
    assert!(runtime.jit.cold.parked.is_empty());
    assert_ne!(runtime.invocations[1].code, placed, "the stale placed code was published");
    assert_eq!(lazy_sites(&runtime, 1), 0, "`f` compiled again calls `g` directly");
    assert_eq!(runtime.run_function_with(1, &[word::small(9).unwrap()], 2 << 20).unwrap(), word::small(9).unwrap());
}

/// Placed code was made where background codegen was allowed; a memory budget since makes the function compile
/// at its call under that budget, as without batches (the placed code stays unused).
#[test]
fn a_budget_set_after_the_batch_compiles_the_callee_under_it() {
    let mut runtime = runtime(BATCH, 1, Batching::Page);
    compile(&mut runtime, 0).unwrap();
    assert!(runtime.jit.cold.parked.contains_key(&1));
    runtime.limits.memory = Some(1);
    runtime.limits.memory_scope = crate::budget::MemoryScope::Runtime;
    let error = run(&mut runtime, 7).unwrap_err();
    assert!(error.0.starts_with("one: compiling it would take more than 0 bytes"), "{}", error.0);
    assert_eq!(runtime.invocations[1].code, 0);
}

/// A chain f0 → f1 → … → f(n−1) whose links have `adds` int additions each (more code per link).
fn chain(n: usize, adds: usize) -> String {
    let mut text = String::from("sparrow 20\nmodule \"chain\" \"1.0.0\"\ntype t0 int\n");
    for function in 0..n {
        let call = if function + 1 < n { format!(" 0: call r1, f{}, [r0]\n", function + 1) } else { " 0: move r1, r0\n".into() };
        let body: String = (0..adds).map(|add| format!(" {}: int.add r1, r1, r2\n", add + 2)).collect();
        text += &format!(
            "function f{function} \"m{function}\" {{\n registers [t0, t0, t0]\n params [r0]\n result t0\n{call} 1: const r2, int 1\n{body} {}: ret r1\n}}\n",
            adds + 2
        );
    }
    text
}

/// At most `RIDERS` callees ride with one caller, whatever room is left. Riders are taken in order while they fit
/// in the last page, so on 4 KiB pages (x86_64 Linux) the room ends first; on 16 KiB pages (Apple Silicon) the
/// cap does.
#[test]
fn a_batch_takes_at_most_its_riders() {
    const N: usize = 40;
    let mut runtime = runtime(&chain(N, 1), 1, Batching::Page);
    let first = compile(&mut runtime, 0).unwrap();
    let riders = parked(&runtime);
    assert!(!riders.is_empty() && riders.len() <= RIDERS, "{riders:?}");
    assert_eq!(riders, (1..=riders.len()).collect::<Vec<_>>(), "riders are the chain's next functions, in order");
    if crate::code_memory::page() >= 16 << 10 {
        assert_eq!(riders.len(), RIDERS, "a 16 KiB page holds the whole cap of this chain");
    }
    assert!(runtime.jit.cold.parked.values().all(|entry| page_of(entry.address) == page_of(first)));
    assert!(runtime.jit.cold.parked.values().all(|entry| entry.address % RIDER_ALIGNMENT == 0), "a rider off its cache line");
    assert_eq!(runtime.run_function_with(0, &[word::small(0).unwrap()], 8 << 20).unwrap(), word::small(N as i64).unwrap());
    // Pages for the chain: one per batch, not one per function.
    let pages: std::collections::BTreeSet<u64> = (0..N).map(|f| page_of(runtime.invocations[f].code)).collect();
    assert!(pages.len() < N / 4, "{} pages for {N} functions", pages.len());
}

/// A rider never commits a page: the first callee whose code does not fit in the room ends the batch and waits
/// for its call in the pool, compiled.
#[test]
fn a_batch_ends_at_the_first_callee_that_does_not_fit_its_page() {
    // Links of about 60 checked additions: a page holds a few of them at most.
    const N: usize = 40;
    let mut runtime = runtime(&chain(N, 60), 1, Batching::Page);
    let first = compile(&mut runtime, 0).unwrap();
    let placed = runtime.jit.cold.parked.len();
    assert!(placed < RIDERS, "{placed} placed: the room never ran out");
    assert_eq!(parked(&runtime), (1..=placed).collect::<Vec<_>>());
    assert!(runtime.jit.cold.parked.values().all(|entry| page_of(entry.address) == page_of(first)));
    assert!(runtime.jit.pending.contains_key(&(placed + 1)), "pending: {:?}", runtime.jit.pending.keys().collect::<Vec<_>>());
    assert_eq!(runtime.run_function_with(0, &[word::small(0).unwrap()], 8 << 20).unwrap(), word::small((60 * N) as i64).unwrap());
}

/// Membership and order of a batch depend on the program and the order of demands only, never on how far the
/// worker got: the riders' offsets from their caller are the same in every run, with one worker or several.
#[test]
fn riders_are_placed_alike_however_far_the_worker_got() {
    // Demand the chain's links in order; each demand of an unplaced link places its riders. The layout: per
    // demand, its riders and their offsets from it.
    let layout = |threads: u8| {
        let mut runtime = runtime(&chain(40, 1), threads, Batching::Callees);
        let mut layout = Vec::new();
        let mut next = 0;
        while next < 20 {
            let address = compile(&mut runtime, next).unwrap();
            let riders: Vec<(usize, u64)> =
                runtime.jit.cold.parked.iter().map(|(&function, entry)| (function, entry.address - address)).collect();
            for &(function, _) in &riders {
                compile(&mut runtime, function).unwrap();
            }
            next = riders.last().map_or(next, |rider| rider.0) + 1;
            layout.push((next, riders));
        }
        layout
    };
    let reference = layout(1);
    assert!(reference.iter().any(|(_, riders)| !riders.is_empty()), "nothing rode: {reference:?}");
    for threads in [1, 2, 4] {
        for _ in 0..5 {
            assert_eq!(layout(threads), reference, "threads {threads}");
        }
    }
}

/// Riders' code ranges and stack maps are registered with the batch, before any of them can run.
#[test]
fn riders_are_registered_before_their_first_call() {
    let mut runtime = runtime(BATCH, 1, Batching::Page);
    compile(&mut runtime, 0).unwrap();
    let text = runtime.jit.cold.parked[&3].address;
    for entry in runtime.jit.cold.parked.values() {
        assert!(runtime.jit.in_code(entry.address));
    }
    // `text` holds its string across its call of `identity`: a stack map in its range.
    let end = runtime.jit.ranges.iter().find(|range| range.0 == text).unwrap().1;
    assert!(runtime.jit.maps.iter().any(|(at, _, slots)| (text..end).contains(at) && !slots.is_empty()));
}

/// #933 holds for every demanded function: it starts at the shift past a page of its own; its riders follow it,
/// each on a cache line of its own.
#[test]
fn a_demanded_function_keeps_its_page_and_shift_and_riders_follow_it() {
    for shift in [0, 64, 1024] {
        let mut runtime = runtime(BATCH, 1, Batching::Page);
        // Nothing is compiled yet: the JIT can be replaced by one with another shift.
        let mut jit = Jit::with_code_shift(shift).unwrap();
        jit.compile_threads = 1;
        jit.cold.batching = Batching::Page;
        jit.no_inline = Chosen { all: true, ..Chosen::default() };
        runtime.jit = jit;
        let main = compile(&mut runtime, 0).unwrap();
        assert_eq!(main as usize % crate::code_memory::page(), shift, "shift {shift}");
        assert_eq!(parked(&runtime), vec![1, 2, 3, 4, 5]);
        for entry in runtime.jit.cold.parked.values() {
            assert!(entry.address > main && entry.address % RIDER_ALIGNMENT == 0, "shift {shift}");
        }
        assert_eq!(run(&mut runtime, 12345).unwrap(), expected(12345));
    }
}
