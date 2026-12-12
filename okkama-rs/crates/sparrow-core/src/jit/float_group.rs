//! #1184: one finiteness test per group of float operations, on the group's sinks, with an exact replay in the cold
//! path (Fable, `okkama-docs/docs/design/0710-fable-architecture.md` §7, CP0 `0710-1184-cp0.md`).
//!
//! A group is a straight run of one function's SPB code (no leader after its first instruction) made of `float.add`,
//! `float.sub`, `float.mul`, `float.div` (checked), `float.neg`, `float.abs`, `move` (carriers), `const` and
//! `float.cmp`: nothing in it calls a helper, allocates, suspends or fails. It starts at a checked operation and ends
//! at its last checked operation, holds 2 to [`FLOAT_GROUP_MAX`] of them, and its operations emit no check. After
//! the last one, the sinks `s` of [`float_sinks`] are tested at once: `Σ (s − s)` is +0 when they are all finite and
//! NaN otherwise. When the test fires, the cold replay receives the group's inputs as block parameters (opaque to the
//! egraph, so nothing merges with the hot code), recomputes the operations in order and sends the first non-finite
//! result to today's slow path of its operation (`rt_float`, its own `check(pc)`, a trap): every call there is
//! terminal, so no value lives across one and the hot code keeps its registers (CP1: same frame, no spill). The
//! failure keeps today's text, instruction, trace and handler.
//!
//! `SPARROW_CORE_FLOAT_GROUPS=0|all|sinks` (read once by the JIT; default `sinks`): `0` emits every operation with its
//! own check as before, `all` tests every checked result of a group (the ticket's form), `sinks` only the sinks.

use super::{Block, Emitter, FLOAT_SLOW_PATH_RETURNED, MemFlagsData, TrapCode, Value, types};
use cranelift_codegen::ir::BlockArg;
use cranelift_codegen::ir::InstBuilder;
use cranelift_codegen::ir::condcodes::FloatCC;
use okkama_sparrow::{Instruction as I, Register};
use std::collections::HashMap;

/// Checked operations in one group at most; a longer run is cut after this many.
pub(super) const FLOAT_GROUP_MAX: usize = 16;

/// The user trap at the end of a replay: the group's test fired and no operation failed, a broken invariant of the
/// sink rule, never a program's failure.
pub(super) const FLOAT_GROUP_REPLAY_FOUND_NOTHING: u8 = 3;

/// `SPARROW_CORE_FLOAT_GROUPS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FloatGroups {
    /// Every float operation keeps its own check.
    Off,
    /// A group tests every checked result.
    All,
    /// A group tests its sinks only.
    Sinks,
}

impl FloatGroups {
    /// The process's setting (default `sinks`, Fable's CP1 ruling); a value it cannot read is an error.
    pub(super) fn from_env() -> Result<Self, String> {
        Ok(match crate::env_switch::choice("SPARROW_CORE_FLOAT_GROUPS", &["0", "all", "sinks"])? {
            Some(0) => Self::Off,
            Some(1) => Self::All,
            Some(_) | None => Self::Sinks,
        })
    }
}

/// `+ − × ÷`: an operation whose result is checked.
fn checked(instruction: &I) -> bool {
    matches!(instruction, I::FloatAdd { .. } | I::FloatSub { .. } | I::FloatMul { .. } | I::FloatDiv { .. })
}

/// The last instruction of the group that starts at the checked operation `start`, or `None` when the run holds
/// fewer than two checked operations. `leader(pc)`: control enters `pc` other than by falling through.
pub(super) fn float_group_end(code: &[I], start: usize, leader: impl Fn(usize) -> bool) -> Option<usize> {
    let (mut end, mut count) = (start, 0);
    for (pc, instruction) in code.iter().enumerate().skip(start) {
        if pc > start && leader(pc) {
            break;
        }
        match instruction {
            instruction if checked(instruction) => {
                count += 1;
                end = pc;
                if count == FLOAT_GROUP_MAX {
                    break;
                }
            }
            I::FloatNeg { .. } | I::FloatAbs { .. } | I::Move { .. } | I::Const { .. } | I::FloatCmp { .. } => {}
            _ => break,
        }
    }
    (count >= 2).then_some(end)
}

/// The group positions of the checked operations whose results the group's one test reads: under `Sinks`, those
/// that no later checked operation of the group carries; under `All`, every one.
///
/// Lemma (§7, CP1): in IEEE arithmetic a non-finite operand makes a non-finite result of + − × and of ÷ as the
/// dividend, and neg, abs and move keep it; a divisor (`x ÷ inf = 0`) and a comparison drop it. A checked result that
/// a later checked operation carries is non-finite only if that later result is, so by induction on position the
/// group's first non-finite result reaches a result nothing carries, which is tested. Nothing about the inputs or
/// about what is live after the group is needed: an input is never tested, and one that is not finite fails today
/// only through a checked result, which the group tests the same way.
pub(super) fn float_sinks(code: &[I], rule: FloatGroups) -> Vec<usize> {
    // The register's value has the finiteness of the checked result at this group position.
    let mut holds: HashMap<Register, usize> = HashMap::new();
    let mut carried = vec![false; code.len()];
    for (position, instruction) in code.iter().enumerate() {
        let mut carry = |register: &Register| {
            if let Some(&origin) = holds.get(register) {
                carried[origin] = true;
            }
        };
        match instruction {
            I::FloatAdd { dst, left, right } | I::FloatSub { dst, left, right } | I::FloatMul { dst, left, right } => {
                carry(left);
                carry(right);
                holds.insert(dst.0, position);
            }
            I::FloatDiv { dst, left, .. } => {
                // The dividend carries; the divisor does not.
                carry(left);
                holds.insert(dst.0, position);
            }
            I::FloatNeg { dst, operand } | I::FloatAbs { dst, operand } | I::Move { dst, source: operand } => {
                match holds.get(operand).copied() {
                    Some(origin) => holds.insert(dst.0, origin),
                    None => holds.remove(&dst.0),
                };
            }
            // A comparison does not carry; its flag is no float.
            I::FloatCmp { dst, .. } | I::Const { dst, .. } => {
                holds.remove(&dst.0);
            }
            other => unreachable!("{} is not in the float-group whitelist", other.mnemonic()),
        }
    }
    (0..code.len())
        .filter(|&position| checked(&code[position]) && (rule == FloatGroups::All || !carried[position]))
        .collect()
}

/// What a group's operation computed, for the replay.
#[derive(Clone, Copy)]
enum Op {
    /// `scalar::FLOAT_ADD` … `FLOAT_DIV`.
    Binary(u64, Value),
    Neg,
    Abs,
}

#[derive(Clone, Copy)]
struct GroupOp {
    pc: usize,
    op: Op,
    operand: Value,
    value: Value,
}

/// The group being emitted.
pub(super) struct FloatGroup {
    end: usize,
    /// The pcs of the checked operations whose results the test reads.
    sinks: Vec<usize>,
    ops: Vec<GroupOp>,
}

impl Emitter<'_, '_> {
    /// At the checked operation `pc`: emit it without its check (true) as part of a group, opening the group here
    /// when none is open and one starts here; false: emit it as before.
    pub(super) fn float_grouped(&mut self, pc: usize, op: u64, left: Value, right: Value, value: Value) -> bool {
        if self.float_group.is_none() {
            self.open_float_group(pc);
        }
        let Some(group) = &mut self.float_group else {
            return false;
        };
        group.ops.push(GroupOp { pc, op: Op::Binary(op, right), operand: left, value });
        if pc == group.end {
            self.close_float_group();
        }
        true
    }

    /// `float.neg` or `float.abs` at `pc` made `value` from `operand`: the replay repeats it when the group is open.
    pub(super) fn float_carried(&mut self, pc: usize, neg: bool, operand: Value, value: Value) {
        if let Some(group) = &mut self.float_group {
            group.ops.push(GroupOp { pc, op: if neg { Op::Neg } else { Op::Abs }, operand, value });
        }
    }

    fn open_float_group(&mut self, pc: usize) {
        let rule = self.jit.float_groups;
        let loaded = self.loaded;
        let source = &loaded.program.functions[self.function];
        // A handler could read a register the group wrote after the failing operation; an async body keeps its
        // registers and roots in its frame; plain code takes the shared path.
        if rule == FloatGroups::Off
            || self.plain
            || source.is_async
            || !source.handlers.is_empty()
            || self.roots.is_some()
            || self.resident
            || self.frame.is_some()
        {
            return;
        }
        let Some(end) = float_group_end(&source.code, pc, |at| self.blocks[at].is_some()) else {
            return;
        };
        let sinks: Vec<usize> =
            float_sinks(&source.code[pc..=end], rule).into_iter().map(|position| pc + position).collect();
        let operations = source.code[pc..=end].iter().filter(|instruction| checked(instruction)).count();
        okkama_devtrace::count!("jit", "float groups");
        okkama_devtrace::count!("jit", "float operations grouped", operations);
        okkama_devtrace::count!("jit", "float group tests", sinks.len());
        self.float_group = Some(FloatGroup { end, sinks, ops: Vec::new() });
    }

    /// After the group's last operation: the test of its sinks, and the cold replay.
    fn close_float_group(&mut self) {
        let group = self.float_group.take().expect("an open float group");
        let mut sum = None;
        for pc in &group.sinks {
            let sink = group.ops.iter().find(|op| op.pc == *pc).expect("a sink is a group operation").value;
            let difference = self.builder.ins().fsub(sink, sink);
            sum = Some(match sum {
                None => difference,
                Some(sum) => self.builder.ins().fadd(sum, difference),
            });
        }
        // The last checked operation is always a sink: nothing after it carries its result.
        let sum = sum.expect("a group has a sink");
        let finite = self.builder.ins().fcmp(FloatCC::Ordered, sum, sum);
        let replay = self.builder.create_block();
        let next = self.builder.create_block();
        self.builder.set_cold_block(replay);
        self.replay(&group, finite, replay, next);
    }

    /// The cold replay: the group's inputs as the block's parameters, the operations again in order, each checked
    /// one followed by its own slow path (terminal) when its result is not finite.
    fn replay(&mut self, group: &FloatGroup, finite: Value, replay: Block, next: Block) {
        let results: Vec<Value> = group.ops.iter().map(|op| op.value).collect();
        let mut inputs: Vec<Value> = Vec::new();
        for op in &group.ops {
            let right = match op.op {
                Op::Binary(_, right) => Some(right),
                _ => None,
            };
            for operand in std::iter::once(op.operand).chain(right) {
                if !results.contains(&operand) && !inputs.contains(&operand) {
                    inputs.push(operand);
                }
            }
        }
        let mut replayed: HashMap<Value, Value> = HashMap::new();
        let args: Vec<BlockArg> = inputs.iter().map(|&input| input.into()).collect();
        self.builder.ins().brif(finite, next, &[], replay, &args);
        self.builder.switch_to_block(replay);
        for &input in &inputs {
            let param = self.builder.append_block_param(replay, types::F64);
            replayed.insert(input, param);
        }
        let ctx = self.ctx();
        for op in &group.ops {
            let operand = replayed[&op.operand];
            let value = match op.op {
                Op::Neg => self.builder.ins().fneg(operand),
                Op::Abs => self.builder.ins().fabs(operand),
                Op::Binary(code, right) => {
                    let right = replayed[&right];
                    let value = match code {
                        crate::scalar::FLOAT_ADD => self.builder.ins().fadd(operand, right),
                        crate::scalar::FLOAT_SUB => self.builder.ins().fsub(operand, right),
                        crate::scalar::FLOAT_MUL => self.builder.ins().fmul(operand, right),
                        _ => self.builder.ins().fdiv(operand, right),
                    };
                    let difference = self.builder.ins().fsub(value, value);
                    let ok = self.builder.ins().fcmp(FloatCC::Ordered, difference, difference);
                    let slow = self.builder.create_block();
                    let cont = self.builder.create_block();
                    self.builder.set_cold_block(slow);
                    self.builder.set_cold_block(cont);
                    self.builder.ins().brif(ok, cont, &[], slow, &[]);
                    // Today's slow path of this operation, with its own pc.
                    self.builder.switch_to_block(slow);
                    let code = self.iconst(code as i64);
                    let left = self.builder.ins().bitcast(types::I64, MemFlagsData::new(), operand);
                    let right = self.builder.ins().bitcast(types::I64, MemFlagsData::new(), right);
                    self.helper(|h| h.float, &[ctx, code, left, right]).expect("result");
                    self.check(op.pc);
                    let current = self.builder.current_block().expect("a block");
                    self.builder.set_cold_block(current);
                    self.builder.ins().trap(TrapCode::unwrap_user(FLOAT_SLOW_PATH_RETURNED));
                    self.builder.switch_to_block(cont);
                    value
                }
            };
            replayed.insert(op.value, value);
        }
        self.builder.ins().trap(TrapCode::unwrap_user(FLOAT_GROUP_REPLAY_FOUND_NOTHING));
        self.builder.switch_to_block(next);
    }
}
