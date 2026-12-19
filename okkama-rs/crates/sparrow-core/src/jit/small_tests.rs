//! #1527: which loops get a small-int version, and which builders it keeps in machine registers.
use super::small::{Admission, kept_builders};
use crate::failures::Resources;
use crate::program::Loaded;

/// A module whose f1 is a loop over r1 turns around `body` (instructions 3 to 5; r3 is the count down), with `registers`
/// after its four; f0 doubles its argument, f2 calls, obj0 is an object of one int.
fn loaded(registers: &str, body: [&str; 3], before: &str) -> Loaded {
    let text = format!(
        "sparrow 21\nmodule \"small\" \"1.0.0\"\ntype t0 int\ntype t1 bool\ntype t2 builder t0\ntype t3 array t0\ntype t4 object obj0\n\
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

/// Run a program tiered, every loop entered from the interpreter at its 100th turn, and hand its runtime to `seen`.
fn entered(source: &str, seen: impl Fn(&crate::runtime::Runtime) + Send + 'static) -> i64 {
    let source = source.to_owned();
    let run = move || {
        let loaded = Loaded::verified(okkama_sparrow::assemble(&source).unwrap_or_else(|e| panic!("{e}"))).unwrap();
        let mut runtime = Box::new(crate::runtime::Runtime::new(loaded).unwrap());
        runtime.use_engine(crate::Engine::Tiered(crate::Tier { calls: 1 << 20, edges: 100 }));
        runtime.jit.cold.promote_behind = false;
        let result = runtime.run_entry(8 << 20).unwrap_or_else(|e| panic!("{}", e.0));
        seen(&runtime);
        result
    };
    std::thread::Builder::new().stack_size(16 << 20).spawn(run).unwrap().join().unwrap()
}

/// main counts down from `turns`, adding `step` to a total from `from` and pushing each count to a builder made before
/// the loop: the result is the count of pushes, and one more when the total grew by `growth`.
fn filling(turns: i64, from: &str, step: &str, growth: &str) -> String {
    format!(
        "sparrow 21\nmodule \"small\" \"1.0.0\"\ntype t0 int\ntype t1 bool\ntype t2 builder t0\ntype t3 array t0\n\
         function f0 \"main\" {{\n registers [t0, t0, t1, t2, t3, t0, t0, t0]\n params []\n result t0\n 0: const r0, int {turns}\n \
         1: const r1, int {from}\n 2: const r5, int {step}\n 3: const r6, int 1\n 4: const r7, int 0\n 5: builder.new r3\n \
         6: int.cmp gt, r2, r0, r7\n 7: br r2, @8, @12\n 8: int.add r1, r1, r5\n 9: builder.push r3, r3, r0\n \
         10: int.sub r0, r0, r6\n 11: jmp @6\n 12: builder.finish r4, r3\n 13: arr.len r0, r4\n 14: const r5, int {from}\n \
         15: int.sub r1, r1, r5\n 16: const r5, int {growth}\n 17: int.cmp eq, r2, r1, r5\n 18: br r2, @19, @20\n \
         19: int.add r0, r0, r6\n 20: ret r0\n}}\nentry f0\n"
    )
}

/// #1519: a loop that runs once, and so began in the interpreter, goes on in its small-int version. An int that leaves
/// the small range later, or is big already when it is entered, goes on in the general version of the same entry from
/// the registers the interpreter left: no push is lost or done twice.
#[test]
fn a_loop_entered_from_the_interpreter_is_a_small_int_version() {
    let loops = |runtime: &crate::runtime::Runtime| -> Vec<bool> {
        let entries = runtime.jit.general.iter().filter(|((_, entry), _)| matches!(entry, super::Entry::Osr(_)));
        entries.map(|(_, general)| general.code != 0).collect()
    };
    assert_eq!(entered(&filling(1000, "5", "7", "7000"), move |r| assert_eq!(loops(r), [false], "no restart")), 1001);
    let late = filling(1000, "4611686018427387000", "1", "1000");
    assert_eq!(entered(&late, move |r| assert_eq!(loops(r), [true], "restarted at turn 904")), 1001);
    let big = filling(1000, "4611686018427387903", "1", "1000");
    assert_eq!(entered(&big, move |r| assert_eq!(loops(r), [true], "big at entry")), 1001);
}

/// #1519: which registers hold one constant wherever they hold a value.
#[test]
fn a_loop_entry_knows_the_constants_of_its_function() {
    let program = okkama_sparrow::assemble(&filling(1000, "5", "7", "7")).unwrap();
    let constants: Vec<u32> = super::constant_registers(&program.functions[0]).iter().map(|(register, _)| register.0).collect();
    // r0 and r1 change in the loop, r5 is another constant in between.
    assert_eq!(constants, [6, 7]);
    let same = okkama_sparrow::assemble(&filling(1, "7", "7", "7")).unwrap();
    let constants: Vec<u32> = super::constant_registers(&same.functions[0]).iter().map(|(register, _)| register.0).collect();
    assert_eq!(constants, [5, 6, 7], "two consts of one value are one constant");
    let loaded = loaded("", ["move r1, r0", "move r1, r0", "move r1, r0"], "const r1, int 1");
    assert!(super::constant_registers(&loaded.program.functions[1]).is_empty(), "a parameter is none");
}
