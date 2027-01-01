//! Проверенный IR → программа Sparrow (SPB).
//!
//! Значения SSA с непересекающейся жизнью делят регистр кадра
//! (`registers`); блоки раскладываются
//! подряд, переход к блоку — переход к его первой инструкции с параллельной
//! записью параметров блока. Значение, которое IR передаёт последним
//! параметром цели (`catch`, `lookup`, отказ `unwind`), пишет сама
//! инструкция (или обработчик). Цель `unwind` блока — обработчик диапазона
//! его инструкций, включая терминатор. Таблицы модуля переносятся целиком.
mod check;
mod registers;

use crate::{ir, source::Span};
use okkama_sparrow::{
    BitOp, CapDecl, CapRef, CatchKind, Cmp, Constant, Data, Dst, EnumDecl, EnumRef, FuncRef, FutOp, Function,
    Handler, Instruction as I, Intrinsic, ObjectDecl, ObjectRef, OrderKey, Program, Register, RoleDecl, RoleMethod,
    GlobalDecl, RoleRef, StrFn, Target, TrapCode, Type, TypeRef, VariantDecl, VariantRef, Witness,
};
use std::{collections::HashMap, fmt};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerateError {
    pub span: Span,
    pub message: String,
    /// The function whose span this is (#1006): with the module's debug
    /// sources it names the file; `None` for module-level errors.
    pub function: Option<usize>,
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sparrow codegen: {}", self.message)
    }
}

impl std::error::Error for GenerateError {}

fn error(span: Span, message: impl Into<String>) -> GenerateError {
    GenerateError {
        span,
        message: message.into(),
        function: None,
    }
}

/// Таблица типов: каждый тип IR — одна запись, вложенные раньше внешних.
#[derive(Default)]
struct Types {
    table: Vec<Type>,
    index: HashMap<ir::Type, TypeRef>,
}

impl Types {
    fn intern(&mut self, ty: &ir::Type) -> TypeRef {
        if let Some(found) = self.index.get(ty) {
            return *found;
        }
        let entry = match ty {
            ir::Type::Int => Type::Int,
            ir::Type::Bool => Type::Bool,
            ir::Type::Byte => Type::Byte,
            ir::Type::Float => Type::Float,
            ir::Type::Rat => Type::Rat,
            ir::Type::Char => Type::Char,
            ir::Type::Str => Type::Str,
            ir::Type::Object(object) => Type::Object(ObjectRef(object.0 as u32)),
            ir::Type::Successor(object) => Type::Successor(ObjectRef(object.0 as u32)),
            ir::Type::Role(role) => Type::Role(RoleRef(role.0 as u32)),
            ir::Type::Enum(id) => Type::Enum(EnumRef(id.0 as u32)),
            ir::Type::Failure => Type::Failure,
            ir::Type::Array(item) => Type::Array(self.intern(item)),
            ir::Type::Never => Type::Never,
            ir::Type::Builder(item) => Type::Builder(self.intern(item)),
            ir::Type::Map(key, value) => {
                let key = self.intern(key);
                Type::Map(key, self.intern(value))
            }
            ir::Type::MapBuilder(key, value) => {
                let key = self.intern(key);
                Type::MapBuilder(key, self.intern(value))
            }
            ir::Type::Region => Type::Region,
            ir::Type::Handle(handle) => Type::Handle(handle.0 as u32),
            ir::Type::Any => Type::Any,
            ir::Type::Range => Type::Range,
            ir::Type::Fn(signature) => {
                let params = signature.params.iter().map(|param| self.intern(param)).collect();
                let result = self.result(&signature.result);
                Type::Fn { params, result }
            }
            ir::Type::Future(result) => Type::Future(self.result(result)),
            ir::Type::Cap(cap) => Type::Cap(CapRef(cap.0 as u32)),
            ir::Type::Variant(variant) => Type::Variant(VariantRef(variant.0 as u32)),
        };
        let reference = TypeRef(self.table.len() as u32);
        self.table.push(entry);
        self.index.insert(ty.clone(), reference);
        reference
    }

    fn result(&mut self, result: &ir::ResultType) -> Option<TypeRef> {
        match result {
            ir::ResultType::Value(ty) => Some(self.intern(ty)),
            ir::ResultType::Void => None,
        }
    }
}

fn cmp(op: ir::CompareOp) -> Cmp {
    match op {
        ir::CompareOp::Eq => Cmp::Eq,
        ir::CompareOp::Ne => Cmp::Ne,
        ir::CompareOp::Lt => Cmp::Lt,
        ir::CompareOp::Le => Cmp::Le,
        ir::CompareOp::Gt => Cmp::Gt,
        ir::CompareOp::Ge => Cmp::Ge,
    }
}

fn reg(value: ir::ValueId) -> Register {
    Register(value.0 as u32)
}

fn regs(values: &[ir::ValueId]) -> Vec<Register> {
    values.iter().map(|value| reg(*value)).collect()
}

/// Генератор одной функции: начала блоков и типы значений.
struct FunctionGen<'a> {
    function: &'a ir::Function,
    starts: Vec<u32>,
    /// The register points write, in a build for a debugger.
    spare: Option<Register>,
}

impl FunctionGen<'_> {
    /// Переход без значения ребра: все параметры цели из аргументов.
    fn target(&self, target: &ir::Target, span: Span) -> Result<Target, GenerateError> {
        let params = &self.function.blocks[target.block.0].params;
        if params.len() != target.args.len() {
            return Err(error(span, "branch argument count does not match block parameters"));
        }
        Ok(Target {
            pc: self.starts[target.block.0],
            // Параметр и аргумент в одном регистре — записи нет.
            moves: params.iter().zip(&target.args).map(|(param, arg)| (reg(*param), reg(*arg))).filter(|(param, arg)| param != arg).collect(),
        })
    }

    /// Переход со значением ребра: последний параметр цели пишет инструкция.
    fn payload_target(&self, target: &ir::Target, span: Span) -> Result<(Target, Register), GenerateError> {
        let params = &self.function.blocks[target.block.0].params;
        let Some((last, rest)) = params.split_last() else {
            return Err(error(span, "edge value target has no parameter"));
        };
        if rest.len() != target.args.len() {
            return Err(error(span, "branch argument count does not match block parameters"));
        }
        Ok((
            Target {
                pc: self.starts[target.block.0],
                moves: rest.iter().zip(&target.args).map(|(param, arg)| (reg(*param), reg(*arg))).filter(|(param, arg)| param != arg).collect(),
            },
            reg(*last),
        ))
    }

    fn value_type(&self, value: ir::ValueId) -> &ir::Type {
        &self.function.values[value.0]
    }

    fn instruction(&self, inst: &ir::Inst) -> Result<I, GenerateError> {
        use ir::InstKind as K;
        let span = inst.span;
        let dst = || inst.result.map(|value| Dst(reg(value))).ok_or_else(|| error(span, "instruction has no result"));
        let opt = inst.result.map(|value| Dst(reg(value)));
        let result_role = || match inst.result.map(|value| self.value_type(value)) {
            Some(ir::Type::Role(role)) => Ok(RoleRef(role.0 as u32)),
            _ => Err(error(span, "role result type is missing")),
        };
        Ok(match &inst.kind {
            K::Global(index) => I::GlobalGet { dst: dst()?, global: *index as u32 },
            K::Const(constant) => I::Const { dst: dst()?, value: constant_of(constant) },
            K::IntBinary { op, left, right } => {
                let (dst, left, right) = (dst()?, reg(*left), reg(*right));
                match op {
                    ir::IntBinaryOp::Add => I::IntAdd { dst, left, right },
                    ir::IntBinaryOp::Sub => I::IntSub { dst, left, right },
                    ir::IntBinaryOp::Mul => I::IntMul { dst, left, right },
                    ir::IntBinaryOp::Mod => I::IntMod { dst, left, right },
                    ir::IntBinaryOp::Div => I::IntDiv { dst, left, right },
                    ir::IntBinaryOp::And => I::IntAnd { dst, left, right },
                    ir::IntBinaryOp::Or => I::IntOr { dst, left, right },
                    ir::IntBinaryOp::Xor => I::IntXor { dst, left, right },
                    ir::IntBinaryOp::Shl => I::IntShl { dst, left, right },
                    ir::IntBinaryOp::Shr => I::IntShr { dst, left, right },
                    ir::IntBinaryOp::Ushr => I::IntUshr { dst, left, right },
                }
            }
            K::IntUnary { op, operand } => match op {
                ir::IntUnaryOp::Neg => I::IntNeg { dst: dst()?, operand: reg(*operand) },
                ir::IntUnaryOp::Not => I::IntNot { dst: dst()?, operand: reg(*operand) },
            },
            K::IntCompare { op, left, right } => I::IntCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::BoolNot(value) => I::BoolNot { dst: dst()?, operand: reg(*value) },
            K::BoolCompare { op, left, right } => I::BoolCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::StrConcat { left, right } => I::StrConcat { dst: dst()?, left: reg(*left), right: reg(*right) },
            K::StrConcatN(parts) => I::StrConcatN { dst: dst()?, parts: regs(parts) },
            K::StrCompare { op, left, right } => I::StrCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::ObjNew { object, fields } => I::ObjNew { dst: dst()?, object: ObjectRef(object.0 as u32), fields: regs(fields) },
            K::ObjInit { object, field, value } | K::OnceStore { object, field, value } => {
                I::ObjInit { object: reg(*object), field: *field as u32, value: reg(*value) }
            }
            K::ObjGet { object, field } | K::ObjPending { object, field } | K::OnceLoad { object, field } => {
                I::ObjGet { dst: dst()?, object: reg(*object), field: *field as u32 }
            }
            K::ObjNext { object, updates } => I::ObjNext {
                dst: dst()?,
                object: reg(*object),
                updates: updates.iter().map(|(field, value)| (*field as u32, reg(*value))).collect(),
            },
            K::Call { func, args } => I::Call { dst: opt, function: FuncRef(func.0 as u32), args: regs(args) },
            K::SuccTake(value) | K::FutureHandoff(value) | K::Retag(value) | K::MapRetag(value) | K::CapMake(value) => {
                I::Move { dst: dst()?, source: reg(*value) }
            }
            K::Cvt(value) => I::Convert { dst: dst()?, source: reg(*value) },
            K::RoleWrap(value) => I::RoleWrap { dst: dst()?, source: reg(*value), role: result_role()? },
            K::VariantNew { case, fields } => {
                let Some(ir::Type::Variant(variant)) = inst.result.map(|value| self.value_type(value)) else {
                    return Err(error(span, "variant.new result type is missing"));
                };
                I::VariantNew { dst: dst()?, variant: VariantRef(variant.0 as u32), case: *case as u32, fields: regs(fields) }
            }
            K::VariantTag(value) => I::VariantTag { dst: dst()?, value: reg(*value) },
            K::VariantGet { value, case, field } => {
                I::VariantGet { dst: dst()?, value: reg(*value), case: *case as u32, field: *field as u32 }
            }
            K::VariantOf(value) => {
                let Some(ir::Type::Variant(variant)) = inst.result.map(|value| self.value_type(value)) else {
                    return Err(error(span, "variant.of result type is missing"));
                };
                I::VariantOf { dst: dst()?, source: reg(*value), variant: VariantRef(variant.0 as u32) }
            }
            K::AnyBox(value) => I::AnyBox { dst: dst()?, source: reg(*value) },
            K::FnClosure { func, captures } => I::Closure { dst: dst()?, function: FuncRef(func.0 as u32), captures: regs(captures) },
            K::CallFn { callee, args } => I::CallFn { dst: opt, callee: reg(*callee), args: regs(args) },
            K::CallCap { cap, field } => {
                let ir::Type::Cap(id) = self.value_type(*cap) else {
                    return Err(error(span, "call.cap of a non-cap value"));
                };
                I::CallCap { dst: dst()?, cap: reg(*cap), ty: CapRef(id.0 as u32), field: *field as u32 }
            }
            K::AwaitTake(future) => I::AwaitTake { dst: opt, future: reg(*future) },
            K::Await(future) => I::Await { dst: opt, future: reg(*future) },
            K::FutSpawn(future) => I::FutSpawn { dst: dst()?, future: reg(*future) },
            K::WorkerSpawn { entry, args, direct } => I::WorkerSpawn { dst: dst()?, entry: reg(*entry), args: regs(args), direct: *direct },
            K::WorkerBind { action, entry, fields } => I::WorkerBind {
                dst: dst()?,
                action: reg(*action),
                entry: reg(*entry),
                fields: regs(fields),
            },
            K::Fut { op, future } => I::Fut {
                op: match op {
                    ir::FutOp::Cancel => FutOp::Cancel,
                    ir::FutOp::Done => FutOp::Done,
                    ir::FutOp::Cancelled => FutOp::Cancelled,
                },
                dst: opt,
                future: reg(*future),
            },
            K::Undef => I::Undef { dst: dst()? },
            K::RoleNarrow { value, message } => I::RoleNarrow {
                dst: dst()?,
                source: reg(*value),
                role: result_role()?,
                message: message.clone(),
            },
            K::CallRole { receiver, slot, args } => {
                let ir::Type::Role(role) = self.value_type(*receiver) else {
                    return Err(error(span, "role receiver type is missing"));
                };
                I::CallRole { dst: opt, receiver: reg(*receiver), role: RoleRef(role.0 as u32), slot: *slot as u32, args: regs(args) }
            }
            K::FailCaused { new, handled } => I::FailCaused { dst: dst()?, new: reg(*new), handled: reg(*handled) },
            K::ArrayNew(elements) => I::ArrayNew { dst: dst()?, elements: regs(elements) },
            K::ArrayLen(array) => I::ArrayLen { dst: dst()?, array: reg(*array) },
            K::ArrayGet { array, index } => I::ArrayGet { dst: dst()?, array: reg(*array), index: reg(*index) },
            K::ArraySlice { array, start, end } => I::ArraySlice { dst: dst()?, array: reg(*array), start: reg(*start), end: reg(*end) },
            K::ArrayReplace { array, index, value } => I::ArrayReplace { dst: dst()?, array: reg(*array), index: reg(*index), value: reg(*value) },
            K::ArrayRemove { array, index } => I::ArrayRemove { dst: dst()?, array: reg(*array), index: reg(*index) },
            K::ArrayJoin { array, separator } => I::ArrayJoin { dst: dst()?, array: reg(*array), separator: reg(*separator) },
            K::ArrayConcat(parts) => I::ArrayConcat { dst: dst()?, parts: regs(parts) },
            K::ArrayDifference { array, removed } => I::ArrayDiff { dst: dst()?, array: reg(*array), removed: regs(removed) },
            K::MapMerge(parts) => I::MapMerge { dst: dst()?, parts: regs(parts) },
            K::MapDifference { map, removed } => I::MapDiff { dst: dst()?, map: reg(*map), removed: regs(removed) },
            K::BuilderNew => I::BuilderNew { dst: dst()? },
            K::BuilderSized(count) => I::BuilderSized { dst: dst()?, count: reg(*count) },
            K::BuilderPush { builder, value } => I::BuilderPush { dst: dst()?, builder: reg(*builder), value: reg(*value) },
            K::BuilderAppend { builder, array } => I::BuilderAppend { dst: dst()?, builder: reg(*builder), array: reg(*array) },
            K::BuilderAppendRange { builder, start, end, inclusive } => I::BuilderRange {
                dst: dst()?,
                builder: reg(*builder),
                start: reg(*start),
                end: reg(*end),
                inclusive: *inclusive,
            },
            K::BuilderFinish(builder) => I::BuilderFinish { dst: dst()?, builder: reg(*builder) },
            K::Str { op, args } => {
                let dst = dst()?;
                let arg = |index: usize| args.get(index).map(|value| reg(*value)).ok_or_else(|| error(span, "string operation argument is missing"));
                if args.len() != op.arity() {
                    return Err(error(span, "string operation argument count mismatch"));
                }
                let str_fn = |op| I::StrFn { op, dst, args: args.iter().map(|value| reg(*value)).collect() };
                match op {
                    ir::StrOp::Len => I::StrLen { dst, text: arg(0)? },
                    ir::StrOp::Slice => I::StrSlice { dst, text: arg(0)?, start: arg(1)?, end: arg(2)? },
                    ir::StrOp::Split => I::StrSplit { dst, text: arg(0)?, separator: arg(1)? },
                    ir::StrOp::Replace => I::StrReplace { dst, text: arg(0)?, pattern: arg(1)?, replacement: arg(2)? },
                    ir::StrOp::ReplaceFirst => I::StrReplaceFirst { dst, text: arg(0)?, pattern: arg(1)?, replacement: arg(2)? },
                    ir::StrOp::Trim => I::StrTrim { dst, text: arg(0)? },
                    ir::StrOp::Chomp => I::StrChomp { dst, text: arg(0)? },
                    ir::StrOp::Utf8 => I::StrUtf8 { dst, text: arg(0)? },
                    ir::StrOp::Find => str_fn(StrFn::Find),
                    ir::StrOp::FindLast => str_fn(StrFn::FindLast),
                    ir::StrOp::StartsWith => str_fn(StrFn::StartsWith),
                    ir::StrOp::EndsWith => str_fn(StrFn::EndsWith),
                    ir::StrOp::TrimStart => str_fn(StrFn::TrimStart),
                    ir::StrOp::TrimEnd => str_fn(StrFn::TrimEnd),
                    ir::StrOp::Lower => str_fn(StrFn::Lower),
                    ir::StrOp::Upper => str_fn(StrFn::Upper),
                    ir::StrOp::Format => str_fn(StrFn::Format),
                    ir::StrOp::Repeat => str_fn(StrFn::Repeat),
                    ir::StrOp::Characters => str_fn(StrFn::Characters),
                }
            }
            K::ValCompare { op, left, right } => I::ValCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::IntAbs(value) => I::IntAbs { dst: dst()?, operand: reg(*value) },
            K::IntSign(value) | K::FloatSign(value) | K::RatSign(value) => I::Sign { dst: dst()?, operand: reg(*value) },
            K::ByteBinary { op, left, right } => {
                let (dst, left, right) = (dst()?, reg(*left), reg(*right));
                match op {
                    ir::IntBinaryOp::And => I::ByteAnd { dst, left, right },
                    ir::IntBinaryOp::Or => I::ByteOr { dst, left, right },
                    ir::IntBinaryOp::Xor => I::ByteXor { dst, left, right },
                    ir::IntBinaryOp::Shl => I::ByteShl { dst, left, right },
                    ir::IntBinaryOp::Shr => I::ByteShr { dst, left, right },
                    ir::IntBinaryOp::Ushr => I::ByteUshr { dst, left, right },
                    other => return Err(error(span, format!("invalid byte operation {other:?}"))),
                }
            }
            K::ByteNot(value) => I::ByteNot { dst: dst()?, operand: reg(*value) },
            K::ByteFrom { value, context } => I::ByteFrom { dst: dst()?, source: reg(*value), context: context.clone() },
            K::ByteCompare { op, left, right } => I::ByteCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::CharCompare { op, left, right } => I::CharCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::Point { .. } | K::Scope(_) => match self.spare {
                Some(spare) => I::Const { dst: Dst(spare), value: Constant::Bool(true) },
                None => return Err(error(span, "a point outside a build for a debugger")),
            },
            K::RegionEnter => I::RegionEnter { dst: dst()? },
            K::RegionAdopt { region, value } => I::RegionAdopt { region: reg(*region), value: reg(*value) },
            K::RegionTransfer { from, to, value } => I::RegionTransfer { from: reg(*from), to: reg(*to), value: reg(*value) },
            K::RegionTrack { region, value } => I::RegionTrack { region: reg(*region), value: reg(*value) },
            K::RegionLeave { region, keep } => I::RegionLeave { region: reg(*region), keep: keep.map(reg) },
            K::RegionUnwind { region, failure } => I::RegionUnwind { dst: dst()?, region: reg(*region), failure: reg(*failure) },
            K::RegionSettle { region, keep } => I::RegionSettle { region: reg(*region), keep: keep.map(reg) },
            K::RegionSettleUnwind { region, failure } => {
                I::RegionSettleUnwind { dst: dst()?, region: reg(*region), failure: reg(*failure) }
            }
            K::FailSecondary { primary, cleanup } => I::FailSecondary { dst: dst()?, primary: reg(*primary), cleanup: reg(*cleanup) },
            K::ResourcePin { value } => I::ResourcePin { value: reg(*value) },
            K::ResourceLeave { value } => I::ResourceLeave { value: reg(*value) },
            K::ResourceUnwind { value, failure } => I::ResourceUnwind { dst: dst()?, value: reg(*value), failure: reg(*failure) },
            K::ResourceSettle { value } => I::ResourceSettle { value: reg(*value) },
            K::ResourceSettleUnwind { value, failure } => {
                I::ResourceSettleUnwind { dst: dst()?, value: reg(*value), failure: reg(*failure) }
            }
            K::EnumCase { ty, case } => I::EnumCase { dst: dst()?, ty: EnumRef(ty.0 as u32), case: *case as u32 },
            K::EnumCompare { op, left, right } => I::EnumCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::Float { op, args } => {
                let dst = dst()?;
                if args.len() != op.arity() {
                    return Err(error(span, "float operation argument count mismatch"));
                }
                let left = reg(args[0]);
                let right = || reg(args[1]);
                match op {
                    ir::FloatOp::Add => I::FloatAdd { dst, left, right: right() },
                    ir::FloatOp::Sub => I::FloatSub { dst, left, right: right() },
                    ir::FloatOp::Mul => I::FloatMul { dst, left, right: right() },
                    ir::FloatOp::Div => I::FloatDiv { dst, left, right: right() },
                    ir::FloatOp::Mod => I::FloatMod { dst, left, right: right() },
                    ir::FloatOp::Pow => I::FloatPow { dst, left, right: right() },
                    ir::FloatOp::Neg => I::FloatNeg { dst, operand: left },
                    ir::FloatOp::Abs => I::FloatAbs { dst, operand: left },
                    ir::FloatOp::Sqrt => I::FloatSqrt { dst, operand: left },
                }
            }
            K::FloatCompare { op, left, right } => I::FloatCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::Rat { op, args } => {
                let dst = dst()?;
                if args.len() != op.arity() {
                    return Err(error(span, "rat operation argument count mismatch"));
                }
                let left = reg(args[0]);
                let right = || reg(args[1]);
                match op {
                    ir::RatOp::New => I::RatNew { dst, left, right: right() },
                    ir::RatOp::Add => I::RatAdd { dst, left, right: right() },
                    ir::RatOp::Sub => I::RatSub { dst, left, right: right() },
                    ir::RatOp::Mul => I::RatMul { dst, left, right: right() },
                    ir::RatOp::Div => I::RatDiv { dst, left, right: right() },
                    ir::RatOp::Mod => I::RatMod { dst, left, right: right() },
                    ir::RatOp::Neg => I::RatNeg { dst, operand: left },
                    ir::RatOp::Abs => I::RatAbs { dst, operand: left },
                }
            }
            K::RatCompare { op, left, right } => I::RatCmp { op: cmp(*op), dst: dst()?, left: reg(*left), right: reg(*right) },
            K::RatPart { value, denominator } => I::RatPart { dst: dst()?, value: reg(*value), denominator: *denominator },
            K::RangeNew { start, end, inclusive } => I::RangeNew { dst: dst()?, start: reg(*start), end: reg(*end), inclusive: *inclusive },
            K::RangePart { range, end } => I::RangePart { dst: dst()?, range: reg(*range), end: *end },
            K::Bits { op, byte, value, count } => I::Bits {
                op: match op {
                    ir::BitOp::BitCount => BitOp::BitCount,
                    ir::BitOp::LeadingZeros => BitOp::LeadingZeros,
                    ir::BitOp::TrailingZeros => BitOp::TrailingZeros,
                    ir::BitOp::RotateLeft => BitOp::RotateLeft,
                    ir::BitOp::RotateRight => BitOp::RotateRight,
                    ir::BitOp::ReverseBits => BitOp::ReverseBits,
                    ir::BitOp::SwapBytes => BitOp::SwapBytes,
                },
                byte: *byte,
                dst: dst()?,
                value: reg(*value),
                count: count.map(reg),
            },
            K::MapNew(entries) => I::MapNew { dst: dst()?, entries: entries.iter().map(|(key, value)| (reg(*key), reg(*value))).collect() },
            K::MapLen(map) => I::MapLen { dst: dst()?, map: reg(*map) },
            K::MapHas { map, key } => I::MapHas { dst: dst()?, map: reg(*map), key: reg(*key) },
            K::MapGet { map, key } => I::MapGet { dst: dst()?, map: reg(*map), key: reg(*key) },
            K::MapKeys(map) => I::MapKeys { dst: dst()?, map: reg(*map) },
            K::MapValues(map) => I::MapValues { dst: dst()?, map: reg(*map) },
            K::MapBuilderNew => I::MapBuilderNew { dst: dst()? },
            K::MapBuilderFrom(map) => I::MapBuilderFrom { dst: dst()?, map: reg(*map) },
            K::MapBuilderPut { builder, key, value } => I::MapBuilderPut {
                dst: dst()?,
                builder: reg(*builder),
                key: reg(*key),
                value: reg(*value),
            },
            K::MapBuilderInsert { builder, key, value, entry } => I::MapBuilderInsert {
                dst: dst()?,
                builder: reg(*builder),
                key: reg(*key),
                value: reg(*value),
                entry: *entry,
            },
            K::MapBuilderFinish(builder) => I::MapBuilderFinish { dst: dst()?, builder: reg(*builder) },
        })
    }

    fn terminator(&self, term: &ir::Terminator) -> Result<I, GenerateError> {
        use ir::TermKind as T;
        let span = term.span;
        Ok(match &term.kind {
            T::Br(target) => I::Jump { target: self.target(target, span)? },
            T::Cond { condition, then_target, else_target } => I::Branch {
                condition: reg(*condition),
                then_target: self.target(then_target, span)?,
                else_target: self.target(else_target, span)?,
            },
            T::Ret(value) => I::Return { value: value.map(reg) },
            T::Panic(message) => I::Panic { message: reg(*message) },
            T::Trap { code, message } => I::Trap {
                code: match code {
                    ir::TrapCode::Confirm => TrapCode::Confirm,
                    ir::TrapCode::Range => TrapCode::Range,
                    ir::TrapCode::Empty => TrapCode::Empty,
                    ir::TrapCode::Unbound => TrapCode::Unbound,
                    ir::TrapCode::Pending => TrapCode::Pending,
                },
                message: message.clone(),
            },
            T::Unreachable => I::Unreachable {},
            T::Throw(value) => I::Throw { value: reg(*value) },
            T::Raise(value) => I::Raise { failure: reg(*value) },
            T::Catch { failure, ty, handler, next } => {
                let (handler, value) = self.payload_target(handler, span)?;
                let (kind, ty) = match ty {
                    ir::CatchType::Object(object) => (CatchKind::Object, object.0 as u32),
                    ir::CatchType::Role(role) => (CatchKind::Role, role.0 as u32),
                    ir::CatchType::Variant(variant) => (CatchKind::Variant, variant.0 as u32),
                };
                I::Catch {
                    failure: reg(*failure),
                    kind,
                    ty,
                    value: Dst(value),
                    handler,
                    next: self.target(next, span)?,
                }
            }
            T::ArrayLookup { array, index, found, missing } => {
                let (found, value) = self.payload_target(found, span)?;
                I::ArrayLookup {
                    array: reg(*array),
                    index: reg(*index),
                    value: Dst(value),
                    found,
                    missing: self.target(missing, span)?,
                }
            }
            T::MapLookup { map, key, found, missing } => {
                let (found, value) = self.payload_target(found, span)?;
                I::MapLookup {
                    map: reg(*map),
                    key: reg(*key),
                    value: Dst(value),
                    found,
                    missing: self.target(missing, span)?,
                }
            }
        })
    }
}

/// `debugger`: each value keeps a register of its own, so that a variable is there to the end of its scope and not only
/// to its last use (#1863).
fn function(function: &ir::Function, types: &mut Types, debugger: bool) -> Result<Function, GenerateError> {
    // Значения с непересекающейся жизнью делят регистр; проверка независима
    // от распределителя (H-10).
    let allocated = if debugger { function.clone() } else { registers::allocate(function) };
    if check_registers() {
        check::check(function, &allocated).map_err(|message| GenerateError {
            span: function.span,
            message: format!("{}: register allocation check: {message}", function.symbol),
            function: None,
        })?;
    }
    let function = &allocated;
    let mut registers: Vec<_> = function.values.iter().map(|ty| types.intern(ty)).collect();
    // What a point writes: an instruction of its own that changes nothing of the program.
    let spare = (debugger && !function.blocks.is_empty()).then(|| {
        registers.push(types.intern(&ir::Type::Bool));
        Register(registers.len() as u32 - 1)
    });
    let result = types.result(&function.result);
    let intrinsic = function.attrs.iter().find_map(|attr| match attr {
        ir::Attr::Intrinsic { name, objects, helpers } => Some(Intrinsic {
            name: name.clone(),
            objects: objects.iter().map(|object| ObjectRef(object.0 as u32)).collect(),
            helpers: helpers.iter().map(|helper| FuncRef(helper.0 as u32)).collect(),
        }),
        _ => None,
    });
    let native = function.extern_symbol().map(str::to_string);
    let mut out = Function {
        symbol: function.symbol.clone(),
        is_async: function.is_async(),
        native,
        intrinsic,
        registers,
        params: regs(&function.params),
        result,
        code: Vec::new(),
        handlers: Vec::new(),
    };
    if out.native.is_some() || out.intrinsic.is_some() {
        return Ok(out);
    }
    let mut starts = Vec::with_capacity(function.blocks.len());
    let mut pc = 0u32;
    for block in &function.blocks {
        starts.push(pc);
        pc += block.insts.len() as u32 + 1;
    }
    let generator = FunctionGen { function, starts, spare };
    for (index, block) in function.blocks.iter().enumerate() {
        let start = generator.starts[index];
        for inst in &block.insts {
            out.code.push(generator.instruction(inst)?);
        }
        out.code.push(generator.terminator(&block.term)?);
        if let Some(unwind) = &block.unwind {
            let (target, failure) = generator.payload_target(unwind, block.term.span)?;
            out.handlers.push(Handler {
                start,
                end: start + block.insts.len() as u32 + 1,
                target,
                failure,
            });
        }
    }
    Ok(out)
}

/// The value a constant's init function builds, as data (#506): the init
/// made by lowering is one block of `const`, `arr.new` and `map.new` ending in
/// `ret`. Anything else (enum cases, rationals, a value used twice) keeps
/// the function.
fn fold(function: &ir::Function) -> Option<Data> {
    let [block] = function.blocks.as_slice() else {
        return None;
    };
    if !function.params.is_empty() || !block.params.is_empty() || block.unwind.is_some() {
        return None;
    }
    // Each value once, with the depth of the arrays and maps it nests.
    let mut values: Vec<Option<(Data, usize)>> = vec![None; function.values.len()];
    for inst in &block.insts {
        let result = inst.result?;
        let (data, depth) = match &inst.kind {
            ir::InstKind::Const(constant) => (Data::Scalar(constant_of(constant)), 0),
            ir::InstKind::ArrayNew(elements) => {
                let mut items = Vec::with_capacity(elements.len());
                let mut depth = 0;
                for element in elements {
                    let (item, below) = taken(&mut values, *element)?;
                    depth = depth.max(below + 1);
                    items.push(item);
                }
                (Data::Array(items), depth.max(1))
            }
            ir::InstKind::MapNew(entries) => {
                let mut pairs = Vec::with_capacity(entries.len());
                let mut depth = 0;
                for (key, value) in entries {
                    let (key, key_depth) = taken(&mut values, *key)?;
                    let (value, value_depth) = taken(&mut values, *value)?;
                    depth = depth.max(key_depth.max(value_depth) + 1);
                    pairs.push((key, value));
                }
                (Data::Map(pairs), depth.max(1))
            }
            _ => return None,
        };
        if depth > Data::MAX_DEPTH {
            return None;
        }
        *values.get_mut(result.0)? = Some((data, depth));
    }
    match block.term.kind {
        ir::TermKind::Ret(Some(value)) => taken(&mut values, value).map(|(data, _)| data),
        _ => None,
    }
}

fn taken(values: &mut [Option<(Data, usize)>], value: ir::ValueId) -> Option<(Data, usize)> {
    values.get_mut(value.0).and_then(Option::take)
}

fn constant_of(constant: &ir::Constant) -> Constant {
    match constant {
        ir::Constant::Int(value) => Constant::Int(value.to_string()),
        ir::Constant::Bool(value) => Constant::Bool(*value),
        ir::Constant::Byte(value) => Constant::Byte(*value),
        ir::Constant::Float(bits) => Constant::Float(*bits),
        ir::Constant::Char(value) => Constant::Char(*value),
        ir::Constant::Str(value) => Constant::Str(value.clone()),
    }
}

/// The init of a constant carried as data (#506): it reads the global, which
/// the runtime builds from the data.
fn stub(function: &ir::Function, global: usize, types: &mut Types) -> Function {
    let ir::ResultType::Value(ty) = &function.result else {
        unreachable!("a constant's init returns its value");
    };
    Function {
        symbol: function.symbol.clone(),
        is_async: false,
        native: None,
        intrinsic: None,
        registers: vec![types.intern(ty)],
        params: Vec::new(),
        result: types.result(&function.result),
        code: vec![
            I::GlobalGet { dst: Dst(Register(0)), global: global as u32 },
            I::Return { value: Some(Register(0)) },
        ],
        handlers: Vec::new(),
    }
}

/// Refuses a table whose indices do not all fit a Sparrow operand (#1630).
fn fits(span: Span, table: &str, len: usize) -> Result<(), GenerateError> {
    if u32::try_from(len).is_ok() {
        return Ok(());
    }
    Err(error(span, format!("{table}: {len} entries, and Sparrow holds at most {}", u32::MAX)))
}

/// The IR counts in `usize`, a Sparrow operand in `u32`. Every table is measured here, once, before anything is
/// generated: [`ir::verify`] has checked that each index is inside its table, so after this no `as u32` in the
/// generator can lose bits (#1630).
fn check_limits(module: &ir::Module) -> Result<(), GenerateError> {
    let of = |table: &str, len: usize| fits(module.span, table, len);
    of("functions", module.functions.len())?;
    of("objects", module.objects.len())?;
    of("roles", module.roles.len())?;
    of("enums", module.enums.len())?;
    of("variants", module.variants.len())?;
    of("capabilities", module.caps.len())?;
    of("handles", module.handles.len())?;
    of("globals", module.globals.len())?;
    for object in &module.objects {
        of(&format!("fields of {}", object.name), object.fields.len())?;
    }
    for role in &module.roles {
        of(&format!("actions of {}", role.name), role.methods.len())?;
    }
    for decl in &module.enums {
        of(&format!("cases of {}", decl.name), decl.cases.len())?;
    }
    for variant in &module.variants {
        of(&format!("cases of {}", variant.name), variant.cases.len())?;
    }
    for cap in &module.caps {
        of(&format!("actions of {}", cap.name), cap.fields.len())?;
    }
    for (index, function) in module.functions.iter().enumerate() {
        let here = |table: &str, len| {
            fits(function.span, &format!("{table} of {}", function.symbol), len)
                .map_err(|error| GenerateError { function: Some(index), ..error })
        };
        here("values", function.values.len())?;
        // One instruction more per block: its terminator.
        here("instructions", function.blocks.iter().map(|block| block.insts.len() + 1).sum())?;
    }
    Ok(())
}

/// Модуль с разрешёнными импортами → программа Sparrow.
pub fn generate(module: &ir::Module) -> Result<Program, GenerateError> {
    ir::verify(module).map_err(|e| error(module.span, format!("invalid IR: {e}")))?;
    if !module.imports.is_empty() {
        return Err(error(module.span, "imports must be resolved before codegen"));
    }
    check_limits(module)?;
    let mut types = Types::default();
    let enums = module
        .enums
        .iter()
        .map(|decl| EnumDecl {
            name: decl.name.clone(),
            cases: decl.cases.clone(),
        })
        .collect();
    let roles = module
        .roles
        .iter()
        .map(|role| RoleDecl {
            name: role.name.clone(),
            builtin: role.builtin,
            methods: role
                .methods
                .iter()
                .map(|method| RoleMethod {
                    name: method.name.clone(),
                    params: method.params.iter().map(|param| types.intern(param)).collect(),
                    result: types.result(&method.result),
                })
                .collect(),
        })
        .collect();
    let objects = module
        .objects
        .iter()
        .map(|object| ObjectDecl {
            name: object.name.clone(),
            fields: object.fields.iter().map(|field| (field.name.clone(), types.intern(&field.ty))).collect(),
            does: object
                .does
                .iter()
                .map(|witness| Witness {
                    role: RoleRef(witness.role.0 as u32),
                    slots: witness.slots.iter().map(|slot| FuncRef(slot.0 as u32)).collect(),
                })
                .collect(),
            destroy: object.destroy.map(|destroy| FuncRef(destroy.0 as u32)),
            order: object
                .order
                .iter()
                .map(|key| OrderKey { field: key.field as u32, descending: key.descending })
                .collect(),
            builtin: object.builtin,
        })
        .collect();
    let handles = module.handles.iter().map(|handle| handle.name.clone()).collect();
    let caps = module
        .caps
        .iter()
        .map(|cap| CapDecl {
            name: cap.name.clone(),
            owner: ObjectRef(cap.owner.0 as u32),
            fields: cap.fields.iter().map(|(name, function)| (name.clone(), FuncRef(function.0 as u32))).collect(),
        })
        .collect();
    let variants = module
        .variants
        .iter()
        .map(|variant| VariantDecl {
            name: variant.name.clone(),
            cases: variant.cases.iter().map(|(name, object)| (name.clone(), ObjectRef(object.0 as u32))).collect(),
        })
        .collect();
    // A constant's init only builds its value: the program carries the value
    // as data, and the init becomes a stub that reads the global (#506).
    let data: Vec<Option<Data>> = module.globals.iter().map(|global| fold(&module.functions[global.init.0])).collect();
    let stubs: HashMap<usize, usize> = module
        .globals
        .iter()
        .zip(&data)
        .enumerate()
        .filter(|(_, (_, data))| data.is_some())
        .map(|(index, (global, _))| (global.init.0, index))
        .collect();
    let globals = module
        .globals
        .iter()
        .zip(data)
        .map(|(global, data)| GlobalDecl {
            ty: types.intern(&global.ty),
            init: FuncRef(global.init.0 as u32),
            data,
        })
        .collect();
    let functions = module
        .functions
        .iter()
        .enumerate()
        .map(|(index, item)| match stubs.get(&index) {
            Some(&global) => Ok(stub(item, global, &mut types)),
            None => function(item, &mut types, module.debug.debugger).map_err(|error| GenerateError { function: Some(index), ..error }),
        })
        .collect::<Result<Vec<_>, _>>()?;
    // The type table grows while the functions are generated, so it is measured when it is whole.
    fits(module.span, "types", types.table.len())?;
    let program = Program {
        module: module.name.clone(),
        version: module.version.clone(),
        types: types.table,
        enums,
        roles,
        objects,
        variants,
        handles,
        caps,
        globals,
        functions,
        entry: module.entry.map(|entry| FuncRef(entry.0 as u32)),
        tests: module
            .tests
            .as_ref()
            .map(|tests| tests.iter().map(|(name, function)| (name.clone(), FuncRef(function.0 as u32))).collect()),
        unimplemented: module
            .unimplemented
            .iter()
            .map(|(file, line)| okkama_sparrow::Unimplemented { file: file.clone(), line: *line })
            .collect(),
    };
    program
        .verify()
        .map_err(|e| error(module.span, format!("generated invalid Sparrow: {e}")))?;
    Ok(program)
}

/// The register check runs in debug builds and with `OKKAMA_CHECK_REGISTERS=1`.
fn check_registers() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| cfg!(debug_assertions) || crate::env_switch::enabled("OKKAMA_CHECK_REGISTERS"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn module(text: &str) -> ir::Module {
        let source = crate::SourceFile::new("test.ok", text).unwrap();
        let program = crate::syntax::parse(&source, &Default::default()).unwrap();
        crate::lowering::with_passes("none", || crate::lowering::lower_program(&program)).unwrap()
    }

    /// #1630: a table of 2^32 entries still has an index in `u32` for each; one more has not, and the error names
    /// the table and the limit.
    #[test]
    fn a_table_longer_than_its_indices_is_refused() {
        let limit = u32::MAX as usize;
        assert_eq!(fits(Span::new(3, 5), "functions", limit), Ok(()));
        let refused = fits(Span::new(3, 5), "functions", limit + 1).unwrap_err();
        assert_eq!(refused.span, Span::new(3, 5));
        assert_eq!(refused.message, "functions: 4294967296 entries, and Sparrow holds at most 4294967295");
    }

    /// #1630: an index past `u32::MAX` whose low bits name an entry of the table never reaches the generator, in any
    /// table an instruction names.
    #[test]
    fn an_index_past_u32_is_refused_and_not_cut() {
        const PAST: usize = 1 << 32;
        let sound = module(
            "module app v1.0.0; const N = [7, 8]; enum Side = (left, right); object A { has n is int; A(:n); f() is int { n; } } \
             main() is int { let side = Side.left; let g = () is int { 1; }; if side == Side.left { A(n: N[0]).f() + g(); } else { 0; } }",
        );
        generate(&sound).unwrap();
        type Edit = fn(&mut ir::InstKind) -> bool;
        let edits: [(&str, Edit); 7] = [
            ("function", |kind| if let ir::InstKind::Call { func, .. } = kind { func.0 += PAST; true } else { false }),
            ("closure", |kind| if let ir::InstKind::FnClosure { func, .. } = kind { func.0 += PAST; true } else { false }),
            ("object", |kind| if let ir::InstKind::ObjNew { object, .. } = kind { object.0 += PAST; true } else { false }),
            ("field", |kind| if let ir::InstKind::ObjGet { field, .. } = kind { *field += PAST; true } else { false }),
            ("enum", |kind| if let ir::InstKind::EnumCase { ty, .. } = kind { ty.0 += PAST; true } else { false }),
            ("case", |kind| if let ir::InstKind::EnumCase { case, .. } = kind { *case += PAST; true } else { false }),
            ("global", |kind| if let ir::InstKind::Global(index) = kind { *index += PAST; true } else { false }),
        ];
        for (table, edit) in edits {
            let mut broken = sound.clone();
            let found = broken.functions.iter_mut().flat_map(|function| &mut function.blocks)
                .flat_map(|block| &mut block.insts).any(|inst| edit(&mut inst.kind));
            assert!(found, "no {table} in the program");
            let refused = std::panic::catch_unwind(|| generate(&broken));
            assert!(matches!(refused, Ok(Err(_))), "{table}: {refused:?}");
        }
    }
}
