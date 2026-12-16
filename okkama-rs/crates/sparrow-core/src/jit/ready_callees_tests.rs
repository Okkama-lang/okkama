//! Generated-code evidence for #542. Inspect CLIF before optimization, and
//! execute the same verified SPB with both dispatch policies, without changing
//! process-wide environment variables in parallel tests.
use super::*;
use cranelift_codegen::ir::{ExternalName, InstructionData, Opcode};

const PAIR: &str = r#"
sparrow 20
module "ready-callees" "1.0.0"
type t0 int
function f0 "identity" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f1 "caller" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
"#;

fn runtime(text: &str, old: bool) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(text).unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    runtime.jit.old_dispatch = Chosen { all: old, ..Chosen::default() };
    // These tests are about the dispatch of calls that stay calls (#926: inlining off).
    runtime.jit.no_inline = Chosen { all: true, ..Chosen::default() };
    runtime
}

fn helper_calls(runtime: &Runtime, caller: usize, helper: FuncId) -> usize {
    let func = &runtime.jit.emitted[&caller];
    func.layout.blocks().flat_map(|block| func.layout.block_insts(block)).filter(|&inst| {
        let InstructionData::Call { func_ref, .. } = func.dfg.insts[inst] else { return false };
        let ExternalName::User(name) = func.dfg.ext_funcs[func_ref].name else { return false };
        func.params.user_named_funcs()[name].index == helper.as_u32()
    }).count()
}

fn compiles(runtime: &Runtime, caller: usize) -> usize {
    helper_calls(runtime, caller, runtime.jit.helpers.compile)
}

fn opcodes(runtime: &Runtime, caller: usize, opcode: Opcode) -> usize {
    let func = &runtime.jit.emitted[&caller];
    func.layout.blocks().flat_map(|block| func.layout.block_insts(block))
        .filter(|&inst| func.dfg.insts[inst].opcode() == opcode).count()
}

#[test]
fn ready_static_target_elides_dispatch_but_keeps_the_call_and_status_check() {
    let mut fast = runtime(PAIR, false);
    let target = compile(&mut fast, 0).unwrap();
    compile(&mut fast, 1).unwrap();
    assert_eq!(compiles(&fast, 1), 0);
    assert_eq!(opcodes(&fast, 1, Opcode::CallIndirect), 1);
    // The embedded value is the published code address, not a function index.
    let func = &fast.jit.emitted[&1];
    assert!(func.layout.blocks().flat_map(|block| func.layout.block_insts(block)).any(|inst| {
        matches!(func.dfg.insts[inst], InstructionData::UnaryImm { opcode: Opcode::Iconst, imm }
            if i64::from(imm) == target as i64)
    }));
    let mut old = runtime(PAIR, true);
    compile(&mut old, 0).unwrap();
    compile(&mut old, 1).unwrap();
    assert_eq!(compiles(&old, 1), 1);
    // Table/status loads and frontend root reloads belong to the fallback;
    // count branches exactly, but leave reload placement to Cranelift.
    assert!(opcodes(&old, 1, Opcode::Load) >= opcodes(&fast, 1, Opcode::Load) + 2);
    // The fallback adds the table check and its compile helper's status check; since #1108 that check enters the
    // same shared failure exit as the call's, so the exit's own branch is not repeated. (#1147 measured dropping
    // the compile check: a register-allocation loss on 09-closures' hot closure, +17% steady; kept.)
    assert_eq!(opcodes(&old, 1, Opcode::Brif), opcodes(&fast, 1, Opcode::Brif) + 2);
    assert!(opcodes(&fast, 1, Opcode::Brif) > 0);
    assert_eq!(fast.run_function_with(1, &[word::small(42).unwrap()], 2 << 20).unwrap(), word::small(42).unwrap());
}

#[test]
fn an_unresolved_target_stays_lazy_even_after_execution() {
    let mut cold = runtime(PAIR, false);
    let caller = compile(&mut cold, 1).unwrap();
    assert_eq!(cold.invocations[0].code, 0, "emitting a caller must not compile its callee");
    assert_eq!(compiles(&cold, 1), 1);
    for n in [17, 31] {
        assert_eq!(cold.run_function_with(1, &[word::small(n).unwrap()], 2 << 20).unwrap(), word::small(n).unwrap());
    }
    assert_eq!(compile(&mut cold, 1).unwrap(), caller, "no warm recompilation");
    assert_eq!(compiles(&cold, 1), 1);
}

/// #1527: a function calls itself directly, without the table of code addresses.
#[test]
fn a_function_calls_itself_directly() {
    let text = PAIR.replace("call r1, f0", "call r1, f1");
    let mut recursive = runtime(&text, false);
    compile(&mut recursive, 1).unwrap();
    assert_eq!(compiles(&recursive, 1), 0);
    assert_eq!(opcodes(&recursive, 1, Opcode::CallIndirect), 0);
    assert_eq!(helper_calls(&recursive, 1, recursive.jit.ids[&1]), 1);
    assert_eq!(recursive.invocations[0].code, 0);
    let mut old = runtime(&text, true);
    compile(&mut old, 1).unwrap();
    assert_eq!(compiles(&old, 1), 1, "the reference dispatch keeps the table");
}

/// #1527: inlined into another function, a recursive one calls its own code through the table: it may not exist yet.
#[test]
fn an_inlined_function_does_not_take_its_caller_for_itself() {
    let text = r#"
sparrow 20
module "inlined-recursion" "1.0.0"
type t0 int
type t1 bool
function f0 "down" {
 registers [t0, t0, t0, t1]
 params [r0]
 result t0
 0: const r1, int 1
 1: int.cmp lt, r3, r0, r1
 2: br r3, @3, @4
 3: ret r0
 4: int.sub r2, r0, r1
 5: call r2, f0, [r2]
 6: ret r2
}
function f1 "caller" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
"#;
    let mut runtime = runtime(text, false);
    runtime.jit.no_inline = Chosen::default();
    compile(&mut runtime, 1).unwrap();
    let own = runtime.jit.ids[&1];
    assert_eq!(helper_calls(&runtime, 1, own), 0, "the caller does not call itself");
    assert!(compiles(&runtime, 1) > 0, "the inlined callee's call goes through the table");
    assert_eq!(runtime.run_function_with(1, &[word::small(50).unwrap()], 2 << 20).unwrap(), word::small(0).unwrap());
    let down = runtime.jit.ids[&0];
    assert!(helper_calls(&runtime, 0, down) > 0, "its own code calls itself");
}

#[test]
fn mutual_recursion_keeps_the_unresolved_edge_and_can_embed_the_ready_edge() {
    let mut program = okkama_sparrow::assemble(PAIR).unwrap();
    program.functions[0] = program.functions[1].clone();
    program.functions[0].symbol = "other".into();
    if let I::Call { function, .. } = &mut program.functions[0].code[0] {
        *function = okkama_sparrow::FuncRef(1);
    }
    program.verify().unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    runtime.jit.old_dispatch = Chosen::default();
    // These tests are about the dispatch of calls that stay calls (#926: inlining off).
    runtime.jit.no_inline = Chosen { all: true, ..Chosen::default() };
    let first = compile(&mut runtime, 0).unwrap();
    assert_eq!(runtime.invocations[1].code, 0);
    assert_eq!(compiles(&runtime, 0), 1);
    compile(&mut runtime, 1).unwrap();
    assert_eq!(compiles(&runtime, 1), 0);
    assert_eq!(runtime.invocations[0].code, first);
}

#[test]
fn forced_plain_and_unoptimized_callers_keep_reference_dispatch() {
    for plain in [false, true] {
        let mut runtime = runtime(PAIR, false);
        if plain {
            runtime.jit.plain = Chosen { all: true, ..Chosen::default() };
        } else {
            runtime.jit.unoptimized = Chosen { all: true, ..Chosen::default() };
            runtime.jit.unoptimized_isa = Some(target("none").unwrap());
        }
        compile(&mut runtime, 0).unwrap();
        compile(&mut runtime, 1).unwrap();
        assert_eq!(compiles(&runtime, 1), 1);
    }
}

#[test]
fn role_and_closure_targets_remain_dynamic_when_all_entries_are_ready() {
    for (text, caller, ready, closure) in [
        (include_str!("../../../../../docs/SparrowBook/examples/shapes.spa"), 2, vec![0, 1], false),
        (include_str!("../../../../../docs/SparrowBook/examples/closures.spa"), 1, vec![0], true),
    ] {
        let mut runtime = runtime(text, false);
        for function in ready { compile(&mut runtime, function).unwrap(); }
        compile(&mut runtime, caller).unwrap();
        if closure {
            assert_eq!(helper_calls(&runtime, caller, runtime.jit.helpers.call_closure), 1);
        } else {
            assert_eq!(compiles(&runtime, caller), 2);
        }
        let result = runtime.run_function(caller, 2 << 20).unwrap();
        assert_eq!(word::small_value(result), Some(if closure { 42 } else { 17 }));
    }
}

#[test]
fn runtimes_keep_their_own_addresses_and_survive_other_module_teardown() {
    for old in [false, true] {
        let mut outer = runtime(PAIR, old);
        let first = compile(&mut outer, 0).unwrap();
        compile(&mut outer, 1).unwrap();
        {
            let mut inner = runtime(PAIR, old);
            let second = compile(&mut inner, 0).unwrap();
            compile(&mut inner, 1).unwrap();
            assert_ne!(first, second);
            assert_eq!(inner.run_function_with(1, &[word::small(31).unwrap()], 2 << 20).unwrap(), word::small(31).unwrap());
        }
        // Move the Box, retain the outer module, then invoke its embedded entry.
        let mut moved = outer;
        assert_eq!(moved.run_function_with(1, &[word::small(17).unwrap()], 2 << 20).unwrap(), word::small(17).unwrap());
        assert_eq!(compile(&mut moved, 0).unwrap(), first);
    }
}

#[test]
fn ordinary_signatures_keep_register_and_stack_arguments() {
    for old in [false, true] {
        for arity in [0, 1, 2, 8, 9, 16] {
            let params = (0..arity).map(|i| format!("r{i}")).collect::<Vec<_>>().join(", ");
            let registers = vec!["t0"; arity.max(1)].join(", ");
            let body = if arity == 0 { "0: const r0, int 42\n 1: ret r0".into() }
                else { format!("0: ret r{}", arity - 1) };
            let mut init = (0..arity).map(|i| format!(" {i}: const r{i}, int {}\n", 43 - arity + i)).collect::<String>();
            init.push_str(&format!(" {arity}: call r{arity}, f0, [{params}]\n {}: ret r{arity}", arity + 1));
            let text = format!(r#"
sparrow 20
module "arity" "1.0.0"
type t0 int
function f0 "callee" {{
 registers [{registers}]
 params [{params}]
 result t0
 {body}
}}
function f1 "caller" {{
 registers [{}]
 params []
 result t0
 {init}
}}
"#, vec!["t0"; arity + 1].join(", "));
            let mut runtime = runtime(&text, old);
            compile(&mut runtime, 0).unwrap();
            assert_eq!(runtime.run_function(1, 2 << 20).unwrap(), word::small(42).unwrap());
            assert_eq!(compiles(&runtime, 1), usize::from(old));
        }
    }
}

#[test]
fn native_trampolines_are_not_used_as_ready_static_ordinary_entries() {
    let text = r#"
sparrow 20
module "native" "1.0.0"
type t0 int
function f0 "clock" native "runtime/time@1::wall_clock/0" {
 registers []
 params []
 result t0
}
function f1 "caller" {
 registers [t0]
 params []
 result t0
 0: call r0, f0, []
 1: ret r0
}
"#;
    for old in [false, true] {
        let mut runtime = runtime(text, old);
        compile(&mut runtime, 0).unwrap();
        compile(&mut runtime, 1).unwrap();
        assert_eq!(helper_calls(&runtime, 1, runtime.jit.helpers.native), 1);
        assert_eq!(opcodes(&runtime, 1, Opcode::CallIndirect), 0);
        assert_eq!(compiles(&runtime, 1), 0);
        assert!(runtime.run_function(1, 2 << 20).is_ok());
    }
}

#[test]
fn ready_async_body_calls_use_the_same_explicit_roots_at_the_final_call() {
    let text = include_str!("../../tests/ready_callees.spa");
    for old in [false, true] {
        for frontend in [false, true] {
            let mut program = okkama_sparrow::assemble(text).unwrap();
            program.functions[1].is_async = true;
            program.verify().unwrap();
            let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
            runtime.jit.old_dispatch = Chosen { all: old, ..Chosen::default() };
            // These tests are about the dispatch of calls that stay calls (#926: inlining off).
            runtime.jit.no_inline = Chosen { all: true, ..Chosen::default() };
            runtime.jit.frontend_maps = Chosen { all: frontend, ..Chosen::default() };
            runtime.heap.set_stress(true);
            compile(&mut runtime, 0).unwrap();
            let big = runtime.heap.big("123456789012345678901234567890".parse().unwrap());
            let text = runtime.heap.allocate_text("heap");
            let label = runtime.heap.allocate_text("object");
            let object = runtime.heap.object_new(0, &[label]);
            let result = runtime.run_function_with(1, &[big, text, object], 2 << 20).unwrap();
            let number = runtime.heap.field(result, 0);
            assert_eq!(runtime.heap.integer(number).to_string(), "246913578024691357802469135780");
            assert_eq!(runtime.heap.text(runtime.heap.field(result, 1)), "heapheapobjectheap");
            assert_eq!(compiles(&runtime, 1), usize::from(old));
        }
    }
}

#[test]
fn failures_and_trace_sites_match_reference_dispatch() {
    let text = include_str!("../../tests/ready_callees.spa");
    let mut reports = Vec::new();
    for old in [false, true] {
        let mut runtime = runtime(text, old);
        runtime.heap.set_stress(true);
        compile(&mut runtime, 2).unwrap();
        let error = runtime.run_function(4, 2 << 20).unwrap_err();
        reports.push((error.0, runtime.uncaught.take().unwrap()));
    }
    assert_eq!(reports[0], reports[1]);
    assert_eq!(reports[0].1.trace.len(), 2);
}

#[test]
fn lazy_compilation_failure_propagates_and_never_publishes_a_zero_entry() {
    for old in [false, true] {
        let mut runtime = runtime(PAIR, old);
        compile(&mut runtime, 1).unwrap();
        runtime.limits.memory = Some(1);
        runtime.limits.memory_scope = crate::budget::MemoryScope::Runtime;
        let error = runtime.run_function_with(1, &[word::small(17).unwrap()], 2 << 20).unwrap_err();
        assert!(error.0.starts_with("identity: compiling it would take more than 0 bytes"), "{}", error.0);
        assert_eq!(runtime.invocations[0].code, 0);
        assert_eq!(compiles(&runtime, 1), 1);
        // A budget large enough to compile under, not none: the runtime's polling is fixed at its first run (#1129).
        runtime.limits.memory = Some(1 << 40);
        assert_eq!(runtime.run_function_with(1, &[word::small(31).unwrap()], 2 << 20).unwrap(), word::small(31).unwrap());
        assert_ne!(runtime.invocations[0].code, 0);
    }
}

#[test]
fn bounded_self_and_mutual_recursion_keep_stack_and_step_checks() {
    let recursive = r#"
sparrow 20
module "recursion" "1.0.0"
type t0 int
type t1 bool
function f0 "recurse" {
 registers [t0, t0, t1, t0, t0]
 params [r0]
 result t0
 0: const r1, int 0
 1: int.cmp eq, r2, r0, r1
 2: br r2, @3, @4
 3: ret r1
 4: const r1, int 1
 5: int.sub r3, r0, r1
 6: call r4, f0, [r3]
 7: int.add r4, r4, r1
 8: ret r4
}
function f1 "caller" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
"#;
    for old in [false, true] {
        for mutual in [false, true] {
            let mut program = okkama_sparrow::assemble(recursive).unwrap();
            if mutual {
                let mut other = program.functions[0].clone();
                other.symbol = "other".into();
                program.functions.push(other);
                if let I::Call { function, .. } = &mut program.functions[0].code[6] {
                    *function = okkama_sparrow::FuncRef(2);
                }
            }
            program.verify().unwrap();
            let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
            runtime.jit.old_dispatch = Chosen { all: old, ..Chosen::default() };
            // These tests are about the dispatch of calls that stay calls (#926: inlining off).
            runtime.jit.no_inline = Chosen { all: true, ..Chosen::default() };
            runtime.limits.steps = Some(100);
            compile(&mut runtime, 0).unwrap();
            for n in [0, 7, 7] {
                assert_eq!(runtime.run_function_with(1, &[word::small(n).unwrap()], 2 << 20).unwrap(), word::small(n).unwrap());
            }
            let error = runtime.run_function_with(1, &[word::small(7).unwrap()], runtime::STACK_HEADROOM + 128).unwrap_err();
            assert!(error.0.contains("Stack overflow"), "{}", error.0);
            runtime.limits.steps = Some(2);
            let error = runtime.run_function_with(1, &[word::small(7).unwrap()], 2 << 20).unwrap_err();
            assert_eq!(error.0, "Execution budget exhausted: steps");
        }
    }
}

#[test]
fn ready_async_entries_still_construct_cold_futures() {
    let text = r#"
sparrow 20
module "async-entry" "1.0.0"
type t0 int
type t1 future t0
function f0 "async" async {
 registers [t0]
 params []
 result t0
 0: const r0, int 42
 1: ret r0
}
function f1 "caller" {
 registers [t1]
 params []
 result t1
 0: call r0, f0, []
 1: ret r0
}
"#;
    let mut runtime = runtime(text, false);
    compile(&mut runtime, 0).unwrap();
    compile(&mut runtime, 1).unwrap();
    assert_eq!(opcodes(&runtime, 1, Opcode::CallIndirect), 0);
    assert_eq!(helper_calls(&runtime, 1, runtime.jit.helpers.future_new), 1);
    assert_eq!(compiles(&runtime, 1), 0);
}

// The projection is no bare accessor: reading one is a load (#1514), and no call is left to dispatch.
#[test]
fn cap_fields_prove_the_target_and_use_the_ordinary_receiver_abi() {
    let text = r#"
sparrow 20
module "cap-entry" "1.0.0"
type t0 int
type t1 object obj0
type t2 cap cap0
object obj0 "Owner" { field "value" t0 }
cap cap0 "Value" obj0 { field "value" f0 }
function f0 "get" {
 registers [t1, t0, t0]
 params [r0]
 result t0
 0: obj.get r1, r0, 0
 1: move r2, r1
 2: ret r2
}

function f1 "caller" {
 registers [t0, t1, t2, t0]
 params []
 result t0
 0: const r0, int 42
 1: obj.new r1, obj0, [r0]
 2: move r2, r1
 3: call.cap r3, r2, cap0, 0
 4: ret r3
}
"#;
    for old in [false, true] {
        let mut runtime = runtime(text, old);
        compile(&mut runtime, 0).unwrap();
        assert_eq!(runtime.run_function(1, 2 << 20).unwrap(), word::small(42).unwrap());
        assert_eq!(compiles(&runtime, 1), usize::from(old));
    }
}

#[test]
fn mixed_closure_captures_keep_the_existing_bridge_and_roots() {
    let text = r#"
sparrow 20
module "captures" "1.0.0"
type t0 int
type t1 str
type t2 object obj0
type t3 fn [t1] -> t2
object obj0 "Result" {
 field "number" t0
 field "text" t1
}
function f0 "closure-body" {
 registers [t0, t1, t1, t1, t2]
 params [r0, r1, r2]
 result t2
 0: str.concat r3, r1, r2
 1: obj.new r4, obj0, [r0, r3]
 2: ret r4
}
function f1 "caller" {
 registers [t0, t1, t1, t3, t2]
 params [r0, r1, r2]
 result t2
 0: fn.closure r3, f0, [r0, r1]
 1: call.fn r4, r3, [r2]
 2: ret r4
}
"#;
    for old in [false, true] {
        for ready in [false, true] {
            let mut runtime = runtime(text, old);
            runtime.heap.set_stress(true);
            if ready { compile(&mut runtime, 0).unwrap(); }
            let big = runtime.heap.big("123456789012345678901234567890".parse().unwrap());
            let capture = runtime.heap.allocate_text("capture");
            let argument = runtime.heap.allocate_text("argument");
            let result = runtime.run_function_with(1, &[big, capture, argument], 2 << 20).unwrap();
            assert_eq!(runtime.heap.integer(runtime.heap.field(result, 0)).to_string(), "123456789012345678901234567890");
            assert_eq!(runtime.heap.text(runtime.heap.field(result, 1)), "captureargument");
            // #928: the helper stays as the fallback; the direct path calls the body for 0, 1 or 2 captures
            // (two here), one indirect call per capture count the site can take (its one argument + up to 2), and
            // one through the closure's entry word (#1110).
            assert_eq!(helper_calls(&runtime, 1, runtime.jit.helpers.call_closure), 1);
            assert_eq!(opcodes(&runtime, 1, Opcode::CallIndirect), 4);
        }
    }
}

#[test]
fn float_bits_use_the_same_word_entry_abi() {
    let text = PAIR.replace("type t0 int", "type t0 float");
    for old in [false, true] {
        let mut runtime = runtime(&text, old);
        compile(&mut runtime, 0).unwrap();
        for value in [0.0f64, -0.0, 1.25, -12345.5] {
            assert_eq!(runtime.run_function_with(1, &[value.to_bits()], 2 << 20).unwrap(), value.to_bits());
        }
        assert_eq!(compiles(&runtime, 1), usize::from(old));
    }
}
/// #1108: the calls of a function share one failure exit per handler context: three calls and no handler leave
/// one `trace` call in the caller, and a failure after each still reports its own pc (the interpreter
/// comparison in `interp::tests` checks the sites).
#[test]
fn calls_share_one_failure_exit() {
    let text = r#"
sparrow 20
module "shared-exit" "1.0.0"
type t0 int
function f0 "identity" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f1 "caller" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: call r1, f0, [r1]
 2: call r1, f0, [r1]
 3: ret r1
}
"#;
    let mut runtime = runtime(text, true);
    compile(&mut runtime, 0).unwrap();
    compile(&mut runtime, 1).unwrap();
    // Late-bound calls: three call sites, each with its compile-on-first-call path, all checked.
    assert_eq!(opcodes(&runtime, 1, Opcode::CallIndirect), 3);
    assert_eq!(helper_calls(&runtime, 1, runtime.jit.helpers.trace), 1);
    assert_eq!(runtime.run_function_with(1, &[word::small(7).unwrap()], 2 << 20).unwrap(), word::small(7).unwrap());
}

/// #1147 (A1): handlers with the same target and failure register share one failure exit: two ranges covering three
/// calls leave one `trace` call (one per handler index before), and the function still runs.
#[test]
fn handlers_with_one_target_share_one_failure_exit() {
    let text = r#"
sparrow 20
module "shared-handler-exit" "1.0.0"
type t0 int
type t1 failure
function f0 "identity" {
 registers [t0]
 params [r0]
 result t0
 0: ret r0
}
function f1 "caller" {
 registers [t0, t0, t1]
 params [r0]
 result t0
 handler 0 1 @4 r2
 handler 1 3 @4 r2
 0: call r1, f0, [r0]
 1: call r1, f0, [r1]
 2: call r1, f0, [r1]
 3: ret r1
 4: ret r0
}
"#;
    let mut runtime = runtime(text, true);
    compile(&mut runtime, 0).unwrap();
    compile(&mut runtime, 1).unwrap();
    assert_eq!(opcodes(&runtime, 1, Opcode::CallIndirect), 3);
    assert_eq!(helper_calls(&runtime, 1, runtime.jit.helpers.trace), 1);
    assert_eq!(runtime.run_function_with(1, &[word::small(7).unwrap()], 2 << 20).unwrap(), word::small(7).unwrap());
}

/// #1147 (step 2): `p` calls `g`, then `f`, and `f` calls `g`. With background codegen, compiling `p` emits `g` and
/// `f` ahead; `f`'s unit left its call of `g` lazy, and `g` is published before `f` is first called, so that unit
/// is stale and `f` is compiled again with a direct call, as a synchronous run compiles it.
const STALE: &str = r#"
sparrow 20
module "background" "1.0.0"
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
fn background_units_install_as_a_synchronous_run_compiles_them() {
    for threads in [0, 2] {
        let mut runtime = runtime(STALE, false);
        runtime.jit.compile_threads = threads;
        // Units waiting for their calls, not placed with their caller (#457, `batch_tests`).
        runtime.jit.cold.batching = Batching::Off;
        // #1404's `skip_stale` would not emit this stale unit ahead at all (`startup_tests`); here the path it takes when
        // it is emitted ahead.
        runtime.jit.cold.startup.skip_stale = false;
        compile(&mut runtime, 2).unwrap();
        if threads > 0 {
            assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), vec![0, 1], "g and f emitted ahead");
        }
        assert_eq!(runtime.run_function_with(2, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
        assert!(runtime.jit.pending.is_empty());
        assert!(runtime.invocations[0].code != 0 && runtime.invocations[1].code != 0);
        // `f` calls the published `g` directly in both modes.
        assert_eq!(compiles(&runtime, 1), 0, "threads {threads}");
    }
}

/// #1519: a hot function waits for the code a worker is making of what it calls, so that its calls are direct whichever
/// is hot first; a callee nobody calls again is installed by the caller's own wait.
#[test]
fn tier_promotes_a_caller_after_the_callee_being_made() {
    let mut runtime = runtime(PAIR, false);
    runtime.use_engine(crate::Engine::Tiered(crate::Tier { calls: 1, edges: 1 }));
    assert!(matches!(promote_body(&mut runtime, 0), Ok(Promotion::Later)), "a worker makes the callee");
    if matches!(promote_body(&mut runtime, 1), Ok(Promotion::Later)) && runtime.invocations[0].code == 0 {
        assert!(!runtime.jit.emitted.contains_key(&1), "the caller is not emitted before its callee has code");
    }
    for function in [1, 1] {
        runtime.jit.settle();
        let _ = promote_body(&mut runtime, function).unwrap();
    }
    assert_ne!(runtime.invocations[0].code, 0, "installed by the caller's wait");
    assert_ne!(runtime.invocations[1].code, 0);
    assert_eq!(helper_calls(&runtime, 1, runtime.jit.helpers.call_cold), 0, "the call is direct");
    assert_eq!(runtime.run_function_with(1, &[word::small(5).unwrap()], 2 << 20).unwrap(), word::small(5).unwrap());
}

/// #1185: a compiled unit keeps its machine code and the names its relocations use, not its CLIF or Cranelift's
/// scratch; it installs and runs as before.
#[test]
fn a_compiled_unit_keeps_its_code_and_drops_its_context() {
    let mut runtime = runtime(STALE, false);
    let Emitted::Unit(mut unit) = emit_unit(&mut runtime, 0, Entry::Body, Version::Ordinary).unwrap() else { panic!("g is not compiled yet") };
    let symbol = unit.symbol.clone();
    assert!(unit.context.func.dfg.num_insts() > 0);
    codegen(&runtime.jit, &mut unit, &symbol).unwrap();
    assert!(unit.code.is_some(), "the code is taken out of the context");
    assert_eq!(unit.context.func.dfg.num_insts(), 0, "the CLIF body is gone");
    assert!(unit.context.compiled_code().is_none());
    install(&mut runtime, unit).unwrap();
    assert_eq!(runtime.run_function_with(2, &[word::small(9).unwrap()], 2 << 20).unwrap(), word::small(9).unwrap());
}

/// A runtime dropped while its compile workers still hold units stops them and frees everything.
#[test]
fn a_runtime_with_units_in_flight_drops_cleanly() {
    for _ in 0..50 {
        let mut runtime = runtime(STALE, false);
        runtime.jit.compile_threads = 2;
        compile(&mut runtime, 2).unwrap();
        drop(runtime);
    }
}

/// #1442 under the default switches (#1404): the situation above no longer arises. `odd`, emitted ahead, would call
/// `even` (being compiled) lazily, so it is dropped: no unit waits for `even` or `odd`, and `odd` is compiled at its
/// call with a direct call of the published `even`.
#[test]
fn by_default_no_unit_is_emitted_ahead_for_the_function_being_compiled() {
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
    let mut runtime = runtime(MUTUAL, false);
    runtime.jit.compile_threads = 1;
    runtime.jit.cold.batching = Batching::Off;
    assert!(runtime.jit.cold.startup.skip_stale, "the default switch");
    compile(&mut runtime, 0).unwrap();
    assert!(runtime.jit.pending.is_empty(), "nothing waits: neither even nor odd");
    for (n, parity) in [(10, 1), (7, 0)] {
        assert_eq!(runtime.run_function_with(0, &[word::small(n).unwrap()], 2 << 20).unwrap(), word::small(parity).unwrap());
    }
    assert_eq!(compiles(&runtime, 1), 0, "odd calls the published even directly");
}

/// #1442: `even` and `odd` call each other. Compiling `even` speculates `odd`, whose call of `even` is lazy, but never
/// `even` itself: its code is being made by this compile. One unit waits, `odd`'s, and each function is emitted once.
#[test]
fn speculation_never_emits_the_function_being_compiled() {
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
    for threads in [1, 2] {
        let mut runtime = runtime(MUTUAL, false);
        runtime.jit.compile_threads = threads;
        runtime.jit.cold.batching = Batching::Off;
        // #1404's `skip_stale` would not emit this stale unit ahead at all (`startup_tests`); here the path it takes when
        // it is emitted ahead.
        runtime.jit.cold.startup.skip_stale = false;
        compile(&mut runtime, 0).unwrap();
        assert_eq!(runtime.jit.pending.keys().copied().collect::<Vec<_>>(), vec![1], "threads {threads}");
        for (n, parity) in [(10, 1), (7, 0)] {
            assert_eq!(runtime.run_function_with(0, &[word::small(n).unwrap()], 2 << 20).unwrap(), word::small(parity).unwrap());
        }
        assert!(runtime.jit.pending.is_empty(), "threads {threads}: a unit was never installed");
        // `odd`'s unit left its call of `even` lazy and `even` was published before `odd`'s call: that unit was stale,
        // and `odd` was compiled again with a direct call (#1147's rule, unchanged).
        assert_eq!(compiles(&runtime, 1), 0);
    }
}
