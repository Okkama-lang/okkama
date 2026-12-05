//! #1331: a FutureScope whose body awaits a scope of its own, so that the scope driver's two direct helper calls (the
//! body's call and the scope's settle, drivers.rs) run on the outer and on a nested level. Natively on the JIT; under
//! Miri (a build without the JIT) on the interpreter, where a call without its loan of the runtime is undefined
//! behaviour. Assembled in process, as in all_futures.rs.

#[test]
fn a_scope_body_runs_a_scope_of_its_own() {
    let program = okkama_sparrow::assemble(include_str!("scope_reentry.spa")).unwrap();
    let bytes = okkama_sparrow::encode(&program).unwrap();
    assert!(sparrow_core::run_tests(bytes, Box::new(std::io::stdout())).unwrap());
}
