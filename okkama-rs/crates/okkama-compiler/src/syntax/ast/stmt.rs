//! Statements and blocks.

use super::{Expr, Name, TypeExpr};
use crate::source::Span;

/// `{ statement* }`
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

/// One selected computed field in `let (:id as key, :name) = card;` (#1803).
#[derive(Clone, Debug, PartialEq)]
pub struct CapBinding {
    pub field: Name,
    pub alias: Option<Name>,
    pub span: Span,
}

impl CapBinding {
    pub fn binding(&self) -> &Name {
        self.alias.as_ref().unwrap_or(&self.field)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum StmtKind {
    CapBindings {
        fields: Vec<CapBinding>,
        value: Expr,
    },
    /// `let name is Type = value;`, or `once let …;` (#491): computed once
    /// per object and kept in a hidden slot.
    Let {
        name: Name,
        ty: Option<TypeExpr>,
        value: Expr,
        once: bool,
        /// `let x = source else return v;` (#1605): the `return`, `next` or
        /// `last` that runs when the source, a `Maybe` or an index or key
        /// read, has no value. `value` is then the source alone.
        exit: Option<Box<Stmt>>,
    },
    /// `defer expr;`
    Defer { value: Expr },
    /// `try { } catch e is T { } ...` in statement position.
    Try(TryBody),
    /// `throw expr;` or the bare rethrow `throw;`, either with an optional
    /// postfix `if cond`.
    Throw {
        value: Option<Expr>,
        condition: Option<Expr>,
    },
    /// `return expr;` or `return;`, either with an optional postfix `if cond`.
    Return {
        value: Option<Expr>,
        condition: Option<Expr>,
    },
    /// `confirm cond;` with an optional `else throw expr` / `else panic expr`.
    Confirm {
        condition: Expr,
        fallback: Option<ConfirmFallback>,
    },
    /// `^field = value;`, with an optional postfix `if cond` (#1535).
    SuccessorAssign {
        name: Name,
        compound: Option<super::BinaryOp>,
        value: Expr,
        condition: Option<Expr>,
    },
    /// A nested `{ ... }` block statement.
    Block(Block),
    /// `if` in statement position (may chain `else if`).
    If(IfStmt),
    /// `match` in statement position.
    Match(MatchBody),
    /// `for source -> a, b { }`, or `for source -> a if guard { }` (#1576): the body runs only for the
    /// elements the guard admits, as if it were `if guard { … }`.
    For {
        is_async: bool,
        source: Expr,
        bindings: Vec<ForBinding>,
        guard: Option<Expr>,
        body: Block,
    },
    /// `next;` or `next if cond;`
    Next { condition: Option<Expr> },
    /// `last;`, `last value;`, `last if cond;`, `last value if cond;`
    Last {
        value: Option<Expr>,
        condition: Option<Expr>,
    },
    /// `name = value;` — constructor field bind or local rebinding (which
    /// one is decided by semantic analysis), with an optional postfix `if
    /// cond` (#1535).
    FieldBind {
        name: Name,
        value: Expr,
        condition: Option<Expr>,
    },
    /// `self.name = value;`, with an optional postfix `if cond` (#1535).
    SelfFieldBind {
        receiver: Span,
        name: Name,
        value: Expr,
        condition: Option<Expr>,
    },
    /// `...` (#1402): a stub. It never completes; reaching it panics with its site, and every launch of the
    /// program warns of it first. Its `;` follows the expression statement's rule.
    Unimplemented,
    /// `expr;` or `expr if cond;`. A statement-level `loop { }` is also an
    /// expression statement (its `;` is optional).
    Expr { expr: Expr, condition: Option<Expr> },
}

/// The failure form after `confirm cond else`.
#[derive(Clone, Debug, PartialEq)]
pub enum ConfirmFallback {
    /// `else panic value`
    Panic { keyword: Span, value: Expr },
    /// `else throw value`
    Throw { keyword: Span, value: Expr },
}

/// `if cond { } else if ... else { }` in statement position.
#[derive(Clone, Debug, PartialEq)]
pub struct IfStmt {
    /// `if let name = source { … }` (#1604): `condition` is the source, a
    /// `Maybe<T>`; the block runs on `some` with the payload bound to `name`.
    pub binding: Option<Name>,
    pub condition: Expr,
    pub then_block: Block,
    pub else_branch: Option<ElseBranch>,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ElseBranch {
    Block(Block),
    If(Box<IfStmt>),
}

/// The shared body of `match` statements and expressions.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchBody {
    pub subject: Expr,
    pub cases: Vec<MatchCase>,
    pub else_block: Option<Block>,
    /// The remainder was written compactly, `case _: value;` (#893).
    pub else_compact: bool,
    /// The remainder was spelled `case _` rather than `else` (#1296): the
    /// formatter keeps the spelling. Always true when `else_compact` is.
    pub else_case: bool,
    /// The remainder's keyword: `else`, or `case` of `case _` (#1464). The
    /// formatter places the remainder's leading comments by it. Meaningful
    /// only when `else_block` is present.
    pub else_keyword: Span,
    pub span: Span,
}

/// `case p1, p2 { }`, `case p if cond { }` (#1242).
#[derive(Clone, Debug, PartialEq)]
pub struct MatchCase {
    pub patterns: Vec<Expr>,
    /// The guard after the patterns: the case runs only when it holds.
    pub guard: Option<Expr>,
    pub body: Block,
    /// Written `case p: value;` (#893): `body` is that one expression statement.
    pub compact: bool,
    pub span: Span,
}

/// The shared body of `try` statements and expressions.
#[derive(Clone, Debug, PartialEq)]
pub struct TryBody {
    pub body: Block,
    pub catches: Vec<CatchClause>,
    pub span: Span,
}

/// `catch name is Type, Other { }` or `catch Enum.case(x), Type { }`.
#[derive(Clone, Debug, PartialEq)]
pub struct CatchClause {
    /// The binding of the binding form; `None` for the pattern form.
    pub name: Option<Name>,
    /// Types of the binding form (one or more).
    pub types: Vec<TypeExpr>,
    /// Patterns of the pattern form: error enum cases (`Enum.case`,
    /// `Enum.case(x, _)`) or whole error types.
    pub patterns: Vec<Expr>,
    pub body: Block,
    pub span: Span,
}

/// A `for` binding: one name per value of the step. There is no batched
/// form `name[INT]` (#967): batching belongs to the source.
#[derive(Clone, Debug, PartialEq)]
pub struct ForBinding {
    pub name: Name,
}
