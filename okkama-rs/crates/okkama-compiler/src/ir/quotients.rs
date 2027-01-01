//! A quotient that is only asked for its whole part is a whole division (#1909).
//!
//! `let half = n / 2; half.int();` made a rational, which allocates, and took its whole part. Written as
//! `(n / 2).int()` it is one `int.div` already (#1686). Here the same holds for a quotient that has a name, that an
//! inlined action gives, or that stood in a field of an object the scalar pass has taken apart.
//!
//! The division stays where it was written, so a zero divisor fails there and with the same message. A quotient that
//! anything else reads, a comparison or a branch's value included, stays a rational.
use super::{Function, InstKind, IntBinaryOp, Module, RatOp, Type, ValueId};
use std::collections::HashMap;

/// Make the quotients of every function that are only truncated whole divisions; how many there were.
pub fn whole_quotients(module: &mut Module) -> usize {
    module.functions.iter_mut().map(whole).sum()
}

fn whole(function: &mut Function) -> usize {
    let mut quotients = vec![false; function.values.len()];
    for inst in function.blocks.iter().flat_map(|block| &block.insts) {
        if let (InstKind::Rat { op: RatOp::New, .. }, Some(result)) = (&inst.kind, inst.result) {
            quotients[result.0] = true;
        }
    }
    if !quotients.contains(&true) {
        return 0;
    }
    let truncated = |function: &Function, kind: &InstKind, result: Option<ValueId>| match (kind, result) {
        (InstKind::Cvt(from), Some(result)) if function.values[result.0] == Type::Int => Some((*from, result)),
        _ => None,
    };
    for block in &function.blocks {
        for inst in &block.insts {
            if truncated(function, &inst.kind, inst.result).is_none() {
                inst.kind.operands().iter().for_each(|read| quotients[read.0] = false);
            }
        }
        let passed = block.term.kind.targets().into_iter().chain(&block.unwind).flat_map(|target| &target.args);
        for read in block.term.kind.operands().iter().chain(passed) {
            quotients[read.0] = false;
        }
    }
    // The whole part of such a quotient is the quotient now.
    let mut same: HashMap<ValueId, ValueId> = HashMap::new();
    for block in &mut function.blocks {
        block.insts.retain_mut(|inst| {
            match (&inst.kind, inst.result) {
                (InstKind::Rat { op: RatOp::New, args }, Some(result)) if quotients[result.0] => {
                    let &[left, right] = &args[..] else { unreachable!("a quotient of two integers") };
                    inst.kind = InstKind::IntBinary { op: IntBinaryOp::Div, left, right };
                }
                (&InstKind::Cvt(from), Some(result)) if quotients[from.0] => {
                    same.insert(result, from);
                    return false;
                }
                _ => {}
            }
            true
        });
    }
    for (index, _) in quotients.iter().enumerate().filter(|(_, whole)| **whole) {
        function.values[index] = Type::Int;
    }
    let read = |value: &mut ValueId| {
        if let Some(&quotient) = same.get(value) {
            *value = quotient;
        }
    };
    for block in &mut function.blocks {
        block.insts.iter_mut().flat_map(|inst| inst.kind.operands_mut()).for_each(read);
        block.term.kind.operands_mut().into_iter().for_each(read);
        let targets = block.term.kind.targets_mut().into_iter().chain(&mut block.unwind);
        targets.flat_map(|target| &mut target.args).for_each(read);
    }
    if !same.is_empty() {
        super::cfg::renumber_values(function);
    }
    quotients.iter().filter(|whole| **whole).count()
}
