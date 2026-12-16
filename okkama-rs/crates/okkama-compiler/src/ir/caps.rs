//! #1514: a cap is its owner seen through a list of projections, and each projection is a function of the owner, known
//! from the cap's type. A read `call.cap %k, #N()` of a cap made in the same function (`%k = cap.make %owner`) is
//! therefore the direct call `call @Owner::Cap.field(%owner)`, as an accessor's is. It runs before `inline`, so that
//! small projections are inlined and the owner can be replaced by its fields (`scalars`).
//!
//! The value the cap was made from is read, not the variable it came from: a cap bound before its object was rebound to
//! a successor still reads the original. A cap that also leaves the function keeps its `cap.make`; a cap that comes from
//! elsewhere (a parameter, a field) keeps its `call.cap`, which the engines call directly. An async projection stays: its
//! call makes a Future.
use super::{FuncId, Function, InstKind, Module, Type, ValueId};

/// Turn the reads of the caps every function makes into direct calls, and drop the caps nothing reads any more.
pub fn resolve_caps(module: &mut Module) {
    let projections: Vec<Vec<Option<FuncId>>> = module.caps.iter()
        .map(|cap| cap.fields.iter()
            .map(|(_, func)| Some(*func).filter(|func| module.function(*func).is_some_and(|callee| !callee.is_async())))
            .collect())
        .collect();
    if projections.is_empty() {
        return;
    }
    for function in &mut module.functions {
        resolve_in(function, &projections);
    }
}

fn resolve_in(function: &mut Function, projections: &[Vec<Option<FuncId>>]) {
    let mut owner: Vec<Option<ValueId>> = vec![None; function.values.len()];
    let mut any = false;
    for inst in function.blocks.iter().flat_map(|block| &block.insts) {
        if let (InstKind::CapMake(made_of), Some(result)) = (&inst.kind, inst.result) {
            owner[result.0] = Some(*made_of);
            any = true;
        }
    }
    if !any {
        return;
    }
    let Function { values, blocks, .. } = &mut *function;
    for inst in blocks.iter_mut().flat_map(|block| &mut block.insts) {
        if let InstKind::CallCap { cap, field } = &inst.kind
            && let Some(owner) = owner[cap.0]
            && let Type::Cap(id) = &values[cap.0]
            && let Some(func) = projections.get(id.0).and_then(|fields| fields.get(*field)).copied().flatten()
        {
            inst.kind = InstKind::Call { func, args: vec![owner] };
        }
    }
    let read = super::inline::read_values(function);
    let mut dropped = false;
    for block in &mut function.blocks {
        block.insts.retain(|inst| {
            let unread = matches!(inst.kind, InstKind::CapMake(_)) && inst.result.is_none_or(|result| !read[result.0]);
            dropped |= unread;
            !unread
        });
    }
    if dropped {
        super::cfg::renumber_values(function);
    }
}
