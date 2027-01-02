//! What a client writes, a condition, a watched expression or a message, as a [`Term`] of one place of the program (#1873).
//!
//! It is read by the parser of the language. A name is a variable the place sees, a field of its `self`, a constant or a case of an enum. All that would run
//! something of the program is refused here, so no later check is needed.

use okkama_compiler::SourceFile;
use okkama_compiler::commands::debugger::{At, Debugged, Held, Seen};
use okkama_compiler::syntax::ast::{Argument, BinaryOp, Expr, ExprKind, Literal, UnaryOp};
use okkama_compiler::syntax::parse_expression;
use sparrow_core::debug::{Arithmetic, Cmp, Scalar, Term};

/// The deepest expression. Who walks a [`Term`] calls itself for each level.
const DEEPEST: usize = 100;

const RUNS: &str = "The debugger runs nothing of the program: it knows names, fields, items, literals, operators, size(), length() and number conversions.";

/// A part of a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Piece<T> {
    Text(String),
    Term(T),
}

/// The expressions in a message are in braces: `{order.total}`. `{{` and `}}` are braces.
pub fn pieces(message: &str) -> Result<Vec<Piece<String>>, String> {
    let (mut pieces, mut text) = (Vec::new(), String::new());
    let mut rest = message;
    while let Some(at) = rest.find(['{', '}']) {
        text.push_str(&rest[..at]);
        let brace = &rest[at..=at];
        rest = &rest[at + 1..];
        if let Some(after) = rest.strip_prefix(brace) {
            text.push_str(brace);
            rest = after;
            continue;
        }
        if brace == "}" {
            return Err("A `}` stands alone: write `}}` for a brace.".to_string());
        }
        // An expression may hold a brace in a string: the first end that makes an expression is the end.
        let ends = rest.match_indices('}').map(|(end, _)| end);
        let first = rest.find('}').ok_or("A `{` is not closed: write `{{` for a brace.")?;
        let end = ends.into_iter().find(|&end| parse_expression(&rest[..end]).is_ok()).unwrap_or(first);
        pieces.extend((!text.is_empty()).then(|| Piece::Text(std::mem::take(&mut text))));
        pieces.push(Piece::Term(rest[..end].to_string()));
        rest = &rest[end + 1..];
    }
    text.push_str(rest);
    pieces.extend((!text.is_empty()).then_some(Piece::Text(text)));
    Ok(pieces)
}

/// `text` for the action at `at`.
pub fn term(debugged: &Debugged<'_>, at: At, text: &str) -> Result<Term, String> {
    let expression = parse_expression(text).map_err(|error| format!("`{}` is no expression: {}", text.trim(), error.message))?;
    let seen = debugged.variables(at.0, at.1);
    Names { debugged, function: at.0, seen: &seen, source: debugged.source_of(at.0) }.term(&expression, 0)
}

struct Names<'a, 'm> {
    debugged: &'a Debugged<'m>,
    function: u32,
    /// The variables; none where a constant is declared.
    seen: &'a [Seen],
    source: Option<&'m SourceFile>,
}

impl Names<'_, '_> {
    fn term(&self, expression: &Expr, depth: usize) -> Result<Term, String> {
        if depth > DEEPEST {
            return Err("The expression is too deep.".to_string());
        }
        let boxed = |of: &Expr| self.term(of, depth + 1).map(Box::new);
        Ok(match &expression.kind {
            ExprKind::Grouping(of) => self.term(of, depth + 1)?,
            ExprKind::Literal(literal) => match literal {
                Literal::Int(value) => Term::Int(value.value().ok_or("This is no int.")?),
                Literal::Float(value) => Term::Float(value.text().parse().map_err(|_| "This is no float.")?),
                Literal::String(value) => Term::Text(value.value.clone()),
                Literal::Char(value) => Term::Char(*value),
                Literal::Bool(value) => Term::Bool(*value),
            },
            ExprKind::Name(name) => self.name(None, &name.text, depth)?,
            ExprKind::SelfValue => self.variable("self").ok_or("There is no self here.")?,
            ExprKind::Get { object, name } => {
                if let ExprKind::Name(of) = &object.kind && self.variable(&of.text).is_none() {
                    if let Some(carries) = self.debugged.case(&of.text, &name.text) {
                        return Ok(Term::Case { name: format!("{}.{}", of.text, name.text), carries });
                    }
                    // A constant of this name, or one in a module of this name.
                    return match self.name(None, &of.text, depth) {
                        Ok(of) => Ok(Term::Field(Box::new(of), name.text.clone())),
                        Err(why) => self.name(Some(&of.text), &name.text, depth).map_err(|_| why),
                    };
                }
                Term::Field(boxed(object)?, name.text.clone())
            }
            ExprKind::Index { object, index, fallback: None } => Term::Item(boxed(object)?, boxed(index)?),
            ExprKind::Array { elements } => Term::List(elements.iter().map(|element| self.term(element, depth + 1)).collect::<Result<_, _>>()?),
            ExprKind::WordList(words) => Term::List(words.iter().cloned().map(Term::Text).collect()),
            ExprKind::Range { inclusive, start, end, .. } => Term::Range { start: boxed(start)?, end: boxed(end)?, inclusive: *inclusive },
            ExprKind::Membership { value, collection, .. } => Term::In(boxed(value)?, boxed(collection)?),
            ExprKind::Unary { op, operand, .. } => match op {
                UnaryOp::Not => Term::Not(boxed(operand)?),
                UnaryOp::Negate => Term::Negate(boxed(operand)?),
                UnaryOp::BitNot => Term::BitNot(boxed(operand)?),
            },
            ExprKind::Binary { op, left, right, .. } => self.binary(*op, left, right, depth)?,
            ExprKind::Call { key: None, callee, args } => self.call(callee, args, depth)?,
            _ => return Err(RUNS.to_string()),
        })
    }

    fn variable(&self, name: &str) -> Option<Term> {
        // The last of two with one name is the one the place sees.
        self.seen.iter().rev().find(|seen| seen.name == name).map(|seen| match &seen.held {
            Held::Register(register) => Term::Register(*register),
            Held::Making { fields, .. } => Term::Making(fields.iter().map(|field| (field.name.clone(), field.at)).collect()),
        })
    }

    /// A field of `self`, which the language lets an action call by its name alone.
    fn field(&self, name: &str) -> Option<Term> {
        let object = self.variable("self")?;
        let has = match &object {
            Term::Register(register) => self.debugged.has_field(self.function, *register, name),
            Term::Making(fields) => fields.iter().any(|(field, _)| field == name),
            _ => false,
        };
        has.then(|| Term::Field(Box::new(object), name.to_string()))
    }

    fn name(&self, namespace: Option<&str>, name: &str, depth: usize) -> Result<Term, String> {
        if namespace.is_none() && let Some(variable) = self.variable(name).or_else(|| self.field(name)) {
            return Ok(variable);
        }
        let constant = self.source.and_then(|source| self.debugged.constant(source, namespace, name));
        let (source, value) = constant.ok_or_else(|| format!("There is no `{name}` here."))?;
        Names { debugged: self.debugged, function: self.function, seen: &[], source: Some(source) }.term(&value, depth + 1)
    }

    fn binary(&self, op: BinaryOp, left: &Expr, right: &Expr, depth: usize) -> Result<Term, String> {
        let boxed = |of: &Expr| self.term(of, depth + 1).map(Box::new);
        let compare = |op| match op {
            BinaryOp::Equal => Some(Cmp::Eq),
            BinaryOp::NotEqual => Some(Cmp::Ne),
            BinaryOp::Less => Some(Cmp::Lt),
            BinaryOp::LessEqual => Some(Cmp::Le),
            BinaryOp::Greater => Some(Cmp::Gt),
            BinaryOp::GreaterEqual => Some(Cmp::Ge),
            _ => None,
        };
        if let Some(cmp) = compare(op) {
            // `0 < x < 10` has the comparison before on its left (#1536).
            if op.ascends().is_some() && let ExprKind::Binary { op: before, .. } = &left.kind && before.ascends().is_some() {
                let right = self.term(right, depth + 1)?;
                return Ok(match self.term(left, depth + 1)? {
                    Term::Chain(first, mut rest) => {
                        rest.push((cmp, right));
                        Term::Chain(first, rest)
                    }
                    Term::Compare(before, first, second) => Term::Chain(first, vec![(before, *second), (cmp, right)]),
                    other => Term::Compare(cmp, Box::new(other), Box::new(right)),
                });
            }
            return Ok(Term::Compare(cmp, boxed(left)?, boxed(right)?));
        }
        let arithmetic = match op {
            BinaryOp::And => return Ok(Term::Both(boxed(left)?, boxed(right)?)),
            BinaryOp::Or => return Ok(Term::Either(boxed(left)?, boxed(right)?)),
            BinaryOp::Add => Arithmetic::Add,
            BinaryOp::Subtract => Arithmetic::Subtract,
            BinaryOp::Multiply => Arithmetic::Multiply,
            BinaryOp::Divide => Arithmetic::Divide,
            BinaryOp::Remainder => Arithmetic::Remainder,
            BinaryOp::BitAnd => Arithmetic::And,
            BinaryOp::BitOr => Arithmetic::Or,
            BinaryOp::BitXor => Arithmetic::Xor,
            BinaryOp::ShiftLeft => Arithmetic::ShiftLeft,
            BinaryOp::ShiftRight => Arithmetic::ShiftRight,
            BinaryOp::ShiftRightUnsigned => Arithmetic::ShiftRightUnsigned,
            _ => return Err(RUNS.to_string()),
        };
        Ok(Term::Arithmetic(arithmetic, boxed(left)?, boxed(right)?))
    }

    /// The calls that run nothing of the program. An object may have an action of the same name: [`Term`] refuses it.
    fn call(&self, callee: &Expr, args: &[Argument], depth: usize) -> Result<Term, String> {
        let boxed = |of: &Expr| self.term(of, depth + 1).map(Box::new);
        match (&callee.kind, args) {
            (ExprKind::Get { object, name }, []) => Ok(match name.text.as_str() {
                "size" => Term::Size(boxed(object)?),
                "length" => Term::Length(boxed(object)?),
                "int" => Term::Convert(Scalar::Int, boxed(object)?),
                "float" => Term::Convert(Scalar::Float, boxed(object)?),
                "rat" => Term::Convert(Scalar::Rat, boxed(object)?),
                _ => return Err(RUNS.to_string()),
            }),
            (ExprKind::Name(name), [value]) if name.text == "byte" && value.name.is_none() => Ok(Term::Byte(boxed(&value.value)?)),
            (ExprKind::Name(name), [over, under]) if name.text == "rat" && over.name.is_none() && under.name.is_none() => {
                Ok(Term::Ratio(boxed(&over.value)?, boxed(&under.value)?))
            }
            _ => Err(RUNS.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Piece, pieces};

    #[test]
    fn a_message_is_text_and_expressions() {
        let read = |message: &str| {
            pieces(message).map(|pieces| pieces.into_iter().map(|piece| match piece {
                Piece::Text(text) => text,
                Piece::Term(term) => format!("<{term}>"),
            }).collect::<String>())
        };
        for (message, expected) in [
            ("", ""), ("plain", "plain"), ("a {b} c{d}", "a <b> c<d>"), ("{{a}} {b}", "{a} <b>"), ("{names[\"}\"]}!", "<names[\"}\"]>!"), ("{a +}", "<a +>"), ("ж{ж}", "ж<ж>"),
        ] {
            assert_eq!(read(message).unwrap(), expected, "{message}");
        }
        for (message, why) in [("a { b", "A `{` is not closed: write `{{` for a brace."), ("a } b", "A `}` stands alone: write `}}` for a brace.")] {
            assert_eq!(read(message).unwrap_err(), why, "{message}");
        }
    }
}
