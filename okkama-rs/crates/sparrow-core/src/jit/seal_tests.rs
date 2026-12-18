//! #1182: blocks sealed as their last predecessor is emitted (`SPARROW_CORE_SEAL=early`). A loop-invariant traced
//! register live across a call keeps no loop-header parameter, so nothing stores it at the header on every turn:
//! in a plain loop, with an `if` inside, around an inlined callee, in nested loops and in a loop whose header is
//! pc 0. A handler target stays open to the end. The guards refuse a broken schedule (test-only faults), and every
//! function gives the interpreter's result, also under collector stress.
use super::seal::{FAULT, Fault, SealPlan, SealPolicy, block_params, seal_order};
use super::*;

const PRELUDE: &str = "sparrow 21\nmodule \"seal\" \"1.0.0\"\ntype t0 int\ntype t1 bool\ntype t2 str\ntype t3 failure\n";

/// f0 `spin` counts its argument down (a loop, so it is never inlined: a real call, a safepoint); f1 `twice` is
/// small and loop-free (inlined).
const CALLEES: &str = r#"function f0 "spin" {
 registers [t0, t0, t1]
 params [r0]
 result t0
 0: const r1, int 0
 1: int.cmp le, r2, r0, r1
 2: br r2, @6, @3
 3: const r1, int 1
 4: int.sub r0, r0, r1
 5: jmp @0
 6: ret r0
}
function f1 "twice" {
 registers [t0, t0]
 params [r0]
 result t0
 0: int.add r1, r0, r0
 1: ret r1
}
"#;

/// The functions under test, f2 on, each taking a count `r1` (and "header at 0" a string `r0` first). `r0` is a
/// heap string made before the loop and left alone inside it: loop-invariant, live across every call, returned
/// doubled. The loops are tested at the bottom (`br … @header`), so the latch instruction has blocks of its own.
const FUNCTIONS: [(&str, &str); 6] = [
    (
        "loop",
        r#" registers [t2, t0, t0, t1, t0, t0]
 params [r1]
 result t2
 0: const r0, str "kept"
 1: str.concat r0, r0, r0
 2: const r2, int 0
 3: call r4, f0, [r2]
 4: const r5, int 1
 5: int.add r2, r2, r5
 6: int.cmp lt, r3, r2, r1
 7: br r3, @3, @8
 8: str.concat r0, r0, r0
 9: ret r0
"#,
    ),
    (
        "if in loop",
        r#" registers [t2, t0, t0, t1, t0, t0, t1]
 params [r1]
 result t2
 0: const r0, str "kept"
 1: str.concat r0, r0, r0
 2: const r2, int 0
 3: int.cmp eq, r6, r2, r1
 4: br r6, @5, @7
 5: call r4, f0, [r2]
 6: jmp @8
 7: call r4, f0, [r1]
 8: const r5, int 1
 9: int.add r2, r2, r5
 10: int.cmp lt, r3, r2, r1
 11: br r3, @3, @12
 12: str.concat r0, r0, r0
 13: ret r0
"#,
    ),
    (
        "inlined",
        r#" registers [t2, t0, t0, t1, t0, t0]
 params [r1]
 result t2
 0: const r0, str "kept"
 1: str.concat r0, r0, r0
 2: const r2, int 0
 3: call r4, f1, [r2]
 4: call r4, f0, [r4]
 5: const r5, int 1
 6: int.add r2, r2, r5
 7: int.cmp lt, r3, r2, r1
 8: br r3, @3, @9
 9: str.concat r0, r0, r0
 10: ret r0
"#,
    ),
    (
        "nested",
        r#" registers [t2, t0, t0, t1, t0, t0, t0]
 params [r1]
 result t2
 0: const r0, str "kept"
 1: str.concat r0, r0, r0
 2: const r2, int 0
 3: const r6, int 0
 4: call r4, f0, [r6]
 5: const r5, int 1
 6: int.add r6, r6, r5
 7: int.cmp lt, r3, r6, r1
 8: br r3, @4, @9
 9: int.add r2, r2, r5
 10: int.cmp lt, r3, r2, r1
 11: br r3, @3, @12
 12: str.concat r0, r0, r0
 13: ret r0
"#,
    ),
    (
        "header at 0",
        r#" registers [t2, t0, t0, t1, t0, t0]
 params [r0, r1]
 result t2
 0: call r4, f0, [r1]
 1: const r5, int 1
 2: int.sub r1, r1, r5
 3: const r2, int 0
 4: int.cmp lt, r3, r2, r1
 5: br r3, @0, @6
 6: str.concat r0, r0, r0
 7: ret r0
"#,
    ),
    (
        "handler",
        r#" registers [t2, t0, t0, t1, t0, t0, t3]
 params [r1]
 result t2
 handler 3 8 @10 r6
 0: const r0, str "kept"
 1: str.concat r0, r0, r0
 2: const r2, int 0
 3: call r4, f0, [r2]
 4: const r5, int 1
 5: int.add r2, r2, r5
 6: int.cmp lt, r3, r2, r1
 7: br r3, @3, @8
 8: str.concat r0, r0, r0
 9: ret r0
 10: ret r0
"#,
    ),
];

/// The stored block parameters each function needs: the loop counters are traced (an int may be a big one) and
/// redefined on every turn, so each has two, its header's and the join after `int.add`'s (or `int.sub`'s) overflow
/// path; "inlined" also stores the inlined callee's result at `ok`, live across the call after it.
const CARRIED: [(&str, u64); 6] =
    [("loop", 2), ("if in loop", 2), ("inlined", 3), ("nested", 4), ("header at 0", 2), ("handler", 2)];

fn program() -> String {
    let mut text = format!("{PRELUDE}{CALLEES}");
    for (index, (name, body)) in FUNCTIONS.iter().enumerate() {
        text.push_str(&format!("function f{} \"{name}\" {{\n{body}}}\n", index + 2));
    }
    text
}

fn index(name: &str) -> usize {
    2 + FUNCTIONS.iter().position(|(n, _)| *n == name).unwrap()
}

fn runtime(policy: SealPolicy) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(&program()).expect("verifies");
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    runtime.jit.seal = policy;
    runtime
}

/// Compile `name` under `policy` with `fault`: (block parameters, those stored as stack-map definitions in their own
/// block) of its CLIF, or the compile's error.
fn compiled(name: &str, policy: SealPolicy, fault: Fault) -> Result<(u64, u64), String> {
    FAULT.with(|cell| cell.set(fault));
    let mut runtime = runtime(policy);
    let result = compile(&mut runtime, index(name));
    FAULT.with(|cell| cell.set(Fault::None));
    result.map_err(|error| error.0)?;
    Ok(block_params(&runtime.jit.emitted[&index(name)]))
}

fn stored(name: &str, policy: SealPolicy, fault: Fault) -> u64 {
    compiled(name, policy, fault).unwrap_or_else(|error| panic!("{name}: {error}")).1
}

/// Early sealing leaves only the loop-carried counters stored at the headers; late sealing also stores `r0` (and,
/// around the inlined call, every register live across it).
#[test]
fn a_loop_invariant_root_keeps_no_stored_header_parameter() {
    for (name, carried) in CARRIED {
        assert_eq!(stored(name, SealPolicy::Early, Fault::None), carried, "{name}: early");
        assert!(stored(name, SealPolicy::Late, Fault::None) > carried, "{name}: late keeps the invariant's parameter");
    }
}

/// Mutation of the order: a header sealed before its latch's own blocks resolves the back edge's value as one of
/// their open parameters, and keeps its own.
#[test]
fn headers_sealed_before_the_latch_blocks_keep_the_parameter() {
    for (name, carried) in CARRIED {
        assert!(stored(name, SealPolicy::Early, Fault::HeadersBeforeOwnBlocks) > carried, "{name}");
    }
}

/// Mutation of the header lookup: without it, `r0`, first used after the loop, is looked up from there through a
/// join inside the loop, and the header keeps a trivial parameter for it.
#[test]
fn without_the_header_lookup_the_parameter_comes_back() {
    assert!(stored("loop", SealPolicy::Early, Fault::NoHeaderLookup) > 2);
}

/// Mutation of the unreachable `fail`: an inlined callee that cannot fail still gets the caller's check, whose zero
/// registers meet the callee's result at `ok`.
#[test]
fn an_unreachable_inline_fail_is_not_emitted() {
    assert!(stored("inlined", SealPolicy::Early, Fault::EmitDeadInlineFail) > 3);
}

/// A handler target is held to the end of emission; a loop header waits for its last jump; a forward target is
/// sealed on arrival; nested headers follow their own latches.
#[test]
fn the_plan_holds_handler_targets_and_waits_for_back_edges() {
    let program = okkama_sparrow::assemble(&program()).expect("verifies");
    let source = &program.functions[index("handler")];
    let plan = SealPlan::new(source, &leaders(source), &[], false);
    assert!(plan.held(10), "the handler target");
    assert!(!plan.on_arrival(3), "the loop header waits for @7");
    assert!(plan.on_arrival(8), "the loop exit");
    let source = &program.functions[index("nested")];
    let plan = SealPlan::new(source, &leaders(source), &[], false);
    assert_eq!(plan.headers_after(8), [4], "the inner header after the inner latch");
    assert_eq!(plan.headers_after(11), [3], "the outer header after the outer latch");
}

/// #1529: a small-int version repeats a loop's test at the back edge (#1526), so that edge enters the body: the body is
/// the block that waits for it, and the header is complete on arrival. An inner loop left from its back edge reaches
/// the outer header from there.
#[test]
fn a_repeated_test_makes_the_body_wait_for_the_back_edge() {
    let text = "sparrow 21\nmodule \"repeats\" \"1.0.0\"\ntype t0 int\ntype t1 bool\nfunction f0 \"loop\" {\n \
                registers [t0, t0, t1]\n params [r0]\n result t0\n 0: const r1, int 0\n 1: int.cmp lt, r2, r1, r0\n \
                2: br r2, @3, @8\n 3: int.add r1, r1, r0\n 4: int.cmp lt, r2, r1, r0\n 5: br r2, @6, @1\n \
                6: int.add r1, r1, r0\n 7: jmp @4\n 8: ret r1\n}\n";
    let program = okkama_sparrow::assemble(text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let source = &program.functions[0];
    let general = SealPlan::new(source, &leaders(source), &[], false);
    assert_eq!((general.headers_after(5), general.headers_after(7)), (&[1][..], &[4][..]));
    let small = SealPlan::new(source, &leaders(source), &[], true);
    assert_eq!(small.headers_after(5), [3], "the outer body after the edge back to the outer test");
    assert_eq!(small.headers_after(7), [6, 1], "the inner body, and the outer header, which the inner test reaches");
    assert!(small.on_arrival(4) && small.on_arrival(8));
}

/// The jump-time guard: with every leader sealed on arrival, the back edge to a sealed header is refused with an
/// error naming the function and the jump, not compiled.
#[test]
fn a_jump_to_a_sealed_leader_is_refused() {
    let error = compiled("loop", SealPolicy::Early, Fault::LeadersOnArrival).expect_err("refused");
    assert!(error.contains("loop:7: a jump to @3, whose block is already sealed"), "{error}");
    // Late sealing has no early seals to break.
    assert!(compiled("loop", SealPolicy::Late, Fault::LeadersOnArrival).is_ok());
}

/// The end-of-emission check: a shared failure exit recorded as sealed when made, then jumped to again, is refused.
#[test]
fn a_branch_into_a_block_after_its_seal_is_refused() {
    let error = compiled("loop", SealPolicy::Early, Fault::ExitsAtBirth).expect_err("refused");
    assert!(error.contains("made after that block was sealed"), "{error}");
    assert!(error.starts_with("loop:"), "{error}");
}

fn run(name: &str, engine: crate::Engine, policy: SealPolicy, stress: bool) -> String {
    let name = name.to_owned();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let mut runtime = runtime(policy);
            runtime.use_engine(engine);
            runtime.heap.set_stress(stress);
            let count = word::small(3).unwrap();
            let args: Vec<Word> = if name == "header at 0" {
                let text = runtime.heap.allocate_text("p");
                vec![text, count]
            } else {
                vec![count]
            };
            let word = runtime.run_function_with(index(&name), &args, crate::STACK_BYTES).unwrap();
            runtime.heap.text(word).to_owned()
        })
        .unwrap()
        .join()
        .unwrap()
}

/// Every function gives the interpreter's result under both schedules, also when the collector runs at every
/// safepoint (a root the stack maps missed would be freed and reused).
#[test]
fn every_schedule_gives_the_interpreters_results() {
    for (name, _) in FUNCTIONS {
        let interpreted = run(name, crate::Engine::Interpreter, SealPolicy::Late, false);
        let expected = if name == "header at 0" { "pp" } else { "keptkeptkeptkept" };
        assert_eq!(interpreted, expected, "{name}");
        for policy in [SealPolicy::Early, SealPolicy::Late] {
            for stress in [false, true] {
                assert_eq!(run(name, crate::Engine::Jit, policy, stress), interpreted, "{name}: {policy:?}, stress {stress}");
            }
        }
    }
}

/// An instruction's own blocks: a join made before its predecessors is sealed after them (the frontend never revisits
/// a parameter it kept); in a cycle the block entered from outside goes last, an inner cycle's entry before an outer
/// one's.
#[test]
fn an_instructions_blocks_are_sealed_after_their_predecessors() {
    // merge (0) made first, then direct (1) and resolve (2), both jumping to it; the start block enters 1 and 2.
    assert_eq!(seal_order(&[vec![], vec![0], vec![0]], &[2, 1, 1]), [1, 2, 0]);
    // A header (0), entered from outside and from its body (1).
    assert_eq!(seal_order(&[vec![1], vec![0]], &[2, 1]), [1, 0]);
    // Outer header 0, inner header 1, inner body 2 (back to 1, on to 3), outer latch 3 (back to 0).
    assert_eq!(seal_order(&[vec![1], vec![2], vec![1, 3], vec![0]], &[2, 2, 1, 1]), [2, 3, 1, 0]);
    // A cycle nothing enters: sealed all the same.
    assert_eq!(seal_order(&[vec![1], vec![0]], &[1, 1]).len(), 2);
}
