//! #1184: float groups. The sink rule on its own (`float_sinks`, `float_group_end`), then whole runs: the JIT under
//! `SPARROW_CORE_FLOAT_GROUPS=0` (today's code, the control), `all` and `sinks`, against the
//! interpreter. Results, failure texts and traces must be equal everywhere; the emitted code must hold one finiteness
//! test per group where groups are on.
use super::float_group::{FloatGroups, float_group_end, float_sinks};
use super::*;
use crate::program::Loaded;
use cranelift_codegen::ir::InstructionData;

const MODES: [FloatGroups; 3] = [FloatGroups::Off, FloatGroups::All, FloatGroups::Sinks];

/// A float constant operand.
fn f(x: f64) -> String {
    format!("float {:#018x}", x.to_bits())
}

/// A module with types t0 float, t1 bool, t2 failure, t3 int and `functions` (f0 first).
fn module(functions: &str) -> String {
    format!("sparrow 20\nmodule \"float-groups\" \"1.0.0\"\ntype t0 float\ntype t1 bool\ntype t2 failure\ntype t3 int\n{functions}")
}

/// What a call shows: the result's bits or the failure text, and the uncaught trace as (function, pc).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Outcome {
    result: Result<u64, String>,
    trace: Vec<(u32, u32)>,
}

/// A runtime for `source`: the interpreter (`None`) or the JIT with `mode`.
fn runtime(source: &str, mode: Option<FloatGroups>, small_ints: bool) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(source).unwrap_or_else(|e| panic!("{e}\n{source}"));
    let mut runtime = Box::new(Runtime::new(Loaded::verified(program).unwrap()).unwrap());
    match mode {
        None => runtime.use_engine(crate::Engine::Interpreter),
        Some(mode) => {
            runtime.use_engine(crate::Engine::Jit);
            runtime.jit.float_groups = mode;
            runtime.jit.small_ints = small_ints;
        }
    }
    runtime
}

fn call(runtime: &mut Box<Runtime>, function: usize, args: &[f64]) -> Outcome {
    let words: Vec<u64> = args.iter().map(|x| x.to_bits()).collect();
    let result = runtime.run_function_with(function, &words, 1 << 24).map_err(|error| error.0);
    let trace = runtime.uncaught.take().map_or_else(Vec::new, |uncaught| {
        uncaught.trace.iter().map(|site| (site.function, site.pc)).collect()
    });
    Outcome { result, trace }
}

/// Every case on every engine and mode: the interpreter's outcome, which each JIT mode must give too.
fn engines(source: &str, function: usize, cases: &[Vec<f64>]) -> Vec<Outcome> {
    let mut interpreter = runtime(source, None, true);
    let expected: Vec<Outcome> = cases.iter().map(|args| call(&mut interpreter, function, args)).collect();
    for mode in MODES {
        for small_ints in [true, false] {
            let mut jit = runtime(source, Some(mode), small_ints);
            for (args, expected) in cases.iter().zip(&expected) {
                assert_eq!(&call(&mut jit, function, args), expected, "{mode:?} (small ints {small_ints}) {args:?}\n{source}");
            }
        }
    }
    expected
}

/// The finiteness tests (`fcmp ord`) in the hot code (blocks not marked cold) `function` compiles to under `mode`.
fn finiteness_tests(source: &str, function: usize, mode: FloatGroups) -> usize {
    let mut runtime = runtime(source, Some(mode), false);
    compile(&mut runtime, function).unwrap();
    let func = &runtime.jit.emitted[&function];
    func.layout
        .blocks()
        .filter(|&block| !func.layout.is_cold(block))
        .flat_map(|block| func.layout.block_insts(block))
        .filter(|&inst| matches!(func.dfg.insts[inst], InstructionData::FloatCompare { cond: FloatCC::Ordered, .. }))
        .count()
}

fn failed(outcome: &Outcome, text: &str, function: u32, pc: u32) {
    assert_eq!(outcome.result.as_ref().err().map(|e| e.contains(text)), Some(true), "{outcome:?}, expected {text}");
    assert_eq!(outcome.trace.first(), Some(&(function, pc)), "{outcome:?}");
}

const FINITE: &str = "Float value must contain a finite number";
const BY_ZERO: &str = "Division by zero";

// ---- the rule on its own ----

/// `Mandel.escape` of ladder 03, as the compiler emits it.
const ESCAPE: &str = r#"function f0 "escape" {
 registers [t3, t0, t0, t0, t0, t3, t3, t1, t1, t0, t0, t3, t0, t0, t0, t3]
 params [r0, r1, r2, r3, r4, r5]
 result t3
 0: const r8, bool true
 1: const r9, float 0x4010000000000000
 2: const r10, float 0x4000000000000000
 3: const r11, int 1
 4: const r6, int 200
 5: jmp @23(r4 <- r1, r12 <- r2, r13 <- r3, r14 <- r4, r15 <- r5)
 6: jmp @12(r7 <- r8)
 7: float.mul r1, r13, r13
 8: float.mul r2, r14, r14
 9: float.add r3, r1, r2
 10: float.cmp gt, r7, r3, r9
 11: jmp @12
 12: br r7, @13, @14
 13: ret r15
 14: float.mul r1, r13, r13
 15: float.mul r2, r14, r14
 16: float.sub r3, r1, r2
 17: float.add r1, r3, r4
 18: float.mul r2, r10, r13
 19: float.mul r3, r2, r14
 20: float.add r2, r3, r12
 21: int.add r5, r15, r11
 22: jmp @23(r13 <- r1, r14 <- r2, r15 <- r5)
 23: int.cmp eq, r7, r15, r6
 24: br r7, @6, @7
}
"#;

/// The sinks (as pcs) of the group starting at `start` in `function`.
fn sinks_of(function: &okkama_sparrow::Function, start: usize, rule: FloatGroups) -> Vec<usize> {
    let leaders = leaders(function);
    let end = float_group_end(&function.code, start, |pc| leaders[pc]).expect("a group");
    float_sinks(&function.code[start..=end], rule).into_iter().map(|position| start + position).collect()
}

fn function_of(functions: &str) -> okkama_sparrow::Function {
    okkama_sparrow::assemble(&module(functions)).unwrap().functions.remove(0)
}

#[test]
fn escape_tests_three_sinks_for_ten_operations() {
    let escape = function_of(ESCAPE);
    let leaders = leaders(&escape);
    assert_eq!(float_group_end(&escape.code, 7, |pc| leaders[pc]), Some(9), "the group ends at its last checked operation");
    assert_eq!(float_group_end(&escape.code, 14, |pc| leaders[pc]), Some(20));
    assert_eq!(sinks_of(&escape, 7, FloatGroups::Sinks), [9], "pc 9 is only compared");
    assert_eq!(sinks_of(&escape, 14, FloatGroups::Sinks), [17, 20], "every other result is carried");
    assert_eq!(sinks_of(&escape, 14, FloatGroups::All), [14, 15, 16, 17, 18, 19, 20]);
}

#[test]
fn a_run_needs_two_checked_operations_and_stops_at_a_leader_or_sixteen() {
    let code = |body: &str| function_of(&format!("function f0 \"g\" {{\n registers [t0, t0, t1]\n params [r0]\n result t0\n{body}}}\n"));
    let one = code(" 0: float.mul r1, r0, r0\n 1: float.neg r1, r1\n 2: ret r1\n");
    assert_eq!(float_group_end(&one.code, 0, |_| false), None);
    let leader = code(" 0: float.mul r1, r0, r0\n 1: jmp @2\n 2: float.mul r1, r1, r0\n 3: ret r1\n");
    assert_eq!(float_group_end(&leader.code, 0, |_| false), None, "a jump ends the run");
    let fallthrough = code(" 0: float.mul r1, r0, r0\n 1: float.mul r1, r1, r0\n 2: ret r1\n");
    assert_eq!(float_group_end(&fallthrough.code, 0, |pc| pc == 1), None, "a leader ends the run");
    assert_eq!(float_group_end(&fallthrough.code, 0, |_| false), Some(1));
    let mut long = String::new();
    for pc in 0..20 {
        long.push_str(&format!(" {pc}: float.add r1, r0, r0\n"));
    }
    long.push_str(" 20: ret r1\n");
    let long = code(&long);
    assert_eq!(float_group_end(&long.code, 0, |_| false), Some(15), "sixteen checked operations at most");
    assert_eq!(float_group_end(&long.code, 16, |_| false), Some(19));
    let sqrt = code(" 0: float.mul r1, r0, r0\n 1: float.sqrt r1, r1\n 2: float.mul r1, r1, r0\n 3: ret r1\n");
    assert_eq!(float_group_end(&sqrt.code, 0, |_| false), None, "sqrt is not in the whitelist");
}

/// One group in `body`, starting at pc 0, over registers r0, r1 (params) and r2–r7 (float), r8 (bool).
fn rule(body: &str, rule: FloatGroups) -> Vec<usize> {
    let function = function_of(&format!(
        "function f0 \"g\" {{\n registers [t0, t0, t0, t0, t0, t0, t0, t0, t1]\n params [r0, r1]\n result t0\n{body}}}\n"
    ));
    sinks_of(&function, 0, rule)
}

#[test]
fn the_divisor_rule() {
    // r2 feeds only a division as its divisor: dropped there (x ÷ inf = 0), so tested itself.
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: float.div r3, r1, r2\n 2: ret r3\n", FloatGroups::Sinks), [0, 1]);
    // As the dividend it carries.
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: float.div r3, r2, r1\n 2: ret r3\n", FloatGroups::Sinks), [1]);
    // Through neg, move and abs to a divisor.
    let chain = " 0: float.mul r2, r0, r0\n 1: float.neg r3, r2\n 2: move r4, r3\n 3: float.abs r5, r4\n 4: float.div r6, r1, r5\n 5: ret r6\n";
    assert_eq!(rule(chain, FloatGroups::Sinks), [0, 4]);
    // x ÷ x: the dividend carries (inf ÷ inf is NaN).
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: float.div r3, r2, r2\n 2: ret r3\n", FloatGroups::Sinks), [1]);
}

#[test]
fn the_comparison_rule() {
    let body = " 0: float.mul r2, r0, r0\n 1: float.add r3, r1, r1\n 2: float.cmp gt, r8, r2, r3\n 3: float.mul r4, r3, r3\n 4: br r8, @5, @6\n 5: ret r4\n 6: ret r1\n";
    assert_eq!(rule(body, FloatGroups::Sinks), [0, 3], "r2 is only compared; r3, compared too, is carried by pc 3");
    let body = " 0: float.mul r2, r0, r0\n 1: float.add r3, r1, r1\n 2: float.cmp gt, r8, r2, r1\n 3: float.mul r4, r3, r3\n 4: br r8, @5, @6\n 5: ret r4\n 6: ret r1\n";
    assert_eq!(rule(body, FloatGroups::Sinks), [0, 3], "r2 is only compared; r3 is carried by pc 3");
}

#[test]
fn a_result_is_tested_exactly_when_nothing_carries_it() {
    // r2 is overwritten before any use: unused, tested.
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: float.add r2, r1, r1\n 2: ret r2\n", FloatGroups::Sinks), [0, 1]);
    // Overwritten by a constant after a carrying use: not tested.
    assert_eq!(rule(&format!(" 0: float.mul r2, r0, r0\n 1: float.add r3, r2, r1\n 2: const r2, {}\n 3: float.add r4, r3, r2\n 4: ret r4\n", f(1.0)), FloatGroups::Sinks), [3]);
    // Carried through a move, then the move is live after the group: carried is enough.
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: move r5, r2\n 2: float.add r3, r2, r1\n 3: float.add r6, r3, r5\n 4: ret r5\n", FloatGroups::Sinks), [3]);
    // Live after the group and carried: not tested.
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: float.add r3, r2, r1\n 2: ret r2\n", FloatGroups::Sinks), [1]);
    // A carrier of an input is not a group result: the input is never tested.
    assert_eq!(rule(" 0: float.mul r2, r0, r0\n 1: float.neg r3, r1\n 2: float.add r4, r2, r3\n 3: float.div r5, r0, r3\n 4: ret r5\n", FloatGroups::Sinks), [2, 3]);
}

// ---- whole runs ----

#[test]
fn laundering_fails_at_the_multiplication_and_never_returns_zero() {
    let source = module(&format!(
        "function f0 \"launder\" {{\n registers [t0, t0, t0, t0]\n params [r0]\n result t0\n 0: float.mul r1, r0, r0\n 1: const r2, {}\n 2: float.div r3, r2, r1\n 3: ret r3\n}}\n",
        f(1.0)
    ));
    let outcomes = engines(&source, 0, &[vec![2.0], vec![1e200], vec![0.0]]);
    assert_eq!(outcomes[0].result, Ok(0.25f64.to_bits()));
    failed(&outcomes[1], FINITE, 0, 0);
    failed(&outcomes[2], BY_ZERO, 0, 2);
    assert_eq!(finiteness_tests(&source, 0, FloatGroups::Off), 2);
    assert_eq!(finiteness_tests(&source, 0, FloatGroups::Sinks), 1, "one test for the group");
}

#[test]
fn inf_times_zero_inf_minus_inf_and_a_division_by_zero_that_flows_on() {
    let source = module(
        "function f0 \"g\" {\n registers [t0, t0, t0, t0, t0, t0]\n params [r0, r1]\n result t0\n 0: float.mul r2, r0, r0\n 1: float.mul r3, r2, r1\n 2: float.sub r4, r3, r3\n 3: float.div r5, r1, r0\n 4: float.add r5, r5, r4\n 5: ret r5\n}\n",
    );
    let outcomes = engines(&source, 0, &[vec![1e200, 0.0], vec![3.0, 1e308], vec![0.0, 1.0], vec![0.0, 0.0], vec![-0.0, 2.0], vec![1e200, 2.0]]);
    failed(&outcomes[0], FINITE, 0, 0);
    failed(&outcomes[5], FINITE, 0, 0);
    failed(&outcomes[1], FINITE, 0, 1);
    failed(&outcomes[2], BY_ZERO, 0, 3);
    failed(&outcomes[3], BY_ZERO, 0, 3);
    failed(&outcomes[4], BY_ZERO, 0, 3);
}

#[test]
fn zero_over_zero_fails_at_the_division() {
    let source = module(
        "function f0 \"g\" {\n registers [t0, t0, t0, t0]\n params [r0, r1]\n result t0\n 0: float.div r2, r0, r1\n 1: float.mul r3, r2, r0\n 2: ret r3\n}\n",
    );
    let outcomes = engines(&source, 0, &[vec![0.0, 0.0], vec![6.0, 3.0]]);
    failed(&outcomes[0], BY_ZERO, 0, 0);
    assert_eq!(outcomes[1].result, Ok(12f64.to_bits()));
}

#[test]
fn x_over_x_and_a_product_over_itself() {
    let source = module(
        "function f0 \"g\" {\n registers [t0, t0, t0, t0, t0, t0]\n params [r0, r1]\n result t0\n 0: float.mul r2, r0, r0\n 1: float.div r3, r2, r2\n 2: float.mul r4, r0, r1\n 3: float.mul r5, r0, r1\n 4: float.div r3, r4, r5\n 5: ret r3\n}\n",
    );
    let outcomes = engines(&source, 0, &[vec![1e200, 1.0], vec![2.0, 1e308], vec![0.0, 5.0], vec![3.0, 2.0]]);
    failed(&outcomes[0], FINITE, 0, 0);
    failed(&outcomes[1], FINITE, 0, 2);
    failed(&outcomes[2], BY_ZERO, 0, 1);
    assert_eq!(outcomes[3].result, Ok(1f64.to_bits()));
}

#[test]
fn the_first_failure_wins_and_an_unused_overflow_fails() {
    let source = module(
        "function f0 \"g\" {\n registers [t0, t0, t0, t0, t0]\n params [r0, r1]\n result t0\n 0: float.mul r2, r0, r0\n 1: float.mul r3, r1, r1\n 2: float.add r4, r1, r1\n 3: ret r4\n}\n",
    );
    let outcomes = engines(&source, 0, &[vec![1e200, 1e200], vec![1e200, 1.0], vec![1.0, 1e200], vec![1.0, 1e308]]);
    failed(&outcomes[0], FINITE, 0, 0);
    failed(&outcomes[1], FINITE, 0, 0);
    failed(&outcomes[2], FINITE, 0, 1);
    failed(&outcomes[3], FINITE, 0, 1);
}

#[test]
fn a_result_used_only_by_a_comparison_fails_before_the_branch() {
    let source = module(
        "function f0 \"g\" {\n registers [t0, t0, t0, t0, t1]\n params [r0, r1]\n result t0\n 0: float.mul r2, r0, r0\n 1: float.add r3, r1, r1\n 2: float.cmp gt, r4, r2, r3\n 3: br r4, @4, @5\n 4: ret r3\n 5: ret r1\n}\n",
    );
    let outcomes = engines(&source, 0, &[vec![1e200, 1.0], vec![3.0, 1.0], vec![0.5, 1.0]]);
    failed(&outcomes[0], FINITE, 0, 0);
    assert_eq!(outcomes[1].result, Ok(2f64.to_bits()));
    assert_eq!(outcomes[2].result, Ok(1f64.to_bits()));
}

#[test]
fn a_function_with_a_handler_is_not_grouped_and_its_handler_sees_the_registers_as_before() {
    // pc 2 fails; pc 3 writes r2 after it in the same run. The handler returns r2: still 7.0.
    let source = module(&format!(
        "function f0 \"g\" {{\n registers [t0, t0, t0, t0, t2]\n params [r0, r1]\n result t0\n handler 1 4 @5 r4\n 0: const r2, {}\n 1: float.mul r3, r0, r0\n 2: float.mul r3, r1, r1\n 3: float.mul r2, r0, r0\n 4: ret r3\n 5: ret r2\n}}\n",
        f(7.0)
    ));
    let outcomes = engines(&source, 0, &[vec![3.0, 1e200], vec![3.0, 2.0]]);
    assert_eq!(outcomes[0].result, Ok(7f64.to_bits()));
    assert_eq!(outcomes[1].result, Ok(4f64.to_bits()));
    assert_eq!(finiteness_tests(&source, 0, FloatGroups::Sinks), 3, "every operation keeps its own check");
}

/// f0 is a small callee (inlined into f1 and f2) with one group; f1 calls it under a handler, f2 without.
fn inlined() -> String {
    module(&format!(
        "function f0 \"square plus\" {{\n registers [t0, t0, t0, t0]\n params [r0, r1]\n result t0\n 0: float.mul r2, r0, r0\n 1: float.add r3, r2, r1\n 2: ret r3\n}}\n\
         function f1 \"catches\" {{\n registers [t0, t0, t0, t2]\n params [r0, r1]\n result t0\n handler 1 2 @3 r3\n 0: const r2, {}\n 1: call r2, f0, [r0, r1]\n 2: ret r2\n 3: ret r2\n}}\n\
         function f2 \"passes\" {{\n registers [t0, t0, t0]\n params [r0, r1]\n result t0\n 0: call r2, f0, [r1, r0]\n 1: ret r2\n}}\n",
        f(5.0)
    ))
}

#[test]
fn an_inlined_callee_group_caught_by_its_caller_handler() {
    let source = inlined();
    let outcomes = engines(&source, 1, &[vec![1e200, 1.0], vec![1.3e154, 1.7e308], vec![3.0, 1.0]]);
    assert_eq!(outcomes[0].result, Ok(5f64.to_bits()), "the handler sees the caller's r2 as before");
    assert_eq!(outcomes[1].result, Ok(5f64.to_bits()));
    assert_eq!(outcomes[2].result, Ok(10f64.to_bits()));
    assert_eq!(finiteness_tests(&source, 1, FloatGroups::Sinks), 1, "the inlined callee is grouped");
}

#[test]
fn an_inlined_callee_group_records_the_callee_then_the_caller() {
    let source = inlined();
    let outcomes = engines(&source, 2, &[vec![1.0, 1e200], vec![1.7e308, 1.3e154]]);
    failed(&outcomes[0], FINITE, 0, 0);
    assert_eq!(outcomes[0].trace, [(0, 0), (2, 0)]);
    assert_eq!(outcomes[1].trace, [(0, 1), (2, 0)]);
}

#[test]
fn the_small_int_version_fails_at_the_same_pc() {
    // Small-int eligible (int arithmetic, floats): `engines` runs it with and without small-int versions.
    let source = module(&format!(
        "function f0 \"g\" {{\n registers [t0, t0, t3, t3, t0, t0, t0]\n params [r0, r1]\n result t0\n 0: const r2, int 1\n 1: int.add r3, r2, r2\n 2: float.mul r4, r0, r1\n 3: float.mul r5, r4, r4\n 4: const r6, {}\n 5: float.div r5, r5, r6\n 6: ret r5\n}}\n",
        f(2.0)
    ));
    let outcomes = engines(&source, 0, &[vec![1e200, 1e200], vec![1e100, 1e100], vec![3.0, 2.0]]);
    failed(&outcomes[0], FINITE, 0, 2);
    failed(&outcomes[1], FINITE, 0, 3);
    assert_eq!(outcomes[2].result, Ok(18f64.to_bits()));
}

#[test]
fn the_switch_at_zero_keeps_one_test_per_operation() {
    let source = module(ESCAPE);
    assert_eq!(finiteness_tests(&source, 0, FloatGroups::Off), 10);
    assert_eq!(finiteness_tests(&source, 0, FloatGroups::Sinks), 2, "two groups");
    assert_eq!(finiteness_tests(&source, 0, FloatGroups::All), 2);
}

// ---- random groups ----

/// A small deterministic generator (no new dependency).
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const VALUES: [f64; 9] = [0.0, -0.0, 1.0, -1.0, 1e308, -1e308, 1e-308, 5e-324, f64::MAX];

/// A function of three float parameters: a run of 2–16 checked operations with carriers, moves, constants and
/// comparisons among them, then a jump and a block that compares two of the registers and returns one.
fn random_function(random: &mut Random) -> String {
    const FLOATS: usize = 10;
    let mut defined: Vec<usize> = vec![0, 1, 2];
    let mut lines = Vec::new();
    let checked = 2 + random.below(15);
    let mut done = 0;
    while done < checked {
        let pc = lines.len();
        let pick = |random: &mut Random, defined: &[usize]| defined[random.below(defined.len())];
        let dst = 3 + random.below(FLOATS - 3);
        let line = match random.below(10) {
            0 => format!("float.neg r{dst}, r{}", pick(random, &defined)),
            1 => format!("float.abs r{dst}, r{}", pick(random, &defined)),
            2 => format!("move r{dst}, r{}", pick(random, &defined)),
            3 => format!("const r{dst}, {}", f(VALUES[random.below(VALUES.len())])),
            4 => format!("float.cmp lt, r{FLOATS}, r{}, r{}", pick(random, &defined), pick(random, &defined)),
            kind => {
                done += 1;
                let op = ["add", "sub", "mul", "div", "mul"][kind - 5];
                format!("float.{op} r{dst}, r{}, r{}", pick(random, &defined), pick(random, &defined))
            }
        };
        if !line.starts_with("float.cmp") && !defined.contains(&dst) {
            defined.push(dst);
        }
        lines.push(format!(" {pc}: {line}"));
    }
    let tail = lines.len();
    let (a, b) = (defined[random.below(defined.len())], defined[random.below(defined.len())]);
    lines.push(format!(" {tail}: jmp @{}", tail + 1));
    lines.push(format!(" {}: float.cmp lt, r{FLOATS}, r{a}, r{b}", tail + 1));
    lines.push(format!(" {}: br r{FLOATS}, @{}, @{}", tail + 2, tail + 3, tail + 4));
    lines.push(format!(" {}: ret r{a}", tail + 3));
    lines.push(format!(" {}: ret r{b}", tail + 4));
    let registers: Vec<&str> = (0..FLOATS).map(|_| "t0").chain(["t1"]).collect();
    format!(
        "function f0 \"random\" {{\n registers [{}]\n params [r0, r1, r2]\n result t0\n{}\n}}\n",
        registers.join(", "),
        lines.join("\n")
    )
}

#[test]
fn random_groups_fail_and_compute_as_the_interpreter() {
    let mut random = Random(0x1184_9e37_79b9_7f4a);
    let mut failures = 0;
    for _ in 0..150 {
        let source = module(&random_function(&mut random));
        let cases: Vec<Vec<f64>> =
            (0..6).map(|_| (0..3).map(|_| VALUES[random.below(VALUES.len())]).collect()).collect();
        failures += engines(&source, 0, &cases).iter().filter(|outcome| outcome.result.is_err()).count();
    }
    assert!(failures > 100, "the inputs exercise the failure paths ({failures} failures)");
}

/// The largest frame `function` compiles to (it alone) under `mode`.
fn frame(source: &str, function: usize, mode: FloatGroups, small_ints: bool) -> u32 {
    let mut runtime = runtime(source, Some(mode), small_ints);
    compile(&mut runtime, function).unwrap();
    runtime.jit.largest_frame
}

/// CP1: the replay keeps nothing alive across a call, so grouping must not grow the frame (a Cranelift that merged
/// the replay into the hot code would spill there). `escape` as a small-int version (its published code: no call in
/// its loop) and the inlined callers keep their frame exactly. The general version of `escape`, whose loop already
/// keeps its floats in stack slots around the int helpers' calls, takes one slot more: the group's inputs are live
/// to its test.
#[test]
fn grouping_keeps_the_frame() {
    let cases = [(module(ESCAPE), 0, true), (inlined(), 2, true), (inlined(), 2, false), (inlined(), 1, true), (inlined(), 1, false)];
    for (source, function, small_ints) in &cases {
        let off = frame(source, *function, FloatGroups::Off, *small_ints);
        assert!(off > 0);
        for mode in [FloatGroups::All, FloatGroups::Sinks] {
            assert_eq!(frame(source, *function, mode, *small_ints), off, "f{function} {mode:?} small ints {small_ints}");
        }
    }
    let general = module(ESCAPE);
    let off = frame(&general, 0, FloatGroups::Off, false);
    assert!(frame(&general, 0, FloatGroups::Sinks, false) <= off + 16, "one spill slot at most");
}
