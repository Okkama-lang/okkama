//! Операторы, `&&`/`||`, `match` и `try`/`catch` (§16, §19.2–19.3).
//!
//! Вид оператора выбран анализом (`BinaryOp`, `UnaryOp`); здесь — только
//! инструкции. `match` сравнивает субъект с образцами тем же `==`, что и
//! выражения; `try` строит dispatch по типам `catch` в порядке исходника.

use super::calls::ir_compare;
use super::{Arm, BodyLowerer, Out, TryCtx, Typed};
use crate::analysis::patterns::{Decision, Head};
use crate::analysis::thir::{self, ArithOp, BinaryOp, BitOp, CompareKind, ExprKind, NumericKind, UnaryOp};
use crate::ir::{
    self, CatchType, Constant, InstKind, IntBinaryOp, IntUnaryOp, IntValue, Target, TermKind,
    Type,
};
use crate::lowering::{LoweringError, Result};
use crate::source::Span;

/// The state of lowering one variant match's decision tree (#288).
struct TreeWalk<'r> {
    body: &'r thir::Match,
    tree: &'r thir::VariantTree,
    want: bool,
    /// Each occurrence's value and tag while the path under it is lowered.
    values: Vec<Option<Typed>>,
    tags: Vec<Option<Typed>>,
    /// How many leaves reach each arm (the `else` last), and the block of an
    /// arm several leaves reach.
    leaves: Vec<usize>,
    shared: Vec<Option<ir::BlockId>>,
    /// The block of each shared subtree once a path reaches it, and those not
    /// lowered yet.
    subtrees: Vec<Option<ir::BlockId>>,
    pending: Vec<usize>,
    arms: Vec<Arm>,
    /// A match with a guard (#1242): code that may rebind variables runs
    /// before shared arms and subtrees, so they start from the join of the
    /// paths reaching them (`incoming`, `entering`) instead of the entry.
    guarded: bool,
    incoming: Vec<Vec<Arm>>,
    entering: Vec<Vec<Arm>>,
}

/// Сравнение двух значений одной категории `kind`.
pub(super) fn compare_inst(
    kind: CompareKind,
    op: ir::CompareOp,
    left: ir::ValueId,
    right: ir::ValueId,
) -> InstKind {
    match kind {
        CompareKind::Int => InstKind::IntCompare { op, left, right },
        CompareKind::Byte => InstKind::ByteCompare { op, left, right },
        CompareKind::Float => InstKind::FloatCompare { op, left, right },
        CompareKind::Rat => InstKind::RatCompare { op, left, right },
        CompareKind::Bool => InstKind::BoolCompare { op, left, right },
        CompareKind::Char => InstKind::CharCompare { op, left, right },
        CompareKind::Str => InstKind::StrCompare { op, left, right },
        CompareKind::Enum => InstKind::EnumCompare { op, left, right },
        CompareKind::Value => InstKind::ValCompare { op, left, right },
    }
}

impl<'r> BodyLowerer<'_, 'r, '_> {
    pub(super) fn unary(
        &mut self,
        op: UnaryOp,
        operand: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        let Some(value) = self.value(operand)? else {
            return Ok(Out::Diverged);
        };
        let (kind, ty) = match op {
            UnaryOp::Not => (InstKind::BoolNot(value.value), Type::Bool),
            UnaryOp::Negate(NumericKind::Int) => (
                InstKind::IntUnary {
                    op: IntUnaryOp::Neg,
                    operand: value.value,
                },
                Type::Int,
            ),
            UnaryOp::Negate(NumericKind::Float) => (
                InstKind::Float {
                    op: ir::FloatOp::Neg,
                    args: vec![value.value],
                },
                Type::Float,
            ),
            // Арифметика над `byte` даёт `int` (§16.2).
            UnaryOp::Negate(NumericKind::Byte) => {
                let widened = self.emit(InstKind::Cvt(value.value), Type::Int, span);
                (
                    InstKind::IntUnary {
                        op: IntUnaryOp::Neg,
                        operand: widened.value,
                    },
                    Type::Int,
                )
            }
            UnaryOp::Negate(NumericKind::Rat) => (
                InstKind::Rat {
                    op: ir::RatOp::Neg,
                    args: vec![value.value],
                },
                Type::Rat,
            ),
            UnaryOp::BitNot { byte: false } => (
                InstKind::IntUnary {
                    op: IntUnaryOp::Not,
                    operand: value.value,
                },
                Type::Int,
            ),
            UnaryOp::BitNot { byte: true } => (InstKind::ByteNot(value.value), Type::Byte),
        };
        Ok(Out::Value(self.emit(kind, ty, span)))
    }

    pub(super) fn logical(
        &mut self,
        and: bool,
        left: &'r thir::Expr,
        right: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        let Some(lhs) = self.value(left)? else {
            return Ok(Out::Diverged);
        };
        let base = self.vars.len();
        let rhs_block = self.b.new_block();
        let short_block = self.b.new_block();
        let (then_target, else_target) = if and {
            (Target::new(rhs_block), Target::new(short_block))
        } else {
            (Target::new(short_block), Target::new(rhs_block))
        };
        self.b.terminate(
            TermKind::Cond {
                condition: lhs.value,
                then_target,
                else_target,
            },
            span,
        );
        let mut arms = Vec::new();
        // Короткое замыкание: `false` для `&&`, `true` для `||`.
        self.b.switch_to(short_block);
        let short = self.constant(Constant::Bool(!and), span);
        arms.extend(self.arm(Out::Value(short)));
        self.b.switch_to(rhs_block);
        if let Some(rhs) = self.value(right)? {
            arms.extend(self.arm(Out::Value(rhs)));
        }
        self.join(arms, base, true, span)
    }

    /// `a.order(b)` → `compare.Order`: `less`, иначе `equal`, иначе `greater`
    /// (порядок случаев в объявлении `enum Order`).
    pub(super) fn order(
        &mut self,
        kind: CompareKind,
        left: ir::ValueId,
        right: ir::ValueId,
        order: ir::EnumId,
        span: Span,
    ) -> Result<Out> {
        let base = self.vars.len();
        let mut arms = Vec::new();
        for (case, op) in [(0, ir::CompareOp::Lt), (1, ir::CompareOp::Eq)] {
            let condition = self.emit(compare_inst(kind, op, left, right), Type::Bool, span);
            let hit = self.b.new_block();
            let rest = self.b.new_block();
            self.b.terminate(
                TermKind::Cond {
                    condition: condition.value,
                    then_target: Target::new(hit),
                    else_target: Target::new(rest),
                },
                span,
            );
            self.b.switch_to(hit);
            let value = self.emit(
                InstKind::EnumCase { ty: order, case },
                Type::Enum(order),
                span,
            );
            arms.extend(self.arm(Out::Value(value)));
            self.b.switch_to(rest);
        }
        let greater = self.emit(
            InstKind::EnumCase { ty: order, case: 2 },
            Type::Enum(order),
            span,
        );
        arms.extend(self.arm(Out::Value(greater)));
        self.join(arms, base, true, span)
    }

    pub(super) fn binary(
        &mut self,
        op: BinaryOp,
        left: &'r thir::Expr,
        right: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        if matches!(
            op,
            BinaryOp::ArrayConcat | BinaryOp::ArrayDifference | BinaryOp::MapMerge | BinaryOp::MapDifference
        ) {
            return self.collection_operator(op, left, right, span);
        }
        if op == BinaryOp::Concat {
            return self.string_concat(left, right, span);
        }
        // Операнды вычисляются ровно один раз, слева направо.
        let Some(lhs) = self.value(left)? else {
            return Ok(Out::Diverged);
        };
        let Some(rhs) = self.value(right)? else {
            return Ok(Out::Diverged);
        };
        Ok(Out::Value(self.binary_values(op, lhs, rhs, span)?))
    }

    /// `a + b + c …` над строками (#1177): части вычисляются слева направо, а склейка — одна
    /// инструкция `str.concat_n`, чтобы строка выделялась и каждая часть копировалась один раз
    /// (попарный `+` копирует всё собранное на каждом шаге). Две части — `str.concat`.
    fn string_concat(&mut self, left: &'r thir::Expr, right: &'r thir::Expr, span: Span) -> Result<Out> {
        let mut parts: Vec<&'r thir::Expr> = Vec::new();
        flatten(BinaryOp::Concat, left, &mut parts);
        flatten(BinaryOp::Concat, right, &mut parts);
        let mut values = Vec::with_capacity(parts.len());
        for part in &parts {
            let Some(value) = self.value(part)? else {
                return Ok(Out::Diverged);
            };
            values.push(value.value);
        }
        let kind = match values[..] {
            [left, right] => InstKind::StrConcat { left, right },
            _ => InstKind::StrConcatN(values),
        };
        Ok(Out::Value(self.emit(kind, Type::Str, span)))
    }

    /// `a + b + c` над коллекциями — одна инструкция над всеми частями, чтобы
    /// результат выделялся один раз; `(a - b) - c` — вычитание объединения
    /// `b` и `c` из `a`. Части вычисляются один раз, слева направо.
    fn collection_operator(
        &mut self,
        op: BinaryOp,
        left: &'r thir::Expr,
        right: &'r thir::Expr,
        span: Span,
    ) -> Result<Out> {
        let concat = matches!(op, BinaryOp::ArrayConcat | BinaryOp::MapMerge);
        let mut parts: Vec<&'r thir::Expr> = Vec::new();
        if concat {
            // Склейка ассоциативна: разворачиваются обе стороны.
            flatten(op, left, &mut parts);
            flatten(op, right, &mut parts);
        } else {
            // Вычитание — только левая цепочка: `a - (b - c)` остаётся вложенным.
            let mut base = left;
            let mut removed = vec![right];
            while let thir::ExprKind::Binary { op: inner, left, right } = &base.kind {
                if *inner != op {
                    break;
                }
                removed.push(right);
                base = left;
            }
            removed.reverse();
            parts.push(base);
            parts.extend(removed);
        }
        let mut values = Vec::with_capacity(parts.len());
        for (index, part) in parts.iter().enumerate() {
            let Some(value) = self.value(part)? else {
                return Ok(Out::Diverged);
            };
            // A `reduce` accumulator held in a builder (#243): the other parts
            // grow it in place.
            if index == 0 && matches!(value.ty, Type::Builder(_) | Type::MapBuilder(..)) {
                return self.grow_builder(value, &parts[1..], span);
            }
            values.push(value);
        }
        // Тип результата — тип первой части с тегом (пустой литерал без тега
        // принимает тип остальных).
        let ty = parts
            .iter()
            .filter_map(|part| part.ty.as_ref())
            .find(|ty| !ty.is_untagged())
            .or(parts[0].ty.as_ref())
            .cloned()
            .expect("collection operands have types");
        let ty = self.ir_type(&ty, span)?;
        let ids: Vec<_> = values.iter().map(|value| value.value).collect();
        let kind = match op {
            BinaryOp::ArrayConcat => InstKind::ArrayConcat(ids),
            BinaryOp::MapMerge => InstKind::MapMerge(ids),
            BinaryOp::ArrayDifference => InstKind::ArrayDifference { array: ids[0], removed: ids[1..].to_vec() },
            _ => InstKind::MapDifference { map: ids[0], removed: ids[1..].to_vec() },
        };
        Ok(Out::Value(self.emit(kind, ty, span)))
    }

    /// `acc + [a, b] + more` on a builder: literal elements are pushed, other
    /// arrays appended, map literal entries put; parts evaluate in order. The
    /// entries of a map are put after all of them are computed: they may read
    /// the accumulator, which has none of them yet (#1698).
    fn grow_builder(&mut self, mut builder: Typed, parts: &[&'r thir::Expr], span: Span) -> Result<Out> {
        let mut computed = Vec::new();
        for part in parts {
            match (&builder.ty, &part.kind) {
                (Type::Builder(element), thir::ExprKind::Array(items))
                    if items.iter().all(|item| matches!(item, thir::ArrayPart::Value(_))) =>
                {
                    let element = (**element).clone();
                    for item in items {
                        let thir::ArrayPart::Value(item) = item else { unreachable!("checked above") };
                        let Some(value) = self.value(item)? else {
                            return Ok(Out::Diverged);
                        };
                        let value = self.normalize(&value, &element, span);
                        self.hand_to_builder_home(&value, span);
                        builder = self.emit(InstKind::BuilderPush { builder: builder.value, value: value.value }, builder.ty.clone(), span);
                    }
                }
                (Type::Builder(_), _) => {
                    let Some(array) = self.value(part)? else {
                        return Ok(Out::Diverged);
                    };
                    self.hand_to_builder_home(&array, span);
                    builder = self.emit(InstKind::BuilderAppend { builder: builder.value, array: array.value }, builder.ty.clone(), span);
                }
                (Type::MapBuilder(key_type, value_type), thir::ExprKind::Map(entries)) => {
                    let (key_type, value_type) = ((**key_type).clone(), (**value_type).clone());
                    // `linear_value` admits only unguarded entries here.
                    for thir::MapEntry { key, value, .. } in entries {
                        let Some(key) = self.value(key)? else {
                            return Ok(Out::Diverged);
                        };
                        let key = self.normalize(&key, &key_type, span);
                        let Some(value) = self.value(value)? else {
                            return Ok(Out::Diverged);
                        };
                        let value = self.normalize(&value, &value_type, span);
                        computed.push((key, value));
                    }
                }
                _ => {
                    return Err(LoweringError::internal(
                        part.span,
                        "a map accumulator grows only by literals",
                    ));
                }
            }
        }
        for (key, value) in computed {
            self.hand_to_builder_home(&value, span);
            builder = self.emit(
                InstKind::MapBuilderPut { builder: builder.value, key: key.value, value: value.value },
                builder.ty.clone(),
                span,
            );
        }
        Ok(Out::Value(builder))
    }

    /// A value pushed onto a `reduce` builder belongs to the scope of that
    /// `reduce` (#266).
    fn hand_to_builder_home(&mut self, value: &Typed, span: Span) {
        if let Some(&home) = self.builder_homes.last() {
            self.hand_to(home, value, span);
        }
    }

    fn binary_values(&mut self, op: BinaryOp, lhs: Typed, rhs: Typed, span: Span) -> Result<Typed> {
        let int_op = |op: ArithOp| match op {
            ArithOp::Add => Some(IntBinaryOp::Add),
            ArithOp::Sub => Some(IntBinaryOp::Sub),
            ArithOp::Mul => Some(IntBinaryOp::Mul),
            ArithOp::Mod => Some(IntBinaryOp::Mod),
            ArithOp::Div => None,
        };
        let bit_op = |op: BitOp| match op {
            BitOp::And => IntBinaryOp::And,
            BitOp::Or => IntBinaryOp::Or,
            BitOp::Xor => IntBinaryOp::Xor,
            BitOp::Shl => IntBinaryOp::Shl,
            BitOp::Shr => IntBinaryOp::Shr,
            BitOp::Ushr => IntBinaryOp::Ushr,
        };
        let (kind, ty) = match op {
            BinaryOp::Arith(NumericKind::Int, arith) => match int_op(arith) {
                Some(op) => (
                    InstKind::IntBinary {
                        op,
                        left: lhs.value,
                        right: rhs.value,
                    },
                    Type::Int,
                ),
                // `int / int` — точное `rat` (делитель 0 — trap).
                None => (
                    InstKind::Rat {
                        op: ir::RatOp::New,
                        args: vec![lhs.value, rhs.value],
                    },
                    Type::Rat,
                ),
            },
            // Арифметика над двумя `byte` идёт в `int` (§16.2).
            BinaryOp::Arith(NumericKind::Byte, arith) => match int_op(arith) {
                Some(op) => {
                    let left = self.emit(InstKind::Cvt(lhs.value), Type::Int, span);
                    let right = self.emit(InstKind::Cvt(rhs.value), Type::Int, span);
                    (
                        InstKind::IntBinary {
                            op,
                            left: left.value,
                            right: right.value,
                        },
                        Type::Int,
                    )
                }
                None => {
                    let left = self.emit(InstKind::Cvt(lhs.value), Type::Int, span);
                    let right = self.emit(InstKind::Cvt(rhs.value), Type::Int, span);
                    (
                        InstKind::Rat {
                            op: ir::RatOp::New,
                            args: vec![left.value, right.value],
                        },
                        Type::Rat,
                    )
                }
            },
            BinaryOp::Arith(NumericKind::Float, arith) => (
                InstKind::Float {
                    op: match arith {
                        ArithOp::Add => ir::FloatOp::Add,
                        ArithOp::Sub => ir::FloatOp::Sub,
                        ArithOp::Mul => ir::FloatOp::Mul,
                        ArithOp::Div => ir::FloatOp::Div,
                        ArithOp::Mod => ir::FloatOp::Mod,
                    },
                    args: vec![lhs.value, rhs.value],
                },
                Type::Float,
            ),
            BinaryOp::Arith(NumericKind::Rat, arith) => (
                InstKind::Rat {
                    op: match arith {
                        ArithOp::Add => ir::RatOp::Add,
                        ArithOp::Sub => ir::RatOp::Sub,
                        ArithOp::Mul => ir::RatOp::Mul,
                        ArithOp::Div => ir::RatOp::Div,
                        ArithOp::Mod => ir::RatOp::Mod,
                    },
                    args: vec![lhs.value, rhs.value],
                },
                Type::Rat,
            ),
            BinaryOp::Bits { byte: false, op } => (
                InstKind::IntBinary {
                    op: bit_op(op),
                    left: lhs.value,
                    right: rhs.value,
                },
                Type::Int,
            ),
            BinaryOp::Bits { byte: true, op } => (
                InstKind::ByteBinary {
                    op: bit_op(op),
                    left: lhs.value,
                    right: rhs.value,
                },
                Type::Byte,
            ),
            BinaryOp::ArrayConcat | BinaryOp::ArrayDifference | BinaryOp::MapMerge | BinaryOp::MapDifference => {
                unreachable!("collection operators lower through collection_operator")
            }
            BinaryOp::Concat => (
                InstKind::StrConcat {
                    left: lhs.value,
                    right: rhs.value,
                },
                Type::Str,
            ),
            BinaryOp::Compare(kind, compare) => {
                // Глубокое равенство: вычисление над значением потребляет successor.
                let (lhs, rhs) = if kind == CompareKind::Value {
                    (self.take(lhs, span), self.take(rhs, span))
                } else {
                    (lhs, rhs)
                };
                (
                    compare_inst(kind, ir_compare(compare), lhs.value, rhs.value),
                    Type::Bool,
                )
            }
        };
        Ok(self.emit(kind, ty, span))
    }

    /// Равенство субъекта `match` с образцом.
    fn pattern_equal(&mut self, subject: &Typed, value: Typed, span: Span) -> Result<Typed> {
        let kind = match subject.ty.taken() {
            Type::Int => CompareKind::Int,
            Type::Byte => CompareKind::Byte,
            Type::Float => CompareKind::Float,
            Type::Bool => CompareKind::Bool,
            Type::Char => CompareKind::Char,
            Type::Str => CompareKind::Str,
            Type::Enum(_) => CompareKind::Enum,
            _ => CompareKind::Value,
        };
        self.binary_values(
            BinaryOp::Compare(kind, thir::CompareOp::Eq),
            subject.clone(),
            value,
            span,
        )
    }

    pub(super) fn match_body(
        &mut self,
        body: &'r thir::Match,
        want: bool,
        span: Span,
    ) -> Result<Out> {
        if let Some(tree) = &body.tree {
            return self.variant_match(body, tree, want, span);
        }
        // Only a variant match takes a payload apart, and only through its
        // tree: a case pattern here would lose its payload tests (the last
        // arm of a covering match below is not tested at all). A pattern that
        // holds an array pattern (#1601) is tested structurally instead, so
        // a tree-less match may hold one, variants around it included.
        if let Some(pat) = body.arms.iter().flat_map(|arm| &arm.pats).find(|pat| {
            !matches!(pat.kind, thir::PatKind::Value(_) | thir::PatKind::Interval { .. } | thir::PatKind::Wild)
                && !holds_array_pattern(pat)
        }) {
            return Err(LoweringError::internal(pat.span, "a variant pattern in a match without a decision tree"));
        }
        let Some(subject) = self.value(&body.subject)? else {
            return Ok(Out::Diverged);
        };
        let subject = self.take(subject, body.subject.span);
        let base = self.vars.len();
        let mut arms: Vec<Arm> = Vec::new();
        for (index, arm) in body.arms.iter().enumerate() {
            let block = &arm.body;
            if body.exhaustive && index + 1 == body.arms.len() && arm.guard.is_none() && !arm.pats.iter().any(structural_pat) {
                let out = self.branch(block, want)?;
                arms.extend(self.arm(out));
                return self.join(arms, base, want, span);
            }
            // A guarded remainder (`case _ if`) tests no pattern: only its guard.
            let next = if arm.pats.iter().any(|pat| matches!(pat.kind, thir::PatKind::Wild)) {
                None
            } else {
                let Some(hit) = self.case_matches(&subject, &arm.pats, span)? else {
                    // Образец ушёл (`return` в нём): дальше case недостижимы.
                    return self.join(arms, base, want, span);
                };
                let taken = self.b.new_block();
                let next = self.b.new_block();
                self.b.terminate(
                    TermKind::Cond {
                        condition: hit.value,
                        then_target: Target::new(taken),
                        else_target: Target::new(next),
                    },
                    block.span,
                );
                self.b.switch_to(taken);
                Some(next)
            };
            let env = self.snapshot();
            // A guard (#1242) runs after the patterns matched; when false the
            // next case is tried, from the variables as the guard left them.
            let mut misses = Vec::new();
            if arm.pats.iter().any(structural_pat) && arm.guard.is_some() {
                let (out, rejected) = self.structural_guarded_arm(arm, want)?;
                misses = rejected;
                arms.extend(self.arm(out));
            } else {
                if let Some(guard) = &arm.guard {
                    let Out::Value(holds) = self.branch(guard, true)? else {
                        let Some(next) = next else {
                            return self.join(arms, base, want, span);
                        };
                        self.restore(&env);
                        self.b.switch_to(next);
                        continue;
                    };
                    let run = self.b.new_block();
                    let fail = self.b.new_block();
                    self.b.terminate(
                        TermKind::Cond {
                            condition: holds.value,
                            then_target: Target::new(run),
                            else_target: Target::new(fail),
                        },
                        guard.span,
                    );
                    let guarded = self.snapshot();
                    self.b.switch_to(fail);
                    misses.extend(self.arm(Out::Unit));
                    self.restore(&guarded);
                    self.b.switch_to(run);
                }
                let out = self.branch(block, want)?;
                arms.extend(self.arm(out));
            }
            self.restore(&env);
            if let Some(next) = next {
                self.b.switch_to(next);
                if misses.is_empty() {
                    continue;
                }
                misses.extend(self.arm(Out::Unit));
            }
            if misses.is_empty() {
                return Err(LoweringError::internal(block.span, "a remainder case without a guard"));
            }
            self.join(misses, base, false, block.span)?;
        }
        let out = match &body.else_block {
            Some(block) => self.branch(block, want)?,
            None if body.exhaustive => {
                // #1601: all structural tests still run; coverage proves this edge impossible.
                self.b.terminate(TermKind::Unreachable, span);
                Out::Diverged
            }
            None => Out::Unit,
        };
        arms.extend(self.arm(out));
        self.join(arms, base, want, span)
    }

    /// Structural bindings share one lifetime across the guard and body (#1601).
    /// In particular a rest read by both is sliced once and released on rejection.
    fn structural_guarded_arm(&mut self, arm: &'r thir::MatchArm, want: bool) -> Result<(Out, Vec<Arm>)> {
        let guard = arm.guard.as_ref().expect("a guarded structural arm");
        self.push_scope();
        let own = self.top_cleanup();
        self.open_cleanup(arm.body.span);
        let result = (|| {
            let Out::Value(holds) = self.stmts(&guard.stmts, true)? else { return Ok((Out::Diverged, Vec::new())); };
            let run = self.b.new_block();
            let fail = self.b.new_block();
            self.b.terminate(TermKind::Cond { condition: holds.value, then_target: Target::new(run), else_target: Target::new(fail) }, guard.span);
            let env = self.snapshot();
            self.b.switch_to(fail);
            let depth = self.position(own);
            let mut misses = Vec::new();
            if self.exit_scopes(depth, None, guard.span)? { misses.extend(self.arm(Out::Unit)); }
            self.restore(&env);
            self.b.switch_to(run);
            let bound: Vec<_> = guard.stmts.iter().filter_map(|s| match s.kind { thir::StmtKind::Let { local, .. } => Some(local), _ => None }).collect();
            let mut out = Out::Unit;
            for (i, stmt) in arm.body.stmts.iter().enumerate() {
                if matches!(stmt.kind, thir::StmtKind::Let { local, .. } if bound.contains(&local)) { continue; }
                let stated = self.stated.len();
                self.point(&arm.body.stmts, i);
                out = self.stmt(stmt, want && i + 1 == arm.body.stmts.len())?;
                self.stated.truncate(stated);
                if matches!(out, Out::Diverged) || !self.b.is_open() { break; }
            }
            if self.b.is_open() {
                let payload = match &out { Out::Value(value) if want => Some(value), _ => None };
                if !self.exit_scopes(depth, payload, arm.body.span)? { out = Out::Diverged; }
            }
            Ok((out, misses))
        })();
        let closed = self.close_cleanup(arm.body.span);
        self.leave_scope();
        let (out, misses) = result?;
        closed?;
        if let Out::Value(value) = &out { self.track(value, arm.body.span); }
        Ok((out, misses))
    }

    /// Pure structural tests (#1601). A miss branches before every dependent read.
    fn structural_test(&mut self, subject: &Typed, pat: &'r thir::Pat) -> Result<Typed> {
        let span = pat.span;
        match &pat.kind {
            // #1601: a rest-only pattern has no structural tests at all.
            thir::PatKind::Array { fields, rest: Some(_) } if fields.is_empty() => return Ok(self.constant(Constant::Bool(true), span)),
            thir::PatKind::Wild | thir::PatKind::Bind(_) => return Ok(self.constant(Constant::Bool(true), span)),
            thir::PatKind::Value(value) => {
                let value = self.value(value)?.ok_or_else(|| LoweringError::internal(span, "a pattern value diverged"))?;
                return self.pattern_equal(subject, value, span);
            }
            thir::PatKind::Interval { lo, hi, inclusive } => {
                let lo = match lo { Some(e) => self.value(e)?, None => None };
                let hi = match hi { Some(e) => self.value(e)?, None => None };
                return self.interval_test(subject, lo, hi, *inclusive, span);
            }
            _ => {}
        }
        let base = self.vars.len();
        let miss = self.b.new_block();
        let (fields, array) = match &pat.kind {
            thir::PatKind::Array { fields, rest } => {
                let len = self.emit(InstKind::ArrayLen(subject.value), Type::Int, span);
                let count = self.constant(Constant::Int(IntValue::from_i64(fields.len() as i64)), span);
                let test = self.binary_values(BinaryOp::Compare(CompareKind::Int, if rest.is_some() { thir::CompareOp::Ge } else { thir::CompareOp::Eq }), len.clone(), count, span)?;
                self.structural_continue(test, miss, span);
                (fields, Some((len, *rest)))
            }
            thir::PatKind::Case { fields, case, .. } => {
                let tag = self.emit(InstKind::VariantTag(subject.value), Type::Int, span);
                let expected = self.constant(Constant::Int(IntValue::from_i64(*case as i64)), span);
                let test = self.binary_values(BinaryOp::Compare(CompareKind::Int, thir::CompareOp::Eq), tag, expected, span)?;
                self.structural_continue(test, miss, span);
                (fields, None)
            }
            _ => return Err(LoweringError::internal(span, "invalid structural pattern")),
        };
        for (i, field) in fields.iter().enumerate() {
            if matches!(field.kind, thir::PatKind::Wild | thir::PatKind::Bind(_)) { continue; }
            let ty = self.ir_type(&field.ty, field.span)?;
            let value = if let Some((len, rest)) = &array {
                let index = if rest.is_some_and(|at| i >= at) {
                    let offset = self.constant(Constant::Int(IntValue::from_i64((fields.len() - i) as i64)), span);
                    self.emit(InstKind::IntBinary { op: ir::IntBinaryOp::Sub, left: len.value, right: offset.value }, Type::Int, span)
                } else { self.constant(Constant::Int(IntValue::from_i64(i as i64)), span) };
                self.emit(InstKind::ArrayGet { array: subject.value, index: index.value }, ty, field.span)
            } else {
                let thir::PatKind::Case { case, .. } = &pat.kind else { unreachable!() };
                self.emit(InstKind::VariantGet { value: subject.value, case: *case, field: i }, ty, field.span)
            };
            let test = self.structural_test(&value, field)?;
            self.structural_continue(test, miss, field.span);
        }
        let yes = self.constant(Constant::Bool(true), span);
        let mut arms: Vec<Arm> = self.arm(Out::Value(yes)).into_iter().collect();
        self.b.switch_to(miss);
        let no = self.constant(Constant::Bool(false), span);
        arms.extend(self.arm(Out::Value(no)));
        match self.join(arms, base, true, span)? {
            Out::Value(value) => Ok(value),
            _ => Err(LoweringError::internal(span, "a structural test without a value")),
        }
    }

    fn structural_continue(&mut self, test: Typed, miss: ir::BlockId, span: Span) {
        let hit = self.b.new_block();
        self.b.terminate(TermKind::Cond { condition: test.value, then_target: Target::new(hit), else_target: Target::new(miss) }, span);
        self.b.switch_to(hit);
    }

    /// `lo <= subject` and `subject < hi` (`<=` when `inclusive`), for the bounds given (#1603): the two
    /// comparisons with a branch between them, or one, or `==` when they name one value.
    fn interval_test(&mut self, subject: &Typed, lo: Option<Typed>, hi: Option<Typed>, inclusive: bool, span: Span) -> Result<Typed> {
        let kind = match subject.ty.taken() {
            Type::Byte => CompareKind::Byte,
            Type::Char => CompareKind::Char,
            _ => CompareKind::Int,
        };
        let compare = |lowerer: &mut Self, op, value: Typed| {
            lowerer.binary_values(BinaryOp::Compare(kind, op), subject.clone(), value, span)
        };
        let high = if inclusive { thir::CompareOp::Le } else { thir::CompareOp::Lt };
        match (lo, hi) {
            (Some(lo), None) => compare(self, thir::CompareOp::Ge, lo),
            (None, Some(hi)) => compare(self, high, hi),
            (None, None) => Ok(self.constant(Constant::Bool(true), span)),
            (Some(lo), Some(hi)) => {
                let base = self.vars.len();
                let above = compare(self, thir::CompareOp::Ge, lo)?;
                let hit = self.b.new_block();
                let miss = self.b.new_block();
                self.b.terminate(
                    TermKind::Cond { condition: above.value, then_target: Target::new(hit), else_target: Target::new(miss) },
                    span,
                );
                let mut arms: Vec<Arm> = Vec::new();
                self.b.switch_to(hit);
                let below = compare(self, high, hi)?;
                arms.extend(self.arm(Out::Value(below)));
                self.b.switch_to(miss);
                let no = self.constant(Constant::Bool(false), span);
                arms.extend(self.arm(Out::Value(no)));
                match self.join(arms, base, true, span)? {
                    Out::Value(value) => Ok(value),
                    _ => Err(LoweringError::internal(span, "an interval test without a value")),
                }
            }
        }
    }

    /// `subject == p1 || subject == p2 || …` с коротким замыканием.
    fn case_matches(
        &mut self,
        subject: &Typed,
        patterns: &'r [thir::Pat],
        span: Span,
    ) -> Result<Option<Typed>> {
        let base = self.vars.len();
        let mut arms: Vec<Arm> = Vec::new();
        let first_span = patterns.first().map_or(span, |pattern| pattern.span);
        for (index, pattern) in patterns.iter().enumerate() {
            let equal = match &pattern.kind {
                thir::PatKind::Value(value) => {
                    let Some(value) = self.value(value)? else {
                        break;
                    };
                    self.pattern_equal(subject, value, pattern.span)?
                }
                // #1603: the bounds are constants; the subject is compared with them directly.
                thir::PatKind::Interval { lo, hi, inclusive } => {
                    let mut bound = |bound: &'r Option<thir::Expr>| -> Result<Option<Typed>> {
                        match bound {
                            Some(bound) => Ok(self.value(bound)?),
                            None => Ok(None),
                        }
                    };
                    let (lo, hi) = (bound(lo)?, bound(hi)?);
                    self.interval_test(subject, lo, hi, *inclusive, pattern.span)?
                }
                thir::PatKind::Array { .. } | thir::PatKind::Case { .. } | thir::PatKind::Bind(_) | thir::PatKind::Wild => self.structural_test(subject, pattern)?,
                _ => return Err(LoweringError::internal(pattern.span, "a scalar match holds value patterns")),
            };
            if index + 1 == patterns.len() {
                arms.extend(self.arm(Out::Value(equal)));
                break;
            }
            let hit = self.b.new_block();
            let rest = self.b.new_block();
            self.b.terminate(
                TermKind::Cond {
                    condition: equal.value,
                    then_target: Target::new(hit),
                    else_target: Target::new(rest),
                },
                pattern.span,
            );
            self.b.switch_to(hit);
            let yes = self.constant(Constant::Bool(true), pattern.span);
            arms.extend(self.arm(Out::Value(yes)));
            self.b.switch_to(rest);
        }
        Ok(match self.join(arms, base, true, first_span)? {
            Out::Value(value) => Some(value),
            _ => None,
        })
    }

    /// A variant match (#288) follows the decision tree analysis built: the
    /// subject's tag is read once, each tested payload is read once on a path
    /// and only under the branch that proved its case, and every arm is
    /// lowered once — inline under its only leaf, or in a block of its own
    /// that several leaves branch to. The tree's code reads tags and payloads,
    /// compares and branches, and nothing else, so its blocks take the
    /// match's unwind target unchanged; the arms bind payloads by borrowing.
    fn variant_match(
        &mut self,
        body: &'r thir::Match,
        tree: &'r thir::VariantTree,
        want: bool,
        span: Span,
    ) -> Result<Out> {
        let ExprKind::VariantTag(variant) = &body.subject.kind else {
            return Err(LoweringError::internal(body.subject.span, "a variant match reads its subject's tag"));
        };
        let Some(subject) = self.value(variant)? else {
            return Ok(Out::Diverged);
        };
        let tag = self.emit(InstKind::VariantTag(subject.value), Type::Int, body.subject.span);
        let base = self.vars.len();
        let entry = self.snapshot();
        let counts = tree.tree.leaves(tree.rows.len());
        let mut leaves = vec![0; body.arms.len() + 1];
        for (row, count) in counts.iter().enumerate() {
            let owner = tree.rows.get(row).copied().unwrap_or(body.arms.len());
            leaves[owner] += count;
        }
        let occurrences = tree.tree.occurrences.len();
        let mut walk = TreeWalk {
            body,
            tree,
            want,
            values: vec![None; occurrences],
            tags: vec![None; occurrences],
            shared: vec![None; leaves.len()],
            leaves,
            subtrees: vec![None; tree.tree.shared.len()],
            pending: Vec::new(),
            arms: Vec::new(),
            guarded: body.arms.iter().any(|arm| arm.guard.is_some()),
            incoming: (0..=body.arms.len()).map(|_| Vec::new()).collect(),
            entering: (0..tree.tree.shared.len()).map(|_| Vec::new()).collect(),
        };
        walk.values[0] = Some(subject.clone());
        walk.tags[0] = Some(tag.clone());
        let proven = self.proven.len();
        self.decision(&tree.tree.decision, &mut walk)?;
        self.proven.truncate(proven);
        if walk.guarded {
            // A shared subtree only reaches subtrees built before it, so
            // the last one first: every path into each is known by then.
            for index in (0..tree.tree.shared.len()).rev() {
                let paths = std::mem::take(&mut walk.entering[index]);
                if paths.is_empty() {
                    continue;
                }
                self.join(paths, base, false, body.subject.span)?;
                walk.values.iter_mut().for_each(|value| *value = None);
                walk.tags.iter_mut().for_each(|tag| *tag = None);
                walk.values[0] = Some(subject.clone());
                walk.tags[0] = Some(tag.clone());
                self.decision(&tree.tree.shared[index], &mut walk)?;
                self.proven.truncate(proven);
            }
            for index in 0..walk.incoming.len() {
                let paths = std::mem::take(&mut walk.incoming[index]);
                if paths.is_empty() {
                    continue;
                }
                let span = walk.body.arms.get(index).map_or(walk.body.subject.span, |arm| arm.body.span);
                self.join(paths, base, false, span)?;
                let out = self.arm_body(index, &walk)?;
                walk.arms.extend(self.arm(out));
            }
            return self.join(walk.arms, base, want, span);
        }
        // A shared subtree starts from the subject alone: what the paths to
        // it read is not available on all of them, so it reads again what it
        // needs (the cases it reads under are proven on every path).
        while let Some(index) = walk.pending.pop() {
            let block = walk.subtrees[index].expect("a pending subtree has its block");
            self.b.switch_to(block);
            self.restore(&entry);
            walk.values.iter_mut().for_each(|value| *value = None);
            walk.tags.iter_mut().for_each(|tag| *tag = None);
            walk.values[0] = Some(subject.clone());
            walk.tags[0] = Some(tag.clone());
            self.decision(&tree.tree.shared[index], &mut walk)?;
            self.proven.truncate(proven);
        }
        for (index, block) in walk.shared.clone().into_iter().enumerate() {
            let Some(block) = block else {
                continue;
            };
            self.b.switch_to(block);
            self.restore(&entry);
            let out = self.arm_body(index, &walk)?;
            walk.arms.extend(self.arm(out));
        }
        self.join(walk.arms, base, want, span)
    }

    /// Arm `index` of the match, or its `else` (one past the last arm).
    fn arm_body(&mut self, index: usize, walk: &TreeWalk<'r>) -> Result<Out> {
        match walk.body.arms.get(index) {
            Some(arm) => self.branch(&arm.body, walk.want),
            None => match &walk.body.else_block {
                Some(block) => self.branch(block, walk.want),
                None => Ok(Out::Unit),
            },
        }
    }

    fn decision(&mut self, node: &'r Decision, walk: &mut TreeWalk<'r>) -> Result<()> {
        let (occurrence, branches, default) = match node {
            Decision::Leaf(row) => return self.leaf(walk.tree.rows[*row], walk),
            Decision::Fail => return self.leaf(walk.body.arms.len(), walk),
            Decision::Shared(index) if walk.guarded => {
                walk.entering[*index].extend(self.arm(Out::Unit));
                self.b.close();
                return Ok(());
            }
            Decision::Guard { row, fail } => return self.guard(*row, fail, walk),
            Decision::Shared(index) => {
                let block = match walk.subtrees[*index] {
                    Some(block) => block,
                    None => {
                        let block = self.b.new_block();
                        walk.subtrees[*index] = Some(block);
                        walk.pending.push(*index);
                        block
                    }
                };
                self.b.terminate(TermKind::Br(Target::new(block)), walk.body.subject.span);
                return Ok(());
            }
            Decision::Switch { occurrence, branches, default } => (*occurrence, branches, default),
        };
        let mut read = Vec::new();
        let tree: &'r thir::VariantTree = walk.tree;
        let ty = &tree.tree.occurrences[occurrence].ty;
        if walk.tags[occurrence].is_none() {
            self.read_occurrence(occurrence, branches[0].span, walk, &mut read)?;
            let value = walk.values[occurrence].clone().expect("just read");
            // A variant is tested by its tag, a scalar by itself (#1241).
            let tag = match ty {
                crate::analysis::ty::Ty::Variant(..) => self.emit(InstKind::VariantTag(value.value), Type::Int, branches[0].span),
                _ => value,
            };
            walk.tags[occurrence] = Some(tag);
        }
        let tag = walk.tags[occurrence].clone().expect("the tag of a tested occurrence");
        for (index, branch) in branches.iter().enumerate() {
            // The cases are complete: the last one needs no test.
            if default.is_none() && index + 1 == branches.len() {
                self.decision(&branch.then, walk)?;
                break;
            }
            let equal = match &branch.head {
                // #1603: a piece of the domain is tested by its bounds.
                Head::Range(lo, hi) => {
                    let mut bound = |value: &Option<IntValue>| -> Result<Option<Typed>> {
                        let Some(value) = value else { return Ok(None) };
                        let constant = match ty {
                            crate::analysis::ty::Ty::Char => Constant::Char(
                                value.to_string().parse::<u32>().ok().and_then(char::from_u32).ok_or_else(|| LoweringError::internal(branch.span, "a char bound outside Unicode"))?,
                            ),
                            crate::analysis::ty::Ty::Byte => Constant::Byte(
                                value.to_string().parse::<u8>().map_err(|_| LoweringError::internal(branch.span, "a byte bound outside 0..=255"))?,
                            ),
                            _ => Constant::Int(value.clone()),
                        };
                        Ok(Some(self.constant(constant, branch.span)))
                    };
                    let (lo, hi) = (bound(lo)?, bound(hi)?);
                    self.interval_test(&tag, lo, hi, true, branch.span)?
                }
                head => {
                    let value = self.head_value(head, ty, branch.span)?;
                    self.pattern_equal(&tag, value, branch.span)?
                }
            };
            let taken = self.b.new_block();
            let next = self.b.new_block();
            let arm = walk.tree.rows[branch.row];
            self.b.terminate(
                TermKind::Cond {
                    condition: equal.value,
                    then_target: Target::new(taken),
                    else_target: Target::new(next),
                },
                walk.body.arms[arm].body.span,
            );
            let env = self.snapshot();
            self.b.switch_to(taken);
            self.decision(&branch.then, walk)?;
            self.restore(&env);
            self.b.switch_to(next);
        }
        if let Some(default) = default {
            self.decision(default, walk)?;
        }
        walk.tags[occurrence] = None;
        for found in read {
            walk.values[found] = None;
            self.proven.pop();
        }
        if occurrence == 0 {
            walk.tags[0] = Some(tag);
        }
        Ok(())
    }

    /// The value a branch compares its occurrence with: a variant's case
    /// number, a bool, an enum case or a literal (#1241).
    fn head_value(&mut self, head: &Head, ty: &crate::analysis::ty::Ty, span: Span) -> Result<Typed> {
        use crate::analysis::ty::Ty;
        Ok(match (head, ty) {
            (Head::Case(case), Ty::Variant(..)) => {
                let case = IntValue::parse(&case.to_string())
                    .ok_or_else(|| LoweringError::internal(span, "malformed integer constant"))?;
                self.constant(Constant::Int(case), span)
            }
            (Head::Case(case), Ty::Bool) => self.constant(Constant::Bool(*case == 1), span),
            (Head::Case(case), Ty::Enum(id)) => {
                let id = self.ctx.enum_id(*id);
                self.emit(InstKind::EnumCase { ty: id, case: *case }, Type::Enum(id), span)
            }
            (Head::Lit(constant), _) => {
                let constant = self.ir_constant(constant, span)?;
                self.constant(constant, span)
            }
            (Head::Case(_), _) => return Err(LoweringError::internal(span, "a case of a type without cases")),
            (Head::Range(..), _) => return Err(LoweringError::internal(span, "an interval is tested by its bounds")),
        })
    }

    /// Row `row` matched and has a guard (#1242): its binding `let`s and its
    /// condition run outside the tree's pure code, under the match's unwind
    /// target; the arm runs when it holds, `fail` decides otherwise.
    fn guard(&mut self, row: usize, fail: &'r Decision, walk: &mut TreeWalk<'r>) -> Result<()> {
        let arm = walk.tree.rows[row];
        let body: &'r thir::Match = walk.body;
        let guard = body.arms[arm]
            .guard
            .as_ref()
            .ok_or_else(|| LoweringError::internal(body.arms[arm].body.span, "a guarded row without a guard"))?;
        let Out::Value(holds) = self.branch(guard, true)? else {
            return Ok(());
        };
        let taken = self.b.new_block();
        let next = self.b.new_block();
        self.b.terminate(
            TermKind::Cond {
                condition: holds.value,
                then_target: Target::new(taken),
                else_target: Target::new(next),
            },
            guard.span,
        );
        let env = self.snapshot();
        self.b.switch_to(taken);
        self.leaf(arm, walk)?;
        self.restore(&env);
        self.b.switch_to(next);
        self.decision(fail, walk)
    }

    /// Read payload `occurrence`, and first its parents not read on this
    /// path (in a shared subtree). Every parent's case is proven on the path,
    /// and an arm's binding of the same payload reuses the value. `read`
    /// collects the occurrences read here, innermost last.
    fn read_occurrence(&mut self, occurrence: usize, span: Span, walk: &mut TreeWalk<'r>, read: &mut Vec<usize>) -> Result<()> {
        if walk.values[occurrence].is_some() {
            return Ok(());
        }
        let found = &walk.tree.tree.occurrences[occurrence];
        let (parent, case, field) = found
            .parent
            .ok_or_else(|| LoweringError::internal(span, "the subject is read before the tree"))?;
        self.read_occurrence(parent, span, walk, read)?;
        let parent = walk.values[parent].clone().expect("the parent was read");
        let ty = self.ir_type(&walk.tree.tree.occurrences[occurrence].ty, span)?;
        let value = self.emit(InstKind::VariantGet { value: parent.value, case, field }, ty, span);
        self.proven.push((parent.value, case, field, value.clone()));
        walk.values[occurrence] = Some(value);
        read.push(occurrence);
        Ok(())
    }

    /// A leaf: arm `index` (or the `else`, one past the last arm) runs here,
    /// or, when other leaves reach it too, in its own block.
    fn leaf(&mut self, index: usize, walk: &mut TreeWalk<'r>) -> Result<()> {
        if walk.leaves[index] > 1 && walk.guarded {
            walk.incoming[index].extend(self.arm(Out::Unit));
            self.b.close();
            return Ok(());
        }
        if walk.leaves[index] > 1 {
            let span = walk.body.arms.get(index).map_or(walk.body.subject.span, |arm| arm.body.span);
            let block = match walk.shared[index] {
                Some(block) => block,
                None => {
                    let block = self.b.new_block();
                    walk.shared[index] = Some(block);
                    block
                }
            };
            self.b.terminate(TermKind::Br(Target::new(block)), span);
            return Ok(());
        }
        let out = self.arm_body(index, walk)?;
        walk.arms.extend(self.arm(out));
        Ok(())
    }

    /// Переменные, которые меняются в теле `try` или `catch` и видны после него.
    fn tracked_for_try(&mut self, body: &thir::Try, span: Span) -> Vec<usize> {
        let mut locals = Vec::new();
        let mut fields = Vec::new();
        super::assigned_in_block(&body.body, &mut locals, &mut fields);
        for catch in &body.catches {
            super::assigned_in_block(&catch.body, &mut locals, &mut fields);
        }
        let mut tracked: Vec<usize> = Vec::new();
        for local in locals {
            if let Some(var) = self.local_vars[local.0]
                && self.vars[var].rebindable && !tracked.contains(&var) {
                    tracked.push(var);
                }
        }
        for field in fields {
            if let Some(var) = self.field_vars.get(field).copied()
                && !tracked.contains(&var) {
                    tracked.push(var);
                }
        }
        tracked.sort_unstable();
        // Staged-поле без значения получает исходное; несвязанное поле не передаётся.
        for var in &tracked {
            if let (None, super::VarKind::Staged(field)) =
                (&self.vars[*var].value, self.vars[*var].kind)
            {
                let original = self.read_field(field, span);
                self.vars[*var].value = Some(original);
            }
        }
        tracked.retain(|var| self.vars[*var].value.is_some());
        // Отслеживаемые `^C` гасятся: обязательства проверил анализ.
        for var in tracked.clone() {
            let value = self.vars[var].value.clone().expect("retained above");
            if matches!(value.ty, Type::Successor(_)) {
                self.take(value, span);
            }
        }
        tracked
    }

    fn catch_type(&mut self, catch: &thir::CatchType, span: Span) -> Result<CatchType> {
        Ok(match catch {
            thir::CatchType::Object(object, args) => {
                let args = args.iter().map(|arg| arg.subst(&self.env)).collect();
                CatchType::Object(self.ctx.object_instance(*object, args, span)?)
            }
            thir::CatchType::Role(role, args) => {
                let args = args.iter().map(|arg| arg.subst(&self.env)).collect();
                // A cancellation caught by the Error role binds a `Cancelled` value, which Sparrow builds from the
                // system object's descriptor: the program has it even when no body names `Cancelled` (#744).
                if *role == self.ctx.reg.system.error {
                    self.ctx.object_instance(self.ctx.reg.system.cancelled, Vec::new(), span)?;
                }
                CatchType::Role(self.ctx.role_instance(*role, args, span)?)
            }
            // Значение error enum в OIR — вариант, каждый случай которого делает Error.
            thir::CatchType::Variant(id) => {
                match self.ctx.ir_type(&crate::analysis::ty::Ty::Variant(*id, Vec::new()), span)? {
                    Type::Variant(variant) => CatchType::Variant(variant),
                    _ => {
                        return Err(LoweringError::internal(
                            span,
                            "an error enum lowers to a variant",
                        ))
                    }
                }
            }
        })
    }

    /// `try { } catch e is T { } ...` как оператор и как выражение (§19.3).
    pub(super) fn try_body(&mut self, body: &'r thir::Try, want: bool, span: Span) -> Result<Out> {
        let mut catch_types = Vec::new();
        let mut alternatives = Vec::new();
        for catch in &body.catches {
            catch_types.push(self.catch_type(&catch.ty, catch.span)?);
            let mut alts = Vec::new();
            for alt in &catch.alternatives {
                alts.push((self.catch_type(&alt.ty, catch.span)?, alt.cases.clone()));
            }
            alternatives.push(alts);
        }
        let base = self.vars.len();
        let tracked = self.tracked_for_try(body, span);
        let types: Vec<Type> = tracked
            .iter()
            .map(|var| self.vars[*var].value.as_ref().expect("tracked").ty.clone())
            .collect();
        let entry = self.snapshot();
        let (dispatch, dispatch_params) = self.block_with(&types, &[Type::Failure]);
        self.inherit_taken(&tracked, &dispatch_params);

        // Тело: новый блок, все его блоки уходят в dispatch при отказе.
        let start = self.b.new_block();
        self.b.terminate(TermKind::Br(Target::new(start)), span);
        self.b.switch_to(start);
        self.tries.push(TryCtx {
            target: dispatch,
            tracked: tracked.clone(),
            handled: None,
        });
        self.sync_unwind();
        let body_out = self.branch(&body.body, want);
        self.leave_try();
        let body_out = body_out?;
        let mut arms: Vec<Arm> = self.arm(body_out).into_iter().collect();

        // Выбор catch в порядке исходника; несовпавший отказ идёт дальше.
        self.restore(&entry);
        self.b.switch_to(dispatch);
        self.bind_tracked(&tracked, &types, &dispatch_params);
        let mut failure = *dispatch_params
            .last()
            .expect("dispatch has a failure parameter");
        for ((catch, catch_type), alts) in body.catches.iter().zip(catch_types).zip(alternatives) {
            let caught = catch_type.ty();
            let (handler, handler_params) =
                self.block_with(&types, &[Type::Failure, caught.clone()]);
            self.inherit_taken(&tracked, &handler_params);
            let count = tracked.len();
            // Альтернативы по порядку: совпадение типа, затем варианта error
            // enum; промах — к следующей альтернативе, после последней — к
            // следующему catch. Значение приводится к типу привязки.
            let mut next = None;
            for (alt_type, cases) in alts {
                let alt_ty = alt_type.ty();
                if cases.is_none() && alt_ty == caught {
                    // Совпадение типа без фильтра ведёт прямо в handler.
                    let (missed, missed_params) = self.block_with(&types, &[Type::Failure]);
                    self.inherit_taken(&tracked, &missed_params);
                    let mut args = self.tracked_args(&tracked);
                    args.push(failure);
                    self.b.terminate(
                        TermKind::Catch {
                            failure,
                            ty: alt_type,
                            handler: Target {
                                block: handler,
                                args: args.clone(),
                            },
                            next: Target {
                                block: missed,
                                args,
                            },
                        },
                        catch.span,
                    );
                    self.restore(&entry);
                    self.b.switch_to(missed);
                    self.bind_tracked(&tracked, &types, &missed_params);
                    failure = missed_params[count];
                    next = Some((missed, missed_params));
                    continue;
                }
                let (matched, matched_params) =
                    self.block_with(&types, &[Type::Failure, alt_ty.clone()]);
                let (missed, missed_params) = self.block_with(&types, &[Type::Failure]);
                self.inherit_taken(&tracked, &matched_params);
                self.inherit_taken(&tracked, &missed_params);
                let mut args = self.tracked_args(&tracked);
                args.push(failure);
                self.b.terminate(
                    TermKind::Catch {
                        failure,
                        ty: alt_type,
                        handler: Target {
                            block: matched,
                            args: args.clone(),
                        },
                        next: Target {
                            block: missed,
                            args,
                        },
                    },
                    catch.span,
                );
                self.restore(&entry);
                self.b.switch_to(matched);
                self.bind_tracked(&tracked, &types, &matched_params);
                let matched_failure = matched_params[count];
                let value = matched_params[count + 1];
                if let Some(cases) = cases {
                    if !matches!(alt_ty, Type::Variant(_)) {
                        return Err(LoweringError::internal(
                            catch.span,
                            "a catch case filter needs an enum",
                        ));
                    }
                    let tag = self.emit(InstKind::VariantTag(value), Type::Int, catch.span);
                    let accept = self.b.new_block();
                    for case in cases {
                        let expected = self.constant(
                            Constant::Int(IntValue::from_i64(case as i64)),
                            catch.span,
                        );
                        let same = self.emit(
                            InstKind::IntCompare {
                                op: ir::CompareOp::Eq,
                                left: tag.value,
                                right: expected.value,
                            },
                            Type::Bool,
                            catch.span,
                        );
                        let other = self.b.new_block();
                        self.b.terminate(
                            TermKind::Cond {
                                condition: same.value,
                                then_target: Target::new(accept),
                                else_target: Target::new(other),
                            },
                            catch.span,
                        );
                        self.b.switch_to(other);
                    }
                    let mut args = self.tracked_args(&tracked);
                    args.push(matched_failure);
                    self.b.terminate(
                        TermKind::Br(Target {
                            block: missed,
                            args,
                        }),
                        catch.span,
                    );
                    self.b.switch_to(accept);
                }
                let value = if alt_ty == caught {
                    value
                } else {
                    self.emit(InstKind::RoleWrap(value), caught.clone(), catch.span)
                        .value
                };
                let mut args = self.tracked_args(&tracked);
                args.push(matched_failure);
                args.push(value);
                self.b.terminate(
                    TermKind::Br(Target {
                        block: handler,
                        args,
                    }),
                    catch.span,
                );
                self.restore(&entry);
                self.b.switch_to(missed);
                self.bind_tracked(&tracked, &types, &missed_params);
                failure = missed_params[count];
                next = Some((missed, missed_params));
            }
            let (next, next_params) = next.expect("a catch has at least one alternative");

            // Тело catch: его отказ получает причину — обрабатываемый отказ.
            let (caused, caused_params) = self.block_with(&types, &[Type::Failure, Type::Failure]);
            self.inherit_taken(&tracked, &caused_params);
            self.restore(&entry);
            self.b.switch_to(handler);
            let handled = handler_params[count];
            let error = handler_params[count + 1];
            self.tries.push(TryCtx {
                target: caused,
                tracked: tracked.clone(),
                handled: Some(handled),
            });
            self.bind_tracked(&tracked, &types, &handler_params);
            self.push_scope();
            let error = Typed {
                value: error,
                ty: caught,
            };
            self.bind_local(catch.local, error.clone());
            // Пойманный Error принадлежит телу handler (§7).
            self.pending_adopt.push(error);
            let out = self.branch(&catch.body, want);
            self.pending_adopt.clear();
            self.pop_scope();
            self.leave_try();
            arms.extend(self.arm(out?));

            self.restore(&entry);
            self.b.switch_to(caused);
            self.bind_tracked(&tracked, &types, &caused_params);
            let chained = self.emit(
                InstKind::FailCaused {
                    new: caused_params[count + 1],
                    handled: caused_params[count],
                },
                Type::Failure,
                catch.span,
            );
            self.b.terminate(TermKind::Raise(chained.value), catch.span);

            self.restore(&entry);
            self.b.switch_to(next);
            self.bind_tracked(&tracked, &types, &next_params);
            failure = next_params[count];
        }
        self.b.terminate(TermKind::Raise(failure), span);
        self.restore(&entry);
        self.join(arms, base, want, span)
    }
}

/// Части склейки `a + b + c` в порядке вычисления.
fn flatten<'r>(op: BinaryOp, expr: &'r thir::Expr, parts: &mut Vec<&'r thir::Expr>) {
    match &expr.kind {
        thir::ExprKind::Binary { op: inner, left, right } if *inner == op => {
            flatten(op, left, parts);
            flatten(op, right, parts);
        }
        _ => parts.push(expr),
    }
}

// Structural rows must test their children even in the last covering arm (#1601).
/// Whether a pattern is or contains an array pattern (#1601), which the structural path tests.
fn holds_array_pattern(pat: &thir::Pat) -> bool {
    match &pat.kind {
        thir::PatKind::Array { .. } => true,
        thir::PatKind::Case { fields, .. } => fields.iter().any(holds_array_pattern),
        _ => false,
    }
}

fn structural_pat(pat: &thir::Pat) -> bool {
    matches!(pat.kind, thir::PatKind::Array { .. } | thir::PatKind::Case { .. })
}
