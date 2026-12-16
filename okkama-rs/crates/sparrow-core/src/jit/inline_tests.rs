//! #926/#927: a small static callee is compiled into its caller (no call left), recursion one level deep; a
//! callee with a handler and `SPARROW_CORE_NO_INLINE` keep the call.
use super::*;
use cranelift_codegen::ir::{ExternalName, InstructionData, Opcode};

const PROGRAM: &str = r#"
sparrow 20
module "inline" "1.0.0"
type t0 int
type t1 bool
type t2 failure
function f0 "twice" {
 registers [t0, t0]
 params [r0]
 result t0
 0: int.add r1, r0, r0
 1: ret r1
}
function f1 "caller" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f0, [r0]
 1: ret r1
}
function f2 "fib" {
 registers [t0, t0, t1, t0, t0, t0]
 params [r0]
 result t0
 0: const r1, int 2
 1: int.cmp lt, r2, r0, r1
 2: br r2, @3, @4
 3: ret r0
 4: const r1, int 1
 5: int.sub r3, r0, r1
 6: call r4, f2, [r3]
 7: const r1, int 2
 8: int.sub r3, r0, r1
 9: call r5, f2, [r3]
 10: int.add r4, r4, r5
 11: ret r4
}
function f3 "guarded" {
 registers [t0, t2]
 params [r0]
 result t0
 handler 0 1 @2 r1
 0: int.add r0, r0, r0
 1: ret r0
 2: const r0, int 0
 3: ret r0
}
function f4 "calls guarded" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f3, [r0]
 1: ret r1
}
function f5 "counts down" {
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
function f6 "calls the loop" {
 registers [t0, t0]
 params [r0]
 result t0
 0: call r1, f5, [r0]
 1: ret r1
}
"#;

fn runtime(no_inline: bool) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(PROGRAM).unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    runtime.jit.no_inline = Chosen { all: no_inline, ..Chosen::default() };
    runtime
}

fn calls(runtime: &mut Runtime, function: usize) -> usize {
    compile(runtime, function).unwrap();
    let own = runtime.jit.ids[&function];
    let func = &runtime.jit.emitted[&function];
    func.layout.blocks().flat_map(|block| func.layout.block_insts(block))
        .filter(|&inst| match func.dfg.insts[inst] {
            // #1527: a call of the function itself is direct.
            InstructionData::Call { func_ref, .. } => match &func.dfg.ext_funcs[func_ref].name {
                ExternalName::User(name) => func.params.user_named_funcs()[*name].index == own.as_u32(),
                _ => false,
            },
            _ => func.dfg.insts[inst].opcode() == Opcode::CallIndirect,
        })
        .count()
}

#[test]
fn a_small_callee_leaves_no_call() {
    assert_eq!(calls(&mut runtime(false), 1), 0);
    assert_eq!(calls(&mut runtime(true), 1), 1, "inlining off keeps the call");
}

#[test]
fn recursion_is_inlined_one_level_deep() {
    assert_eq!(calls(&mut runtime(true), 2), 2);
    assert_eq!(calls(&mut runtime(false), 2), 4, "each inlined body keeps its own two calls");
}

#[test]
fn a_callee_with_a_handler_keeps_its_call() {
    assert_eq!(calls(&mut runtime(false), 4), 1);
}

/// A callee with a loop is not inlined: the loop amortizes the call, and moved into the caller it would compete
/// for the caller's registers.
#[test]
fn a_callee_with_a_loop_keeps_its_call() {
    assert_eq!(calls(&mut runtime(false), 6), 1);
}

/// #1528: a module of `objects` implementers of one role and a loop that calls it on its parameter; `body` is the
/// method, whose receiver is r0.
fn shapes(objects: usize, body: &str, looped: bool) -> String {
    let mut text = String::from("sparrow 20\nmodule \"roles\" \"1.0.0\"\ntype t0 int\ntype t1 bool\ntype t2 role role0\n");
    (0..objects).for_each(|i| text.push_str(&format!("type t{} object obj{i}\n", i + 3)));
    (0..objects).for_each(|i| text.push_str(&format!("object obj{i} \"Shape{i}\" {{\n field \"side\" t0\n does role0 [f{i}]\n}}\n")));
    text.push_str("role role0 \"Shape\" {\n method \"area\" [] -> t0\n}\n");
    for i in 0..objects {
        text.push_str(&format!("function f{i} \"Shape{i}.area\" {{\n registers [t{}, t0, t0]\n params [r0]\n result t0\n{body}}}\n", i + 3));
    }
    let back = if looped { "@1" } else { "@6" };
    text.push_str(&format!(
        "function f{objects} \"total\" {{\n registers [t2, t0, t0, t0, t1]\n params [r0, r1]\n result t0\n 0: const r2, int 0\n \
         1: int.cmp gt, r4, r1, r2\n 2: br r4, @3, @6\n 3: call.role r3, r0, role0, 0, []\n 4: int.sub r1, r1, r3\n 5: jmp {back}\n 6: ret r1\n}}\n"
    ));
    text
}

/// How many times a method that multiplies once is in the code of `total`.
fn inlined(objects: usize, body: &str, looped: bool) -> usize {
    let text = shapes(objects, body, looped);
    let program = okkama_sparrow::assemble(&text).unwrap_or_else(|e| panic!("{e}\n{text}"));
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    compile(&mut runtime, objects).unwrap();
    let func = &runtime.jit.emitted[&objects];
    func.layout.blocks().flat_map(|block| func.layout.block_insts(block))
        .filter(|&inst| func.dfg.insts[inst].opcode() == Opcode::SmulOverflow)
        .count()
}

#[test]
fn short_methods_of_a_role_are_inlined_in_a_loop() {
    const SHORT: &str = " 0: obj.get r1, r0, 0\n 1: int.mul r2, r1, r1\n 2: ret r2\n";
    assert_eq!(inlined(1, SHORT, true), 1);
    assert_eq!(inlined(4, SHORT, true), 4);
    assert_eq!(inlined(5, SHORT, true), 0, "more implementers than are worth a test each");
    assert_eq!(inlined(2, SHORT, false), 0, "a call outside a loop");
    const CALLS: &str = " 0: obj.get r1, r0, 0\n 1: int.mul r2, r1, r1\n 2: call r2, f0, [r0]\n 3: ret r2\n";
    assert_eq!(inlined(1, CALLS, true), 0, "a method that calls");
}
