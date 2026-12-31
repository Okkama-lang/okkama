//! `const NAME = value;` модуля (#153): значение вычисляет компилятор.
//!
//! Инициализатор проверяется как выражение модуля без локальных, `self` и
//! вызовов и вычисляется общими операциями значений (`okkama_runtime_core::ops`),
//! поэтому константа равна тому, что программа получила бы во время
//! исполнения. Допустимы литералы, варианты enum без данных, операторы над
//! ними и над другими константами, массивы и словари таких значений. На месте
//! использования скаляр становится литералом, а массив или словарь — ссылкой
//! на одно значение, построенное движком при загрузке (`ExprKind::Global`).

use std::rc::Rc;

use okkama_runtime_core::{IntValue, Value, heap::ArrayHeap, ops};

use super::expected::Expected;
use super::{Checker, Kind};
use crate::analysis::registry::{ConstResult, ConstState, Registry};
use crate::analysis::thir::{
    ArithOp, ArrayPart, BinaryOp, BitOp, CastTarget, CompareKind, CompareOp, ConstValue, Constant, Expr,
    ExprKind, NumericKind, UnaryOp,
};
use crate::analysis::ty::{EnumId, Ty};
use crate::source::Span;
use crate::syntax::ast;

impl Checker<'_, '_> {
    /// `NAME` на месте использования: литерал или ссылка на значение.
    pub(super) fn const_value(&mut self, id: usize, span: Span) -> Expr {
        self.reg.const_uses.push((self.module, span, id));
        let Some(result) = evaluate(self.reg, id) else {
            return Self::poisoned(span);
        };
        let kind = match &result.value {
            ConstValue::Scalar(constant) => ExprKind::Constant(constant.clone()),
            ConstValue::Rat(numerator, denominator) => {
                let int = |text: &String| Box::new(Self::typed(ExprKind::Constant(Constant::Int(text.clone())), Ty::Int, span));
                ExprKind::RatNew {
                    numerator: int(numerator),
                    denominator: int(denominator),
                }
            }
            ConstValue::Enum(ty, case) => ExprKind::EnumCase { ty: *ty, case: *case },
            ConstValue::Array(_) | ConstValue::Map(_) => ExprKind::Global(id),
        };
        Self::typed(kind, result.ty, span)
    }
}

/// Значение константы `id`, вычисленное один раз; `None` — ошибка сообщена.
pub(super) fn evaluate(reg: &mut Registry<'_>, id: usize) -> Option<ConstResult> {
    if reg.const_state.len() < reg.consts.len() {
        reg.const_state.resize(reg.consts.len(), ConstState::Pending);
    }
    let info = reg.consts[id].clone();
    match &reg.const_state[id] {
        ConstState::Done(result) => return result.clone(),
        ConstState::Busy => {
            let previous = reg.current_module();
            reg.set_module(info.module);
            reg.error(info.decl.name.span, format!("Constant \"{}\" depends on itself", info.name));
            reg.set_module(previous);
            return None;
        }
        ConstState::Pending => {}
    }
    reg.const_state[id] = ConstState::Busy;
    let previous = reg.current_module();
    let result = {
        let mut checker = Checker::new(reg, Kind::Const, None, None);
        checker.module = info.module;
        checker.reg.set_module(info.module);
        let declared = info.decl.ty.as_ref().map(|ty| checker.reg.resolve(ty, &[]));
        // The ordinary expression checker applies static comparability and the
        // AST constructor boundary before Eval sees any folded values (#1349).
        let value = checker.value(&info.decl.value, Expected::required(declared.as_ref()));
        let value = match &declared {
            Some(ty) if !value.diverges => checker.coerce(value, ty, info.decl.value.span, "Constant"),
            _ => value,
        };
        let ty = Checker::ty_of(&value).taken();
        // A public constant is a public position: its type, inferred or
        // declared, may not reach a hidden type (#1435, Bible 19.5).
        if !info.decl.hidden
            && !ty.is_error()
            && let Some(hidden) = checker.reg.hidden_in(&ty)
        {
            let message = format!("Public constant \"{}\" exposes hidden type \"{hidden}\"", info.name);
            checker.error(info.decl.name.span, message);
        }
        if ty.is_error() || value.diverges {
            None
        } else {
            match (Eval { reg: checker.reg }).expr(&value) {
                Ok(runtime) => Some(ConstResult {
                    value: tree(&runtime),
                    ty,
                    runtime,
                }),
                Err(problem) => {
                    let computed = problem.starts_with("it calls") || problem.starts_with("only literals");
                    let problem = if computed && substitutes(&info.decl.value) {
                        "a substitution `{…}` makes its text when the program runs; a constant is made of literals, operators and other constants".into()
                    } else {
                        problem
                    };
                    let message = format!("Constant \"{}\" cannot be computed by the compiler: {problem}", info.name);
                    checker.error(info.decl.value.span, message);
                    None
                }
            }
        }
    };
    reg.set_module(previous);
    reg.const_state[id] = ConstState::Done(result.clone());
    result
}

/// The initializer is an interpolated string, or joins one with `+` (#1813).
fn substitutes(value: &ast::Expr) -> bool {
    match &value.kind {
        ast::ExprKind::Call { callee, .. } => crate::syntax::is_interpolation(callee),
        ast::ExprKind::Binary { left, right, .. } => substitutes(left) || substitutes(right),
        _ => false,
    }
}

/// The key a map-literal entry has when the compiler can compute it (#954):
/// literals, operators over them, `rat(…)` and constants, by the same rules as
/// a module `const`, so no action, constructor or variable is evaluated.
/// `None` when the key is not a constant: its equality is left to the run.
pub(super) fn constant_key(reg: &Registry<'_>, key: &Expr) -> Option<okkama_runtime_core::heap::MapKey> {
    let value = (Eval { reg }).expr(key).ok()?;
    okkama_runtime_core::heap::MapKey::from_value(&value).ok()
}

/// The scalar an interval bound (#1603) stands for, computed by the rules of a
/// module `const`: an int, a char or a byte. The error says why it is not one.
pub(super) fn constant_scalar(reg: &Registry<'_>, bound: &Expr) -> Result<Constant, String> {
    match (Eval { reg }).expr(bound)? {
        Value::Int(value) => Ok(Constant::Int(value.to_string())),
        Value::Char(value) => Ok(Constant::Char(value)),
        Value::Byte(value) => Ok(Constant::Byte(value)),
        _ => Err("its value is not an int, a char or a byte".into()),
    }
}

/// Built-in `in` in a constant initializer, after ordinary operand checking.
/// User membership calls never enter this path.
pub(super) fn membership(reg: &Registry<'_>, item: &Expr, collection: &Expr) -> Result<bool, String> {
    (Eval { reg }).membership(item, collection)
}

/// A short spelling of a constant key for a diagnostic.
pub(super) fn key_text(key: &okkama_runtime_core::heap::MapKey) -> String {
    use okkama_runtime_core::heap::MapKey;
    match key {
        MapKey::Int(value) => value.to_string(),
        MapKey::Float(value) => format!("{value:?}"),
        MapKey::Bool(value) => value.to_string(),
        MapKey::Byte(value) => format!("byte({value})"),
        MapKey::Char(value) => format!("{value:?}"),
        MapKey::Str(value) => format!("{:?}", value.as_ref()),
        MapKey::Rat(value) => value.to_string(),
        MapKey::Enum { .. } | MapKey::Object { .. } => "an equal key".to_string(),
    }
}

/// Вычисление проверенного инициализатора общими операциями значений.
struct Eval<'r, 'a> {
    reg: &'r Registry<'a>,
}

type Outcome = Result<Value, String>;

fn fault(error: impl std::fmt::Debug) -> String {
    let text = format!("{error:?}");
    // `Trap("Division by zero")` → `Division by zero`.
    match (text.find('"'), text.rfind('"')) {
        (Some(start), Some(end)) if end > start => text[start + 1..end].to_string(),
        _ => text,
    }
}

impl Eval<'_, '_> {
    fn membership(&self, item: &Expr, collection: &Expr) -> Result<bool, String> {
        let item = self.expr(item)?;
        // A range is only an intermediate membership operand, not a new kind
        // of stored constant. Use the runtime bounds and validity rules.
        if let ExprKind::Range { start, end, inclusive } = &collection.kind {
            let start = self.expr(start)?;
            let end = self.expr(end)?;
            let range = ops::range_new(start.as_int().map_err(fault)?, end.as_int().map_err(fault)?, *inclusive)
                .map_err(fault)?;
            let low = ops::range_part(&range, false).map_err(fault)?;
            let high = ops::range_part(&range, true).map_err(fault)?;
            let lower = ops::int_compare(ops::Cmp::Le, &low, &item).map_err(fault)?;
            let upper = ops::int_compare(ops::Cmp::Lt, &item, &high).map_err(fault)?;
            return Ok(matches!(lower, Value::Bool(true)) && matches!(upper, Value::Bool(true)));
        }
        let collection = self.expr(collection)?;
        match collection {
            Value::Array(_) => {
                for element in ArrayHeap.elements(&collection).map_err(fault)?.iter() {
                    if ops::equal(element, &item).map_err(fault)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Value::Map(_) => Ok(ops::map_lookup(&collection, &item).map_err(fault)?.is_some()),
            _ => Err("constant membership needs an array, range or map".into()),
        }
    }

    fn expr(&self, expr: &Expr) -> Outcome {
        match &expr.kind {
            ExprKind::Constant(constant) => scalar(constant),
            ExprKind::EnumCase { ty, case } => Ok(Value::Enum {
                declaration: ty.0,
                case: *case,
            }),
            ExprKind::Global(id) => match &self.reg.const_state.get(*id) {
                Some(ConstState::Done(Some(result))) => Ok(result.runtime.clone()),
                _ => Err("it depends on a constant that has no value".into()),
            },
            ExprKind::RatNew { numerator, denominator } => {
                let (numerator, denominator) = (self.expr(numerator)?, self.expr(denominator)?);
                ops::rat_op(ops::RatOp::New, &[&numerator, &denominator]).map_err(fault)
            }
            ExprKind::Unary { op, operand } => {
                let value = self.expr(operand)?;
                match op {
                    UnaryOp::Not => ops::bool_not(&value),
                    UnaryOp::Negate(NumericKind::Int) => ops::int_unary(ops::IntUnOp::Neg, &value),
                    UnaryOp::Negate(NumericKind::Byte) => {
                        let int = ops::convert(&value, ops::Scalar::Int).map_err(fault)?;
                        ops::int_unary(ops::IntUnOp::Neg, &int)
                    }
                    UnaryOp::Negate(NumericKind::Float) => ops::float_op(ops::FloatOp::Neg, &[&value]),
                    UnaryOp::Negate(NumericKind::Rat) => ops::rat_op(ops::RatOp::Neg, &[&value]),
                    UnaryOp::BitNot { byte: false } => ops::int_unary(ops::IntUnOp::Not, &value),
                    UnaryOp::BitNot { byte: true } => ops::byte_not(&value),
                }
                .map_err(fault)
            }
            ExprKind::Logical { and, left, right } => {
                let left = self.expr(left)?;
                match (left, and) {
                    (Value::Bool(false), true) => Ok(Value::Bool(false)),
                    (Value::Bool(true), false) => Ok(Value::Bool(true)),
                    _ => self.expr(right),
                }
            }
            ExprKind::Binary { op, left, right } => {
                let (left, right) = (self.expr(left)?, self.expr(right)?);
                binary(*op, &left, &right)
            }
            ExprKind::Cast { target, value, .. } => {
                let value = self.expr(value)?;
                match target {
                    CastTarget::Byte => ops::byte_from(&value, None),
                    CastTarget::Int => ops::convert(&value, ops::Scalar::Int),
                    CastTarget::Float => ops::convert(&value, ops::Scalar::Float),
                    CastTarget::Rat => ops::convert(&value, ops::Scalar::Rat),
                    CastTarget::Str => ops::convert(&value, ops::Scalar::Str),
                    CastTarget::Char => ops::convert(&value, ops::Scalar::Char),
                }
                .map_err(fault)
            }
            ExprKind::Coerce { coercion, value } => match coercion {
                crate::analysis::thir::Coercion::Retag => self.expr(value),
                _ => Err("its value has to cross a role or `any` boundary".into()),
            },
            ExprKind::Array(parts) => {
                let mut items = Vec::new();
                for part in parts {
                    // A constant guard (#1569) keeps or drops its part here.
                    let part = match part {
                        ArrayPart::Guarded { guard, part } => match self.expr(guard)? {
                            Value::Bool(true) => &**part,
                            Value::Bool(false) => continue,
                            _ => return Err("a guard is a bool".into()),
                        },
                        part => part,
                    };
                    match part {
                        ArrayPart::Guarded { .. } => unreachable!("guards do not nest"),
                        ArrayPart::Value(value) => items.push(self.expr(value)?),
                        // #1600: a constant array's elements, one level deep.
                        ArrayPart::Spread(value) => {
                            let inner = match &value.kind {
                                ExprKind::Unpack(inner) => &**inner,
                                _ => value,
                            };
                            let array = self.expr(inner)?;
                            match ArrayHeap.elements(&array) {
                                Ok(elements) => items.extend(elements.iter().cloned()),
                                Err(_) => return Err("a spread takes an array".into()),
                            }
                        }
                        ArrayPart::Selected { object, start, end, .. } => {
                            let array = self.expr(object)?;
                            let first = word(&self.expr(start)?)?;
                            let last = word(&self.expr(end)?)?;
                            let elements = ArrayHeap.elements(&array).map_err(|_| "a selection takes an array".to_string())?;
                            if first < 0 || last < first || last as usize > elements.len() { return Err("Array index out of bounds".into()); }
                            items.extend(elements[first as usize..last as usize].iter().cloned());
                        }
                        ArrayPart::Range { start, end, inclusive } => {
                            let (start, end) = (self.expr(start)?, self.expr(end)?);
                            let (start, end) = (word(&start)?, word(&end)?);
                            if start > end {
                                return Err("Range start must be less than or equal to range end".into());
                            }
                            // #1234: counted in i128, so that endpoints at the edges of `int` cannot wrap past the bound.
                            let count = i128::from(end) - i128::from(start) + i128::from(*inclusive);
                            if count > i128::from(MAX_ELEMENTS) {
                                return Err(format!("a range of more than {MAX_ELEMENTS} elements"));
                            }
                            items.extend((0..count as i64).map(|k| Value::Int(IntValue::from_i64(start + k))));
                        }
                    }
                }
                Ok(ArrayHeap.allocate(items))
            }
            ExprKind::Map(entries) => {
                let mut pairs = Vec::new();
                for entry in entries {
                    if let Some(guard) = &entry.guard {
                        match self.expr(guard)? {
                            Value::Bool(true) => {}
                            Value::Bool(false) => continue,
                            _ => return Err("a guard is a bool".into()),
                        }
                    }
                    pairs.push((self.expr(&entry.key)?, self.expr(&entry.value)?));
                }
                ops::map_new(pairs).map_err(fault)
            }
            ExprKind::Local(_) | ExprKind::SelfValue | ExprKind::Field(_) | ExprKind::PendingField(_) => {
                Err("it reads a variable".into())
            }
            ExprKind::Call { .. } => {
                Err("it calls an action or a constructor; a constant is made of literals, operators and other constants".into())
            }
            _ => Err("only literals, enum cases, operators, arrays, maps and other constants are allowed".into()),
        }
    }
}

/// The most elements a range may add to a constant array.
const MAX_ELEMENTS: i64 = 1 << 20;

fn word(value: &Value) -> Result<i64, String> {
    okkama_runtime_core::integer::word(value.as_int().map_err(fault)?).map_err(str::to_string)
}

fn scalar(constant: &Constant) -> Outcome {
    Ok(match constant {
        Constant::Int(text) => Value::Int(IntValue::parse(text).ok_or("an invalid integer literal")?),
        Constant::Float(bits) => return ops::float_constant(*bits).map_err(fault),
        Constant::Str(text) => Value::Str(Rc::from(text.as_str())),
        Constant::Char(value) => Value::Char(*value),
        Constant::Bool(value) => Value::Bool(*value),
        Constant::Byte(value) => Value::Byte(*value),
    })
}

fn binary(op: BinaryOp, left: &Value, right: &Value) -> Outcome {
    let arith_int = |op: ArithOp| match op {
        ArithOp::Add => Some(ops::IntOp::Add),
        ArithOp::Sub => Some(ops::IntOp::Sub),
        ArithOp::Mul => Some(ops::IntOp::Mul),
        ArithOp::Mod => Some(ops::IntOp::Mod),
        ArithOp::Div => None,
    };
    let bits = |op: BitOp| match op {
        BitOp::And => ops::IntOp::And,
        BitOp::Or => ops::IntOp::Or,
        BitOp::Xor => ops::IntOp::Xor,
        BitOp::Shl => ops::IntOp::Shl,
        BitOp::Shr => ops::IntOp::Shr,
        BitOp::Ushr => ops::IntOp::Ushr,
    };
    let cmp = |op: CompareOp| match op {
        CompareOp::Eq => ops::Cmp::Eq,
        CompareOp::Ne => ops::Cmp::Ne,
        CompareOp::Lt => ops::Cmp::Lt,
        CompareOp::Le => ops::Cmp::Le,
        CompareOp::Gt => ops::Cmp::Gt,
        CompareOp::Ge => ops::Cmp::Ge,
    };
    match op {
        BinaryOp::Arith(NumericKind::Int, arith) => match arith_int(arith) {
            Some(op) => ops::int_binary(op, left, right),
            None => ops::rat_op(ops::RatOp::New, &[left, right]),
        },
        BinaryOp::Arith(NumericKind::Byte, arith) => {
            let (left, right) = (
                ops::convert(left, ops::Scalar::Int).map_err(fault)?,
                ops::convert(right, ops::Scalar::Int).map_err(fault)?,
            );
            match arith_int(arith) {
                Some(op) => ops::int_binary(op, &left, &right),
                None => ops::rat_op(ops::RatOp::New, &[&left, &right]),
            }
        }
        BinaryOp::Arith(NumericKind::Float, arith) => {
            let op = match arith {
                ArithOp::Add => ops::FloatOp::Add,
                ArithOp::Sub => ops::FloatOp::Sub,
                ArithOp::Mul => ops::FloatOp::Mul,
                ArithOp::Div => ops::FloatOp::Div,
                ArithOp::Mod => ops::FloatOp::Mod,
            };
            ops::float_op(op, &[left, right])
        }
        BinaryOp::Arith(NumericKind::Rat, arith) => {
            let op = match arith {
                ArithOp::Add => ops::RatOp::Add,
                ArithOp::Sub => ops::RatOp::Sub,
                ArithOp::Mul => ops::RatOp::Mul,
                ArithOp::Div => ops::RatOp::Div,
                ArithOp::Mod => ops::RatOp::Mod,
            };
            ops::rat_op(op, &[left, right])
        }
        BinaryOp::Bits { byte: false, op } => ops::int_binary(bits(op), left, right),
        BinaryOp::Bits { byte: true, op } => ops::byte_binary(bits(op), left, right),
        BinaryOp::Concat => ops::concat(left, right),
        BinaryOp::ArrayConcat => ops::array_concat(&[left, right]),
        // `ops::array_difference` takes the arrays to remove, as `map_difference`
        // takes maps (#1437: its elements were passed).
        BinaryOp::ArrayDifference => ops::array_difference(left, &[right]),
        BinaryOp::MapMerge => ops::map_merge(&[left, right]),
        BinaryOp::MapDifference => ops::map_difference(left, &[right]),
        BinaryOp::Compare(kind, op) => match kind {
            CompareKind::Int => ops::int_compare(cmp(op), left, right),
            CompareKind::Float => ops::float_compare(cmp(op), left, right),
            CompareKind::Rat => ops::rat_compare(cmp(op), left, right),
            CompareKind::Bool => ops::bool_compare(cmp(op), left, right),
            CompareKind::Byte | CompareKind::Char => ops::scalar_compare(cmp(op), left, right),
            CompareKind::Str => ops::string_compare(cmp(op), left, right),
            CompareKind::Enum | CompareKind::Value => {
                let equal = ops::equal(left, right).map_err(fault)?;
                return Ok(Value::Bool(if op == CompareOp::Eq { equal } else { !equal }));
            }
        },
    }
    .map_err(fault)
}

/// Значение рантайма как дерево для lowering.
fn tree(value: &Value) -> ConstValue {
    match value {
        Value::Int(value) => ConstValue::Scalar(Constant::Int(value.to_string())),
        Value::Float(value) => ConstValue::Scalar(Constant::Float(value.to_bits())),
        Value::Str(text) => ConstValue::Scalar(Constant::Str(text.to_string())),
        Value::Char(value) => ConstValue::Scalar(Constant::Char(*value)),
        Value::Bool(value) => ConstValue::Scalar(Constant::Bool(*value)),
        Value::Byte(value) => ConstValue::Scalar(Constant::Byte(*value)),
        Value::Rat(rat) => {
            ConstValue::Rat(rat.numerator().to_string(), rat.denominator().to_string())
        }
        Value::Enum { declaration, case } => ConstValue::Enum(EnumId(*declaration), *case),
        Value::Array(_) => ConstValue::Array(
            ArrayHeap.elements(value).map(|items| items.iter().map(tree).collect()).unwrap_or_default(),
        ),
        Value::Map(_) => {
            let keys = ops::map_keys(value).ok();
            let values = ops::map_values(value).ok();
            match (keys, values) {
                (Some(keys), Some(values)) => {
                    let keys = ArrayHeap.elements(&keys).map(|items| items.to_vec()).unwrap_or_default();
                    let values = ArrayHeap.elements(&values).map(|items| items.to_vec()).unwrap_or_default();
                    ConstValue::Map(keys.iter().map(tree).zip(values.iter().map(tree)).collect())
                }
                _ => ConstValue::Map(Vec::new()),
            }
        }
        _ => ConstValue::Array(Vec::new()),
    }
}

/// Evaluate an already checked static selector with ordinary constant semantics.
pub(super) fn action_selector(reg: &Registry<'_>, expr: &Expr) -> Option<ConstValue> {
    (Eval { reg }).expr(expr).ok().map(|value| tree(&value))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ints(values: &[i64]) -> Value {
        ArrayHeap.allocate(values.iter().map(|value| Value::Int(IntValue::from_i64(*value))).collect())
    }

    fn texts(value: &Value) -> Vec<String> {
        ArrayHeap.elements(value).expect("an array").iter().map(|item| format!("{item:?}")).collect()
    }

    /// #1437: `[1, 2] - [2]` in a constant is `[1]`, as at run time; a map
    /// difference on the same path keeps the left map's other entries.
    #[test]
    fn differences_of_constant_collections() {
        let rest = binary(BinaryOp::ArrayDifference, &ints(&[1, 2, 2, 3]), &ints(&[2, 4])).expect("difference");
        assert_eq!(texts(&rest), texts(&ints(&[1, 3])));
        let empty = binary(BinaryOp::ArrayDifference, &ints(&[1]), &ints(&[])).expect("difference");
        assert_eq!(texts(&empty), texts(&ints(&[1])));
        let int = |value: i64| Value::Int(IntValue::from_i64(value));
        let map = ops::map_new([(int(1), int(10)), (int(2), int(20))]).unwrap();
        let removed = ops::map_new([(int(2), int(0))]).unwrap();
        let kept = binary(BinaryOp::MapDifference, &map, &removed).expect("difference");
        let text = |value: Option<Value>| format!("{value:?}");
        assert_eq!(text(Some(ops::map_len(&kept).unwrap())), text(Some(int(1))));
        assert_eq!(text(ops::map_lookup(&kept, &int(1)).unwrap()), text(Some(int(10))));
        assert!(ops::map_lookup(&kept, &int(2)).unwrap().is_none());
    }
}
