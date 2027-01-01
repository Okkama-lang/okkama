//! The fields an object is ordered by, read from the body of its `order` (#1932).
//!
//! Sorting objects calls `order` for every comparison. When `order` only hands the question to a field, or to two
//! fields one after the other, the runtime can compare those fields itself. Here the compiler says so, from what the
//! action does and not from the object's name, and [`crate::ir::Object::order`] carries it to the runtime.
//!
//! Two bodies are recognised, and everything else keeps its calls:
//!
//! ```text
//! order(other is Own) is Order { key.order(other.key()); }     // by key
//! order(other is Own) is Order { other.key().order(key); }     // by key, the greatest first
//!
//! order(other is Own) is Order {                               // by first, then by second
//!     let order = first.order(other.first());
//!     if order == Order.equal { second.order(other.second()); } else { order; }
//! }
//! ```
//!
//! `key()` has to be an action that only gives the field `key`.

use crate::analysis::check::strip_grouping;
use crate::analysis::registry::{MethodInfo, ObjectInfo};
use crate::analysis::ty::{ObjectId, Ty};
use crate::syntax::ast::{self, BinaryOp, Block, ElseBranch, Expr, ExprKind, StmtKind};

/// A field by its name, and whether the greatest value comes first.
pub(super) type SortKey<'a> = (&'a str, bool);

/// The fields that decide the order of `object`, the declaration `id`, first to last; none when its `order` does
/// anything else.
pub(super) fn sort_keys<'a>(id: ObjectId, object: &ObjectInfo<'a>) -> Vec<SortKey<'a>> {
    keys(id, object).unwrap_or_default()
}

fn keys<'a>(id: ObjectId, object: &ObjectInfo<'a>) -> Option<Vec<SortKey<'a>>> {
    let &[index] = object.methods_named("order") else { return None };
    if !matches!(&object.methods[index].params[..], [(_, Ty::Object(own, _))] if *own == id) {
        return None;
    }
    let order = only(object, "order")?;
    let [other] = &order.params[..] else { return None };
    if other.variadic || other.default.is_some() || is_field(object, &other.name.text) {
        return None;
    }
    let scope = Scope { object, other: &other.name.text };
    let mut keys = Vec::new();
    scope.body(&order.body, &mut keys)?;
    Some(keys)
}

/// The action `name` when the object has exactly one, synchronous and written out.
fn only<'a>(object: &ObjectInfo<'a>, name: &str) -> Option<&'a ast::ActionDecl> {
    let &[index] = object.methods_named(name) else { return None };
    let MethodInfo { decl: Some(action), .. } = &object.methods[index] else { return None };
    (!action.is_async && action.keyed.is_none() && action.delegate.is_none()).then_some(*action)
}

fn is_field(object: &ObjectInfo, name: &str) -> bool {
    object.fields.iter().any(|field| field.name == name)
}

/// The value of a block that is one expression.
fn value(block: &Block) -> Option<&Expr> {
    let [only] = &block.stmts[..] else { return None };
    match &only.kind {
        StmtKind::Expr { expr, condition: None } | StmtKind::Return { value: Some(expr), condition: None } => {
            Some(strip_grouping(expr))
        }
        _ => None,
    }
}

fn is_name(expr: &Expr, name: &str) -> bool {
    matches!(&strip_grouping(expr).kind, ExprKind::Name(found) if found.text == name)
}

struct Scope<'o, 'a> {
    object: &'o ObjectInfo<'a>,
    /// The parameter of `order`.
    other: &'o str,
}

impl<'a> Scope<'_, 'a> {
    fn body(&self, block: &'a Block, keys: &mut Vec<SortKey<'a>>) -> Option<()> {
        if let Some(value) = value(block) {
            keys.push(self.comparison(value)?);
            return Some(());
        }
        let [first, rest] = &block.stmts[..] else { return None };
        let StmtKind::Let { name, value: compared, once: false, exit: None, .. } = &first.kind else { return None };
        let StmtKind::If(ast::IfStmt {
            binding: None,
            condition,
            then_block,
            else_branch: Some(ElseBranch::Block(decided)),
            ..
        }) = &rest.kind
        else {
            return None;
        };
        // A name that hides a field or the parameter would change what the rest means.
        if name.text == self.other || is_field(self.object, &name.text) {
            return None;
        }
        if !self.ties(condition, &name.text) || !is_name(value(decided)?, &name.text) {
            return None;
        }
        keys.push(self.comparison(compared)?);
        self.body(then_block, keys)
    }

    /// `name == Order.equal`: the checker has made sure that both are an `Order`.
    fn ties(&self, condition: &Expr, name: &str) -> bool {
        let ExprKind::Binary { op: BinaryOp::Equal, left, right, .. } = &strip_grouping(condition).kind else {
            return false;
        };
        let ExprKind::Get { object, name: case } = &strip_grouping(right).kind else { return false };
        let ExprKind::Name(owner) = &object.kind else { return false };
        is_name(left, name) && case.text == "equal" && owner.text != name && owner.text != self.other
            && !is_field(self.object, &owner.text)
    }

    /// `key.order(other.key())`, or the other way round.
    fn comparison(&self, expr: &'a Expr) -> Option<SortKey<'a>> {
        let (left, action, [right]) = call(expr)? else { return None };
        if action != "order" || right.name.is_some() {
            return None;
        }
        let right = &right.value;
        let (own, others, descending) = match self.field(left) {
            Some(own) => (own, right, false),
            None => (self.field(right)?, left, true),
        };
        (self.given(others)? == own).then_some((own, descending))
    }

    /// The field that `key` or `self.key` reads.
    fn field(&self, expr: &'a Expr) -> Option<&'a str> {
        field(self.object, expr)
    }

    /// The field that `other.key()` gives.
    fn given(&self, expr: &'a Expr) -> Option<&'a str> {
        let (receiver, action, []) = call(expr)? else { return None };
        if !is_name(receiver, self.other) {
            return None;
        }
        let getter = only(self.object, action)?;
        if !getter.params.is_empty() {
            return None;
        }
        field(self.object, value(&getter.body)?)
    }
}

fn field<'a>(object: &ObjectInfo, expr: &'a Expr) -> Option<&'a str> {
    let name = match &strip_grouping(expr).kind {
        ExprKind::Name(name) => name,
        ExprKind::Get { object, name } if matches!(object.kind, ExprKind::SelfValue) => name,
        _ => return None,
    };
    is_field(object, &name.text).then_some(&name.text)
}

/// `receiver.action(args)`.
fn call(expr: &Expr) -> Option<(&Expr, &str, &[ast::Argument])> {
    let ExprKind::Call { key: None, callee, args } = &strip_grouping(expr).kind else { return None };
    let ExprKind::Get { object, name } = &callee.kind else { return None };
    Some((object, &name.text, args))
}
