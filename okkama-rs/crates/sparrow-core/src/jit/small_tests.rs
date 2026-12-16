//! #1527: which loops get a small-int version, and which builders it keeps in machine registers.
use super::small::{Admission, kept_builders};
use crate::failures::Resources;
use crate::program::Loaded;

/// A module whose f1 is a loop over r1 turns around `body` (instructions 3 to 5; r3 is the count down), with `registers`
/// after its four; f0 doubles its argument, f2 calls, obj0 is an object of one int.
fn loaded(registers: &str, body: [&str; 3], before: &str) -> Loaded {
    let text = format!(
        "sparrow 20\nmodule \"small\" \"1.0.0\"\ntype t0 int\ntype t1 bool\ntype t2 builder t0\ntype t3 array t0\ntype t4 object obj0\n\
         type t5 str\ntype t6 builder t5\nobject obj0 \"Cell\" {{\n field \"value\" t0\n}}\n\
         function f0 \"twice\" {{\n registers [t0, t0]\n params [r0]\n result t0\n 0: int.add r1, r0, r0\n 1: ret r1\n}}\n\
         function f1 \"loop\" {{\n registers [t0, t0, t1{registers}]\n params [r0]\n result t0\n 0: {before}\n 1: const r1, int 0\n \
         2: int.cmp gt, r2, r0, r1\n 3: br r2, @4, @9\n 4: {}\n 5: {}\n 6: {}\n 7: int.sub r0, r0, r0\n 8: jmp @2\n 9: ret r0\n}}\n\
         function f2 \"calls\" {{\n registers [t0, t0]\n params [r0]\n result t0\n 0: call r1, f0, [r0]\n 1: ret r1\n}}\n",
        body[0], body[1], body[2]
    );
    Loaded::new(okkama_sparrow::assemble(&text).unwrap_or_else(|e| panic!("{e}\n{text}")))
}

fn admits(loaded: &Loaded, resources: &Resources, values: bool, calls: bool) -> bool {
    Admission { loaded, resources, values, calls }.admits(1)
}

#[test]
fn a_loop_may_fill_builders_and_call_short_pure_methods() {
    let none = Resources::default();
    let pushes = loaded(", t2", ["builder.push r3, r3, r0", "move r1, r0", "move r1, r0"], "builder.new r3");
    assert!(admits(&pushes, &none, true, true));
    assert!(admits(&pushes, &none, true, false), "a builder is no call");
    assert!(!admits(&pushes, &none, false, false), "the switch");

    let calls = loaded("", ["call r1, f0, [r0]", "move r1, r0", "move r1, r0"], "const r1, int 1");
    assert!(admits(&calls, &none, true, true));
    assert!(!admits(&calls, &none, true, false), "the call would stay a call");
    let deeper = loaded("", ["call r1, f2, [r0]", "move r1, r0", "move r1, r0"], "const r1, int 1");
    assert!(!admits(&deeper, &none, true, true), "the callee calls");
    let itself = loaded("", ["call r1, f1, [r0]", "move r1, r0", "move r1, r0"], "const r1, int 1");
    assert!(!admits(&itself, &none, true, true), "the callee has a loop");

    assert!(!Admission { loaded: &calls, resources: &none, values: true, calls: true }.admits(2), "no loop, nothing to gain");
}

fn reaching(flags: Vec<bool>) -> Resources {
    let mut resources = Resources::default();
    (resources.enabled, resources.flags) = (true, flags);
    resources
}

/// An object with a resource identity is destroyed when its owner ends: making it twice would be seen.
#[test]
fn a_loop_makes_only_objects_without_a_destroy() {
    let makes = loaded(", t4", ["obj.new r3, obj0, [r0]", "obj.get r1, r3, 0", "move r1, r0"], "const r1, int 1");
    assert!(admits(&makes, &Resources::default(), true, true));
    let destroyed = reaching(vec![true]);
    assert!(!admits(&makes, &destroyed, true, true));
    let others = reaching(vec![false]);
    assert!(admits(&makes, &others, true, true));
}

#[test]
fn a_builder_is_kept_in_registers_only_while_one_register_holds_it() {
    let kept = |loaded: &Loaded| kept_builders(loaded, 1);
    let linear = loaded(", t2, t2", ["builder.push r4, r3, r0", "move r3, r4", "move r1, r0"], "builder.new r3");
    assert_eq!(kept(&linear), [false, false, false, true, true]);
    let twice = loaded(", t2, t2", ["builder.push r4, r3, r0", "builder.push r4, r3, r0", "move r3, r4"], "builder.new r3");
    assert!(kept(&twice).is_empty(), "r3 is pushed to again after r4 took it");
    let copied = loaded(", t2, t2", ["move r4, r3", "builder.push r3, r3, r0", "builder.push r4, r4, r0"], "builder.new r3");
    assert!(kept(&copied).is_empty(), "two registers hold one builder");
    // The collector reads the length in the cell to find the elements it must keep.
    let texts = loaded(", t6, t5", ["const r4, str \"a\"", "builder.push r3, r3, r4", "move r1, r0"], "builder.new r3");
    assert_eq!(kept(&texts), Vec::<bool>::new());
}
