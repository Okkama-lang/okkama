//! What a debugger works out in a stopped run (#1873): names, fields, items, literals and operators.
//!
//! Nothing of the program runs for it, and nothing is made in its heap: an action, a view or a native has no form here. The work is
//! bounded by the values it reads, for a term has no loops. Operators are those of the language, with its rule that two
//! operands are of one type.

use super::{Path, Shown, Stopped};
use crate::dump::{Part, float_text};
use crate::ops::{self, MapValue};
use crate::word::Word;
use okkama_runtime_core::ops::{Cmp, FloatOp, IntOp, IntUnOp, RatOp, Scalar};
use okkama_runtime_core::testing::{char_literal, literal};
use okkama_runtime_core::{IntValue, Value, ops as values};
use okkama_sparrow::{Type, TypeRef};
use std::rc::Rc;

/// An expression whose names have been found. It belongs to one function and one instruction of it.
#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    Int(IntValue),
    Float(f64),
    Bool(bool),
    Char(char),
    Text(String),
    /// A case of an enum, `Status.paid`. `carries`: it has data, so only its name can be compared.
    Case { name: String, carries: bool },
    /// What a name stands for.
    Register(u32),
    /// The object a constructor makes: for each field the register of its value and the one that says whether it is bound.
    Making(Vec<(String, Option<(u32, u32)>)>),
    Field(Box<Term>, String),
    Item(Box<Term>, Box<Term>),
    List(Vec<Term>),
    Range { start: Box<Term>, end: Box<Term>, inclusive: bool },
    Not(Box<Term>),
    Negate(Box<Term>),
    BitNot(Box<Term>),
    Both(Box<Term>, Box<Term>),
    Either(Box<Term>, Box<Term>),
    Compare(Cmp, Box<Term>, Box<Term>),
    /// `0 < x <= 9`: each operand once.
    Chain(Box<Term>, Vec<(Cmp, Term)>),
    Arithmetic(Arithmetic, Box<Term>, Box<Term>),
    In(Box<Term>, Box<Term>),
    /// `size()` of an array or a map.
    Size(Box<Term>),
    /// `length()` of a string.
    Length(Box<Term>),
    Convert(Scalar, Box<Term>),
    Byte(Box<Term>),
    Ratio(Box<Term>, Box<Term>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arithmetic {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    And,
    Or,
    Xor,
    ShiftLeft,
    ShiftRight,
    ShiftRightUnsigned,
}

impl Arithmetic {
    fn symbol(self) -> &'static str {
        match self {
            Self::Add => "+",
            Self::Subtract => "-",
            Self::Multiply => "*",
            Self::Divide => "/",
            Self::Remainder => "%",
            Self::And => "&",
            Self::Or => "|",
            Self::Xor => "^",
            Self::ShiftLeft => "<<",
            Self::ShiftRight => ">>",
            Self::ShiftRightUnsigned => ">>>",
        }
    }
}

/// What a term is.
enum Found {
    /// A value of the program that has parts, and where it is when somebody will ask for them.
    Held { word: Word, ty: TypeRef, path: Option<Path> },
    /// One that has none, or has been worked out.
    Plain(Value),
    /// A case of an enum. `word`: of a value of the program, with what it carries.
    Case { name: String, carries: bool, word: Option<(Word, TypeRef, Option<Path>)> },
    List(Vec<Found>),
    Range(IntValue, IntValue, bool),
    Making(Vec<(String, Option<(u32, u32)>)>),
}

type Outcome<T> = Result<T, String>;

const MAKING: &str = "The object is still being made: only its fields can be read.";

impl Stopped<'_> {
    /// The value of `term` in frame `frame`, its text no longer than `limit`; where it is, when it has parts.
    pub fn work_out(&self, task: Option<u64>, frame: usize, term: &Term, limit: usize) -> Outcome<(Shown, Option<Path>)> {
        let eval = Eval { stopped: self, task, frame, paths: true };
        let plain = |text: String, ty: &str| Shown { text, ty: ty.to_string(), parts: 0, destroyed: false };
        Ok(match eval.term(term)? {
            Found::Held { word, ty, path } | Found::Case { word: Some((word, ty, path)), .. } => (self.shown(&Part::Value(word, ty), limit), path),
            Found::Plain(value) => (plain(cut(text(&value), limit), kind(&value)), None),
            Found::Case { name, .. } => {
                let ty = name.split('.').next().unwrap_or_default().to_string();
                (plain(name, &ty), None)
            }
            Found::Range(start, end, inclusive) => (plain(format!("{start}{}{end}", if inclusive { "..=" } else { ".." }), "range"), None),
            Found::List(_) => return Err("A list can only stand after `in`.".to_string()),
            Found::Making(_) => return Err(MAKING.to_string()),
        })
    }

    /// Whether the condition `term` holds in the innermost frame.
    pub fn holds(&self, term: &Term) -> Outcome<bool> {
        let eval = Eval { stopped: self, task: None, frame: 0, paths: false };
        eval.truth(term)
    }

    /// The value of `term` in the innermost frame as a message has it: a string without its quotes.
    pub fn says(&self, term: &Term, limit: usize) -> Outcome<String> {
        let eval = Eval { stopped: self, task: None, frame: 0, paths: false };
        match eval.term(term)? {
            Found::Plain(Value::Str(text)) => Ok(cut(text.to_string(), limit)),
            Found::Plain(Value::Char(value)) => Ok(value.to_string()),
            _ => self.work_out(None, 0, term, limit).map(|(shown, _)| shown.text),
        }
    }
}

struct Eval<'a, 's> {
    stopped: &'a Stopped<'s>,
    task: Option<u64>,
    frame: usize,
    /// Somebody asks for the parts of the result, so where it is matters. An entry of a map is counted for it.
    paths: bool,
}

impl Eval<'_, '_> {
    fn term(&self, term: &Term) -> Outcome<Found> {
        let plain = |value| Ok(Found::Plain(value));
        match term {
            Term::Int(value) => plain(Value::Int(value.clone())),
            Term::Float(value) => plain(Value::Float(*value)),
            Term::Bool(value) => plain(Value::Bool(*value)),
            Term::Char(value) => plain(Value::Char(*value)),
            Term::Text(value) => plain(Value::Str(Rc::from(value.as_str()))),
            Term::Case { name, carries } => Ok(Found::Case { name: name.clone(), carries: *carries, word: None }),
            Term::Register(register) => self.register(*register),
            Term::Making(fields) => Ok(Found::Making(fields.clone())),
            Term::Field(of, name) => self.field(self.term(of)?, name),
            Term::Item(of, index) => self.item(self.term(of)?, &self.term(index)?),
            Term::List(items) => items.iter().map(|item| self.term(item)).collect::<Outcome<_>>().map(Found::List),
            Term::Range { start, end, inclusive } => match (self.plain(start)?, self.plain(end)?) {
                (Value::Int(start), Value::Int(end)) => Ok(Found::Range(start, end, *inclusive)),
                _ => Err("A range goes from an int to an int.".to_string()),
            },
            Term::Not(of) => plain(Value::Bool(!self.truth(of)?)),
            Term::Negate(of) => negate(&self.plain(of)?).map(Found::Plain),
            Term::BitNot(of) => match self.plain(of)? {
                value @ Value::Int(_) => done(values::int_unary(IntUnOp::Not, &value)),
                value @ Value::Byte(_) => done(values::byte_not(&value)),
                value => Err(format!("`~` takes an int or a byte, and this is {}.", kind(&value))),
            }.map(Found::Plain),
            Term::Both(left, right) => plain(Value::Bool(self.truth(left)? && self.truth(right)?)),
            Term::Either(left, right) => plain(Value::Bool(self.truth(left)? || self.truth(right)?)),
            Term::Compare(op, left, right) => plain(Value::Bool(self.compare(*op, &self.term(left)?, &self.term(right)?)?)),
            Term::Chain(first, rest) => {
                let mut left = self.term(first)?;
                for (op, right) in rest {
                    let right = self.term(right)?;
                    if !self.compare(*op, &left, &right)? {
                        return plain(Value::Bool(false));
                    }
                    left = right;
                }
                plain(Value::Bool(true))
            }
            Term::Arithmetic(op, left, right) => arithmetic(*op, &self.plain(left)?, &self.plain(right)?).map(Found::Plain),
            Term::In(value, collection) => plain(Value::Bool(self.holds(&self.term(value)?, &self.term(collection)?)?)),
            Term::Size(of) => {
                let found = self.term(of)?;
                let size = match &found {
                    Found::Held { word, ty, .. } if matches!(self.stopped.values().kind(*word, *ty), "array" | "map") => self.stopped.values().size(*word, *ty),
                    Found::List(items) => items.len(),
                    _ => return Err(format!("Only an array and a map have a size() here, and this is {}.", self.type_of(&found))),
                };
                plain(Value::Int(IntValue::from_i64(size as i64)))
            }
            Term::Length(of) => match self.plain(of)? {
                Value::Str(text) => plain(Value::Int(IntValue::from_i64(text.chars().count() as i64))),
                value => Err(format!("Only a string has a length() here, and this is {}.", kind(&value))),
            },
            Term::Convert(to, of) => done(values::convert(&self.plain(of)?, *to)).map(Found::Plain),
            Term::Byte(of) => match self.plain(of)? {
                value @ Value::Byte(_) => plain(value),
                value => done(values::byte_from(&value, None)).map(Found::Plain),
            },
            Term::Ratio(over, under) => ratio(&self.plain(over)?, &self.plain(under)?).map(Found::Plain),
        }
    }

    fn register(&self, register: u32) -> Outcome<Found> {
        let path = Path { task: self.task, frame: self.frame, register, parts: Vec::new() };
        match self.stopped.part(&path) {
            Some(Part::Value(word, ty)) => Ok(self.found(word, ty, Some(path))),
            _ => Err("It has no value here.".to_string()),
        }
    }

    fn found(&self, word: Word, ty: TypeRef, path: Option<Path>) -> Found {
        let values = self.stopped.values();
        if let Some(value) = values.plain(word, ty) {
            return Found::Plain(value);
        }
        let path = path.filter(|_| self.paths);
        match values.case_name(word, ty) {
            Some((name, carries)) => Found::Case { name, carries, word: Some((word, ty, path)) },
            None => Found::Held { word, ty, path },
        }
    }

    fn plain(&self, term: &Term) -> Outcome<Value> {
        match self.term(term)? {
            Found::Plain(value) => Ok(value),
            Found::Making(_) => Err(MAKING.to_string()),
            other => Err(format!("This operator takes no {}.", self.type_of(&other))),
        }
    }

    fn truth(&self, term: &Term) -> Outcome<bool> {
        match self.term(term)? {
            Found::Plain(Value::Bool(value)) => Ok(value),
            other => Err(format!("This must be a bool, and it is {}.", self.type_of(&other))),
        }
    }

    fn type_of(&self, found: &Found) -> String {
        match found {
            Found::Held { word, ty, .. } => self.stopped.values().type_name(*word, *ty),
            Found::Plain(value) => kind(value).to_string(),
            Found::Case { name, .. } => name.split('.').next().unwrap_or_default().to_string(),
            Found::List(_) => "list".to_string(),
            Found::Range(..) => "range".to_string(),
            Found::Making(_) => "an object in the making".to_string(),
        }
    }

    fn field(&self, of: Found, name: &str) -> Outcome<Found> {
        let values = self.stopped.values();
        let (word, ty, path) = match &of {
            Found::Held { word, ty, path } | Found::Case { word: Some((word, ty, path)), .. } if values.has_fields(*word, *ty) => (*word, *ty, path),
            Found::Making(fields) => {
                let (_, at) = fields.iter().find(|(field, _)| field == name).ok_or_else(|| format!("The object has no field `{name}`."))?;
                return match at {
                    Some((value, bound)) if self.stopped.is_true(self.task, self.frame, *bound) => self.register(*value),
                    _ => Err(format!("`{name}` is not bound yet.")),
                };
            }
            _ => return Err(format!("{} has no field `{name}`.", self.type_of(&of))),
        };
        let parts = values.parts(word, ty, 0, usize::MAX, 0);
        match parts.into_iter().enumerate().find(|(_, (part, _))| part == name) {
            Some((index, (_, Part::Value(word, ty)))) => Ok(self.found(word, ty, path.as_ref().map(|path| inner(path, index)))),
            Some((_, (_, Part::Unbound(_)))) => Err(format!("`{name}` is not bound yet.")),
            _ => Err(format!("{} has no field `{name}`.", self.type_of(&of))),
        }
    }

    fn item(&self, of: Found, index: &Found) -> Outcome<Found> {
        let values = self.stopped.values();
        let Found::Held { word, ty, path } = &of else { return Err(format!("{} has no items.", self.type_of(&of))) };
        let at = |index: usize, part: Part| match part {
            Part::Value(word, ty) => Ok(self.found(word, ty, path.as_ref().map(|path| inner(path, index)))),
            _ => Err("It has no value.".to_string()),
        };
        match values.kind(*word, *ty) {
            "array" => {
                let Found::Plain(Value::Int(index)) = index else { return Err(format!("The index of an array is an int, and this is {}.", self.type_of(index))) };
                let size = values.size(*word, *ty);
                let place = index.to_i64().and_then(|index| usize::try_from(index).ok()).filter(|&index| index < size);
                let place = place.ok_or_else(|| format!("The index {index} is out of the bounds of an array of {size}."))?;
                at(place, values.parts(*word, *ty, place, 1, 0).remove(0).1)
            }
            "map" => {
                let (place, part) = self.entry(*word, *ty, index, path.is_some())?.ok_or("The map has no such key.")?;
                at(place, part)
            }
            _ => Err(format!("{} has no items.", self.type_of(&of))),
        }
    }

    /// The entry of a map with this key, and the place it has when it is `counted`.
    fn entry(&self, map: Word, ty: TypeRef, key: &Found, counted: bool) -> Outcome<Option<(usize, Part)>> {
        let runtime = self.stopped.runtime;
        let (map, key_ty, value_ty) = self.stopped.values().map(map, ty).ok_or("It is no map.")?;
        let entries = &runtime.heap.payload::<MapValue>(map).ok_or("It is no map.")?.entries;
        let found = match (key, runtime.loaded.program.ty(key_ty)) {
            (Found::Plain(Value::Str(text)), Some(Type::Str)) => entries.get_text(text),
            (Found::Plain(Value::Int(value)), Some(Type::Int)) => match value.to_i64() {
                Some(value) => entries.get(&ops::Key::Small(value)),
                None => entries.values().find(|entry| runtime.int_value(entry.0) == *value),
            },
            _ => {
                let mut found = None;
                for entry in entries.values() {
                    if self.compare(Cmp::Eq, &self.found(entry.0, key_ty, None), key)? {
                        found = Some(entry);
                        break;
                    }
                }
                found
            }
        };
        let place = |key: Word| if counted { entries.values().position(|entry| entry.0 == key).unwrap_or(0) } else { 0 };
        Ok(found.map(|&(key, value)| (place(key), Part::Value(value, value_ty))))
    }

    fn holds(&self, value: &Found, collection: &Found) -> Outcome<bool> {
        let values = self.stopped.values();
        match collection {
            Found::List(items) => {
                for item in items {
                    if self.compare(Cmp::Eq, item, value)? {
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Found::Range(start, end, inclusive) => within(value, start, end, *inclusive).ok_or_else(|| format!("A range holds ints, and this is {}.", self.type_of(value))),
            Found::Held { word, ty, .. } => match values.kind(*word, *ty) {
                "array" => {
                    for (word, ty) in values.items(*word, *ty) {
                        if self.compare(Cmp::Eq, &self.found(word, ty, None), value)? {
                            return Ok(true);
                        }
                    }
                    Ok(false)
                }
                "map" => self.entry(*word, *ty, value, false).map(|entry| entry.is_some()),
                "range" => {
                    let range = self.stopped.runtime.heap.payload::<ops::RangeValue>(*word).ok_or("It is no range.")?;
                    let bound = |word| self.stopped.runtime.int_value(word);
                    within(value, &bound(range.start), &bound(range.end), range.inclusive).ok_or_else(|| format!("A range holds ints, and this is {}.", self.type_of(value)))
                }
                _ => Err(format!("`in` does not look into {} here.", self.type_of(collection))),
            },
            _ => Err(format!("`in` does not look into {} here.", self.type_of(collection))),
        }
    }

    fn compare(&self, op: Cmp, left: &Found, right: &Found) -> Outcome<bool> {
        let equality = matches!(op, Cmp::Eq | Cmp::Ne);
        let differ = || format!("`{}` takes two values of one type, and these are {} and {}.", symbol(op), self.type_of(left), self.type_of(right));
        let equal = match (left, right) {
            (Found::Plain(left), Found::Plain(right)) => {
                let result = match (left, right) {
                    (Value::Int(_), Value::Int(_)) => values::int_compare(op, left, right),
                    (Value::Float(_), Value::Float(_)) => values::float_compare(op, left, right),
                    (Value::Rat(_), Value::Rat(_)) => values::rat_compare(op, left, right),
                    (Value::Str(_), Value::Str(_)) => values::string_compare(op, left, right),
                    (Value::Byte(_), Value::Byte(_)) | (Value::Char(_), Value::Char(_)) => values::scalar_compare(op, left, right),
                    (Value::Bool(_), Value::Bool(_)) if equality => values::bool_compare(op, left, right),
                    _ => return Err(differ()),
                };
                return Ok(matches!(done(result)?, Value::Bool(true)));
            }
            _ if !equality => return Err(differ()),
            (Found::Held { word: a, ty: x, .. }, Found::Held { word: b, ty: y, .. }) if x == y => ops::equal(self.stopped.runtime, *a, *b, *x)?,
            (Found::Case { name: a, carries: more, word: x }, Found::Case { name: b, word: y, .. }) => match (x, y) {
                (Some((a, x, _)), Some((b, y, _))) if x == y => ops::equal(self.stopped.runtime, *a, *b, *x)?,
                _ if a.split('.').next() != b.split('.').next() => return Err(differ()),
                _ if a == b && *more => return Err(format!("{a} carries data: compare its fields.")),
                _ => a == b,
            },
            _ => return Err(differ()),
        };
        Ok(equal == (op == Cmp::Eq))
    }
}

fn inner(path: &Path, index: usize) -> Path {
    let mut inner = path.clone();
    inner.parts.push(index);
    inner
}

fn within(value: &Found, start: &IntValue, end: &IntValue, inclusive: bool) -> Option<bool> {
    let Found::Plain(Value::Int(value)) = value else { return None };
    let order = okkama_runtime_core::integer::compare;
    let above = order(start, value).is_le();
    Some(above && if inclusive { order(value, end).is_le() } else { order(value, end).is_lt() })
}

fn kind(value: &Value) -> &'static str {
    match value {
        Value::Int(_) => "int",
        Value::Float(_) => "float",
        Value::Rat(_) => "rat",
        Value::Bool(_) => "bool",
        Value::Byte(_) => "byte",
        Value::Char(_) => "char",
        Value::Str(_) => "string",
        _ => "value",
    }
}

fn text(value: &Value) -> String {
    match value {
        Value::Int(value) => value.to_string(),
        Value::Float(value) => float_text(*value),
        Value::Rat(value) => value.to_string(),
        Value::Bool(value) => value.to_string(),
        Value::Byte(value) => value.to_string(),
        Value::Char(value) => char_literal(*value),
        Value::Str(value) => literal(value),
        _ => String::new(),
    }
}

/// As [`crate::dump::Values::alone`] cuts a text.
fn cut(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        text.truncate(text.floor_char_boundary(limit));
        text.push_str("...");
    }
    text
}

fn symbol(op: Cmp) -> &'static str {
    match op {
        Cmp::Eq => "==",
        Cmp::Ne => "!=",
        Cmp::Lt => "<",
        Cmp::Le => "<=",
        Cmp::Gt => ">",
        Cmp::Ge => ">=",
    }
}

fn done(result: values::Result<Value>) -> Outcome<Value> {
    result.map_err(|fault| match fault {
        values::Fault::Trap(message) | values::Fault::Invalid(message) | values::Fault::Unsupported(message) => message,
    })
}

fn negate(value: &Value) -> Outcome<Value> {
    done(match value {
        Value::Int(_) => values::int_unary(IntUnOp::Neg, value),
        Value::Byte(_) => values::int_unary(IntUnOp::Neg, &done(values::convert(value, Scalar::Int))?),
        Value::Float(_) => values::float_op(FloatOp::Neg, &[value]),
        Value::Rat(_) => values::rat_op(RatOp::Neg, &[value]),
        _ => return Err(format!("`-` takes a number, and this is {}.", kind(value))),
    })
}

fn ratio(over: &Value, under: &Value) -> Outcome<Value> {
    let int = |value: &Value| match value {
        Value::Int(_) => Ok(value.clone()),
        Value::Byte(_) => done(values::convert(value, Scalar::Int)),
        _ => Err(format!("rat(…) takes ints, and this is {}.", kind(value))),
    };
    done(values::rat_op(RatOp::New, &[&int(over)?, &int(under)?]))
}

fn arithmetic(op: Arithmetic, left: &Value, right: &Value) -> Outcome<Value> {
    use Arithmetic as A;
    let refused = || Err(format!("`{}` does not take {} and {}.", op.symbol(), kind(left), kind(right)));
    let whole = match op {
        A::Add => Some(IntOp::Add),
        A::Subtract => Some(IntOp::Sub),
        A::Multiply => Some(IntOp::Mul),
        A::Remainder => Some(IntOp::Mod),
        A::And => Some(IntOp::And),
        A::Or => Some(IntOp::Or),
        A::Xor => Some(IntOp::Xor),
        A::ShiftLeft => Some(IntOp::Shl),
        A::ShiftRight => Some(IntOp::Shr),
        A::ShiftRightUnsigned => Some(IntOp::Ushr),
        A::Divide => None,
    };
    let bits = matches!(op, A::And | A::Or | A::Xor | A::ShiftLeft | A::ShiftRight | A::ShiftRightUnsigned);
    done(match (left, right, whole) {
        (Value::Int(_), Value::Int(_), Some(op)) => values::int_binary(op, left, right),
        (Value::Byte(_), Value::Byte(_), Some(op)) if matches!(op, IntOp::And | IntOp::Or | IntOp::Xor) => values::byte_binary(op, left, right),
        (Value::Byte(_), Value::Int(_), Some(op)) if matches!(op, IntOp::Shl | IntOp::Shr | IntOp::Ushr) => values::byte_binary(op, left, right),
        (Value::Byte(_), Value::Byte(_), Some(op)) if !bits => {
            let int = |value| done(values::convert(value, Scalar::Int));
            values::int_binary(op, &int(left)?, &int(right)?)
        }
        (Value::Int(_), Value::Int(_), None) | (Value::Byte(_), Value::Byte(_), None) => return ratio(left, right),
        (Value::Str(_), Value::Str(_), _) if op == A::Add => values::concat(left, right),
        (Value::Float(_), Value::Float(_), _) if !bits => values::float_op(match op {
            A::Add => FloatOp::Add,
            A::Subtract => FloatOp::Sub,
            A::Multiply => FloatOp::Mul,
            A::Divide => FloatOp::Div,
            _ => FloatOp::Mod,
        }, &[left, right]),
        (Value::Rat(_), Value::Rat(_), _) if !bits => values::rat_op(match op {
            A::Add => RatOp::Add,
            A::Subtract => RatOp::Sub,
            A::Multiply => RatOp::Mul,
            A::Divide => RatOp::Div,
            _ => RatOp::Mod,
        }, &[left, right]),
        _ => return refused(),
    })
}
