//! #1333: the debug loan check on the JIT's real machine code. Built only with debug assertions and the JIT (the
//! dev profile; CI's job `Tests (debug)` runs it by its exact name and fails unless it ran), each case asserts that the
//! JIT compiled the code that ran and no interpreter exists, so a missing loan on the seam or a nested helper call
//! (drivers.rs's scope body and settle, `invoke` under a helper, `resume`) stops the run with the check's message.
use super::*;

/// A runtime of `source` on the JIT; the program's entry, or its first test with `test`.
fn on_the_jit(source: &str, test: bool) -> (Box<runtime::Runtime>, Result<(), Error>) {
    let program = okkama_sparrow::assemble(source).expect("assembles");
    let entry = match &program.tests {
        Some(tests) if test => tests[0].1.0 as usize,
        _ => program.entry.expect("an entry").0 as usize,
    };
    let mut runtime = Box::new(runtime::Runtime::new(program::Loaded::verified(program).expect("verifies")).expect("a runtime"));
    runtime.use_engine(Engine::Jit);
    runtime.emulated_workers = true;
    if let Some(host) = runtime.host.as_mut() {
        host.test_failures = Some(Vec::new());
    }
    let outcome = runtime.run_function(entry, STACK_BYTES).map(|_| ());
    (runtime, outcome)
}

fn assert_jit(runtime: &runtime::Runtime) {
    assert!(runtime.interp.is_none(), "no interpreter: the JIT ran this");
    let compiled = runtime.invocations.iter().filter(|invocation| invocation.code != 0).count();
    assert!(compiled > 0, "the JIT published machine code");
    // In CI's log (the step runs with --nocapture): the evidence that this ran on the JIT.
    println!("#1333 loan check on the JIT: {compiled} functions with machine code, no interpreter");
}

#[test]
fn loan_check_on_the_jit_through_nested_entries() {
    // A FutureScope whose body awaits one of its own: the scope driver calls the body (`rt_call_closure` through
    // `invoke`) and settles the scope through direct helper calls, on the outer and a nested level.
    let (runtime, outcome) = on_the_jit(include_str!("../tests/scope_reentry.spa"), true);
    outcome.expect("the scope test runs");
    let failures = runtime.host.as_ref().and_then(|host| host.test_failures.clone()).unwrap_or_default();
    assert!(failures.is_empty(), "{failures:?}");
    assert_jit(&runtime);
    // A destroy that the region's close runs through `invoke` (the hot seam), its body calling a helper.
    let (runtime, outcome) = on_the_jit(DESTROYS, false);
    outcome.expect("the destroys run");
    assert_jit(&runtime);
    // Async bodies started and resumed (`resume`'s open loan) with helpers in them; the program ends in its
    // planned failure (`interp_tests::async_bodies_suspend_resume_and_settle_alike`).
    let (runtime, outcome) = on_the_jit(include_str!("../tests/mnemonics/async.spa"), false);
    assert!(outcome.expect_err("the planned failure").0.contains("oops"));
    assert_jit(&runtime);
}

/// Two objects whose destroy concatenates text (`rt_concat`, a helper), closed by leaving their region.
const DESTROYS: &str = r#"sparrow 19
module "loans" "1.0.0"
type t0 int
type t1 str
type t2 object obj0
type t3 region
object obj0 "Handle" {
    field "name" t1
    destroy f0
}
function f0 "Handle.destroy" {
    registers [t2, t1, t1, t1]
    params [r0]
    result void
    0: const r1, str "closing "
    1: obj.get r2, r0, 0
    2: str.concat r3, r1, r2
    3: ret _
}
function f1 "main" {
    registers [t3, t1, t2, t0, t1]
    params []
    result t0
    0: region.enter r0
    1: const r1, str "a"
    2: obj.new r2, obj0, [r1]
    3: region.track r0, r2
    4: region.adopt r0, r2
    5: const r4, str "b"
    6: obj.new r2, obj0, [r4]
    7: region.track r0, r2
    8: region.adopt r0, r2
    9: const r3, int 0
    10: region.leave r0, _
    11: ret r3
}
entry f1
"#;
