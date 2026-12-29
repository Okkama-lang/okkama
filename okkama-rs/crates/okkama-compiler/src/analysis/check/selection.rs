//! Checked array selections and receiver-relative `#` (#1599).
use super::{Checker, Expected};
use crate::analysis::thir::{ArrayPart, Block, Builtin, Callee, Constant, Expr, ExprKind, Stmt, StmtKind};
use crate::analysis::ty::Ty;
use crate::source::Span;
use crate::syntax::ast::{self, BinaryOp, Selector};

fn number(n: i64, span: Span) -> Expr {
    Checker::typed(ExprKind::Constant(Constant::Int(n.to_string())), Ty::Int, span)
}
fn binary(op: BinaryOp, left: Expr, right: Expr, ty: Ty, span: Span) -> Expr {
    use crate::analysis::thir::{BinaryOp as B, NumericKind, ArithOp, CompareKind, CompareOp};
    let op = match op {
        BinaryOp::Add => B::Arith(NumericKind::Int, ArithOp::Add),
        BinaryOp::Subtract => B::Arith(NumericKind::Int, ArithOp::Sub),
        BinaryOp::Less => B::Compare(CompareKind::Int, CompareOp::Lt),
        BinaryOp::LessEqual => B::Compare(CompareKind::Int, CompareOp::Le),
        _ => unreachable!("selection arithmetic"),
    };
    Checker::typed(ExprKind::Binary { op, left: Box::new(left), right: Box::new(right) }, ty, span)
}
fn call(receiver: Expr, op: Builtin, args: Vec<Expr>, ty: Ty, span: Span) -> Expr {
    Checker::typed(ExprKind::Call { callee: Callee::Builtin { receiver: Box::new(receiver), op }, args, order: None, defaulted: Box::default() }, ty, span)
}
fn stmt(value: Expr) -> Stmt { Stmt { span: value.span, kind: StmtKind::Expr(value) } }
impl Checker<'_, '_> {
    pub(super) fn selection_bind(&mut self, value: Expr, span: Span) -> (Stmt, Expr) {
        let ty = Self::ty_of(&value).clone();
        let local = self.declare(&ast::Name { text: format!("$select{}", self.locals.len()), span }, ty.clone(), false);
        (Stmt { kind: StmtKind::Let { local, value, once: false }, span }, Self::typed(ExprKind::Local(local), ty, span))
    }
    pub(super) fn selection_block(&self, mut stmts: Vec<Stmt>, value: Expr, span: Span) -> Expr {
        let ty = value.ty.clone();
        let diverges = value.diverges;
        stmts.push(stmt(value));
        Expr { kind: ExprKind::Block(Block { stmts, span }), ty, diverges, span }
    }
    pub(super) fn last_index(&mut self, span: Span) -> Expr {
        let receiver = self.index_receivers.last().cloned().or_else(|| {
            if !self.inherited_index_receiver { return None; }
            let local = self.local("$index_receiver")?;
            Some(Self::typed(ExprKind::Local(local), self.locals[local.0].ty.clone(), span))
        });
        let Some(receiver) = receiver else {
            self.error(span, "`#` is available only inside an array subscript.");
            return Self::poisoned(span);
        };
        if !matches!(receiver.ty, Some(Ty::Array(_))) {
            self.error(span, "`#` requires an array subscript receiver.");
            return Self::poisoned(span);
        }
        binary(BinaryOp::Subtract, call(receiver, Builtin::ArraySize, vec![], Ty::Int, span), number(1, span), Ty::Int, span)
    }
    pub(super) fn array_selection(&mut self, object: &ast::Expr, selectors: &[Selector], fallback: Option<&ast::Expr>, span: Span) -> Expr {
        let receiver = Self::consume(self.value(object, Expected::Free));
        let ty = Self::ty_of(&receiver).taken();
        if !matches!(&ty, Ty::Array(element) if **element != Ty::Never) {
            self.error(object.span, if ty == Ty::Str {
                "Array selections require an array; use text.slice(a, b) or text.characters() for strings."
            } else { "Array selections require a typed array receiver." });
            return Self::poisoned(span);
        }
        let (binding, receiver) = self.selection_bind(receiver, object.span);
        let size = call(receiver.clone(), Builtin::ArraySize, vec![], Ty::Int, span);
        let (size_binding, size) = self.selection_bind(size, span);
        self.index_receivers.push(receiver.clone());
        let mut steps = Vec::new();
        let mut parts = Vec::new();
        for selector in selectors {
            let mut bindings = Vec::new();
            let (start, end, inclusive, at) = match selector {
                Selector::Index(index) => (Some(index), Some(index), true, index.span),
                Selector::Range { start, end, inclusive, span } => (start.as_ref(), end.as_ref(), *inclusive, *span),
            };
            let first = if let Some(value) = start {
                let value_checked = self.value(value, Expected::Required(&Ty::Int));
                self.expect(&value_checked, &Ty::Int, value.span, "Array selection bound");
                let (binding, read) = self.selection_bind(value_checked, value.span);
                bindings.push(binding); read
            } else { number(0, at) };
            let last = if matches!(selector, Selector::Index(_)) { first.clone() }
            else if let Some(value) = end {
                let checked = self.value(value, Expected::Required(&Ty::Int));
                self.expect(&checked, &Ty::Int, value.span, "Array selection bound");
                let (binding, read) = self.selection_bind(checked, value.span);
                bindings.push(binding); read
            } else { size.clone() };
            let lower = binary(BinaryOp::LessEqual, number(0, at), first.clone(), Ty::Bool, at);
            let order = binary(BinaryOp::LessEqual, first.clone(), last.clone(), Ty::Bool, at);
            let upper = binary(if inclusive { BinaryOp::Less } else { BinaryOp::LessEqual }, last.clone(), size.clone(), Ty::Bool, at);
            let and = |a, b| Self::typed(ExprKind::Logical { and: true, left: Box::new(a), right: Box::new(b) }, Ty::Bool, at);
            let valid = and(lower, and(order, upper));
            let failure = if fallback.is_some() { None } else if matches!(selector, Selector::Index(_)) {
                let Ty::Array(element) = &ty else { unreachable!() };
                Some(Self::typed(ExprKind::Index {
                    object: Box::new(receiver.clone()), index: Box::new(first.clone()), fallback: None,
                }, (**element).clone(), at))
            } else {
                // Report original bounds, before inclusive conversion, without reevaluation.
                let text = |s: &str| Self::typed(ExprKind::Constant(Constant::Str(s.into())), Ty::Str, at);
                let string = |value| Self::typed(ExprKind::Cast {
                    target: crate::analysis::thir::CastTarget::Str, value: Box::new(value), position: None,
                }, Ty::Str, at);
                let mut message = text("Array selection out of bounds: range ");
                for part in [string(first.clone()), text(if inclusive { "..=" } else { ".." }), string(last.clone()), text(", length "), string(size.clone())] {
                    message = Self::typed(ExprKind::Binary {
                        op: crate::analysis::thir::BinaryOp::Concat,
                        left: Box::new(message), right: Box::new(part),
                    }, Ty::Str, at);
                }
                let mut failure = Self::typed(ExprKind::Panic(Box::new(message)), Ty::Never, at);
                failure.diverges = true;
                Some(failure)
            };
            // Inclusive conversion is inside the successful branch, after validation.
            let exclusive = if inclusive { binary(BinaryOp::Add, last, number(1, at), Ty::Int, at) } else { last };
            parts.push(ArrayPart::Selected { object: receiver.clone(), start: first, end: exclusive, scalar: matches!(selector, Selector::Index(_)) });
            steps.push((bindings, valid, failure));
        }
        self.index_receivers.pop(); // The selection's fallback is outside its own `#` scope.
        let found = Self::typed(ExprKind::Unreachable, ty.clone(), span);
        let missing = fallback.map(|value| self.value(value, Expected::Required(&ty)));
        let (joined_ty, joined_diverges) = match &missing {
            Some(checked) => self.join(&[&found, checked], true, span),
            None => (Some(ty.clone()), false),
        };
        // #1599: reject an oversized aggregate before allocating the builder. This
        // is an allocation failure, outside bounds fallback handling.
        let boolean = |value| Self::typed(ExprKind::Constant(Constant::Bool(value)), Ty::Bool, span);
        let (valid_binding, valid_read) = self.selection_bind(boolean(true), span);
        let (total_binding, total_read) = self.selection_bind(number(0, span), span);
        let ExprKind::Local(valid_local) = valid_read.kind else { unreachable!() };
        let ExprKind::Local(total_local) = total_read.kind else { unreachable!() };
        self.locals[valid_local.0].rebindable = true;
        self.locals[total_local.0].rebindable = true;
        let mut statements = vec![binding, size_binding, valid_binding, total_binding];
        // Flat guarded statements keep compiler stack usage independent of selector count.
        // No synthetic loop: user `last` and `next` still name their written loop.
        for ((bindings, condition, failure), part) in steps.into_iter().zip(&parts) {
            let mut evaluate = Vec::new();
            for binding in bindings {
                let StmtKind::Let { local, value, .. } = binding.kind else { unreachable!() };
                self.locals[local.0].rebindable = true;
                statements.push(Stmt { kind: StmtKind::Let { local, value: number(0, span), once: false }, span });
                evaluate.push(Stmt { kind: StmtKind::Rebind { local, value }, span });
            }
            let ArrayPart::Selected { start, end, scalar, .. } = part else { unreachable!() };
            let count = if *scalar { number(1, span) } else { binary(BinaryOp::Subtract, end.clone(), start.clone(), Ty::Int, span) };
            let total = binary(BinaryOp::Add, total_read.clone(), count, Ty::Int, span);
            let update = Stmt { kind: StmtKind::Rebind { local: total_local, value: total }, span };
            let miss = Stmt { kind: StmtKind::Rebind { local: valid_local, value: boolean(false) }, span };
            let checked = Expr { kind: ExprKind::If {
                condition: Box::new(condition),
                then_block: Block { stmts: vec![update], span },
                else_block: Some(Block { stmts: failure.map_or_else(|| vec![miss], |failure| vec![stmt(failure)]), span }),
            }, ty: None, diverges: false, span };
            evaluate.push(stmt(checked));
            statements.push(stmt(Expr { kind: ExprKind::If {
                condition: Box::new(valid_read.clone()),
                then_block: Block { stmts: evaluate, span },
                else_block: None,
            }, ty: None, diverges: false, span }));
        }
        let fits = binary(BinaryOp::LessEqual, total_read, number(4_294_967_295, span), Ty::Bool, span);
        let mut result = if parts.len() == 1 {
            let ArrayPart::Selected { object, start, end, .. } = parts.pop().unwrap() else { unreachable!() };
            call(object, Builtin::ArraySlice, vec![start, end], ty.clone(), span)
        } else { Self::typed(ExprKind::Array(parts), ty.clone(), span) };
        let message = Self::typed(ExprKind::Constant(Constant::Str("array: the result would pass the 4294967295 elements an array can hold".into())), Ty::Str, span);
        let mut failure = Self::typed(ExprKind::Panic(Box::new(message)), Ty::Never, span);
        failure.diverges = true;
        result = Self::typed(ExprKind::If {
            condition: Box::new(fits),
            then_block: Block { stmts: vec![stmt(result)], span },
            else_block: Some(Block { stmts: vec![stmt(failure)], span }),
        }, ty.clone(), span);
        if let Some(missing) = missing {
            result = Self::typed(ExprKind::If {
                condition: Box::new(valid_read),
                then_block: Block { stmts: vec![stmt(result)], span },
                else_block: Some(Block { stmts: vec![stmt(missing)], span }),
            }, ty, span);
        }
        result.ty = joined_ty;
        result.diverges = joined_diverges;
        self.selection_block(statements, result, span)
    }
}
