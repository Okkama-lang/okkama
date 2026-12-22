//! `value in collection` (#1568): whether an array, a range, a map or an object that does `Membership<T>` holds a
//! value. Both operands are evaluated once, left first, into hidden locals; the test is then the array's `contains`,
//! the range's bounds, the map's `has` or the object's `membership`, each by its ordinary rules.

use super::expected::Expected;
use super::stmt::strip_grouping;
use super::Checker;
use crate::analysis::thir::{ArrayPart, Block, Constant, Expr, ExprKind, LocalId, Stmt, StmtKind};
use crate::analysis::ty::Ty;
use crate::source::Span;
use crate::syntax::ast;

impl Checker<'_, '_> {
    pub(super) fn membership(&mut self, value: &ast::Expr, collection: &ast::Expr, span: Span) -> Expr {
        let needs_context = matches!(&strip_grouping(value).kind, ast::ExprKind::Get { .. })
            && self.generic_constructor(value);
        let (item, held) = if matches!(&strip_grouping(collection).kind, ast::ExprKind::Array { .. })
            && !needs_context
        {
            let item = Self::consume(self.value(value, Expected::Free));
            // Preserve contextual elements and empty literals on the right.
            let hint = Ty::Array(Box::new(Self::ty_of(&item).taken()));
            let expected = if item.diverges || Self::ty_of(&item).taken().is_error() {
                Expected::Free
            } else {
                Expected::Hint(&hint)
            };
            let held = Self::consume(self.value(collection, expected));
            (item, held)
        } else {
            // Type checking may visit the collection first; the THIR bindings below
            // still evaluate the value first, exactly once.
            let held = Self::consume(self.value(collection, Expected::Free));
            let held_ty = Self::ty_of(&held).taken();
            let expected = match &held_ty {
                Ty::Array(element) => Expected::Hint(element),
                _ => Expected::Free,
            };
            let item = Self::consume(self.value(value, expected));
            (item, held)
        };
        if item.diverges || held.diverges {
            return self.binary_values(ast::BinaryOp::Equal, item, held, span);
        }
        let item_ty = Self::ty_of(&item).taken();
        let held_ty = Self::ty_of(&held).taken();
        if item_ty.is_error() || held_ty.is_error() {
            return Self::poisoned(span);
        }
        // Evaluate only built-in membership in a constant initializer. Type and
        // comparability checks below still run before the folded result is used.
        let constant = if matches!(self.kind, super::Kind::Const)
            && matches!(held_ty, Ty::Array(_) | Ty::Range | Ty::Map(..))
        {
            Some(super::consts::membership(self.reg, &item, &held))
        } else {
            None
        };
        let (item_name, item_local) = self.membership_local(value.span, item_ty.clone());
        let (held_name, held_local) = self.membership_local(collection.span, held_ty.clone());
        // #1568: constants have no observable construction effects. Compare them directly, avoiding
        // a temporary array and its search loop; effectful literals still build every element first.
        let constants = match &held.kind {
            ExprKind::Array(parts) => parts.iter().map(|part| match part {
                ArrayPart::Value(expr) if matches!(expr.kind, ExprKind::Constant(_) | ExprKind::EnumCase { .. }) => {
                    Some(expr.clone())
                }
                _ => None,
            }).collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let mut stmts = vec![bind(item_local, item, value.span)];
        if constants.is_none() {
            stmts.push(bind(held_local, held, collection.span));
        }
        let read_item = || Self::typed(ExprKind::Local(item_local), item_ty.clone(), value.span);
        let read_held = || Self::typed(ExprKind::Local(held_local), held_ty.clone(), collection.span);
        let test = match &held_ty {
            Ty::Array(element) => {
                if !self.comparable_member(&item_ty, element, span) {
                    return Self::poisoned(span);
                }
                if let Some(constants) = constants {
                    self.constant_membership(&constants, &read_item(), span)
                } else {
                    self.value(&method(&held_name, "contains", &item_name, span), Expected::Free)
                }
            }
            Ty::Range => {
                if item_ty != Ty::Int {
                    let message = format!("A range holds ints, and the value before `in` is {}", self.type_name(&item_ty));
                    self.error(value.span, message);
                    return Self::poisoned(span);
                }
                let bound = |end: bool| {
                    Self::typed(ExprKind::RangeBound { range: Box::new(read_held()), end }, Ty::Int, collection.span)
                };
                let low = self.binary_values(ast::BinaryOp::LessEqual, bound(false), read_item(), span);
                let high = self.binary_values(ast::BinaryOp::Less, read_item(), bound(true), span);
                Self::typed(ExprKind::Logical { and: true, left: Box::new(low), right: Box::new(high) }, Ty::Bool, span)
            }
            Ty::Map(key, _) => {
                if !self.comparable_member(&item_ty, key, span) {
                    return Self::poisoned(span);
                }
                self.value(&method(&held_name, "has", &item_name, span), Expected::Free)
            }
            Ty::Str => {
                self.error(
                    collection.span,
                    "`in` does not look into a string; for a part of it, write text.contains(part)".to_string(),
                );
                return Self::poisoned(span);
            }
            _ => match self.member_call(read_held(), &held_ty, &item_ty, &item_name, value, collection, span) {
                Some(call) => call,
                None => return Self::poisoned(span),
            },
        };
        if let Some(result) = constant {
            return match result {
                Ok(found) => Self::typed(ExprKind::Constant(Constant::Bool(found)), Ty::Bool, span),
                Err(problem) => {
                    self.error(span, format!("Constant membership cannot be computed by the compiler: {problem}"));
                    Self::poisoned(span)
                }
            };
        }
        let diverges = stmts.iter().any(|stmt| matches!(&stmt.kind, StmtKind::Let { value, .. } if value.diverges))
            || test.diverges;
        stmts.push(Stmt { kind: StmtKind::Expr(test), span });
        Expr { kind: ExprKind::Block(Block { stmts, span }), ty: Some(Ty::Bool), diverges, span }
    }

    /// #1568: a balanced tree keeps large constant lists from growing the THIR traversal stack.
    fn constant_membership(&mut self, elements: &[Expr], item: &Expr, span: Span) -> Expr {
        match elements {
            [] => Self::typed(ExprKind::Constant(Constant::Bool(false)), Ty::Bool, span),
            [element] => self.binary_values(ast::BinaryOp::Equal, element.clone(), item.clone(), span),
            _ => {
                let (first, last) = elements.split_at(elements.len() / 2);
                let left = self.constant_membership(first, item, span);
                let right = self.constant_membership(last, item, span);
                Self::typed(ExprKind::Logical { and: false, left: Box::new(left), right: Box::new(right) }, Ty::Bool, span)
            }
        }
    }

    /// A hidden local the membership binds an operand to, by a name no program can write.
    fn membership_local(&mut self, span: Span, ty: Ty) -> (ast::Name, LocalId) {
        let name = ast::Name { text: format!("$in{}", self.locals.len()), span };
        let local = self.declare(&name, ty, false);
        (name, local)
    }

    /// Can the value be compared by `==` with the array's elements or the map's keys? The same rule as `==`.
    fn comparable_member(&mut self, item: &Ty, member: &Ty, span: Span) -> bool {
        if member == &Ty::Never {
            return true;
        }
        let before = self.reg.errors.len();
        let probe = |ty: &Ty| Self::typed(ExprKind::Unreachable, ty.clone(), span);
        let _ = self.binary_values(ast::BinaryOp::Equal, probe(item), probe(member), span);
        self.reg.errors.len() == before
    }

    /// `collection.membership(value)` on an object, a role reference or a type parameter that declares
    /// `Membership<T>`, with a value of exactly `T`.
    #[allow(clippy::too_many_arguments)]
    fn member_call(
        &mut self,
        held: Expr,
        held_ty: &Ty,
        item_ty: &Ty,
        item_name: &ast::Name,
        value: &ast::Expr,
        collection: &ast::Expr,
        span: Span,
    ) -> Option<Expr> {
        let role = self.reg.standard.operators.membership;
        let instances = role.map(|role| self.declared_roles(held_ty, role)).unwrap_or_default();
        let (item_text, held_text) = (self.source_or(value.span, "value"), self.source_or(collection.span, "collection"));
        if instances.is_empty() {
            let set = self.reg.find_type(self.module, "Set");
            let through_set = matches!((held_ty, set), (Ty::Role(found, _), Some(crate::analysis::registry::TypeRef::Role(set))) if *found == set);
            let message = if through_set {
                format!(
                    "A Set<T> reference does not do Membership: write {held_text}.membership({item_text}), or hold the set as Membership<{}>",
                    self.type_name(item_ty)
                )
            } else {
                format!(
                    "Type {} does not support membership testing. Implement `Membership<{}>` to use `{item_text} in {held_text}`",
                    self.type_name(held_ty),
                    self.type_name(item_ty)
                )
            };
            self.error(collection.span, message);
            return None;
        }
        if !instances.iter().any(|args| args.first() == Some(item_ty)) {
            let declared: Vec<String> =
                instances.iter().filter_map(|args| args.first()).map(|ty| format!("Membership<{}>", self.type_name(ty))).collect();
            let message = format!(
                "`in` on {} takes a value of exactly the type its {} declares, and {item_text} is {}; a value is not converted",
                self.type_name(held_ty),
                declared.join(", "),
                self.type_name(item_ty)
            );
            self.error(value.span, message);
            return None;
        }
        if let Some(role) = role {
            self.rely(&Ty::Role(role, Vec::new()));
        }
        let args = [ast::Argument { name: None, value: name_expr(item_name), span: value.span, shorthand: false }];
        Some(self.role_action(held, "membership", &args, span))
    }
}

fn bind(local: LocalId, value: Expr, span: Span) -> Stmt {
    Stmt { kind: StmtKind::Let { local, value, once: false }, span }
}

fn name_expr(name: &ast::Name) -> ast::Expr {
    ast::Expr { kind: ast::ExprKind::Name(name.clone()), span: name.span }
}

/// `receiver.action(argument)`, written over the hidden locals.
fn method(receiver: &ast::Name, action: &str, argument: &ast::Name, span: Span) -> ast::Expr {
    let callee = ast::Expr {
        kind: ast::ExprKind::Get {
            object: Box::new(name_expr(receiver)),
            name: ast::Name { text: action.to_string(), span },
        },
        span,
    };
    let args = vec![ast::Argument { name: None, value: name_expr(argument), span: argument.span, shorthand: false }];
    ast::Expr { kind: ast::ExprKind::Call { key: None, callee: Box::new(callee), args }, span }
}
