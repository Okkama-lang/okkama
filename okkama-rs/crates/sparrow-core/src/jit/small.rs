//! Which functions get a small-int version (#1113): their ints are untagged machine words, checked once, where they
//! enter (a parameter, an array element, a field, an arithmetic result). An int that leaves the tagged-small range
//! restarts the call from its entry in the general version, so nothing such a function did may be observable.
//!
//! Every such function: arithmetic, comparisons, array reads, traps, moves and branches. A function with a loop may
//! also (#1527) fill builders, make and read objects without a resource identity, and call short methods of the same
//! kind, which are inlined: what it made before a restart nobody has seen, and the collector takes it.
use super::{INLINE_CALLEE, INLINE_TOTAL, ROLE_INLINES, accessor, has_loop};
use crate::failures::Resources;
use crate::program::{Kind, Loaded};
use crate::word;
use okkama_sparrow::{Access, Constant, Function, Instruction as I, Register, RoleRef, Target, Type};

/// What a small-int version may hold besides the plain instructions (#1527).
#[derive(Clone, Copy)]
pub(super) struct Admission<'a> {
    pub loaded: &'a Loaded,
    pub resources: &'a Resources,
    /// Builders and objects.
    pub values: bool,
    /// Calls, inlined.
    pub calls: bool,
}

/// Does `function` get a small-int version by its plain instructions alone?
pub(super) fn plain(loaded: &Loaded, function: usize) -> bool {
    let source = &loaded.program.functions[function];
    let mut arithmetic = false;
    shape(loaded, function)
        && source.code.iter().all(|instruction| {
            arithmetic |= is_arithmetic(instruction);
            plain_instruction(instruction)
        })
        && arithmetic
}

/// A synchronous Okkama function without handlers whose registers are ints, raw words (bool, char, enum), floats
/// (#1178) and references.
fn shape(loaded: &Loaded, function: usize) -> bool {
    let source = &loaded.program.functions[function];
    !source.is_async
        && source.native.is_none()
        && source.intrinsic.is_none()
        && source.handlers.is_empty()
        && loaded.functions[function].kinds.iter().all(|kind| matches!(kind, Kind::Int | Kind::Raw | Kind::Ref | Kind::Float))
}

fn is_arithmetic(instruction: &I) -> bool {
    matches!(instruction, I::IntAdd { .. } | I::IntSub { .. } | I::IntMul { .. } | I::IntMod { .. } | I::IntDiv { .. } | I::IntCmp { .. })
}

fn plain_instruction(instruction: &I) -> bool {
    match instruction {
        I::Const { value: Constant::Int(text), .. } => {
            text.parse::<i64>().is_ok_and(|n| (word::SMALL_MIN..=word::SMALL_MAX).contains(&n))
        }
        I::Const { value: Constant::Bool(_) | Constant::Char(_) | Constant::Float(_), .. } => true,
        // #1178: float arithmetic and comparisons (never a conversion: its fast path reads an int's tag). It is pure,
        // and a float failure fails this call at the same instruction as the general version would.
        I::FloatAdd { .. } | I::FloatSub { .. } | I::FloatMul { .. } | I::FloatDiv { .. } | I::FloatNeg { .. }
        | I::FloatAbs { .. } | I::FloatSqrt { .. } | I::FloatCmp { .. } => true,
        I::Move { .. } | I::BoolNot { .. } | I::BoolCmp { .. } | I::Jump { .. } | I::Branch { .. } | I::Return { .. } => true,
        // #1525: a range's check, say. It fails the call at the same instruction as the general version would.
        I::Trap { .. } => true,
        // #1525: arrays are immutable, so reading one again observes the same.
        I::ArrayLen { .. } | I::ArrayGet { .. } => true,
        _ => is_arithmetic(instruction),
    }
}

impl Admission<'_> {
    /// Does `function` get a small-int version?
    pub(super) fn admits(&self, function: usize) -> bool {
        if plain(self.loaded, function) {
            return true;
        }
        let source = &self.loaded.program.functions[function];
        if !self.values || !shape(self.loaded, function) || !has_loop(source) {
            return false;
        }
        let mut arithmetic = false;
        // Instructions inlined so far, as the emitter counts them against `INLINE_TOTAL`.
        let mut inlined = 0;
        let admitted = source.code.iter().all(|instruction| {
            arithmetic |= is_arithmetic(instruction);
            plain_instruction(instruction)
                || self.value_instruction(source, instruction)
                || match self.inlined_by(function, instruction) {
                    Some(callees) => {
                        inlined += callees.iter().map(|&(_, callee)| self.loaded.program.functions[callee].code.len()).sum::<usize>();
                        inlined <= INLINE_TOTAL
                    }
                    None => false,
                }
        });
        admitted && arithmetic
    }

    /// An instruction that makes or reads a value nobody else sees change (#1527).
    fn value_instruction(&self, source: &Function, instruction: &I) -> bool {
        let ty = |register: &Register| self.loaded.program.ty(source.registers[register.0 as usize]);
        // Making an object with a resource identity is an effect: its destroy runs.
        let silent = |object: u32| !self.resources.enabled || !self.resources.flags[object as usize];
        match instruction {
            I::Const { value: Constant::Str(_), .. } => true,
            I::BuilderNew { dst } | I::BuilderSized { dst, .. } => matches!(ty(&dst.0), Some(Type::Builder(_))),
            I::BuilderPush { .. } => true,
            I::BuilderFinish { dst, .. } => matches!(ty(&dst.0), Some(Type::Array(_))),
            I::ObjNew { object, .. } => silent(object.0),
            I::ObjGet { .. } | I::RoleWrap { .. } | I::EnumCase { .. } | I::EnumCmp { .. } => true,
            _ => false,
        }
    }

    /// The (object, function) pairs a call in a small-int version of `function` inlines: one function for a static
    /// call (its object is 0), an implementer each for a role's. None when it is no such call.
    fn inlined_by(&self, function: usize, instruction: &I) -> Option<Vec<(usize, usize)>> {
        let kinds = &self.loaded.functions[function].kinds;
        let kind = |register: &Register| kinds[register.0 as usize];
        let fits = |callee: usize, registers: &[Register], dst: Option<Register>| {
            let source = &self.loaded.program.functions[callee];
            let callee = &self.loaded.functions[callee];
            source.params.len() == registers.len()
                && source.params.iter().zip(registers).all(|(param, register)| callee.kinds[param.0 as usize] == kind(register))
                && dst.is_none_or(|dst| source.result.is_some_and(|result| Kind::of(&self.loaded.program, result) == kind(&dst)))
        };
        match instruction {
            I::Call { dst, function: callee, args } => {
                let callee = callee.0 as usize;
                (self.leaf(callee) && fits(callee, args, dst.as_ref().map(|dst| dst.0))).then(|| vec![(0, callee)])
            }
            I::CallRole { dst, receiver, role, slot, args } => {
                let registers: Vec<Register> = std::iter::once(*receiver).chain(args.iter().copied()).collect();
                let callees = self.implementers(*role, *slot)?;
                callees.iter().all(|&(_, callee)| fits(callee, &registers, dst.as_ref().map(|dst| dst.0))).then_some(callees)
            }
            _ => None,
        }
    }

    /// The implementers of a role's slot, as (object, function), when there are from one to `ROLE_INLINES` and each is
    /// a [`Admission::leaf`].
    pub(super) fn implementers(&self, role: RoleRef, slot: u32) -> Option<Vec<(usize, usize)>> {
        let mut found = Vec::new();
        for (object, declaration) in self.loaded.program.objects.iter().enumerate() {
            let Some(witness) = declaration.does.iter().find(|witness| witness.role == role) else { continue };
            let function = witness.slots[slot as usize].0 as usize;
            if found.len() == ROLE_INLINES || !self.leaf(function) {
                return None;
            }
            found.push((object, function));
        }
        (!found.is_empty()).then_some(found)
    }

    /// A short function without a loop or a call of its own, all of whose instructions a small-int version may hold.
    fn leaf(&self, function: usize) -> bool {
        let source = &self.loaded.program.functions[function];
        self.calls
            && shape(self.loaded, function)
            && source.code.len() <= INLINE_CALLEE
            && !has_loop(source)
            && (accessor(source).is_some()
                || source.code.iter().all(|instruction| plain_instruction(instruction) || self.value_instruction(source, instruction)))
    }
}

/// May the code of `source`, or of what it inlines, reach a safepoint while a reference is in use? Then a small-int
/// version keeps stack maps for its references.
pub(super) fn has_safepoints(source: &Function) -> bool {
    source.code.iter().any(|instruction| {
        matches!(
            instruction,
            I::BuilderNew { .. } | I::BuilderSized { .. } | I::BuilderPush { .. } | I::BuilderFinish { .. } | I::ObjNew { .. }
                | I::Call { .. } | I::CallRole { .. }
        )
    })
}

/// #1519: may a small-int version of `function` be entered at loop header `pc` with the registers of an interpreted
/// activation? Its builders are copied there, so each must be held by one register.
pub(super) fn loop_entry(loaded: &Loaded, function: usize, pc: usize) -> bool {
    let source = &loaded.program.functions[function];
    let Some(live) = live_at(source, pc) else { return false };
    let builders = builders(loaded, function);
    !live.iter().zip(&builders).any(|(live, builder)| *live && builder.is_some()) || linear(source, &builders)
}

/// The registers of `source` live at instruction `pc`.
pub(super) fn live_at(source: &Function, pc: usize) -> Option<Vec<bool>> {
    let live = okkama_sparrow::live_sets(source)?;
    Some((0..source.registers.len()).map(|register| live[pc][register / 64] >> (register % 64) & 1 != 0).collect())
}

/// Per register, whether it holds a builder, and then whether of elements without pointers.
fn builders(loaded: &Loaded, function: usize) -> Vec<Option<bool>> {
    loaded.program.functions[function]
        .registers
        .iter()
        .map(|&ty| match loaded.program.ty(ty) {
            Some(Type::Builder(element)) => Some(Kind::of(&loaded.program, *element) != Kind::Ref),
            _ => None,
        })
        .collect()
}

/// #1527: the registers of `function` whose builder's length, capacity and buffer a small-int version may keep in
/// machine registers while it is filled (a length read back from memory makes every push wait for the one before).
/// Those that hold elements without pointers, so that the collector misses nothing in a builder whose length in memory
/// is behind; and only when no builder is used again after the push, the move or the finish that took it.
pub(super) fn kept_builders(loaded: &Loaded, function: usize) -> Vec<bool> {
    let source = &loaded.program.functions[function];
    let registers = builders(loaded, function);
    if registers.contains(&Some(true)) && linear(source, &registers) {
        registers.into_iter().map(|kept| kept == Some(true)).collect()
    } else {
        Vec::new()
    }
}

/// Is no builder of `source` (`registers` says which hold one) used again after the push, the move or the finish that
/// took it?
fn linear(source: &Function, registers: &[Option<bool>]) -> bool {
    let Some(live) = okkama_sparrow::live_sets(source) else { return false };
    let lives = |pc: usize, register: Register| live[pc][register.0 as usize / 64] >> (register.0 % 64) & 1 != 0;
    let is_builder = |register: &Register| registers[register.0 as usize].is_some();
    let moved = |target: &Target| {
        target.moves.iter().enumerate().all(|(index, (_, from))| {
            !is_builder(from)
                || (!target.moves[..index].iter().any(|(_, other)| other == from)
                    && (!lives(target.pc as usize, *from) || target.moves.iter().any(|(dst, _)| dst == from)))
        })
    };
    source.code.iter().enumerate().all(|(pc, instruction)| {
        let taken = |from: &Register, dst: &Register| from == dst || !lives(pc + 1, *from);
        match instruction {
            I::BuilderPush { dst, builder, value } => !is_builder(value) && taken(builder, &dst.0),
            I::BuilderFinish { dst, builder } => taken(builder, &dst.0),
            I::Move { dst, source } if is_builder(source) => taken(source, &dst.0),
            _ => {
                let mut fine = true;
                instruction.visit(&mut |access| match access {
                    Access::Use(register) => fine &= !is_builder(&register),
                    Access::Target(target) => fine &= moved(target),
                    _ => {}
                });
                fine
            }
        }
    })
}
