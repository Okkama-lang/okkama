//! Expressions.

use super::{ActionResult, Block, MatchBody, Name, Param, TryBody};
use crate::source::Span;
use crate::syntax::regex::RegexLiteral;
use crate::syntax::token::{FloatLiteral, IntLiteral, StrLiteral};

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Selector {
    Index(Expr),
    Range { start: Option<Expr>, end: Option<Expr>, inclusive: bool, span: Span },
}

impl Selector {
    pub fn exprs(&self) -> impl Iterator<Item = &Expr> {
        let (a, b) = match self {
            Self::Index(value) => (Some(value), None),
            Self::Range { start, end, .. } => (start.as_ref(), end.as_ref()),
        };
        a.into_iter().chain(b)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExprKind {
    TypeValue(super::TypeExpr),
    Throw(Box<Expr>),
    Coalesce {
        value: Box<Expr>,
        fallback: Box<Expr>,
    },
    Literal(Literal),
    /// A variable or any other bare name (types, actions, `test`, ...).
    Name(Name),
    /// `self`
    SelfValue,
    /// The element bound by a collection shorthand (#1570).
    Element,
    /// `( expr )` — kept because grouping changes how a reader (and the
    /// `for` source rule) sees the expression.
    Grouping(Box<Expr>),
    Unary {
        op: UnaryOp,
        op_span: Span,
        operand: Box<Expr>,
    },
    Binary {
        op: BinaryOp,
        op_span: Span,
        left: Box<Expr>,
        right: Box<Expr>,
    },
    /// `qr/…/`: a `Regex` (#1546).
    Regex(Box<RegexLiteral>),
    /// `qw/GET POST/` or `qw{…}` (#1566): an `@string` of the words, split by the lexer.
    WordList(Vec<String>),
    /// `.name` in a `match` pattern (#1607): a case of the enum that the
    /// pattern's position expects, the subject's or a payload field's.
    ImpliedCase(Name),
    /// `subject =~ m/…/`, `subject !~ m/…/` or `subject =~ s/…/…/` (#1546).
    RegexMatch {
        negated: bool,
        op_span: Span,
        subject: Box<Expr>,
        literal: Box<RegexLiteral>,
    },
    /// `value in collection` (#1568): whether the collection holds the value; `in` is contextual.
    Membership {
        op_span: Span,
        value: Box<Expr>,
        collection: Box<Expr>,
    },
    /// `sink <- source`
    StreamWrite {
        op_span: Span,
        sink: Box<Expr>,
        source: Box<Expr>,
    },
    /// `start..end` or `start..=end`
    Range {
        inclusive: bool,
        op_span: Span,
        start: Box<Expr>,
        end: Box<Expr>,
    },
    /// An interval pattern with one bound (#1603): `..b`, `..=b` or `a..`, only in a case pattern. A closed
    /// `a..b` is a `Range`, read as an interval when the subject is an int, a char or a byte.
    Interval {
        inclusive: bool,
        op_span: Span,
        start: Option<Box<Expr>>,
        end: Option<Box<Expr>>,
    },
    /// `callee(args)` — calls, constructions and primitive casts such as
    /// `byte(112)` all share this node; telling them apart is semantic.
    Call {
        key: Option<Box<Expr>>,
        callee: Box<Expr>,
        args: Vec<Argument>,
    },
    /// `@int(args)` / `@byte(...)` — the array cast syntax. The target is
    /// one of `int`, `float`, `byte`, `string`.
    ArrayCast {
        target: Name,
        args: Vec<Argument>,
    },
    /// `object.name`
    Get {
        object: Box<Expr>,
        name: Name,
    },
    /// `object::name` — cap selection.
    Select {
        object: Box<Expr>,
        name: Name,
    },
    /// `Owner::field` inside an external cap body whose owner is `Owner`.
    OwnerField {
        owner: Name,
        name: Name,
    },
    /// `[+] xs`, a reduction, or `[<] xs`, adjacent comparisons (#1571, #1661).
    Reduce { collection: Box<Expr>, op: BinaryOp, op_span: Span },
    /// `object[index]` with an optional `else fallback`.
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
        fallback: Option<Box<Expr>>,
    },
    /// Array selection and receiver-relative last index (#1599).
    ArraySelection { object: Box<Expr>, selectors: Vec<Selector>, fallback: Option<Box<Expr>> },
    LastIndex,
    /// Postfix unpack `operand...`.
    Unpack {
        operand: Box<Expr>,
    },
    /// `receiver.map() -> a { }`, `.filter()`, `.reduce(init) -> acc, a { }`, `.any()`, `.all()`, `.find()`.
    Functional {
        operation: FunctionalOp,
        operation_name: Name,
        receiver: Box<Expr>,
        args: Vec<Argument>,
        bindings: Vec<Name>,
        body: Block,
    },
    /// `(a is int, b is int) is int { }`
    AnonymousAction {
        /// `async (…) is T { … }` (#1499).
        is_async: bool,
        params: Vec<Param>,
        result: ActionResult,
        body: Block,
    },
    /// `[a, b]` (`[]` is empty)
    Array {
        elements: Vec<Expr>,
    },
    /// `value if guard`, only as an element of an array literal (#1569): the
    /// element is there when the guard holds; the guard runs first.
    Guarded {
        value: Box<Expr>,
        guard: Box<Expr>,
    },
    /// `[k: v]` (`[:]` is empty)
    Map {
        entries: Vec<MapEntry>,
    },
    /// `if cond { } else { }` in expression position (`else` is mandatory and
    /// must be a block).
    If {
        condition: Box<Expr>,
        then_block: Block,
        else_block: Block,
    },
    /// `match` in expression position.
    Match(Box<MatchBody>),
    /// `loop { }` — produces the value of `last value`.
    Loop {
        body: Block,
    },
    /// `try { } catch ...` in expression position.
    Try(Box<TryBody>),
    /// `try? value` (`Maybe<T>`, none on a thrown error) or `try! value`
    /// (a thrown error becomes a panic).
    TryMark {
        force: bool,
        value: Box<Expr>,
    },
    /// `panic value`
    Panic {
        value: Box<Expr>,
    },
    /// `await value`
    Await {
        value: Box<Expr>,
    },
    /// `spawn call`
    Spawn {
        call: Box<Expr>,
    },
}

/// A literal value with its decoded representation.
#[derive(Clone, Debug, PartialEq)]
pub enum Literal {
    Int(IntLiteral),
    Float(FloatLiteral),
    String(StrLiteral),
    Char(char),
    Bool(bool),
}

/// A call argument: positional `expr`, named `name: expr`, or the shorthand `:name` (#1567). The parser
/// expands the shorthand into the named argument `name: name`, whose label and value share the span of the
/// identifier; `shorthand` only tells the formatter and the editor how it was written.
#[derive(Clone, Debug, PartialEq)]
pub struct Argument {
    pub name: Option<Name>,
    pub value: Expr,
    pub span: Span,
    pub shorthand: bool,
}

/// `key: value` in a map literal, or `key: value if guard` (#1569): the
/// guard runs first, and when it is false neither key nor value is evaluated.
#[derive(Clone, Debug, PartialEq)]
pub struct MapEntry {
    pub key: Expr,
    pub value: Expr,
    pub guard: Option<Expr>,
    pub span: Span,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum UnaryOp {
    /// `!`
    Not,
    /// `-`
    Negate,
    /// `~`
    BitNot,
}

impl UnaryOp {
    pub fn symbol(self) -> &'static str {
        match self {
            UnaryOp::Not => "!",
            UnaryOp::Negate => "-",
            UnaryOp::BitNot => "~",
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BinaryOp {
    Or,
    And,
    Equal,
    NotEqual,
    Less,
    LessEqual,
    Greater,
    GreaterEqual,
    BitOr,
    BitXor,
    BitAnd,
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
}

impl BinaryOp {
    /// The operators that form a chain, `0 < x <= 9` (#1536): `Some(true)` for `<` and `<=`, `Some(false)` for `>`
    /// and `>=`.
    pub fn ascends(self) -> Option<bool> {
        match self {
            BinaryOp::Less | BinaryOp::LessEqual => Some(true),
            BinaryOp::Greater | BinaryOp::GreaterEqual => Some(false),
            _ => None,
        }
    }

    pub fn symbol(self) -> &'static str {
        match self {
            BinaryOp::Or => "||",
            BinaryOp::And => "&&",
            BinaryOp::Equal => "==",
            BinaryOp::NotEqual => "!=",
            BinaryOp::Less => "<",
            BinaryOp::LessEqual => "<=",
            BinaryOp::Greater => ">",
            BinaryOp::GreaterEqual => ">=",
            BinaryOp::BitOr => "|",
            BinaryOp::BitXor => "^",
            BinaryOp::BitAnd => "&",
            BinaryOp::ShiftLeft => "<<",
            BinaryOp::ShiftRight => ">>",
            BinaryOp::ShiftRightUnsigned => ">>>",
            BinaryOp::Add => "+",
            BinaryOp::Subtract => "-",
            BinaryOp::Multiply => "*",
            BinaryOp::Divide => "/",
            BinaryOp::Remainder => "%",
        }
    }
}

/// The six functional collection operations.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum FunctionalOp {
    Map,
    Filter,
    Reduce,
    /// Early exit (#150): true at the first item whose block is true.
    Any,
    /// Early exit: false at the first item whose block is false.
    All,
    /// Early exit: `Maybe.some(item)` at the first item whose block is true.
    Find,
}

impl FunctionalOp {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "map" => Some(FunctionalOp::Map),
            "filter" => Some(FunctionalOp::Filter),
            "reduce" => Some(FunctionalOp::Reduce),
            "any" => Some(FunctionalOp::Any),
            "all" => Some(FunctionalOp::All),
            "find" => Some(FunctionalOp::Find),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            FunctionalOp::Map => "map",
            FunctionalOp::Filter => "filter",
            FunctionalOp::Reduce => "reduce",
            FunctionalOp::Any => "any",
            FunctionalOp::All => "all",
            FunctionalOp::Find => "find",
        }
    }
}

impl Expr {
    /// Вид узла; оставшаяся оболочка освобождается без детей.
    pub fn into_kind(mut self) -> ExprKind {
        std::mem::replace(&mut self.kind, ExprKind::SelfValue)
    }
}

/// Освобождение без рекурсии (H-03): цепочки `a + a + … + a` и `x.a.b.c…`
/// парсер строит циклом, и дерево получается глубиной в длину цепочки, а
/// рекурсивное освобождение `Box<Expr>` переполнило бы стек. Дочерние
/// выражения переносятся в очередь; блоки внутри выражений освобождаются
/// обычным путём — их вложенность ограничена рекурсией парсера.
impl Drop for Expr {
    fn drop(&mut self) {
        let mut pending = Vec::new();
        self.kind.take_children(&mut pending);
        while let Some(mut expr) = pending.pop() {
            expr.kind.take_children(&mut pending);
        }
    }
}

impl ExprKind {
    /// Переносит дочерние выражения в `out`, оставляя на их месте листья.
    fn take_children(&mut self, out: &mut Vec<Expr>) {
        let mut take = |expr: &mut Box<Expr>| {
            out.push(std::mem::replace(
                &mut **expr,
                Expr {
                    kind: ExprKind::SelfValue,
                    span: Span::default(),
                },
            ));
        };
        match self {
            ExprKind::Throw(operand)
            | ExprKind::Grouping(operand)
            | ExprKind::Unary { operand, .. }
            | ExprKind::Reduce { collection: operand, .. } // #1571
            | ExprKind::Unpack { operand, .. }
            | ExprKind::Get {
                object: operand, ..
            }
            | ExprKind::Select {
                object: operand, ..
            }
            | ExprKind::Panic { value: operand }
            | ExprKind::TryMark { value: operand, .. }
            | ExprKind::Await { value: operand }
            | ExprKind::Spawn { call: operand }
            | ExprKind::RegexMatch { subject: operand, .. }
            | ExprKind::If {
                condition: operand, ..
            } => take(operand),
            ExprKind::Coalesce {
                value: left,
                fallback: right,
            }
            | ExprKind::Binary { left, right, .. }
            | ExprKind::StreamWrite {
                sink: left,
                source: right,
                ..
            }
            | ExprKind::Membership {
                value: left,
                collection: right,
                ..
            }
            | ExprKind::Range {
                start: left,
                end: right,
                ..
            } => {
                take(left);
                take(right);
            }
            ExprKind::Interval { start, end, .. } => {
                for bound in [start, end].into_iter().flatten() {
                    take(bound);
                }
            }
            ExprKind::ArraySelection { object, selectors, fallback } => {
                take(object);
                for selector in selectors.drain(..) {
                    match selector {
                        Selector::Index(value) => out.push(value),
                        Selector::Range { start, end, .. } => { out.extend(start); out.extend(end); }
                    }
                }
                out.extend(fallback.take().map(|v| *v));
            }
            ExprKind::Index {
                object,
                index,
                fallback,
            } => {
                take(object);
                take(index);
                if let Some(fallback) = fallback {
                    take(fallback);
                }
            }
            ExprKind::Call { callee, args, key } => {
                take(callee);
                out.extend(key.take().map(|key| *key));
                out.extend(args.drain(..).map(|arg| arg.value));
            }
            ExprKind::Functional { receiver, args, .. } => {
                take(receiver);
                out.extend(args.drain(..).map(|arg| arg.value));
            }
            ExprKind::ArrayCast { args, .. } => out.extend(args.drain(..).map(|arg| arg.value)),
            ExprKind::Array { elements } => out.append(elements),
            ExprKind::Guarded { value, guard } => {
                take(guard);
                take(value);
            }
            ExprKind::Map { entries } => {
                for entry in entries.drain(..) {
                    out.extend(entry.guard);
                    out.push(entry.key);
                    out.push(entry.value);
                }
            }
            ExprKind::TypeValue(_)
            | ExprKind::Literal(_)
            | ExprKind::Regex(_)
            | ExprKind::LastIndex
            | ExprKind::WordList(_)
            | ExprKind::ImpliedCase(_)
            | ExprKind::Name(_)
            | ExprKind::SelfValue
            | ExprKind::Element
            | ExprKind::OwnerField { .. }
            | ExprKind::AnonymousAction { .. }
            | ExprKind::Match(_)
            | ExprKind::Loop { .. }
            | ExprKind::Try(_) => {}
        }
    }
}
