//! Выражения: литералы, имена, операторы, условные и составные формы.

use super::stmt::{ElsePart, literal_condition, strip_grouping};
use super::expected::Expected;
use super::{Checker, Kind, LoopCtx};
use crate::analysis::thir::{
    ArithOp, ArrayPart, BinaryOp, BitOp, Catch, CatchAlt, CatchType, Coercion, CompareKind, CompareOp,
    Constant, Expr, ExprKind, Match, MatchArm, NumericKind, Pat, PatKind, Stmt, StmtKind, Try, UnaryOp,
};
use crate::analysis::registry::TypeRef;
use crate::analysis::ty::{EnumId, ParamId, RoleId, Ty};
use crate::ir::IntValue;
use crate::source::Span;
use crate::syntax::ast;
use crate::syntax::token::{StrLiteral, StringForm};

impl Checker<'_, '_> {
    /// Выражение в позиции значения: ошибка, если значения нет.
    pub(super) fn value(&mut self, expr: &ast::Expr, expected: Expected<'_>) -> Expr {
        let checked = self.expr(expr, true, expected);
        if checked.ty.is_none() && !checked.diverges {
            let (span, message) = self
                .missing_cases(&checked)
                .unwrap_or_else(|| (expr.span, "Expression does not produce a value".to_string()));
            self.error(span, message);
            return Self::poisoned(expr.span);
        }
        checked
    }

    /// The `match` that is the value of `checked`, also as the last value of
    /// a block, and its span.
    pub(super) fn tail_match(checked: &Expr) -> Option<(&Match, Span)> {
        match &checked.kind {
            ExprKind::Block(block) => match &block.stmts.last()?.kind {
                StmtKind::Expr(last) => Self::tail_match(last),
                _ => None,
            },
            ExprKind::Match(matched) => Some((matched, checked.span)),
            _ => None,
        }
    }

    /// Why `checked` has no value when that is a `match` over an enum that
    /// leaves cases out (#229), also as the last value of a block (#291):
    /// the match and a message that names the cases.
    pub(super) fn missing_cases(&self, checked: &Expr) -> Option<(Span, String)> {
        let (matched, span) = Self::tail_match(checked)?;
        Some((span, self.uncovered_message(matched, "an `else` branch")?))
    }

    /// The cases of its enum a `match` without `else` leaves out, in
    /// declaration order, as the IDE lint `non-exhaustive-match` names them;
    /// `fallback` is the branch that would cover the rest. `None` when the
    /// match is exhaustive.
    ///
    /// Over any other subject (int, string, …) the cases cannot cover every
    /// value, so a match whose cases all give a value lacks only the
    /// remainder branch, and the message names it (#955).
    fn uncovered_message(&self, matched: &Match, fallback: &str) -> Option<String> {
        // A case whose patterns were all refused (#1438) was reported already.
        if matched.exhaustive || matched.else_block.is_some() || matched.arms.iter().any(|arm| arm.pats.is_empty()) {
            return None;
        }
        let subject = matched.subject.ty.as_ref()?.taken();
        let Ty::Enum(id) = &subject else {
            let gives_value = |block: &crate::analysis::thir::Block| match block.stmts.last().map(|stmt| &stmt.kind) {
                Some(StmtKind::Expr(value)) => value.ty.is_some() || value.diverges,
                Some(StmtKind::Return(_) | StmtKind::Throw(_) | StmtKind::Rethrow) => true,
                _ => false,
            };
            if subject.is_error() || matches!(subject, Ty::Variant(..)) || !matched.arms.iter().all(|arm| gives_value(&arm.body)) {
                return None;
            }
            // A bool has two values, so a match over it can name the missing one; a guarded case covers nothing.
            if subject == Ty::Bool {
                let missing: Vec<&str> = [(false, "false"), (true, "true")]
                    .into_iter()
                    .filter(|(value, _)| {
                        !matched.arms.iter().filter(|arm| arm.guard.is_none()).flat_map(|arm| arm.values()).any(|pattern| {
                            matches!(&pattern.kind, ExprKind::Constant(Constant::Bool(seen)) if seen == value)
                        })
                    })
                    .map(|(_, name)| name)
                    .collect();
                return Some(format!(
                    "match over bool does not cover {}, so it has no value here; add the case or {fallback}",
                    missing.join(", ")
                ));
            }
            // #1603: intervals leave nameable gaps, and the message names them.
            if let Some(missing) = self.scalar_missing(&subject, &matched.arms) {
                return Some(format!(
                    "match over {} does not cover {}, so it has no value here; add the cases or {fallback}",
                    self.type_name(&subject),
                    missing.join(", ")
                ));
            }
            return Some(format!(
                "match over {} cannot cover every value, so it has no value here; add {fallback} (or `case _`)",
                self.type_name(&subject)
            ));
        };
        let declaration = &self.reg.enums[id.0];
        let mut seen = vec![false; declaration.cases.len()];
        for arm in &matched.arms {
            for pattern in arm.values() {
                match &pattern.kind {
                    ExprKind::EnumCase { ty, case } if ty == id => seen[*case] |= arm.guard.is_none(),
                    _ => return None,
                }
            }
        }
        let missing: Vec<&str> = declaration.cases.iter().zip(&seen).filter(|(_, seen)| !**seen).map(|(name, _)| name.as_str()).collect();
        (!missing.is_empty()).then(|| {
            format!(
                "match over enum `{}` does not cover {}, so it has no value here; add the cases or {fallback}",
                declaration.name,
                missing.join(", ")
            )
        })
    }

    /// Выражение; `want` — значение используется, `expected` — тип границы,
    /// которого ждут (вывод generic-конструирования, тег пустых коллекций).
    pub(super) fn expr(&mut self, expr: &ast::Expr, want: bool, expected: Expected<'_>) -> Expr {
        let span = expr.span;
        match &expr.kind {
            // #1603: the parser builds an open interval only in a case pattern.
            ast::ExprKind::Interval { .. } => {
                self.error(span, "An interval with one bound is a case pattern of a match on an int, a char or a byte");
                Self::poisoned(span)
            }
            // #1568: `value in collection`.
            ast::ExprKind::Membership { value, collection, .. } => self.membership(value, collection, span),
            // The parser builds a guarded element only inside an array literal.
            ast::ExprKind::Guarded { .. } => {
                self.error(span, "A guard \"if condition\" follows an element of an array literal");
                Self::poisoned(span)
            }
            ast::ExprKind::Throw(value) => {
                let value = self.thrown(value);
                Self::diverged(
                    ExprKind::Block(crate::analysis::thir::Block {
                        stmts: vec![crate::analysis::thir::Stmt {
                            kind: crate::analysis::thir::StmtKind::Throw(value),
                            span,
                        }],
                        span,
                    }),
                    span,
                )
            }
            ast::ExprKind::TypeValue(_) => {
                self.error(span, "A type is not a value");
                Self::poisoned(span)
            }
            ast::ExprKind::Coalesce { value, fallback } => {
                self.optional_fallback(value, super::variants::Fallback::Value(fallback), expected, span)
            }
            ast::ExprKind::Literal(literal) => self.literal(literal, span),
            ast::ExprKind::Regex(literal) => self.regex_value(literal),
            ast::ExprKind::RegexMatch { .. } => self.regex_match(expr).0,
            ast::ExprKind::Name(name) => self.read_name(name),
            ast::ExprKind::SelfValue => self.self_expr(span),
            // #1570: the impossible source name is installed by functional_body.
            ast::ExprKind::Element => {
                if self.local("$").is_some() {
                    if let Some(uses) = self.element_uses.last_mut() { *uses += 1; }
                    self.read_name(&ast::Name { text: "$".into(), span })
                } else {
                    self.error(span, "Unbound `$`; use it in a collection filter or map expression, or write an explicit block with a named binding");
                    Self::poisoned(span)
                }
            }
            ast::ExprKind::Grouping(inner) => self.expr(inner, want, expected),
            ast::ExprKind::Unary { op, operand, .. } => self.unary(*op, operand, span),
            ast::ExprKind::Binary {
                op: op @ (ast::BinaryOp::And | ast::BinaryOp::Or),
                left,
                right,
                ..
            } => self.logical(*op, left, right, span),
            // #1536: an ungrouped comparison on the left of a comparison is a chain.
            ast::ExprKind::Binary { op, left, .. }
                if op.ascends().is_some()
                    && matches!(&left.kind, ast::ExprKind::Binary { op, .. } if op.ascends().is_some()) =>
            {
                let mut links = Vec::new();
                let mut first = expr;
                while let ast::ExprKind::Binary { op, op_span, left, right } = &first.kind
                    && op.ascends().is_some()
                {
                    links.push(Link { op: *op, op_span: *op_span, right });
                    first = left;
                }
                links.reverse();
                self.comparison_chain(first.clone(), &links, span)
            }
            ast::ExprKind::Binary {
                op, left, right, ..
            } => {
                let equality = matches!(op, ast::BinaryOp::Equal | ast::BinaryOp::NotEqual);
                // #1457: a constructor of a generic variant written without type
                // arguments on the left takes its type from the right operand, as
                // the right one does from the left. Only the checking order changes:
                // the operands still run left to right.
                let (lhs, rhs) = if equality
                    && self.generic_constructor(left)
                    && !self.generic_constructor(right)
                {
                    let rhs = self.value(right, Expected::Free);
                    let expected = matches!(rhs.ty, Some(Ty::Variant(..))).then(|| Self::ty_of(&rhs).taken());
                    (self.value(left, Expected::required(expected.as_ref())), rhs)
                } else {
                    let lhs = self.value(left, Expected::Free);
                    if Self::operator_operand(*op, &lhs) {
                        return self.operator_call(*op, lhs, right, span);
                    }
                    let rhs = self.binary_rhs(&lhs, right);
                    (lhs, rhs)
                };
                let selected = if equality {
                    [self.explicit_variant_case(left, &lhs), self.explicit_variant_case(right, &rhs)]
                } else {
                    [None; 2]
                };
                self.binary_values_selected(*op, lhs, rhs, span, selected)
            }
            ast::ExprKind::If {
                condition,
                then_block,
                else_block,
            } => self.if_parts(
                condition,
                then_block,
                Some(ElsePart::Block(else_block)),
                want,
                expected,
                span,
            ),
            ast::ExprKind::Loop { body } => self.loop_expr(body, want, expected, span),
            ast::ExprKind::Panic { value } => {
                let message = self.panic_message(value);
                Self::diverged(ExprKind::Panic(Box::new(message)), span)
            }
            ast::ExprKind::Call { callee, args, .. } if crate::syntax::is_interpolation(callee) => {
                self.interpolation(args, span)
            }
            ast::ExprKind::Call { callee, args, key } => {
                if let Some(key) = key { self.keyed_call(callee, key, args, span) }
                else { self.call(callee, args, span, expected) }
            },
            ast::ExprKind::Get { object, name } => self.get(object, name, span, expected),
            ast::ExprKind::Try(body) => self.try_body(body, want, expected, span),
            ast::ExprKind::TryMark { force, value } => {
                self.try_mark(*force, value, want, expected, span)
            }
            ast::ExprKind::Match(body) => self.match_body(body, want, expected, span),
            ast::ExprKind::Array { elements } => self.array_literal(elements, expected, span),
            ast::ExprKind::WordList(words) => self.word_list(words, span),
            // #1607: only a pattern position gives `.name` its enum (variants.rs `implied_case`).
            ast::ExprKind::ImpliedCase(name) => {
                self.error(
                    span,
                    format!("A case written `.{}` stands only as a match pattern over an enum; here write the enum: `Type.{}`", name.text, name.text),
                );
                Self::poisoned(span)
            }
            ast::ExprKind::Map { entries } => self.map_literal(entries, expected, span),
            ast::ExprKind::Range {
                inclusive,
                start,
                end,
                ..
            } => {
                let (start, end) = self.range_bounds(start, end);
                Self::typed(
                    ExprKind::Range {
                        start: Box::new(start),
                        end: Box::new(end),
                        inclusive: *inclusive,
                    },
                    Ty::Range,
                    span,
                )
            }
            ast::ExprKind::Reduce { collection, op, op_span } => {
                self.postfix_reduce(collection, *op, *op_span, span)
            }
            ast::ExprKind::LastIndex => self.last_index(span), // #1599
            ast::ExprKind::ArraySelection { object, selectors, fallback } => self.array_selection(object, selectors, fallback.as_deref(), span),
            ast::ExprKind::Index {
                object,
                index,
                fallback,
            } => self.index(object, index, fallback.as_deref().map(super::variants::Fallback::Value), expected, span),
            ast::ExprKind::Functional {
                operation,
                receiver,
                args,
                bindings,
                body,
                ..
            } => self.functional(*operation, receiver, args, bindings, body, expected, span),
            ast::ExprKind::ArrayCast { target, args, .. } => self.array_cast(target, args, span),
            ast::ExprKind::Unpack { .. } => {
                self.error(
                    span,
                    "Unpack is allowed only as a let value, a field value, a for source, a variadic argument, an element of an array literal or an array cast operand",
                );
                Self::poisoned(span)
            }
            ast::ExprKind::Await { value } => self.await_expr(value, want, span),
            ast::ExprKind::Spawn { call } => self.spawn(call, span),
            ast::ExprKind::AnonymousAction {
                is_async,
                params,
                result,
                body,
            } => self.closure(*is_async, params, result, body, span),
            ast::ExprKind::StreamWrite { sink, source, .. } => {
                self.stream_write(sink, source, span)
            }
            ast::ExprKind::Select { object, name } => self.select(object, name, span),
            ast::ExprKind::OwnerField { owner, name } => self.owner_field(owner, name, span),
        }
    }

    // ----- литералы и имена -----

    fn literal(&mut self, literal: &ast::Literal, span: Span) -> Expr {
        let (constant, ty) = match literal {
            ast::Literal::Int(int) => match int_value(int) {
                Some(value) => (Constant::Int(value.to_string().to_string()), Ty::Int),
                None => {
                    self.error(span, "Integer literal cannot be represented exactly");
                    return Self::poisoned(span);
                }
            },
            ast::Literal::Float(float) => match float_value(float) {
                // A literal that is not zero but rounds to it lost its value (#57).
                Some(value) if value == 0.0 && float.nonzero() => {
                    self.error(span, "Float literal is too small: it would round to 0.0");
                    return Self::poisoned(span);
                }
                Some(value) => (Constant::Float(value.to_bits()), Ty::Float),
                None => {
                    self.error(span, "Float value must contain a finite number");
                    return Self::poisoned(span);
                }
            },
            ast::Literal::String(text) => (Constant::Str(text.value.clone()), Ty::Str),
            ast::Literal::Char(ch) => (Constant::Char(*ch), Ty::Char),
            ast::Literal::Bool(value) => (Constant::Bool(*value), Ty::Bool),
        };
        Self::typed(ExprKind::Constant(constant), ty, span)
    }

    /// Чтение имени: локальная привязка, затем поле `self` (в actions).
    fn read_name(&mut self, name: &ast::Name) -> Expr {
        if let Some((ty, value)) = self.constant_binding(&name.text) {
            return Self::typed(value.expression(), ty, name.span);
        }
        if let Some(local) = self.local(&name.text) {
            if self.locals[local.0].variadic {
                self.error(
                    name.span,
                    format!(
                        "Variadic parameter \"{0}\" must be unpacked with \"{0}...\"",
                        name.text
                    ),
                );
                return Self::poisoned(name.span);
            }
            let ty = self.locals[local.0].ty.clone();
            return Self::typed(ExprKind::Local(local), ty, name.span);
        }
        if self.kind == Kind::CapField && self.cap_external && self.own_field(&name.text).is_some()
        {
            let owner = self
                .object
                .map(|object| self.reg.objects[object.0].name.clone())
                .unwrap_or_default();
            self.error(
                name.span,
                format!("External view owner fields require {owner}:: qualification"),
            );
            return Self::poisoned(name.span);
        }
        if (matches!(
            self.kind,
            Kind::Method | Kind::Successor | Kind::Destroy | Kind::CapField
        ) || (self.kind == Kind::Closure && self.self_ty.is_some()))
            && let Some(field) = self.own_field(&name.text) {
                let ty = self.field_type(field);
                return Self::typed(ExprKind::Field(field), ty, name.span);
            }
        if let Some(id) = self.reg.find_const(self.module, &name.text) {
            return self.const_value(id, name.span);
        }
        if name.text == "test" {
            return Self::typed(ExprKind::TestCapability, Ty::Test, name.span);
        }
        // Выходы из цикла в других языках здесь читаются как имена (#256).
        let hint = match name.text.as_str() {
            "break" => "; Okkama leaves a loop with `last`",
            "continue" => "; Okkama starts the next iteration with `next`",
            _ => "",
        };
        if let Some(message) = self.group_out_of_sight(&name.text) {
            self.error(name.span, message);
            return Self::poisoned(name.span);
        }
        self.error(name.span, format!("Undefined variable \"{}\"{hint}", name.text));
        Self::poisoned(name.span)
    }

    fn self_expr(&mut self, span: Span) -> Expr {
        match self.kind {
            Kind::Method | Kind::Successor | Kind::Destroy => {
                let ty = self.self_ty.clone().expect("actions have a receiver");
                Self::typed(ExprKind::SelfValue, ty, span)
            }
            Kind::Closure if self.self_ty.is_some() => {
                let ty = self.self_ty.clone().expect("checked");
                Self::typed(ExprKind::SelfValue, ty, span)
            }
            // Незавершённый receiver можно передать дальше; вызывать его
            // действия нельзя (§11.4).
            Kind::Ctor => {
                let ty = self.self_ty.clone().expect("constructors have a receiver");
                Self::typed(ExprKind::SelfValue, ty, span)
            }
            Kind::CapField => {
                self.error(span, "self is not available inside a view field");
                Self::poisoned(span)
            }
            _ => {
                self.error(span, "`self` is available only inside object actions");
                Self::poisoned(span)
            }
        }
    }

    // ----- операторы -----

    fn unary(&mut self, op: ast::UnaryOp, operand: &ast::Expr, span: Span) -> Expr {
        // `-2.5` и `-7` — константы (сохраняют `-0.0`, точный минимум int).
        if op == ast::UnaryOp::Negate {
            match &operand.kind {
                ast::ExprKind::Literal(ast::Literal::Float(float)) => {
                    return match float_value(float) {
                        Some(value) if value == 0.0 && float.nonzero() => {
                            self.error(operand.span, "Float literal is too small: it would round to 0.0");
                            Self::poisoned(span)
                        }
                        Some(value) => Self::typed(
                            ExprKind::Constant(Constant::Float((-value).to_bits())),
                            Ty::Float,
                            span,
                        ),
                        None => {
                            self.error(operand.span, "Float value must contain a finite number");
                            Self::poisoned(span)
                        }
                    };
                }
                ast::ExprKind::Literal(ast::Literal::Int(int)) => {
                    return match int_value(int) {
                        Some(value) => Self::typed(
                            ExprKind::Constant(Constant::Int(
                                value.negated().to_string().to_string(),
                            )),
                            Ty::Int,
                            span,
                        ),
                        None => {
                            self.error(
                                operand.span,
                                "Integer literal cannot be represented exactly",
                            );
                            Self::poisoned(span)
                        }
                    };
                }
                _ => {}
            }
        }
        if op == ast::UnaryOp::Not && self.negated_text(operand, span) {
            return Self::poisoned(span);
        }
        let value = self.value(operand, Expected::Free);
        if value.diverges {
            return value;
        }
        let ty = Self::ty_of(&value).taken();
        if ty.is_error() {
            return Self::poisoned(span);
        }
        if op == ast::UnaryOp::Negate && matches!(ty, Ty::Object(..) | Ty::Role(..) | Ty::Param(_)) {
            return self.negation_call(value, span);
        }
        let (unary, result) = match (op, &ty) {
            (ast::UnaryOp::Not, Ty::Bool) => (UnaryOp::Not, Ty::Bool),
            (ast::UnaryOp::Negate, Ty::Int) => (UnaryOp::Negate(NumericKind::Int), Ty::Int),
            (ast::UnaryOp::Negate, Ty::Float) => (UnaryOp::Negate(NumericKind::Float), Ty::Float),
            (ast::UnaryOp::Negate, Ty::Rat) => (UnaryOp::Negate(NumericKind::Rat), Ty::Rat),
            // Арифметика над `byte` даёт `int` (§8.3).
            (ast::UnaryOp::Negate, Ty::Byte) => (UnaryOp::Negate(NumericKind::Byte), Ty::Int),
            (ast::UnaryOp::BitNot, Ty::Int) => (UnaryOp::BitNot { byte: false }, Ty::Int),
            (ast::UnaryOp::BitNot, Ty::Byte) => (UnaryOp::BitNot { byte: true }, Ty::Byte),
            (op, ty) => {
                let message = format!(
                    "Operator {} cannot be applied to {}",
                    op.symbol(),
                    self.type_name(ty)
                );
                self.error(span, message);
                return Self::poisoned(span);
            }
        };
        Self::typed(
            ExprKind::Unary {
                op: unary,
                operand: Box::new(value),
            },
            result,
            span,
        )
    }

    fn logical(
        &mut self,
        op: ast::BinaryOp,
        left: &ast::Expr,
        right: &ast::Expr,
        span: Span,
    ) -> Expr {
        if op == ast::BinaryOp::And {
            return self.conjunction(left, right, span).0;
        }
        // The groups of a match under `||` are certain nowhere (#1546).
        let (lhs, _) = self.condition(left, "Operand of ||");
        let (rhs, _) = self.condition(right, "Operand of ||");
        let diverges = lhs.diverges;
        let mut expr = Self::typed(
            ExprKind::Logical {
                and: false,
                left: Box::new(lhs),
                right: Box::new(rhs),
            },
            Ty::Bool,
            span,
        );
        expr.diverges = diverges;
        expr
    }

    /// #1536: `a < b < c` is `a < b && b < c` with `b` evaluated once. An operand that two comparisons read is a local
    /// of the chain unless it is a name or a literal; the operand before it is then a local too, to keep the order.
    fn comparison_chain(&mut self, mut left: ast::Expr, links: &[Link], span: Span) -> Expr {
        let compare = |link: &Link, left: ast::Expr, right: ast::Expr| ast::Expr {
            span: left.span.to(right.span),
            kind: ast::ExprKind::Binary {
                op: link.op,
                op_span: link.op_span,
                left: Box::new(left),
                right: Box::new(right),
            },
        };
        let (link, rest) = links.split_first().expect("a chain has a comparison");
        let mut right = link.right.clone();
        if rest.is_empty() {
            return self.value(&compare(link, left, right), Expected::Free);
        }
        let mut stmts = Vec::new();
        let bound = !repeatable(&right);
        if bound {
            self.push_scope();
            for operand in [&mut left, &mut right] {
                if repeatable(operand) {
                    continue;
                }
                let value = self.value(operand, Expected::Free);
                let name = ast::Name { text: format!("$chain{}", self.locals.len()), span: operand.span };
                let local = self.declare(&name, Self::ty_of(&value), false);
                stmts.push(Stmt { kind: StmtKind::Let { local, value, once: false }, span: operand.span });
                *operand = ast::Expr { span: operand.span, kind: ast::ExprKind::Name(name) };
            }
        }
        let first = self.value(&compare(link, left, right.clone()), Expected::Free);
        // One report for an operand: the next comparison would repeat it.
        let result = if first.diverges || Self::ty_of(&first).taken().is_error() {
            first
        } else {
            let next = self.comparison_chain(right, rest, span);
            let kind = ExprKind::Logical { and: true, left: Box::new(first), right: Box::new(next) };
            Self::typed(kind, Ty::Bool, span)
        };
        if !bound {
            return result;
        }
        self.pop_scope();
        let ty = Self::ty_of(&result);
        stmts.push(Stmt { kind: StmtKind::Expr(result), span });
        Self::typed(ExprKind::Block(crate::analysis::thir::Block { stmts, span }), ty, span)
    }

    fn binary_rhs(&mut self, lhs: &Expr, right: &ast::Expr) -> Expr {
        if matches!(lhs.ty, Some(Ty::Variant(..))) {
            let ty = Self::ty_of(lhs).taken();
            self.value(right, Expected::Required(&ty))
        } else {
            self.value(right, Expected::Free)
        }
    }

    pub(super) fn compound_value(&mut self, op: ast::BinaryOp, lhs: Expr, right: &ast::Expr) -> Expr {
        let span = lhs.span.to(right.span);
        if Self::operator_operand(op, &lhs) {
            return self.operator_call(op, lhs, right, span);
        }
        let rhs = self.binary_rhs(&lhs, right);
        self.binary_values(op, lhs, rhs, span)
    }

    /// Бинарный оператор над проверенными операндами. Разные числовые
    /// категории без явного каста не смешиваются (R02, D-046).
    pub(super) fn binary_values(
        &mut self,
        op: ast::BinaryOp,
        lhs: Expr,
        rhs: Expr,
        span: Span,
    ) -> Expr {
        self.binary_values_selected(op, lhs, rhs, span, [None; 2])
    }

    /// Only the binary AST boundary supplies explicit constructor cases.
    fn binary_values_selected(
        &mut self,
        op: ast::BinaryOp,
        lhs: Expr,
        rhs: Expr,
        span: Span,
        selected: [Option<usize>; 2],
    ) -> Expr {
        use ast::BinaryOp as B;
        if lhs.diverges || rhs.diverges {
            // The operands run from left to right up to the one that does not return (#1531); the operator itself never
            // runs, so any operator of two plain operands stands for it.
            let op = BinaryOp::Compare(CompareKind::Int, CompareOp::Eq);
            return Self::diverged(ExprKind::Binary { op, left: Box::new(lhs), right: Box::new(rhs) }, span);
        }
        // `[]`/`[:]` в сравнении получают тип типизированной коллекции другой
        // стороны, как ветви `join`.
        let (lhs, rhs) = if matches!(op, B::Equal | B::NotEqual) {
            self.retag_operands(lhs, rhs)
        } else {
            (lhs, rhs)
        };
        let (left, right) = (Self::ty_of(&lhs).taken(), Self::ty_of(&rhs).taken());
        if left.is_error() || right.is_error() {
            return Self::poisoned(span);
        }
        if matches!(op, B::Equal | B::NotEqual) && self.regex_compared((lhs.span, &left), (rhs.span, &right), op == B::Equal, span) {
            return Self::poisoned(span);
        }
        if left == right && matches!(op, B::Equal | B::NotEqual) {
            // DEC-04: a payload-free constructor on either side makes this
            // tag-only. Otherwise each explicit constructor owes its own fields.
            let selected = if let Ty::Variant(id, _) = &left {
                selected.into_iter().flatten()
                    .find(|case| self.reg.enums[id.0].payloads[*case].is_empty())
                    .map_or(selected, |case| [Some(case), None])
            } else {
                selected
            };
            let comparison = if selected.iter().any(Option::is_some) {
                selected.into_iter().flatten().try_for_each(|case| self.comparable_case(&left, case, span))
            } else {
                self.comparable_at(&left, span)
            };
            if let Err(refusal) = comparison {
                self.error(span, self.comparison_error(&left, &refusal));
                return Self::poisoned(span);
            }
            // On equal tags either selected case is sufficient; unequal tags
            // short-circuit before any payload read. Both were checked above.
            let selected = selected[0].or(selected[1]);
            if let Ty::Variant(id, types) = &left
                && (selected.is_some() || !self.reg.enums[id.0].recursive)
            {
                return self.variant_compare(lhs, rhs, *id, types.clone(), op == B::NotEqual, span, selected);
            }
        }
        let arith = match op {
            B::Add => Some(ArithOp::Add),
            B::Subtract => Some(ArithOp::Sub),
            B::Multiply => Some(ArithOp::Mul),
            B::Divide => Some(ArithOp::Div),
            B::Remainder => Some(ArithOp::Mod),
            _ => None,
        };
        let bits = match op {
            B::BitAnd => Some(BitOp::And),
            B::BitOr => Some(BitOp::Or),
            B::BitXor => Some(BitOp::Xor),
            B::ShiftLeft => Some(BitOp::Shl),
            B::ShiftRight => Some(BitOp::Shr),
            B::ShiftRightUnsigned => Some(BitOp::Ushr),
            _ => None,
        };
        let compare = match op {
            B::Equal => Some(CompareOp::Eq),
            B::NotEqual => Some(CompareOp::Ne),
            B::Less => Some(CompareOp::Lt),
            B::LessEqual => Some(CompareOp::Le),
            B::Greater => Some(CompareOp::Gt),
            B::GreaterEqual => Some(CompareOp::Ge),
            _ => None,
        };
        let numeric = |ty: &Ty| match ty {
            Ty::Int => Some(NumericKind::Int),
            Ty::Byte => Some(NumericKind::Byte),
            Ty::Float => Some(NumericKind::Float),
            Ty::Rat => Some(NumericKind::Rat),
            _ => None,
        };
        let result: Result<(BinaryOp, Ty), String> = if let Some(arith) = arith {
            match (numeric(&left), numeric(&right), &left, &right) {
                (Some(kind), Some(other), ..) if kind == other => {
                    let ty = match (kind, arith) {
                        (NumericKind::Int | NumericKind::Byte, ArithOp::Div) => Ty::Rat,
                        (NumericKind::Byte, _) => Ty::Int,
                        (NumericKind::Int, _) => Ty::Int,
                        (NumericKind::Float, _) => Ty::Float,
                        (NumericKind::Rat, _) => Ty::Rat,
                    };
                    Ok((BinaryOp::Arith(kind, arith), ty))
                }
                (_, _, Ty::Str, Ty::Str) if arith == ArithOp::Add => {
                    Ok((BinaryOp::Concat, Ty::Str))
                }
                // Массивы и словари: `+` склеивает, `-` вычитает; оба операнда
                // одного типа (пустой литерал `[]`/`[:]` принимает тип другого).
                (_, _, Ty::Array(_), Ty::Array(_)) | (_, _, Ty::Map(..), Ty::Map(..))
                    if matches!(arith, ArithOp::Add | ArithOp::Sub) =>
                {
                    self.collection_operator(op, arith, &left, &right, span)
                }
                (_, _, Ty::Str, _) | (_, _, _, Ty::Str) if arith == ArithOp::Add => {
                    let place = if left == Ty::Str { rhs.span } else { lhs.span };
                    if self.match_in_sum(place, self.operator_error(op, &left, &right)) {
                        return Self::poisoned(span);
                    }
                    Err(self.operator_error(op, &left, &right))
                }
                _ => Err(self.operator_error(op, &left, &right)),
            }
        } else if let Some(bits) = bits {
            let shift = matches!(bits, BitOp::Shl | BitOp::Shr | BitOp::Ushr);
            match (&left, &right) {
                (Ty::Int, Ty::Int) => Ok((
                    BinaryOp::Bits {
                        byte: false,
                        op: bits,
                    },
                    Ty::Int,
                )),
                (Ty::Byte, Ty::Byte) if !shift => Ok((
                    BinaryOp::Bits {
                        byte: true,
                        op: bits,
                    },
                    Ty::Byte,
                )),
                (Ty::Byte, Ty::Int) if shift => Ok((
                    BinaryOp::Bits {
                        byte: true,
                        op: bits,
                    },
                    Ty::Byte,
                )),
                (Ty::Int | Ty::Byte, Ty::Byte) | (Ty::Byte, Ty::Int) if shift => {
                    Err("Shift count must have type int".to_string())
                }
                (Ty::Int | Ty::Byte, Ty::Int | Ty::Byte) => {
                    Err("Bitwise operands must have the same int or byte category".to_string())
                }
                _ => Err(self.operator_error(op, &left, &right)),
            }
        } else {
            let compare = compare.expect("binary operators are arithmetic, bitwise or comparisons");
            let kind = if left == right { equality_kind(&left) } else { None };
            match kind {
                Some(kind) if compare.is_equality() => {
                    Ok((BinaryOp::Compare(kind, compare), Ty::Bool))
                }
                Some(
                    kind @ (CompareKind::Int
                    | CompareKind::Byte
                    | CompareKind::Float
                    | CompareKind::Rat),
                ) => Ok((BinaryOp::Compare(kind, compare), Ty::Bool)),
                _ if compare.is_equality() => Err(format!(
                    "Cannot compare {} and {}",
                    self.type_name(&left),
                    self.type_name(&right)
                )),
                _ => Err(self.operator_error(op, &left, &right)),
            }
        };
        match result {
            Ok((op, ty)) => Self::typed(
                ExprKind::Binary {
                    op,
                    left: Box::new(Self::consume(lhs)),
                    right: Box::new(Self::consume(rhs)),
                },
                ty,
                span,
            ),
            Err(message) => {
                self.error(span, message);
                Self::poisoned(span)
            }
        }
    }

    /// Whether `op` with this left operand goes through an operator role (#215):
    /// arithmetic or ordering with an object, a role or a type parameter.
    fn operator_operand(op: ast::BinaryOp, lhs: &Expr) -> bool {
        use ast::BinaryOp as B;
        matches!(
            op,
            B::Add | B::Subtract | B::Multiply | B::Divide | B::Remainder | B::Less | B::LessEqual | B::Greater | B::GreaterEqual
        ) && !lhs.diverges
            && matches!(Self::ty_of(lhs).taken(), Ty::Object(..) | Ty::Role(..) | Ty::Param(_))
    }

    /// The instances of `role` that `ty` declares, as role arguments: an
    /// object's `does`, a role reference of that role, or a type parameter
    /// bounded by it.
    pub(super) fn declared_roles(&self, ty: &Ty, role: RoleId) -> Vec<Vec<Ty>> {
        match ty {
            Ty::Object(object, type_args) => {
                let info = &self.reg.objects[object.0];
                let env: Vec<(ParamId, Ty)> = info.params.iter().copied().zip(type_args.iter().cloned()).collect();
                info.does
                    .iter()
                    .filter(|(found, _)| *found == role)
                    .map(|(_, args)| args.iter().map(|arg| arg.subst(&env)).collect())
                    .collect()
            }
            Ty::Role(found, args) if *found == role => vec![args.clone()],
            Ty::Param(param) => match &self.reg.params[param.0].bound {
                Some(Ty::Role(found, args)) if *found == role => vec![args.clone()],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    /// The action call an operator stands for, on an already checked left
    /// operand; `None` for the role name when the type has no such action.
    pub(super) fn role_action(&mut self, target: Expr, action: &str, args: &[ast::Argument], span: Span) -> Expr {
        let name = ast::Name { text: action.to_string(), span };
        match Self::ty_of(&target).taken() {
            Ty::Object(object, type_args) => self.object_method(target, object, type_args, &name, args, false, span),
            Ty::Role(role, role_args) => self.role_method(target, role, role_args, &name, args, span),
            Ty::Param(param) => match self.reg.params[param.0].bound.clone() {
                Some(Ty::Role(role, role_args)) => self.role_method(target, role, role_args, &name, args, span),
                _ => Self::poisoned(span),
            },
            _ => Self::poisoned(span),
        }
    }

    /// `a op b` through the operator role of `a` (#215): `a.plus(b)`, …;
    /// `<`, `<=`, `>`, `>=` compare `a.order(b)` with an `Order` case. The
    /// right operand is checked by the action's own overload selection, and
    /// the chosen overload must be one the declared role instances name.
    fn operator_call(&mut self, op: ast::BinaryOp, lhs: Expr, right: &ast::Expr, span: Span) -> Expr {
        use ast::BinaryOp as B;
        let operators = self.reg.standard.operators;
        let (role, action, role_name) = match op {
            B::Add => (operators.adding, "plus", "Adding"),
            B::Subtract => (operators.subtracting, "minus", "Subtracting"),
            B::Multiply => (operators.multiplying, "times", "Multiplying"),
            B::Divide => (operators.dividing, "divided", "Dividing"),
            B::Remainder => (operators.remaindering, "remainder", "Remaindering"),
            _ => (self.reg.standard.comparing, "order", "Comparing"),
        };
        let left = Self::ty_of(&lhs).taken();
        let instances = role.map(|role| self.declared_roles(&left, role)).unwrap_or_default();
        if instances.is_empty() {
            let rhs = self.value(right, Expected::Free);
            let right_ty = Self::ty_of(&rhs).taken();
            if !right_ty.is_error() {
                let message = format!(
                    "Operator {} cannot be applied to {} and {}: {} does not do {}",
                    op.symbol(),
                    self.type_name(&left),
                    self.type_name(&right_ty),
                    self.type_name(&left),
                    role_name
                );
                self.error(span, message);
            }
            return Self::poisoned(span);
        }
        let args = [ast::Argument { name: None, value: right.clone(), span: right.span, shorthand: false }];
        let call = self.role_action(lhs, action, &args, span);
        let (operand, result) = match &call.kind {
            ExprKind::Call { args, .. } if !call.diverges => (
                args.first().map(|arg| Self::ty_of(arg).taken()),
                Self::ty_of(&call).taken(),
            ),
            _ => return call,
        };
        // #1477 (#215: "an exactly matching right operand type and no implicit
        // conversion"): the right operand is not wrapped into a role, narrowed
        // to another role or boxed into `any` to reach the declared type.
        if let ExprKind::Call { args, .. } = &call.kind
            && let Some(Expr { kind: ExprKind::Coerce { coercion, value }, .. }) = args.first()
            && matches!(coercion, Coercion::RoleWrap | Coercion::RoleNarrow { .. } | Coercion::Box)
        {
            let message = format!(
                "Operator {} on {} takes a right operand of exactly {}, got {}: an operand is not converted implicitly",
                op.symbol(),
                self.type_name(&left),
                operand.as_ref().map_or_else(String::new, |ty| self.type_name(ty)),
                self.type_name(&Self::ty_of(value).taken()),
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        let comparison = !matches!(op, B::Add | B::Subtract | B::Multiply | B::Divide | B::Remainder);
        let declared = instances.iter().any(|args| {
            operand.as_ref() == args.first() && (comparison || Some(&result) == args.get(1))
        });
        if !declared {
            let message = format!(
                "Operator {} on {} calls {}({}), which is not one of the {} roles {} declares",
                op.symbol(),
                self.type_name(&left),
                action,
                operand.as_ref().map_or_else(String::new, |ty| self.type_name(ty)),
                role_name,
                self.type_name(&left)
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        // #1336: the operator goes through its standard role, a comparison through `Order` as well.
        if let Some(role) = role {
            self.rely(&Ty::Role(role, Vec::new()));
        }
        if !comparison {
            return call;
        }
        let Some(order) = self.reg.standard.order else {
            return Self::poisoned(span);
        };
        self.rely(&Ty::Enum(order));
        let (case_name, negated) = match op {
            B::Less => ("less", false),
            B::LessEqual => ("greater", true),
            B::Greater => ("greater", false),
            _ => ("less", true),
        };
        let Some(case) = self.reg.enums[order.0].cases.iter().position(|case| case == case_name) else {
            return Self::poisoned(span);
        };
        let constant = Self::typed(ExprKind::EnumCase { ty: order, case }, Ty::Enum(order), span);
        self.binary_values(if negated { B::NotEqual } else { B::Equal }, call, constant, span)
    }

    /// `-a` through `Negating<R>` (#215).
    fn negation_call(&mut self, value: Expr, span: Span) -> Expr {
        let ty = Self::ty_of(&value).taken();
        let instances = self
            .reg
            .standard
            .operators
            .negating
            .map(|role| self.declared_roles(&ty, role))
            .unwrap_or_default();
        if instances.is_empty() {
            let message = format!(
                "Operator - cannot be applied to {}: {} does not do Negating",
                self.type_name(&ty),
                self.type_name(&ty)
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        let call = self.role_action(value, "negated", &[], span);
        if call.diverges || !matches!(call.kind, ExprKind::Call { .. }) {
            return call;
        }
        let result = Self::ty_of(&call).taken();
        if !instances.iter().any(|args| args.first() == Some(&result)) {
            let message = format!(
                "Operator - on {} gives {}, which is not the result its Negating role declares",
                self.type_name(&ty),
                self.type_name(&result)
            );
            self.error(span, message);
            return Self::poisoned(span);
        }
        if let Some(role) = self.reg.standard.operators.negating {
            self.rely(&Ty::Role(role, Vec::new()));
        }
        call
    }

    /// `+`/`-` над массивами и словарями: тип результата — общий тип операндов.
    fn collection_operator(&mut self, op: ast::BinaryOp, arith: ArithOp, left: &Ty, right: &Ty, span: Span) -> Result<(BinaryOp, Ty), String> {
        let ty = if left.is_untagged() {
            right.clone()
        } else if right.is_untagged() || left == right {
            left.clone()
        } else {
            return Err(format!(
                "Operator {} needs two collections of the same type, got {} and {}",
                op.symbol(),
                self.type_name(left),
                self.type_name(right)
            ));
        };
        let array = matches!(ty, Ty::Array(_));
        if arith == ArithOp::Sub && let Ty::Array(element) = &ty {
            self.comparable_at(element, span).map_err(|refusal| self.comparison_error(element, &refusal))?;
        }
        let kind = match (array, arith) {
            (true, ArithOp::Add) => BinaryOp::ArrayConcat,
            (true, _) => BinaryOp::ArrayDifference,
            (false, ArithOp::Add) => BinaryOp::MapMerge,
            (false, _) => BinaryOp::MapDifference,
        };
        Ok((kind, ty))
    }

    fn operator_error(&self, op: ast::BinaryOp, left: &Ty, right: &Ty) -> String {
        format!(
            "Operator {} cannot be applied to {} and {}",
            op.symbol(),
            self.type_name(left),
            self.type_name(right)
        )
    }

    // ----- условия и циклы -----

    pub(super) fn if_parts(
        &mut self,
        condition: &ast::Expr,
        then_block: &ast::Block,
        else_part: Option<ElsePart<'_>>,
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let label = if self.for_guard == Some(condition.span) { "For guard" } else { "If condition" };
        let (check, bound) = self.condition(condition, label);
        self.push_scope();
        self.bind_groups(bound);
        let then_value = self.block(then_block, want, expected);
        self.pop_scope();
        let else_value = else_part.map(|part| self.else_part(part, want, expected));
        // Литеральное условие: исполняемая ветвь известна, другая только проверяется.
        let (ty, diverges) = if check.diverges {
            (Some(Ty::Never), true)
        } else {
            match literal_condition(condition) {
                Some(true) => Self::selected(&then_value, else_value.as_ref()),
                Some(false) => match &else_value {
                    Some(value) => Self::selected(value, Some(&then_value)),
                    None => (None, false),
                },
                None => {
                    let absent = Self::unit(ExprKind::Unreachable, span);
                    let other = else_value.as_ref().unwrap_or(&absent);
                    self.join(&[&then_value, other], want, span)
                }
            }
        };
        let then_block = self.block_of(then_value);
        let else_block = else_value.map(|value| self.block_of(value));
        Expr {
            kind: ExprKind::If {
                condition: Box::new(check),
                then_block,
                else_block,
            },
            ty,
            diverges,
            span,
        }
    }

    /// The flow of an `if` whose literal condition selects `chosen`: when it
    /// diverges, the other branch still gives the type (#307), so an
    /// enclosing `try?` recovering from a `throw` there keeps its `Maybe<T>`.
    fn selected(chosen: &Expr, other: Option<&Expr>) -> (Option<Ty>, bool) {
        let ty = match other {
            Some(other) if chosen.diverges && !other.diverges && other.ty.is_some() => other.ty.clone(),
            _ => chosen.ty.clone(),
        };
        (ty, chosen.diverges)
    }

    fn loop_expr(
        &mut self,
        body: &ast::Block,
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        self.loops.push(LoopCtx {
            functional: false,
            want,
            exits: Vec::new(),
            plain_exit: false,
            bare_last_ok: false,
            expected: expected.cloned(),
            deferred: self.deferred,
        });
        // Значение последнего оператора тела `loop` отбрасывается.
        let checked = self.block(body, false, Expected::Free);
        let frame = self.loops.pop().expect("loop frame pushed above");
        let block = self.block_of(checked);
        if frame.exits.is_empty() && !frame.plain_exit {
            return Self::diverged(ExprKind::Loop(block), span);
        }
        let ty = if want && !frame.exits.is_empty() && !frame.plain_exit {
            // The `last` values meet like branch values (#994): an untagged
            // `[]`/`[:]` takes the type of a tagged one at any depth (#297),
            // and lowering retags it when it joins the exits.
            if frame.exits.iter().any(Ty::is_error) {
                Some(Ty::Error)
            } else if let Some(joined) = Ty::unify_all(&frame.exits) {
                Some(joined)
            } else {
                let (joined, other) = conflict(&frame.exits);
                let message = format!(
                    "Branches produce different types: {} and {}",
                    self.type_name(&joined),
                    self.type_name(&other)
                );
                self.error(span, message);
                Some(Ty::Error)
            }
        } else {
            None
        };
        Expr {
            kind: ExprKind::Loop(block),
            ty,
            diverges: false,
            span,
        }
    }

    // ----- match и try -----

    pub(super) fn match_body(
        &mut self,
        body: &ast::MatchBody,
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let subject = Self::consume(self.value(&body.subject, Expected::Free));
        let subject_ty = Self::ty_of(&subject).taken();
        // #1823: a `Maybe` pattern over `map[key]` is told that this is the value itself.
        let map = match (&subject.kind, &body.subject.kind) {
            (ExprKind::Index { object, fallback: None, .. }, ast::ExprKind::Index { object: written, .. })
                if matches!(Self::ty_of(object).taken(), Ty::Map(..)) => self.reg.source_text(self.module, written.span).map(str::to_string),
            _ => None,
        };
        // #1580: `case m/…/ if guard` is `case _ if subject =~ m/…/ && guard` over the evaluated subject.
        let (bound_subject, subject, regex_subject) = if body.cases.iter().any(|case| Self::regex_case(case).is_some()) {
            match self.regex_case_subject(&body.subject, subject) {
                Some((bound, subject, name)) => (bound, subject, Some(name)),
                None => return Self::poisoned(body.subject.span),
            }
        } else {
            (None, subject, None)
        };
        if let Ty::Variant(id, args) = &subject_ty {
            return self.variant_match(body, subject, *id, args.clone(), want, expected, span);
        }
        // #1601: binding reads share the evaluated subject with structural tests.
        let (array_binding, subject) = if body.cases.iter().flat_map(|c| &c.patterns).any(|p| matches!(p.kind, ast::ExprKind::Array { .. })) {
            let (binding, at) = self.variant_temp(subject);
            (Some(binding), at)
        } else { (None, subject) };
        let mut cases = Vec::new();
        let mut arms: Vec<Expr> = Vec::new();
        // A refused variant pattern (#1438) leaves the coverage unknown: no
        // second error for a value the match may not have.
        let mut refused = false;
        for case in &body.cases {
            self.push_scope();
            let mut patterns = Vec::new();
            let mut poisoned = Vec::new();
            let regex = regex_subject.as_ref().and_then(|name| Self::regex_case(case).map(|literal| (literal, name)));
            if regex.is_some() {
                patterns.push(Pat { span: case.patterns[0].span, ty: subject_ty.clone(), kind: PatKind::Wild });
            }
            for pattern in case.patterns.iter().filter(|_| regex.is_none()) {
                // #1601: a direct bracket is structural regardless of outer name lookup.
                if let ast::ExprKind::Array { elements } = &pattern.kind {
                    if case.patterns.len() > 1 && Self::array_pattern_binds(pattern) {
                        self.error(pattern.span, "Array binding patterns require a separate case arm");
                        self.poison_pattern(pattern, &mut poisoned);
                        patterns.push(Pat { span: pattern.span, ty: subject_ty.clone(), kind: PatKind::Error });
                        refused = true;
                        continue;
                    }
                    patterns.push(self.array_pattern(elements, &subject_ty, subject.clone(), pattern.span, &mut poisoned));
                    continue;
                }
                if array_binding.is_some() && Self::is_wildcard(pattern) {
                    patterns.push(Pat { span: pattern.span, ty: subject_ty.clone(), kind: PatKind::Wild });
                    continue;
                }
                // #1438, #1823: only a value of the enum is taken apart by a variant pattern.
                if self.foreign_variant_pattern(pattern, map.as_deref(), &subject_ty, &mut poisoned) {
                    refused = true;
                    continue;
                }
                // `case _ if cond` (#1242, owner 2026-12-12): a guarded remainder; the guard reads the subject.
                if case.guard.is_some() && case.patterns.len() == 1 && Self::is_wildcard(pattern) {
                    patterns.push(Pat { span: pattern.span, ty: subject_ty.clone(), kind: PatKind::Wild });
                    continue;
                }
                // #1607: `.name` is a case of the subject's enum; a payload-free case takes no bindings.
                let (implied, called) = match &pattern.kind {
                    ast::ExprKind::ImpliedCase(name) => (Some(name), false),
                    ast::ExprKind::Call { callee, .. } => match &callee.kind {
                        ast::ExprKind::ImpliedCase(name) => (Some(name), true),
                        _ => (None, false),
                    },
                    _ => (None, false),
                };
                if let Some(name) = implied {
                    match self.implied_case(name, pattern.span, &subject_ty) {
                        Some((id, case)) if !called => {
                            let value = Self::typed(ExprKind::EnumCase { ty: id, case }, subject_ty.clone(), pattern.span);
                            patterns.push(Pat { span: pattern.span, ty: subject_ty.clone(), kind: PatKind::Value(value) });
                            continue;
                        }
                        Some(_) => self.error(pattern.span, "Wrong number of variant pattern bindings"),
                        None => {}
                    }
                    refused = true;
                    self.poison_pattern(pattern, &mut poisoned);
                    continue;
                }
                // #1603: an interval over an int, a char or a byte compares its constant bounds.
                if let Some(interval) = self.interval_pattern(pattern, &subject_ty) {
                    match interval.kind {
                        PatKind::Error => refused = true,
                        _ => patterns.push(interval),
                    }
                    continue;
                }
                let mut value = self.value(pattern, Expected::Required(&subject_ty));
                // #1603: a constant int, char or byte (`byte(127)`, a named constant) is its value, so coverage
                // sees it beside the intervals.
                if matches!(subject_ty, Ty::Int | Ty::Char | Ty::Byte)
                    && !matches!(value.kind, ExprKind::Constant(_))
                    && Self::ty_of(&value).taken() == subject_ty
                    && let Ok(constant) = super::consts::constant_scalar(self.reg, &value)
                {
                    value = Self::typed(ExprKind::Constant(constant), subject_ty.clone(), value.span);
                }
                // Совпадение — тот же `==`, что и в выражениях.
                let probe =
                    Self::typed(ExprKind::Unreachable, subject_ty.clone(), body.subject.span);
                let _ =
                    self.binary_values(ast::BinaryOp::Equal, probe, value.clone(), pattern.span);
                patterns.push(Pat {
                    span: value.span,
                    ty: subject_ty.clone(),
                    kind: PatKind::Value(value),
                });
            }
            let mut guard = match regex {
                Some((literal, name)) => Some(self.regex_case_guard(literal, &case.patterns[0], name, case.guard.as_ref(), &mut poisoned)),
                None => case.guard.as_ref().map(|condition| self.case_guard(condition, &poisoned)),
            };
            let out = self.block(&case.body, want, expected);
            Self::trim_array_rests(&mut poisoned, &out, &mut guard);
            arms.push(out.clone());
            let mut body = self.block_of(out);
            poisoned.append(&mut body.stmts);
            body.stmts = poisoned;
            cases.push(MatchArm { pats: patterns, guard, body });
            self.pop_scope();
        }
        // #286, #1241: the variant checker finds the repeated and unreachable
        // patterns and whether the unguarded ones cover every value.
        let covered = if array_binding.is_some() {
            self.structural_coverage(&subject_ty, &cases, body, span)
        } else { self.scalar_coverage(&subject_ty, &cases) };
        let exhaustive = body.else_block.is_none() && covered;
        // #286: an `else` after cases that cover every value can never run.
        if covered && array_binding.is_none() && let Some(block) = &body.else_block {
            self.error(block.span, "Unreachable else: the cases already cover every value");
        }
        let else_value = body
            .else_block
            .as_ref()
            .map(|block| self.block(block, want, expected));
        let absent = Self::unit(ExprKind::Unreachable, span);
        let mut refs: Vec<&Expr> = arms.iter().collect();
        match &else_value {
            Some(value) => refs.push(value),
            None if !exhaustive && !refused => refs.push(&absent),
            None => {}
        }
        let (ty, diverges) = if subject.diverges {
            (Some(Ty::Never), true)
        } else {
            self.join(&refs, want, span)
        };
        let else_block = else_value.map(|value| self.block_of(value));
        let matched = Expr {
            kind: ExprKind::Match(Box::new(Match {
                subject,
                arms: cases,
                else_block,
                exhaustive,
                tree: None,
            })),
            ty,
            diverges,
            span,
        };
        match bound_subject.or(array_binding) {
            Some(bound) => {
                let (ty, diverges) = (matched.ty.clone(), matched.diverges);
                let stmts = vec![bound, Stmt { kind: StmtKind::Expr(matched), span }];
                Expr { kind: ExprKind::Block(crate::analysis::thir::Block { stmts, span }), ty, diverges, span }
            }
            None => matched,
        }
    }

    pub(super) fn enum_named(&self, name: &str) -> Option<crate::analysis::ty::EnumId> {
        match self.reg.find_type(self.module, name) {
            Some(crate::analysis::registry::TypeRef::Enum(id)) => Some(id),
            _ => None,
        }
    }

    /// Тип `catch`: объект, делающий `Error`, error enum или роль `Error`.
    fn catch_type(&mut self, ty: &ast::TypeExpr) -> Option<CatchType> {
        let resolved = self.resolve_type(ty);
        if resolved.is_error() {
            return None;
        }
        let catch = match &resolved {
            Ty::Object(object, args) if self.throwable(&resolved) => {
                Some(CatchType::Object(*object, args.clone()))
            }
            Ty::Role(role, args) if self.throwable(&resolved) => {
                Some(CatchType::Role(*role, args.clone()))
            }
            Ty::Variant(id, _) if self.throwable(&resolved) => Some(CatchType::Variant(*id)),
            _ => None,
        };
        if catch.is_none() {
            let message = format!(
                "Catch type \"{}\" does not satisfy Error; catch an error enum or Error",
                self.type_name(&resolved)
            );
            self.error(ty.span, message);
        }
        catch
    }

    /// Образец catch: вариант error enum (`Enum.case`, `Enum.case(x, _)`) или
    /// тип ошибки; привязки payload — для тела.
    #[allow(clippy::type_complexity)] // alternative and the enum case it binds
    fn catch_pattern(
        &mut self,
        pattern: &ast::Expr,
    ) -> Option<(CatchAlt, Option<(EnumId, usize, Vec<ast::Argument>)>)> {
        let (callee, args) = match &strip_grouping(pattern).kind {
            ast::ExprKind::Call { key: Some(key), .. } => {
                self.error(key.span, "A static key is not allowed in a pattern");
                return None;
            }
            ast::ExprKind::Call { callee, args, .. } => (&**callee, Some(args)),
            _ => (pattern, None),
        };
        if let ast::ExprKind::Get { object, name } = &strip_grouping(callee).kind
            && let Some((id, _)) = self.variant_receiver(object) {
                let decl = self.reg.enums[id.0].clone();
                if !decl.error {
                    self.error(
                        pattern.span,
                        format!("Catch pattern belongs to \"{}\", which is not an error enum", decl.name),
                    );
                    return None;
                }
                let Some(case) = decl.cases.iter().position(|c| *c == name.text) else {
                    self.error(name.span, "Unknown enum variant");
                    return None;
                };
                let given = args.map_or(0, Vec::len);
                if given != decl.payloads[case].len() {
                    self.error(pattern.span, "Wrong number of variant pattern bindings");
                    return None;
                }
                let alt = CatchAlt {
                    ty: CatchType::Variant(id),
                    cases: Some(vec![case]),
                };
                return Some((alt, Some((id, case, args.cloned().unwrap_or_default()))));
            }
        // A case of a plain enum (#983): never an error enum, since error enums are always variant
        // enums; say so instead of reading `Color.red` as a type path.
        if let ast::ExprKind::Get { object, .. } = &strip_grouping(callee).kind
            && let Some(id) = self.enum_receiver(object)
        {
            let name = self.reg.enums[id.0].name.clone();
            self.error(
                pattern.span,
                format!("Catch pattern belongs to \"{name}\", which is not an error enum"),
            );
            return None;
        }
        let path = args.is_none().then(|| expr_path(callee)).flatten();
        let Some(path) = path else {
            self.error(
                pattern.span,
                "Expected an error enum case or an error type in a catch pattern",
            );
            return None;
        };
        let ty = ast::TypeExpr {
            kind: ast::TypeKind::Named {
                path,
                args: Vec::new(),
            },
            span: pattern.span,
        };
        let ty = self.catch_type(&ty)?;
        Some((CatchAlt { ty, cases: None }, None))
    }

    /// Тип привязки catch как тип анализа.
    fn catch_binding_ty(ty: &CatchType) -> Ty {
        match ty {
            CatchType::Object(object, args) => Ty::Object(*object, args.clone()),
            CatchType::Role(role, args) => Ty::Role(*role, args.clone()),
            CatchType::Variant(id) => Ty::Variant(*id, Vec::new()),
        }
    }

    /// `try? value` — `Maybe<T>`: `some(value)` или `none`, если брошена ошибка;
    /// `try! value` — значение, брошенная ошибка становится panic. Это обычный
    /// `try` с `catch` по `Error`: panic и программные ошибки проходят насквозь.
    fn try_mark(
        &mut self,
        force: bool,
        value: &ast::Expr,
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let maybe = crate::analysis::ty::EnumId(0);
        let open = std::mem::take(&mut self.open_try);
        let inner = match expected.ty() {
            Some(ty) if force => Some(ty),
            Some(Ty::Variant(id, args)) if *id == maybe => args.first(),
            _ => None,
        };
        self.push_scope();
        let checked = self.expr(value, want || !force, expected.with(inner));
        self.pop_scope();
        let operand = checked.ty.clone();
        // A caught error leaves `try?` with `none`, so only `try!` (whose
        // handler panics) diverges with its operand, as `try/catch` joins.
        let diverges = force && checked.diverges;
        let result = if force {
            operand.clone()
        } else {
            match &operand {
                None if !diverges => {
                    self.error(
                        value.span,
                        "try? needs a value; a void call is handled with try/catch",
                    );
                    return Self::poisoned(span);
                }
                Some(ty) if ty.is_successor() => {
                    self.error(
                        value.span,
                        "try? cannot wrap a successor result: its must-use obligation would be lost",
                    );
                    return Self::poisoned(span);
                }
                Some(ty) if ty.is_error() => return Self::poisoned(span),
                // No successful path: the boundary gives `T`, or the fallback
                // does (`Maybe<never>` until `optional_fallback` settles it).
                // A fallback's own type comes before a hint (#1553).
                Some(Ty::Never) | None => match inner
                    .filter(|_| !open || matches!(expected, Expected::Required(_)))
                    .cloned()
                    .or(open.then_some(Ty::Never))
                {
                    Some(ty) => Some(Ty::Variant(maybe, vec![ty])),
                    None => {
                        self.error(
                            value.span,
                            "Cannot infer the type of try?: its operand never produces a value; declare Maybe<T> or add a fallback",
                        );
                        return Self::poisoned(span);
                    }
                },
                Some(ty) => Some(Ty::Variant(maybe, vec![ty.clone()])),
            }
        };
        if result.as_ref().is_some_and(Ty::is_error) {
            return Self::poisoned(span);
        }
        let body_value = match &result {
            // An operand that never gives a value is not wrapped in `some`.
            Some(maybe_ty) if !force && !checked.diverges => Self::typed(
                ExprKind::VariantNew {
                    case: 0,
                    values: vec![checked],
                },
                maybe_ty.clone(),
                span,
            ),
            _ => checked,
        };
        let body = crate::analysis::thir::Block {
            stmts: vec![crate::analysis::thir::Stmt {
                kind: crate::analysis::thir::StmtKind::Expr(body_value),
                span,
            }],
            span,
        };
        let error = self.reg.system.error;
        self.push_scope();
        let name = ast::Name {
            text: "$try".into(),
            span,
        };
        let local = self.declare(&name, Ty::role(error), false);
        let handled = if force {
            // panic "Unexpected error: " + $try.text()
            let text = ast::Expr {
                kind: ast::ExprKind::Call {
                    key: None, callee: Box::new(ast::Expr {
                        kind: ast::ExprKind::Get {
                            object: Box::new(ast::Expr {
                                kind: ast::ExprKind::Name(name.clone()),
                                span,
                            }),
                            name: ast::Name {
                                text: "text".into(),
                                span,
                            },
                        },
                        span,
                    }),
                    args: Vec::new(),
                },
                span,
            };
            let message = ast::Expr {
                kind: ast::ExprKind::Binary {
                    op: ast::BinaryOp::Add,
                    op_span: span,
                    left: Box::new(ast::Expr {
                        kind: ast::ExprKind::Literal(ast::Literal::String(
                            crate::syntax::token::StrLiteral {
                                value: "Unexpected error: ".into(),
                                form: crate::syntax::token::StringForm::Quoted,
                            },
                        )),
                        span,
                    }),
                    right: Box::new(text),
                },
                span,
            };
            let message = self.panic_message(&message);
            Self::diverged(ExprKind::Panic(Box::new(message)), span)
        } else {
            Self::typed(
                ExprKind::VariantNew {
                    case: 1,
                    values: Vec::new(),
                },
                result.clone().expect("try? has a Maybe result"),
                span,
            )
        };
        self.pop_scope();
        let catch = Catch {
            local,
            ty: CatchType::Role(error, Vec::new()),
            alternatives: vec![CatchAlt {
                ty: CatchType::Role(error, Vec::new()),
                cases: None,
            }],
            body: crate::analysis::thir::Block {
                stmts: vec![crate::analysis::thir::Stmt {
                    kind: crate::analysis::thir::StmtKind::Expr(handled),
                    span,
                }],
                span,
            },
            span,
        };
        Expr {
            kind: ExprKind::Try(Box::new(Try {
                body,
                catches: vec![catch],
            })),
            ty: result,
            diverges,
            span,
        }
    }

    pub(super) fn try_body(
        &mut self,
        body: &ast::TryBody,
        want: bool,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        // Типы и образцы catch проверяются до тела.
        type Payload = Option<(EnumId, usize, Vec<ast::Argument>)>;
        let mut plans: Vec<Option<(Vec<CatchAlt>, Payload)>> = Vec::new();
        for clause in &body.catches {
            let mut alternatives = Vec::new();
            let mut payload = None;
            let mut valid = true;
            if clause.name.is_some() {
                for ty in &clause.types {
                    match self.catch_type(ty) {
                        Some(ty) => alternatives.push(CatchAlt { ty, cases: None }),
                        None => valid = false,
                    }
                }
            } else {
                for pattern in &clause.patterns {
                    match self.catch_pattern(pattern) {
                        Some((alt, found)) => {
                            let named = found.as_ref().is_some_and(|(_, _, args)| {
                                args.iter().any(|arg| {
                                    !matches!(&arg.value.kind, ast::ExprKind::Name(n) if n.text == "_")
                                })
                            });
                            if named && clause.patterns.len() > 1 {
                                self.error(
                                    pattern.span,
                                    "Payload bindings in a catch need a single pattern",
                                );
                                valid = false;
                            }
                            if clause.patterns.len() == 1 {
                                payload = found;
                            }
                            alternatives.push(alt);
                        }
                        None => valid = false,
                    }
                }
            }
            plans.push(valid.then_some((alternatives, payload)));
        }
        let main = self.block(&body.body, want, expected);
        let mut arms = vec![main.clone()];
        let mut catches = Vec::new();
        let error = self.reg.system.error;
        for (clause, plan) in body.catches.iter().zip(plans) {
            self.push_scope();
            let binding = match &plan {
                Some((alternatives, _)) if alternatives.len() == 1 => alternatives[0].ty.clone(),
                Some(_) => CatchType::Role(error, Vec::new()),
                None => CatchType::Role(error, Vec::new()),
            };
            let ty = if plan.is_some() {
                Self::catch_binding_ty(&binding)
            } else {
                Ty::Error
            };
            let name = clause.name.clone().unwrap_or_else(|| ast::Name {
                text: "$caught".into(),
                span: clause.span,
            });
            let local = self.declare(&name, ty.clone(), false);
            let mut bindings = Vec::new();
            // The payload bindings of `Enum.case(x, _)`: the same elaboration
            // as a match arm's (#288), names and `_` only.
            if let Some((_, Some((id, case, args)))) = &plan {
                let subject = Self::typed(ExprKind::Local(local), ty.clone(), clause.span);
                let fields = self.payload_types(&Ty::Variant(*id, Vec::new()), *case);
                self.payload_patterns(id.0, *case, args, &fields, &subject, false, &mut bindings);
            }
            self.catch_depth += 1;
            let out = self.block(&clause.body, want, expected);
            self.catch_depth -= 1;
            self.pop_scope();
            arms.push(out.clone());
            if let Some((alternatives, _)) = plan {
                let mut block = self.block_of(out);
                bindings.append(&mut block.stmts);
                block.stmts = bindings;
                catches.push(Catch {
                    local,
                    ty: binding,
                    alternatives,
                    body: block,
                    span: clause.span,
                });
            }
        }
        let refs: Vec<&Expr> = arms.iter().collect();
        let (ty, diverges) = self.join(&refs, want, span);
        Expr {
            kind: ExprKind::Try(Box::new(Try {
                body: self.block_of(main),
                catches,
            })),
            ty,
            diverges,
            span,
        }
    }

    // ----- коллекции -----

    /// Границы диапазона — `int`; `byte` требует явного `.int()` (R02).
    pub(super) fn range_bounds(&mut self, start: &ast::Expr, end: &ast::Expr) -> (Expr, Expr) {
        let first = self.value(start, Expected::Required(&Ty::Int));
        self.expect(&first, &Ty::Int, start.span, "Range start");
        let last = self.value(end, Expected::Required(&Ty::Int));
        self.expect(&last, &Ty::Int, end.span, "Range end");
        (first, last)
    }

    /// `[a, b, 1..=3]`: элементы одного точного типа; диапазоны раскрываются.
    /// С целевым `@E` каждый элемент пересекает границу `E`; разнородные
    /// элементы — только под явным `@any`, каждый в box (R08, #315).
    /// `qw/GET POST/` (#1566): the array literal of its words, always an `@string`, empty or not.
    fn word_list(&mut self, words: &[String], span: Span) -> Expr {
        let elements: Vec<ast::Expr> = words
            .iter()
            .map(|word| ast::Expr {
                kind: ast::ExprKind::Literal(ast::Literal::String(StrLiteral { value: word.clone(), form: StringForm::Quoted })),
                span,
            })
            .collect();
        let strings = Ty::Array(Box::new(Ty::Str));
        self.array_literal(&elements, Expected::required(Some(&strings)), span)
    }

    fn array_literal(&mut self, elements: &[ast::Expr], expected: Expected<'_>, span: Span) -> Expr {
        // Цель — `@E` или роль массивов `Sequencing<E>`/`Iterating<E>`.
        let target = match expected.ty() {
            Some(Ty::Array(element)) if **element != Ty::Never => Some((**element).clone()),
            Some(Ty::Role(role, args))
                if args.len() == 1
                    && (Some(*role) == self.reg.standard.sequencing
                        || Some(*role) == self.reg.standard.iterating) =>
            {
                Some(args[0].clone())
            }
            _ => None,
        };
        enum Part {
            Value(Expr),
            Range(Expr, Expr, bool),
            // #1600: `xs...`, an array of its elements' type.
            Spread(Expr, Ty),
            // #1602: `Color...`, every case of a payload-free enum in declaration order.
            Cases(Vec<Expr>, Ty),
        }
        // Each part with its guard (#1569) and the element it was written as.
        let mut parts: Vec<(Option<Expr>, Part, &ast::Expr)> = Vec::new();
        let mut diverges = false;
        for written in elements {
            let (element, guard) = match &written.kind {
                ast::ExprKind::Guarded { value, guard } => (&**value, Some(&**guard)),
                _ => (written, None),
            };
            // The guard runs first; groups of a regex it matches are named in
            // the element alone.
            let guard = guard.map(|guard| {
                let (check, bound) = self.condition(guard, "Element guard");
                diverges |= check.diverges;
                self.push_scope();
                self.bind_groups(bound);
                check
            });
            let part = if let ast::ExprKind::Range {
                inclusive,
                start,
                end,
                ..
            } = &element.kind
            {
                let (first, last) = self.range_bounds(start, end);
                diverges |= guard.is_none() && (first.diverges || last.diverges);
                Part::Range(first, last, *inclusive)
            } else if let ast::ExprKind::Unpack { operand } = &element.kind
                && let Some(cases) = self.enum_spread(operand)
            {
                match cases {
                    Some((cases, ty)) => Part::Cases(cases, ty),
                    None => Part::Cases(Vec::new(), Ty::Error),
                }
            } else if let ast::ExprKind::Unpack { operand } = &element.kind {
                let (spread, item) = self.literal_spread(operand, target.as_ref(), element.span);
                diverges |= guard.is_none() && spread.diverges;
                Part::Spread(spread, item)
            } else {
                let value = self.value(element, Expected::required(target.as_ref()));
                diverges |= guard.is_none() && value.diverges;
                Part::Value(value)
            };
            if guard.is_some() {
                self.pop_scope();
            }
            parts.push((guard, part, element));
        }
        let types: Vec<Ty> = parts
            .iter()
            .filter_map(|(_, part, _)| match part {
                Part::Value(value) if !value.diverges => Some(Self::ty_of(value).taken()),
                Part::Value(_) => None,
                Part::Range(..) => Some(Ty::Int),
                // An empty untyped source adds no type; a typed empty one does.
                Part::Spread(spread, item) if !spread.diverges && *item != Ty::Never => Some(item.clone()),
                Part::Spread(..) => None,
                Part::Cases(_, ty) => Some(ty.clone()),
            })
            .collect();
        let element_type = match &target {
            Some(target) => Some(target.clone()),
            None if types.iter().any(Ty::is_error) => Some(Ty::Error),
            // Elements meet at the type each fits by retagging, so `[]` adds no
            // conflict to `[1]` at any depth (#297); concrete differences need
            // an explicit `@any` (#315).
            None if types.is_empty() => None,
            None => Some(match Ty::unify_all(&types) {
                Some(ty) => ty,
                None => {
                    let (first, other) = conflict(&types);
                    let message = format!(
                        "Array elements have incompatible types {} and {}; declare an explicit @any boundary to allow heterogeneous values",
                        self.type_name(&first),
                        self.type_name(&other)
                    );
                    self.error(span, message);
                    Ty::Error
                }
            }),
        };
        let Some(element_type) = element_type else {
            let mut out = Self::typed(ExprKind::Array(Vec::new()), Ty::array(Ty::Never), span);
            out.diverges = diverges;
            return out;
        };
        let mut checked = Vec::new();
        for (guard, part, element) in parts {
            if let Part::Cases(cases, item) = part {
                if !item.is_error() && !element_type.is_error() && item != element_type {
                    let message = format!(
                        "A spread adds its elements as they are: they are {}, and this array holds {}",
                        self.type_name(&item),
                        self.type_name(&element_type)
                    );
                    self.error(element.span, message);
                }
                // Unguarded, the cases are the elements written out; a guard decides once for all of
                // them, over the literal of the cases spread into this one (lowering appends its parts).
                match guard {
                    None => checked.extend(cases.into_iter().map(ArrayPart::Value)),
                    Some(guard) => {
                        let cases = Self::typed(
                            ExprKind::Array(cases.into_iter().map(ArrayPart::Value).collect()),
                            Ty::array(item.clone()),
                            element.span,
                        );
                        let spread = Self::typed(ExprKind::Unpack(Box::new(cases)), Ty::array(item), element.span);
                        checked.push(ArrayPart::Guarded {
                            guard,
                            part: Box::new(ArrayPart::Spread(spread)),
                        });
                    }
                }
                continue;
            }
            let part = match part {
                Part::Range(start, end, inclusive) => {
                    if element_type != Ty::Int
                        && element_type != Ty::Any
                        && !element_type.is_error()
                    {
                        let message = format!(
                            "Array element must be {}, got int",
                            self.type_name(&element_type)
                        );
                        self.error(element.span, message);
                    }
                    ArrayPart::Range {
                        start,
                        end,
                        inclusive,
                    }
                }
                Part::Cases(..) => unreachable!("cases are added above"),
                Part::Spread(spread, item) => {
                    if item == Ty::Never || item.is_error() || element_type.is_error() || spread.diverges {
                        let array = Ty::array(element_type.clone());
                        ArrayPart::Spread(self.coerce(spread, &array, element.span, "Array spread"))
                    } else {
                        if item != element_type {
                            let message = format!(
                                "A spread adds its elements as they are: they are {}, and this array holds {}",
                                self.type_name(&item),
                                self.type_name(&element_type)
                            );
                            self.error(element.span, message);
                        }
                        ArrayPart::Spread(spread)
                    }
                }
                // Сохранение в агрегат потребляет successor.
                Part::Value(value) => ArrayPart::Value(self.coerce(
                    value,
                    &element_type,
                    element.span,
                    "Array element",
                )),
            };
            checked.push(match guard {
                Some(guard) => ArrayPart::Guarded {
                    guard,
                    part: Box::new(part),
                },
                None => part,
            });
        }
        let mut out = Self::typed(ExprKind::Array(checked), Ty::array(element_type), span);
        out.diverges = diverges;
        out
    }

    /// `Color...` in an array literal (#1602): `None` when the operand names no type, so it is a value
    /// spread; otherwise the cases of a payload-free enum in declaration order and the enum's type, or
    /// `Some(None)` after an error for an enum with a payload or another type.
    fn enum_spread(&mut self, operand: &ast::Expr) -> Option<Option<(Vec<Expr>, Ty)>> {
        let operand = strip_grouping(operand);
        let id = match &operand.kind {
            ast::ExprKind::TypeValue(ty) => match self.resolve_type(ty) {
                Ty::Variant(id, _) => id,
                Ty::Error => return Some(None),
                other => {
                    let message = format!(
                        "{} is a type, and only the cases of an enum spread: [Color...]",
                        self.type_name(&other)
                    );
                    self.error(operand.span, message);
                    return Some(None);
                }
            },
            ast::ExprKind::Name(name) if !self.has_local(&name.text) => match self.reg.find_type(self.module, &name.text) {
                Some(TypeRef::Enum(id)) => id,
                Some(_) => {
                    let message = format!("{} is a type, and only the cases of an enum spread: [Color...]", name.text);
                    self.error(operand.span, message);
                    return Some(None);
                }
                None => return None,
            },
            ast::ExprKind::Get { object, name } => match &strip_grouping(object).kind {
                ast::ExprKind::Name(space) if !self.has_local(&space.text) => {
                    match self.reg.find_qualified(self.module, &space.text, &name.text) {
                        Some(TypeRef::Enum(id)) => id,
                        Some(_) => {
                            let message = format!(
                                "{}.{} is a type, and only the cases of an enum spread: [Color...]",
                                space.text, name.text
                            );
                            self.error(operand.span, message);
                            return Some(None);
                        }
                        None => return None,
                    }
                }
                _ => return None,
            },
            _ => return None,
        };
        let decl = &self.reg.enums[id.0];
        if let Some(case) = decl.payloads.iter().position(|payload| !payload.is_empty()) {
            let message = format!(
                "Only the cases of an enum without payloads spread, and case \"{}\" of {} carries a payload. List the values you want: [{}.{}(…), …]",
                decl.cases[case], decl.name, decl.name, decl.cases[case]
            );
            self.error(operand.span, message);
            return Some(None);
        }
        if !decl.params.is_empty() {
            let message = format!("Only the cases of a plain enum spread, and {} takes type parameters", decl.name);
            self.error(operand.span, message);
            return Some(None);
        }
        // Each case is the value `E.case` would be: an error enum is a variant without payloads.
        let (variant, names) = (decl.variant, decl.cases.clone());
        let cases: Vec<Expr> = names
            .into_iter()
            .enumerate()
            .map(|(case, text)| match variant {
                true => {
                    let name = ast::Name { text, span: operand.span };
                    self.variant_construct(id, None, &name, &[], Expected::Free, operand.span)
                }
                false => Self::typed(ExprKind::EnumCase { ty: id, case }, Ty::Enum(id), operand.span),
            })
            .collect();
        let ty = match cases.first() {
            Some(first) => Self::ty_of(first).taken(),
            None => Ty::Enum(id),
        };
        Some(Some((cases, ty)))
    }

    /// `xs...` in an array literal (#1600): an array or a variadic binding, as an `Unpack`, and its element type.
    /// A string, a map, an iterator or a scalar is refused; a string names the array of its characters.
    fn literal_spread(&mut self, operand: &ast::Expr, target: Option<&Ty>, span: Span) -> (Expr, Ty) {
        let value = match &strip_grouping(operand).kind {
            ast::ExprKind::Name(name) => match self.local(&name.text) {
                Some(local) if self.locals[local.0].variadic => {
                    let ty = self.locals[local.0].ty.clone();
                    Self::typed(ExprKind::Local(local), ty, operand.span)
                }
                _ => self.value(operand, Expected::Free),
            },
            _ => {
                let hint = target.map(|item| Ty::array(item.clone()));
                match &hint {
                    Some(hint) => self.value(operand, Expected::Hint(hint)),
                    None => self.value(operand, Expected::Free),
                }
            }
        };
        let ty = Self::ty_of(&value).taken();
        let item = match &ty {
            Ty::Array(item) | Ty::Varargs(item) => (**item).clone(),
            Ty::Error => Ty::Error,
            Ty::Never => Ty::Never,
            other => {
                let message = format!("A spread in an array literal takes an array or a variadic binding, and this is {}.", self.type_name(other));
                if *other == Ty::Str {
                    let mended = format!("{}.characters()", self.source_or(operand.span, "text"));
                    self.error_fixed(operand.span, format!("{message} For its characters, write: {mended}..."), operand.span, mended);
                } else {
                    self.error(operand.span, format!("{message} Make an array of it first."));
                }
                Ty::Error
            }
        };
        let diverges = value.diverges;
        let mut out = Self::typed(ExprKind::Unpack(Box::new(Self::consume(value))), Ty::array(item.clone()), span);
        out.diverges = diverges;
        (out, item)
    }

    /// `[k: v, …]`: ключи и значения — по одному точному типу; повтор ключа —
    /// последнее значение (R05). Разнородные значения — только под явным
    /// `%K:any` (#315).
    fn map_literal(
        &mut self,
        entries: &[ast::MapEntry],
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let target = match expected.ty() {
            Some(Ty::Map(key, value)) if **key != Ty::Never => {
                Some(((**key).clone(), (**value).clone()))
            }
            _ => None,
        };
        let mut pairs = Vec::new();
        let mut guards = Vec::new();
        let mut diverges = false;
        for entry in entries {
            // The guard runs first (#1569); groups of a regex it matches are
            // named in the key and the value of its entry alone.
            let guard = entry.guard.as_ref().map(|guard| {
                let (check, bound) = self.condition(guard, "Entry guard");
                diverges |= check.diverges;
                self.push_scope();
                self.bind_groups(bound);
                check
            });
            let key = self.value(&entry.key, Expected::required(target.as_ref().map(|(key, _)| key)));
            let value = self.value(&entry.value, Expected::required(target.as_ref().map(|(_, value)| value)));
            diverges |= guard.is_none() && (key.diverges || value.diverges);
            if guard.is_some() {
                self.pop_scope();
            }
            guards.push(guard);
            pairs.push((key, value));
        }
        let keys: Vec<Ty> = pairs
            .iter()
            .map(|(key, _)| Self::ty_of(key).taken())
            .collect();
        let values: Vec<Ty> = pairs
            .iter()
            .map(|(_, value)| Self::ty_of(value).taken())
            .collect();
        let (key_type, value_type) = match &target {
            Some((key, value)) => (key.clone(), value.clone()),
            None if pairs.is_empty() => {
                let mut out = Self::typed(
                    ExprKind::Map(Vec::new()),
                    Ty::map(Ty::Never, Ty::Never),
                    span,
                );
                out.diverges = diverges;
                return out;
            }
            None => {
                let key = if keys.iter().any(Ty::is_error) {
                    Ty::Error
                } else if keys.iter().all(|ty| *ty == keys[0]) {
                    keys[0].clone()
                } else {
                    // Ключи — одного типа: `any` ключом не бывает (§6.2, D-047).
                    let other = keys
                        .iter()
                        .find(|ty| **ty != keys[0])
                        .expect("keys differ")
                        .clone();
                    let message = format!(
                        "Map keys have different types: {} and {}",
                        self.type_name(&keys[0]),
                        self.type_name(&other)
                    );
                    self.error(span, message);
                    Ty::Error
                };
                let value = if values.iter().any(Ty::is_error) {
                    Ty::Error
                } else if let Some(value) = Ty::unify_all(&values) {
                    value
                } else {
                    // Разнородные значения — только под явным `%K:any` (#315).
                    let (first, other) = conflict(&values);
                    let message = format!(
                        "Map values have incompatible types {} and {}; declare an explicit %{}:any boundary to allow heterogeneous values",
                        self.type_name(&first),
                        self.type_name(&other),
                        self.type_name(&key)
                    );
                    self.error(span, message);
                    Ty::Error
                };
                (key, value)
            }
        };
        // A literal keyed by a parameter bounds its argument like `%T:V` (#242).
        self.reg.mark_key_params(&key_type);
        if let Some(message) = self.reg.key_problem(&key_type) {
            let at = entries.first().map_or(span, |entry| entry.key.span);
            self.error(at, message);
            return Self::poisoned(span);
        }
        let mut checked = Vec::new();
        // A literal names each key once (#954): two keys the compiler can
        // compute and that are one map key are an error here; keys it cannot
        // compute are checked when the literal is built.
        let mut seen = std::collections::BTreeMap::new();
        for (((key, value), guard), entry) in pairs.into_iter().zip(guards).zip(entries) {
            let key = self.coerce(key, &key_type, entry.key.span, "Map key");
            let value = self.coerce(value, &value_type, entry.value.span, "Map value");
            if !key_type.is_error()
                && let Some(constant) = super::consts::constant_key(self.reg, &key)
            {
                let text = super::consts::key_text(&constant);
                if let Some(&first) = seen.get(&constant) {
                    self.error(entry.key.span, format!("Duplicate key in map literal: {text}"));
                    self.error(first, format!("Map key {text} first appears here"));
                } else {
                    seen.insert(constant, entry.key.span);
                }
            }
            checked.push(crate::analysis::thir::MapEntry { guard, key, value });
        }
        let mut out = Self::typed(ExprKind::Map(checked), Ty::map(key_type, value_type), span);
        out.diverges = diverges;
        out
    }

    /// `xs[i]` и `xs[i] else fallback` (fallback — только при промахе).
    pub(super) fn index(
        &mut self,
        object: &ast::Expr,
        index: &ast::Expr,
        fallback: Option<super::variants::Fallback<'_>>,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let target = Self::consume(self.value(object, Expected::Free));
        self.index_checked(target, object.span, index, fallback, expected, span)
    }

    /// The rest of [`Checker::index`] on its checked receiver, out of line: a
    /// chain `x[0][0]…` recurses through the receiver, and this frame must not
    /// ride along on every level.
    #[inline(never)]
    fn index_checked(
        &mut self,
        target: Expr,
        object_span: Span,
        index: &ast::Expr,
        fallback: Option<super::variants::Fallback<'_>>,
        expected: Expected<'_>,
        span: Span,
    ) -> Expr {
        let target_ty = Self::ty_of(&target).taken();
        let (key_type, element) = match &target_ty {
            Ty::Array(element) if **element != Ty::Never => (Ty::Int, (**element).clone()),
            Ty::Array(_) => {
                self.error(
                    object_span,
                    "An empty untyped array has no elements to index",
                );
                (Ty::Error, Ty::Error)
            }
            Ty::Map(key, _) if **key == Ty::Never => {
                // `[:][k] else fallback` — всегда fallback.
                if fallback.is_none() {
                    self.error(span, "An empty untyped map has no entries to index");
                }
                (Ty::Error, Ty::Never)
            }
            Ty::Map(key, value) => ((**key).clone(), (**value).clone()),
            Ty::Str => {
                self.error(object_span, "Strings cannot be subscripted; use text.slice(a, b) or text.characters()."); // #1599
                (Ty::Error, Ty::Error)
            }
            Ty::Error => (Ty::Error, Ty::Error),
            Ty::Any => {
                self.error(span, "Cannot index any without narrowing");
                (Ty::Error, Ty::Error)
            }
            other => {
                let message = format!("Type {} cannot be indexed", self.type_name(other));
                self.error(object_span, message);
                (Ty::Error, Ty::Error)
            }
        };
        // #1599: the receiver is evaluated before its index and exactly once.
        let (binding, target) = if crate::syntax::limits::has_last_index(index) {
            let (binding, read) = self.selection_bind(target, object_span);
            (Some(binding), read)
        } else { (None, target) };
        if binding.is_some() { self.index_receivers.push(target.clone()); }
        let position = self.value(index, Expected::Required(&key_type));
        if binding.is_some() { self.index_receivers.pop(); }
        let what = if matches!(target_ty, Ty::Array(_)) {
            "Array index"
        } else {
            "Map key"
        };
        if !key_type.is_error() {
            self.expect(&position, &key_type, index.span, what);
        }
        let found = Self::typed(ExprKind::Unreachable, element.clone(), span);
        let other = fallback.map(|fallback| {
            let hint = if element == Ty::Never {
                expected
            } else {
                Expected::Required(&element)
            };
            match fallback {
                super::variants::Fallback::Value(value) => self.expr(value, true, hint),
                exit => self.fallback_value(exit, hint),
            }
        });
        let (ty, diverges) = match &other {
            None => (Some(element), false),
            Some(other) if element == Ty::Never => (other.ty.clone(), other.diverges),
            Some(other) => self.join(&[&found, other], true, span),
        };
        let diverges = diverges || target.diverges || position.diverges;
        let result = Expr {
            kind: ExprKind::Index {
                object: Box::new(target),
                index: Box::new(position),
                fallback: other.map(Box::new),
            },
            ty,
            diverges,
            span,
        };
        if let Some(binding) = binding { self.selection_block(vec![binding], result, span) } else { result }
    }

    // ----- async -----

    fn await_expr(&mut self, value: &ast::Expr, want: bool, span: Span) -> Expr {
        if !self.is_async {
            self.error(span, "await is available only inside an async action");
        }
        let operand = self.value(value, Expected::Free);
        let ty = Self::ty_of(&operand).taken();
        let result = match &ty {
            Ty::Future(Some(inner)) => Some((**inner).clone()),
            Ty::Future(None) => {
                if want {
                    self.error(
                        span,
                        "Await of an async void action cannot be used as a value.",
                    );
                }
                None
            }
            Ty::Error => Some(Ty::Error),
            other => {
                let message = format!(
                    "await operand must have type Future<T>, got {}",
                    self.type_name(other)
                );
                self.error(span, message);
                Some(Ty::Error)
            }
        };
        let diverges = operand.diverges;
        Expr {
            kind: ExprKind::Await(Box::new(operand)),
            ty: result,
            diverges,
            span,
        }
    }

    fn spawn(&mut self, call: &ast::Expr, span: Span) -> Expr {
        let direct = match &strip_grouping(call).kind {
            ast::ExprKind::Call { callee, .. } => matches!(
                &strip_grouping(callee).kind,
                ast::ExprKind::Get { object, .. }
                    if matches!(strip_grouping(object).kind, ast::ExprKind::Call { .. })
            ),
            _ => false,
        };
        let value = self.value(call, Expected::Free);
        let bound = matches!(value.kind, ExprKind::CallValue { .. });
        let worker = !matches!(value.ty, Some(Ty::Future(_)));
        if bound && worker {
            self.reg.worker_actions = true;
        }
        if worker {
            self.check_transferable(&value, span);
        }
        if !direct && !bound {
            // #1288: the bound form is how an existing object's action is
            // spawned; the message shows it.
            self.error(
                span,
                "spawn requires a direct object action or a typed bound action value; to spawn an action \
                 of an existing object, bind it first: `let run is async () is void = batch.run; spawn run();`",
            );
        }
        let ty = match Self::ty_of(&value) {
            future @ Ty::Future(_) => future,
            Ty::Error => Ty::Error,
            other => Ty::Future(Some(Box::new(other.taken()))),
        };
        Self::typed(ExprKind::Spawn(Box::new(value)), ty, span)
    }

    /// Синхронный `spawn` (§18.1): аргументы конструктора и действия и
    /// результат пересекают границу процесса — только скаляры, массивы и map
    /// из них. Параметры типа проверяет lowering после подстановки.
    fn check_transferable(&mut self, value: &Expr, span: Span) {
        let mut types: Vec<Ty> = Vec::new();
        match &value.kind {
            ExprKind::Call {
                callee: crate::analysis::thir::Callee::Method { receiver, .. },
                args,
                ..
            } => {
                if let ExprKind::Call { args: ctor, .. } = &receiver.kind {
                    types.extend(ctor.iter().map(Self::ty_of));
                }
                types.extend(args.iter().map(Self::ty_of));
            }
            ExprKind::CallValue { args, .. } => types.extend(args.iter().map(Self::ty_of)),
            _ => {}
        }
        if let Some(result) = &value.ty {
            types.push(result.taken());
        }
        for ty in types {
            if let Some(bad) = untransferable(&ty) {
                let message = format!(
                    "spawn cannot transfer value of type {}",
                    self.type_name(&bad)
                );
                self.error(span, message);
                return;
            }
        }
    }

    // ----- потоки и caps -----

    fn stream_write(&mut self, sink: &ast::Expr, source: &ast::Expr, span: Span) -> Expr {
        let sink_value = self.value(sink, Expected::Free);
        let sink_ty = Self::ty_of(&sink_value).taken();
        let writing = self.reg.standard.writing.map(crate::analysis::ty::Ty::role);
        if !sink_ty.is_error() {
            let ok = writing
                .as_ref()
                .is_some_and(|role| self.reg.assignable(&sink_ty, role));
            // #1336: `<-` writes through `Writing`.
            if let Some(role) = writing.as_ref().filter(|_| ok) {
                self.rely(role);
            }
            if !ok {
                let message = format!(
                    "The left operand of <- must perform role \"Writing\", got {}",
                    self.type_name(&sink_ty)
                );
                self.error(sink.span, message);
            }
        }
        let (source_expr, unpack) = match &strip_grouping(source).kind {
            ast::ExprKind::Unpack { operand, .. } => (operand.as_ref(), true),
            _ => (source, false),
        };
        let source_value = self.value(source_expr, Expected::Free);
        let source_ty = Self::ty_of(&source_value).taken();
        let item = if unpack {
            match &source_ty {
                Ty::Array(element) | Ty::Varargs(element) => (**element).clone(),
                Ty::Error => Ty::Error,
                other => {
                    let message = format!(
                        "Only arrays and variadic bindings can be unpacked with `...`, got {}",
                        self.type_name(other)
                    );
                    self.error(source_expr.span, message);
                    Ty::Error
                }
            }
        } else {
            source_ty
        };
        let byte_source = self.reg.standard.byte_source.map(Ty::role);
        let through_role = byte_source.as_ref().is_some_and(|role| self.reg.assignable(&item, role));
        let accepted = item.is_error() || item == Ty::Str || item == Ty::array(Ty::Byte) || through_role;
        // #1336: a source other than string or @byte is read through `ByteSource`.
        if let Some(role) = byte_source.as_ref().filter(|_| through_role && item != Ty::Str && item != Ty::array(Ty::Byte)) {
            self.rely(role);
        }
        if !accepted {
            let message = format!(
                "Stream source must be string, @byte or perform role \"ByteSource\", got {}; use an explicit conversion",
                self.type_name(&item)
            );
            self.error(source.span, message);
        }
        Self::typed(
            ExprKind::StreamWrite {
                sink: Box::new(sink_value),
                source: Box::new(source_value),
                unpack,
            },
            sink_ty,
            span,
        )
    }

    /// `Owner::field` в теле внешнего cap.
    fn owner_field(&mut self, owner: &ast::Name, name: &ast::Name, span: Span) -> Expr {
        let own = self
            .object
            .map(|object| self.reg.objects[object.0].name.clone());
        if self.kind != Kind::CapField
            || !self.cap_external
            || own.as_deref() != Some(owner.text.as_str())
        {
            self.error(
                owner.span,
                format!(
                    "\"{}::{}\" is available only in an external view of {}",
                    owner.text, name.text, owner.text
                ),
            );
            return Self::poisoned(span);
        }
        match self.own_field(&name.text) {
            Some(field) => {
                let ty = self.field_type(field);
                Self::typed(ExprKind::OwnerField(field), ty, span)
            }
            None => {
                self.error(name.span, format!("Owner has no field \"{}\"", name.text));
                Self::poisoned(span)
            }
        }
    }

    /// `owner::Cap` и `cap::field`.
    fn select(&mut self, object: &ast::Expr, name: &ast::Name, span: Span) -> Expr {
        let owner = self.value(object, Expected::Free);
        match Self::ty_of(&owner).taken() {
            Ty::Object(id, args) => {
                if self.kind == Kind::Ctor
                    && matches!(strip_grouping(object).kind, ast::ExprKind::SelfValue)
                {
                    self.error(
                        name.span,
                        "Cannot obtain a view before construction completes",
                    );
                    return Self::poisoned(span);
                }
                match self.reg.objects[id.0]
                    .caps
                    .iter()
                    .position(|cap| cap.name == name.text)
                {
                    // Получение cap — использование владельца, как вызов на receiver.
                    Some(cap) => Self::typed(
                        ExprKind::CapSelect {
                            owner: Box::new(Self::consume(owner)),
                            object: id,
                            cap,
                        },
                        Ty::Cap(id, args, cap),
                        span,
                    ),
                    None => {
                        self.error(name.span, format!("Object has no view \"{}\"", name.text));
                        Self::poisoned(span)
                    }
                }
            }
            Ty::Cap(..) => self.read_cap(owner, name, span),
            Ty::Error => Self::poisoned(span),
            _ => {
                self.error(name.span, "View selection requires a full object reference");
                Self::poisoned(span)
            }
        }
    }

    /// Both a written cap read and a selected binding use the declared computed
    /// field and substitute the owner's actual type arguments.
    pub(super) fn read_cap(&mut self, owner: Expr, name: &ast::Name, span: Span) -> Expr {
        let Some(Ty::Cap(id, args, cap)) = &owner.ty else {
            return Self::poisoned(span);
        };
        let (id, cap) = (*id, *cap);
        let info = &self.reg.objects[id.0];
        let Some(field) = info.caps[cap]
            .fields
            .iter()
            .position(|(field, _, _)| *field == name.text)
        else {
            self.error(
                name.span,
                format!("View has no computed field \"{}\"", name.text),
            );
            return Self::poisoned(span);
        };
        let env: Vec<_> = info
            .params
            .iter()
            .copied()
            .zip(args.iter().cloned())
            .collect();
        let ty = info.caps[cap].fields[field].1.subst(&env);
        Self::typed(
            ExprKind::CapRead {
                cap: Box::new(owner),
                object: id,
                index: cap,
                field,
            },
            ty,
            span,
        )
    }
}

fn int_value(literal: &crate::syntax::token::IntLiteral) -> Option<IntValue> {
    literal.value()
}

/// Конечный binary64 литерала `whole.fraction[e±exponent]`; экспонента любой
/// длины разбирается без раскрытия в цифры (`1e999999999` — бесконечность).
pub(super) fn float_value(literal: &crate::syntax::token::FloatLiteral) -> Option<f64> {
    literal
        .text()
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
}

/// Первый тип, не пересекающий границу процесса-воркера (§18.1, Библия
/// 21.5.1). Пересекают только значения, которые кодирует формат передачи
/// OKW3 (`sparrow-core/src/worker_wire.rs`): `int`, `float`, `string`, `char`,
/// `byte`, `bool` и массивы и словари из них. `rat` неизменяем, но формат
/// его не кодирует, поэтому он тоже не пересекает границу (#987).
fn untransferable(ty: &Ty) -> Option<Ty> {
    match ty {
        Ty::Int
        | Ty::Float
        | Ty::Str
        | Ty::Char
        | Ty::Byte
        | Ty::Bool
        | Ty::Param(_)
        | Ty::Error
        | Ty::Never => None,
        Ty::Array(element) => untransferable(element),
        Ty::Map(key, value) => untransferable(key).or_else(|| untransferable(value)),
        Ty::Varargs(element) => untransferable(element),
        other => Some(other.clone()),
    }
}

/// `a.b.C` как путь имени типа.
fn expr_path(expr: &ast::Expr) -> Option<Vec<ast::Name>> {
    match &strip_grouping(expr).kind {
        ast::ExprKind::Name(name) => Some(vec![name.clone()]),
        ast::ExprKind::Get { object, name } => {
            let mut path = expr_path(object)?;
            path.push(name.clone());
            Some(path)
        }
        _ => None,
    }
}

/// Первая пара типов без общего: объединение предыдущих и элемент, который
/// с ним не сходится (`unify_all` уже вернул `None`, #315). Ветви `if`/`match`
/// сообщаются так же (#982): `[[]]` подходит к обеим `[[1]]` и `[["x"]]`, а
/// объединение `@@int` с `@@string` — нет.
pub(super) fn conflict(types: &[Ty]) -> (Ty, Ty) {
    let mut joined = types[0].clone();
    for ty in &types[1..] {
        match joined.unify_untagged(ty) {
            Some(next) => joined = next,
            None => return (joined, ty.clone()),
        }
    }
    unreachable!("the types have no common type")
}

/// Comparison opcode category; every semantic caller also uses `comparable`.
pub(super) fn equality_kind(ty: &Ty) -> Option<CompareKind> {
    match ty {
        Ty::Int => Some(CompareKind::Int),
        Ty::Byte => Some(CompareKind::Byte),
        Ty::Float => Some(CompareKind::Float),
        Ty::Rat => Some(CompareKind::Rat),
        Ty::Bool => Some(CompareKind::Bool),
        Ty::Char => Some(CompareKind::Char),
        Ty::Str => Some(CompareKind::Str),
        Ty::Enum(_) => Some(CompareKind::Enum),
        // A variant compares by case and payload: `==` desugars to that
        // (`variant_compare`), searches use the same deep equality (#300).
        Ty::Object(..)
        | Ty::Role(..)
        | Ty::Variant(..)
        | Ty::Array(_)
        | Ty::Map(..)
        | Ty::Range
        | Ty::Param(_)
        | Ty::Future(_)
        | Ty::Action(_)
        | Ty::Never => Some(CompareKind::Value),
        _ => None,
    }
}

/// One comparison of a chain (#1536): its operator and the operand on its right.
struct Link<'a> {
    op: ast::BinaryOp,
    op_span: Span,
    right: &'a ast::Expr,
}

/// A name or a literal: two comparisons of a chain may both read it (#1536).
fn repeatable(expr: &ast::Expr) -> bool {
    match &expr.kind {
        ast::ExprKind::Name(_) | ast::ExprKind::SelfValue => true,
        ast::ExprKind::Literal(literal) => !matches!(literal, ast::Literal::String(_)),
        ast::ExprKind::Unary { op: ast::UnaryOp::Negate, operand, .. } => {
            matches!(operand.kind, ast::ExprKind::Literal(_))
        }
        ast::ExprKind::Grouping(inner) => repeatable(inner),
        _ => false,
    }
}
