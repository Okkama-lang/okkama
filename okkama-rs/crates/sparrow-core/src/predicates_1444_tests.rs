//! #1444: the last copies of the "may this reach an identity" test go through `heap::interesting`. What must hold:
//! a new object whose fields are only inert containers gets no identity, alike on both engines (Rust's
//! `fields_may_reach_identity` and machine code's `pointer_may_reach_identity`); an unbound reference field still
//! gives one; a message pins exactly the identities it reaches, past inert containers and objects that are no
//! identity.
use super::*;

/// `Vault` has a destroy; `Box` holds an array of them, `Shelf` a map of them; neither has a destroy of its own, so
/// each gets an identity only when a field may reach one (`created_built`, machine code's inline test).
const PROGRAM: &str = r#"
sparrow 20
module "p1444" "1.0.0"
type t0 int
type t1 object obj0
type t2 array t1
type t3 object obj1
type t4 map t0 t1
type t5 object obj2
object obj0 "Vault" {
 field "n" t0
 destroy f1
}
object obj1 "Box" {
 field "items" t2
}
object obj2 "Shelf" {
 field "items" t4
}
function f0 "empty_array" {
 registers [t2, t3]
 params []
 result t3
 0: arr.new r0, []
 1: obj.new r1, obj1, [r0]
 2: ret r1
}
function f1 "Vault.destroy" {
 registers [t1]
 params [r0]
 result void
 0: ret _
}
function f2 "inert_slice" {
 registers [t2, t0, t2, t3]
 params []
 result t3
 0: arr.new r0, []
 1: const r1, int 0
 2: arr.slice r2, r0, r1, r1
 3: obj.new r3, obj1, [r2]
 4: ret r3
}
function f3 "empty_map" {
 registers [t4, t5]
 params []
 result t5
 0: map.new r0, []
 1: obj.new r1, obj2, [r0]
 2: ret r1
}
function f4 "holding_a_vault" {
 registers [t0, t1, t2, t3]
 params []
 result t3
 0: const r0, int 1
 1: obj.new r1, obj0, [r0]
 2: arr.new r2, [r1]
 3: obj.new r3, obj1, [r2]
 4: ret r3
}
function f5 "unbound" {
 registers [t2, t3]
 params []
 result t3
 0: undef r0
 1: obj.new r1, obj1, [r0]
 2: ret r1
}
function f6 "main" {
 registers [t0]
 params []
 result t0
 0: const r0, int 0
 1: ret r0
}
entry f6
"#;

/// The engines of this build: the interpreter, and the JIT when it is built (the wasm job runs without it).
fn engines() -> Vec<crate::Engine> {
    #[cfg(feature = "jit")]
    return vec![crate::Engine::Interpreter, crate::Engine::Jit];
    #[cfg(not(feature = "jit"))]
    vec![crate::Engine::Interpreter]
}

/// Whether the object `function` returns has a resource identity, on `engine`.
fn identity_of(function: usize, engine: crate::Engine) -> bool {
    let program = okkama_sparrow::assemble(PROGRAM).unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::verified(program).unwrap()).unwrap());
    runtime.use_engine(engine);
    let object = runtime.run_function_with(function, &[], 2 << 20).unwrap();
    runtime.heap.header_of(object) & heap::IDENTITY != 0
}

/// An object over an empty array, an inert slice or an empty map reaches nothing: no identity, on either engine.
/// Over an array that holds a resource, and with an unbound reference field, it gets one, on both.
#[test]
fn an_object_over_inert_containers_gets_no_identity_on_either_engine() {
    heap::INERT_OVERRIDE.with(|inert| inert.set(Some(true)));
    for (function, name, expected) in
        [(0, "empty array", false), (2, "inert slice", false), (3, "empty map", false), (4, "a vault", true), (5, "unbound", true)]
    {
        let engines = engines();
        let found: Vec<bool> = engines.iter().map(|&engine| identity_of(function, engine)).collect();
        assert_eq!(found, vec![expected; engines.len()], "{name}: [interpreter, JIT]");
    }
}

/// Machine code decides inline that such an object needs no identity: it calls the `created` helper (which decides
/// in Rust) only for the object that may reach one. Without the inert test it would call it for every one.
#[cfg(feature = "jit")]
#[test]
fn machine_code_calls_the_created_helper_only_where_a_field_may_reach_an_identity() {
    heap::INERT_OVERRIDE.with(|inert| inert.set(Some(true)));
    // f4 calls it twice: for the Vault (which has a destroy of its own) and for the Box that holds it.
    for (function, calls) in [(0, 0), (2, 0), (3, 0), (4, 2)] {
        let program = okkama_sparrow::assemble(PROGRAM).unwrap();
        let mut runtime = Box::new(Runtime::new(crate::program::Loaded::verified(program).unwrap()).unwrap());
        runtime.use_engine(crate::Engine::Jit);
        // Machine code compiled under statistics counts its helper calls.
        runtime.stats = Some(Box::default());
        runtime.run_function_with(function, &[], 2 << 20).unwrap();
        let created = runtime.jit.helper_calls().into_iter().find(|(name, _)| name == "helper created").map_or(0, |(_, n)| n);
        assert_eq!(created, calls, "f{function}");
    }
}

/// With the bit off, both engines give the identity as before #1444.
#[test]
fn without_the_bit_an_object_over_an_empty_array_gets_its_identity_as_before() {
    heap::INERT_OVERRIDE.with(|inert| inert.set(Some(false)));
    for engine in engines() {
        assert!(identity_of(0, engine));
    }
}

fn runtime() -> Runtime {
    heap::INERT_OVERRIDE.with(|inert| inert.set(Some(true)));
    let program = okkama_sparrow::assemble(PROGRAM).unwrap();
    let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
    runtime.resources.enabled = true;
    runtime
}

/// A message holding a resource three containers deep, beside inert containers, pins exactly that resource.
#[test]
fn a_message_pins_the_resource_three_containers_deep_beside_inert_ones() {
    let mut runtime = runtime();
    let vault = runtime.heap.object_new(0, &[crate::word::small(1).unwrap()]);
    runtime.created(0, vault);
    let text = runtime.heap.allocate_text("leaf");
    let inert = runtime.heap.allocate_array(Repr::Ref, &[text, text]);
    assert!(runtime.heap.set_inert(inert));
    let empty = runtime.heap.empty_array(2);
    let deep = runtime.heap.allocate_array(Repr::Ref, &[vault]);
    let middle = runtime.heap.allocate_array(Repr::Ref, &[inert, deep]);
    let outer = runtime.heap.allocate_array(Repr::Ref, &[empty, middle, inert]);
    assert_eq!(runtime.message_identities(outer), vec![vault]);
}

/// A message holding an object whose type can reach a destroy but that is no identity (a Box over an empty array)
/// pins nothing, as before (#905: an object that is no identity reaches none).
#[test]
fn a_message_holding_an_object_that_is_no_identity_pins_nothing() {
    let mut runtime = runtime();
    let empty = runtime.heap.empty_array(2);
    let boxed = runtime.heap.object_new(1, &[empty]);
    runtime.created_built(1, boxed);
    assert_eq!(runtime.heap.header_of(boxed) & heap::IDENTITY, 0, "the box got an identity");
    let message = runtime.heap.allocate_array(Repr::Ref, &[boxed]);
    assert!(runtime.message_identities(message).is_empty());
}
