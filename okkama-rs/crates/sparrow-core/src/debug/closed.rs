//! Which functions may run as machine code under a debugger (#1878): those that no way leads from to a place where it stops.
//!
//! A debugger reads the actions in progress from the interpreter's activations, and machine code has none: its values are in registers
//! and slots that only the collector can find, and only the references among them. So what a debugger shows is interpreted. Most of std
//! shows nothing and calls nothing that does. Nobody can tell on which engine such a function ran, since nothing stops while it is in
//! progress, so a hot one is compiled as in any other run.

use crate::intrinsics::{Intrinsic, sorts_alone};
use okkama_sparrow::{Instruction as I, Program};
use std::collections::HashMap;

/// For each function of `program`: no function that `shown` names can be in progress above it.
pub(super) fn closed(program: &Program, shown: impl Fn(usize) -> bool) -> Vec<bool> {
    let functions = &program.functions;
    // Who leads to whom, backwards: to each function, then to each slot of a role that is called, then to the end of an object.
    let mut from: Vec<Vec<usize>> = vec![Vec::new(); functions.len()];
    let mut slots: HashMap<(u32, u32), usize> = HashMap::new();
    let ends = from.len();
    from.push(Vec::new());
    let mut open: Vec<usize> = Vec::new();
    for (index, function) in functions.iter().enumerate() {
        // What waits leaves the stack and comes back to it, and a debugger shows who waits for whom.
        let mut leads = shown(index) || function.is_async || function.intrinsic.as_ref().is_some_and(|intrinsic| {
            Intrinsic::resolve(&intrinsic.name).is_none_or(|intrinsic| !intrinsic.is_alone() && !(intrinsic == Intrinsic::Ordering && sorts_alone(program, function)))
        });
        for instruction in &function.code {
            match instruction {
                I::Call { function, .. } => from[function.0 as usize].push(index),
                I::CallRole { role, slot, .. } => {
                    let slot = *slots.entry((role.0, *slot)).or_insert_with(|| {
                        from.push(Vec::new());
                        from.len() - 1
                    });
                    from[slot].push(index);
                }
                I::CallCap { ty, field, .. } => match program.caps[ty.0 as usize].fields.get(*field as usize) {
                    Some((_, function)) => from[function.0 as usize].push(index),
                    None => leads = true,
                },
                I::RegionLeave { .. } | I::RegionUnwind { .. } | I::ResourceLeave { .. } | I::ResourceUnwind { .. } => from[ends].push(index),
                // Whose action it is nobody knows before.
                I::CallFn { .. } | I::WorkerSpawn { .. } | I::Fut { .. } | I::FutSpawn { .. } => leads = true,
                // Only an async function has these, and that is open.
                I::Await { .. } | I::AwaitTake { .. } | I::RegionSettle { .. } | I::RegionSettleUnwind { .. } | I::ResourceSettle { .. } | I::ResourceSettleUnwind { .. } => leads = true,
                _ => {}
            }
        }
        if leads {
            open.push(index);
        }
    }
    for object in &program.objects {
        // An async one never runs in a function that does not wait.
        if let Some(destroy) = object.destroy.filter(|destroy| !functions[destroy.0 as usize].is_async) {
            from[destroy.0 as usize].push(ends);
        }
        for witness in &object.does {
            for (slot, function) in witness.slots.iter().enumerate() {
                if let Some(&slot) = slots.get(&(witness.role.0, slot as u32)) {
                    from[function.0 as usize].push(slot);
                }
            }
        }
    }
    let mut closed = vec![true; from.len()];
    open.iter().for_each(|&index| closed[index] = false);
    while let Some(index) = open.pop() {
        for &before in &from[index] {
            if std::mem::replace(&mut closed[before], false) {
                open.push(before);
            }
        }
    }
    closed.truncate(functions.len());
    closed
}

#[cfg(test)]
mod tests {
    use super::closed;

    /// `f0` is the program's action, which a debugger shows; the others are std. What each does is its last word.
    const PROGRAM: &str = r#"sparrow 25
module "closed" "1.0.0"
type t0 int
type t1 fn [] -> t0
type t2 array t0
type t3 object obj0
type t4 object obj1
type t5 role role0
type t6 region
type t7 array t3
role role0 "Sized" {
    method "size" [] -> t0
}
object obj0 "Own" {
    field "n" t0
    does role0 [f0]
DESTROY
}
object obj1 "Plain" {
    field "n" t0
    does role0 [f1]
}
function f0 "Own.size" {
    registers [t3, t0]
    params [r0]
    result t0
    0: const r1, int 1
    1: ret r1
}
function f1 "Plain.size: nothing" {
    registers [t4, t0]
    params [r0]
    result t0
    0: const r1, int 1
    1: ret r1
}
function f2 "calls it" {
    registers [t3, t0]
    params [r0]
    result t0
    0: call r1, f0, [r0]
    1: ret r1
}
function f3 "calls who calls it" {
    registers [t3, t0]
    params [r0]
    result t0
    0: call r1, f2, [r0]
    1: ret r1
}
function f4 "calls itself and nothing" {
    registers [t4, t0, t0]
    params [r0]
    result t0
    0: call r1, f1, [r0]
    1: call r2, f4, [r0]
    2: ret r1
}
function f5 "calls what it is given" {
    registers [t1, t0]
    params [r0]
    result t0
    0: call.fn r1, r0, []
    1: ret r1
}
function f6 "calls through a role" {
    registers [t5, t0]
    params [r0]
    result t0
    0: call.role r1, r0, role0, 0, []
    1: ret r1
}
function f7 "leaves a region" {
    registers [t6, t0]
    params []
    result t0
    0: region.enter r0
    1: const r1, int 1
    2: region.leave r0, _
    3: ret r1
}
function f8 "sorts numbers" intrinsic "okkama.array.ordering" [] [] {
    registers [t2]
    params [r0]
    result t2
}
function f9 "sorts" {
    registers [t2, t2]
    params [r0]
    result t2
    0: call r1, f8, [r0]
    1: ret r1
}
function f10 "destroy" {
    registers [t3]
    params [r0]
    result void
    0: ret _
}
entry f7
"#;

    /// The closed functions when those of `shown` are.
    fn of(source: &str, shown: &[usize]) -> Vec<usize> {
        let program = okkama_sparrow::assemble(source).unwrap_or_else(|error| panic!("{error}"));
        closed(&program, |function| shown.contains(&function)).iter().enumerate().filter_map(|(index, closed)| closed.then_some(index)).collect()
    }

    #[test]
    fn what_leads_to_a_shown_action_is_open() {
        let plain = PROGRAM.replace("DESTROY\n", "");
        assert_eq!(of(&plain, &[0]), [1, 4, 7, 8, 9, 10]);
        // Nothing is shown, and still nobody knows what a closure is.
        assert_eq!(of(&plain, &[]), [0, 1, 2, 3, 4, 6, 7, 8, 9, 10]);
        // The other object is the program's: a call through the role may come to it.
        assert_eq!(of(&plain, &[1]), [0, 2, 3, 7, 8, 9, 10]);
    }

    #[test]
    fn the_end_of_an_object_is_a_call() {
        let ends = PROGRAM.replace("DESTROY", "    destroy f10");
        assert_eq!(of(&ends, &[0]), [1, 4, 7, 8, 9, 10], "the destroy is std's");
        assert_eq!(of(&ends, &[10]), [0, 1, 2, 3, 4, 6, 8, 9], "it is the program's");
    }
}
