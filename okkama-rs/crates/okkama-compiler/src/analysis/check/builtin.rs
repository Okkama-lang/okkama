//! Builtin-действия значений (§6.6) и явные приведения (§6.6.1).
//!
//! Таблица действий: категория получателя,
//! точная арность, параметры той же категории (`same`) без расширения,
//! только позиционные аргументы.

use super::Checker;
use super::expected::Expected;
use super::expr::equality_kind;
use crate::analysis::thir::{
    Builtin, Callee, CastPart, CastTarget, CompareKind, CompareOp, Expr, ExprKind,
};
use crate::analysis::registry::Standard;
use crate::analysis::ty::{ObjectId, Ty};
use crate::source::Span;
use crate::syntax::ast;

/// Параметр builtin-действия.
#[derive(Clone)]
enum Param {
    /// Тип категории получателя.
    Same,
    Exact(Ty),
    /// Любой скалярный ключ словаря.
    Key,
    /// Элемент массива-получателя (`contains`, `index_of`).
    Element,
    /// A value stored as an element (`replaced`, #250): the element type,
    /// reached by the boundary rules of an action parameter (a role wraps
    /// its implementer, `any` boxes).
    Stored,
}

impl Param {
    // #1586: the concrete contract shared by calls and delegation. Untyped
    // collection literals have no exact element/key contract.
    fn exact_type(&self, receiver: &Ty) -> Option<Ty> {
        match self {
            Self::Same => Some(receiver.clone()),
            Self::Exact(ty) => Some(ty.clone()),
            Self::Key => match receiver {
                Ty::Map(key, _) if **key != Ty::Never => Some((**key).clone()),
                _ => None,
            },
            Self::Element | Self::Stored => match receiver {
                Ty::Array(element) if **element != Ty::Never => Some((**element).clone()),
                _ => None,
            },
        }
    }
}

/// Битовые действия `int`/`byte`.
const BIT_ACTIONS: [&str; 7] = [
    "bit_count",
    "leading_zeros",
    "trailing_zeros",
    "rotate_left",
    "rotate_right",
    "reverse_bits",
    "swap_bytes",
];

fn compare_kind(ty: &Ty) -> Option<CompareKind> {
    match ty {
        Ty::Int => Some(CompareKind::Int),
        Ty::Byte => Some(CompareKind::Byte),
        Ty::Float => Some(CompareKind::Float),
        Ty::Rat => Some(CompareKind::Rat),
        Ty::Str => Some(CompareKind::Str),
        Ty::Char => Some(CompareKind::Char),
        _ => None,
    }
}

fn ordering(name: &str) -> Option<CompareOp> {
    match name {
        "less" => Some(CompareOp::Lt),
        "less_or_equal" => Some(CompareOp::Le),
        "greater" => Some(CompareOp::Gt),
        "greater_or_equal" => Some(CompareOp::Ge),
        _ => None,
    }
}

/// `Maybe<T>`: the enum of the prelude, first in the registry.
fn maybe(ty: Ty) -> Ty {
    Ty::Variant(crate::analysis::ty::EnumId(0), vec![ty])
}

fn cast_target(name: &str) -> Option<CastTarget> {
    match name {
        "int" => Some(CastTarget::Int),
        "byte" => Some(CastTarget::Byte),
        "float" => Some(CastTarget::Float),
        "rat" => Some(CastTarget::Rat),
        "string" => Some(CastTarget::Str),
        "char" => Some(CastTarget::Char),
        _ => None,
    }
}

/// Every name of a builtin action, of any receiver. `signature` answers only these, so an action added to its table
/// and not here is refused everywhere and its own tests fail; `actions` lists a receiver's from them (#1196).
const NAMES: [&str; 80] = [
    "abs",
    "atan2",
    "bit_count",
    "byte",
    "cancel",
    "cancelled",
    "ceil",
    "char",
    "characters",
    "chomp",
    "clamp",
    "code",
    "contains",
    "cos",
    "cursor",
    "denominator",
    "done",
    "drop",
    "empty",
    "ends_with",
    "exp",
    "find",
    "find_last",
    "finite",
    "first",
    "float",
    "floor",
    "greater",
    "greater_or_equal",
    "has",
    "index_of",
    "int",
    "item",
    "join",
    "keys",
    "last",
    "leading_zeros",
    "length",
    "less",
    "less_or_equal",
    "ln",
    "log10",
    "log2",
    "lower",
    "max",
    "min",
    "nan",
    "numerator",
    "order",
    "ordering",
    "pow",
    "rat",
    "removed_at",
    "repeat",
    "replace",
    "replace_first",
    "replaced",
    "reverse_bits",
    "reversed",
    "rotate_left",
    "rotate_right",
    "round",
    "sign",
    "sin",
    "size",
    "slice",
    "split",
    "sqrt",
    "starts_with",
    "string",
    "swap_bytes",
    "take",
    "tan",
    "trailing_zeros",
    "trim",
    "trim_end",
    "trim_start",
    "trunc",
    "upper",
    "values",
];

/// The signature of a builtin action: its parameters and result (`None`: no such action). The one table of the
/// builtin actions: the checker, the "no builtin action" message and `okkama man` read it (#1196).
fn signature(standard: &Standard, receiver: &Ty, name: &str) -> Option<(Builtin, Vec<Param>, Option<Ty>)> {
    if NAMES.binary_search(&name).is_err() {
        return None;
    }
    let int = || Param::Exact(Ty::Int);
    let string = || Param::Exact(Ty::Str);
    let order = standard.order.map(Ty::Enum);
    Some(match (receiver, name) {
        (Ty::Array(_), "size") => (Builtin::ArraySize, vec![], Some(Ty::Int)),
        (Ty::Array(_), "slice") => (
            Builtin::ArraySlice,
            vec![int(), int()],
            Some(receiver.clone()),
        ),
        (Ty::Array(_), "join") => (Builtin::ArrayJoin, vec![string()], Some(Ty::Str)),
        (Ty::Array(element), "item") => {
            (Builtin::ArrayItem, vec![int()], Some((**element).clone()))
        }
        (Ty::Array(element), "first") => {
            (Builtin::ArrayFirst, vec![], Some((**element).clone()))
        }
        (Ty::Array(element), "last") => (Builtin::ArrayLast, vec![], Some((**element).clone())),
        (Ty::Array(element), "cursor") => {
            let cursor = standard.cursor?;
            (
                Builtin::ArrayCursor,
                vec![],
                Some(Ty::Role(cursor, vec![(**element).clone()])),
            )
        }
        (Ty::Array(_), "ordering") => (Builtin::ArrayOrdering, vec![], Some(receiver.clone())),
        // Search and shape (#211): equality is that of `==`.
        (Ty::Array(element), "contains" | "index_of") => {
            // Availability is separate from semantic equality at the call.
            let kind = equality_kind(element).unwrap_or(CompareKind::Value);
            if name == "contains" {
                (Builtin::ArrayContains(kind), vec![Param::Element], Some(Ty::Bool))
            } else {
                (Builtin::ArrayIndexOf(kind), vec![Param::Element], Some(maybe(Ty::Int)))
            }
        }
        (Ty::Array(_), "reversed") => (Builtin::ArrayReversed, vec![], Some(receiver.clone())),
        (Ty::Array(_), "take") => (Builtin::ArrayTake, vec![int()], Some(receiver.clone())),
        (Ty::Array(_), "drop") => (Builtin::ArrayDrop, vec![int()], Some(receiver.clone())),
        (Ty::Array(_), "replaced") => {
            (Builtin::ArrayReplaced, vec![int(), Param::Stored], Some(receiver.clone()))
        }
        (Ty::Array(_), "removed_at") => (Builtin::ArrayRemovedAt, vec![int()], Some(receiver.clone())),
        (Ty::Map(..), "size") => (Builtin::MapSize, vec![], Some(Ty::Int)),
        (Ty::Map(..), "has") => (Builtin::MapHas, vec![Param::Key], Some(Ty::Bool)),
        (Ty::Map(key, _), "keys") => {
            (Builtin::MapKeys, vec![], Some(Ty::array((**key).clone())))
        }
        (Ty::Map(_, value), "values") => (
            Builtin::MapValues,
            vec![],
            Some(Ty::array((**value).clone())),
        ),
        (Ty::Str, "length") => (Builtin::StrLength, vec![], Some(Ty::Int)),
        (Ty::Str, "empty") => (Builtin::StrEmpty, vec![], Some(Ty::Bool)),
        (Ty::Str, "slice") => (Builtin::StrSlice, vec![int(), int()], Some(Ty::Str)),
        (Ty::Str, "split") => (
            Builtin::StrSplit,
            vec![Param::Same],
            Some(Ty::array(Ty::Str)),
        ),
        (Ty::Str, "replace") => (
            Builtin::StrReplace,
            vec![Param::Same, Param::Same],
            Some(Ty::Str),
        ),
        (Ty::Str, "replace_first") => (
            Builtin::StrReplaceFirst,
            vec![Param::Same, Param::Same],
            Some(Ty::Str),
        ),
        (Ty::Str, "trim") => (Builtin::StrTrim, vec![], Some(Ty::Str)),
        (Ty::Str, "chomp") => (Builtin::StrChomp, vec![], Some(Ty::Str)),
        // Search, edges, case and repetition (#210); characters (#231).
        (Ty::Str, "contains") => (Builtin::StrContains, vec![Param::Same], Some(Ty::Bool)),
        (Ty::Str, "starts_with") => (Builtin::StrStartsWith, vec![Param::Same], Some(Ty::Bool)),
        (Ty::Str, "ends_with") => (Builtin::StrEndsWith, vec![Param::Same], Some(Ty::Bool)),
        (Ty::Str, "find") => (Builtin::StrFind, vec![Param::Same], Some(maybe(Ty::Int))),
        (Ty::Str, "find_last") => (Builtin::StrFindLast, vec![Param::Same], Some(maybe(Ty::Int))),
        (Ty::Str, "trim_start") => (Builtin::StrTrimStart, vec![], Some(Ty::Str)),
        (Ty::Str, "trim_end") => (Builtin::StrTrimEnd, vec![], Some(Ty::Str)),
        (Ty::Str, "lower") => (Builtin::StrLower, vec![], Some(Ty::Str)),
        (Ty::Str, "upper") => (Builtin::StrUpper, vec![], Some(Ty::Str)),
        (Ty::Str, "repeat") => (Builtin::StrRepeat, vec![int()], Some(Ty::Str)),
        (Ty::Str, "characters") => (Builtin::StrCharacters, vec![], Some(Ty::array(Ty::Char))),
        (Ty::Char, "code") => (Builtin::CharCode, vec![], Some(Ty::Int)),
        // Порядок строк — по code point, как у `order()` (#281); `greater`
        // у строк нет.
        (Ty::Str, "less" | "less_or_equal") => (
            Builtin::StrCompare(ordering(name)?),
            vec![Param::Same],
            Some(Ty::Bool),
        ),
        (Ty::Str, "string") => (Builtin::Convert(CastTarget::Str), vec![], Some(Ty::Str)),
        (Ty::Str | Ty::Char | Ty::Int | Ty::Float | Ty::Rat | Ty::Byte, "order") => (
            Builtin::Order(compare_kind(receiver)?),
            vec![Param::Same],
            Some(order?),
        ),
        (
            Ty::Int | Ty::Float | Ty::Rat | Ty::Byte,
            "less" | "less_or_equal" | "greater" | "greater_or_equal",
        ) => (
            Builtin::Compare(compare_kind(receiver)?, ordering(name)?),
            vec![Param::Same],
            Some(Ty::Bool),
        ),
        (Ty::Int | Ty::Float | Ty::Rat | Ty::Byte | Ty::Bool | Ty::Char, cast)
            if cast_target(cast).is_some() =>
        {
            let target = cast_target(cast)?;
            // `bool` and `char` become text only; a `char` comes from an
            // `int` code point (#231).
            let allowed = match receiver {
                Ty::Bool | Ty::Char => target == CastTarget::Str,
                Ty::Int => true,
                _ => target != CastTarget::Char,
            };
            if !allowed {
                return None;
            }
            let ty = match target {
                CastTarget::Int => Ty::Int,
                CastTarget::Byte => Ty::Byte,
                CastTarget::Float => Ty::Float,
                CastTarget::Rat => Ty::Rat,
                CastTarget::Str => Ty::Str,
                CastTarget::Char => Ty::Char,
            };
            (Builtin::Convert(target), vec![], Some(ty))
        }
        (Ty::Int | Ty::Float, "abs") => (Builtin::Abs, vec![], Some(receiver.clone())),
        (Ty::Rat, "abs") => (Builtin::Abs, vec![], Some(Ty::Rat)),
        (Ty::Int | Ty::Float | Ty::Rat, "sign") => (Builtin::Sign, vec![], Some(Ty::Int)),
        // Exact powers (#228): an int stays an int, a rat a rat.
        (Ty::Int, "pow") => (Builtin::Pow, vec![Param::Exact(Ty::Int)], Some(Ty::Int)),
        (Ty::Rat, "pow") => (Builtin::Pow, vec![Param::Exact(Ty::Int)], Some(Ty::Rat)),
        (Ty::Float, "pow") => (Builtin::Pow, vec![Param::Same], Some(Ty::Float)),
        (Ty::Int | Ty::Float, "sqrt") => (Builtin::Sqrt, vec![], Some(Ty::Float)),
        // Elementary functions (#192): intrinsics of every engine. A result
        // must be finite, as every float; x.atan2(y) is the angle of (x, y).
        (
            Ty::Float,
            "floor" | "ceil" | "round" | "trunc" | "exp" | "ln" | "log2" | "log10" | "sin"
            | "cos" | "tan",
        ) => (Builtin::Math(format!("okkama.float.{name}")), vec![], Some(Ty::Float)),
        (Ty::Float, "atan2") => {
            (Builtin::Math("okkama.float.atan2".into()), vec![Param::Same], Some(Ty::Float))
        }
        (Ty::Float, "finite" | "nan") => {
            (Builtin::Math(format!("okkama.float.{name}")), vec![], Some(Ty::Bool))
        }
        (Ty::Int | Ty::Float, "min" | "max") => (
            Builtin::Math(format!("okkama.{}.{name}", if *receiver == Ty::Int { "int" } else { "float" })),
            vec![Param::Same],
            Some(receiver.clone()),
        ),
        (Ty::Int | Ty::Float, "clamp") => (
            Builtin::Math(format!("okkama.{}.clamp", if *receiver == Ty::Int { "int" } else { "float" })),
            vec![Param::Same, Param::Same],
            Some(receiver.clone()),
        ),
        // #743: the parts of the canonical form are ints; the denominator is positive.
        (Ty::Rat, "numerator") => (Builtin::Numerator, vec![], Some(Ty::Int)),
        (Ty::Rat, "denominator") => (Builtin::Denominator, vec![], Some(Ty::Int)),
        (Ty::Int | Ty::Byte, bits) if BIT_ACTIONS.contains(&bits) => {
            let rotates = bits.starts_with("rotate");
            let counts = matches!(bits, "bit_count" | "leading_zeros" | "trailing_zeros");
            (
                Builtin::Bits {
                    name: bits.to_string(),
                    byte: *receiver == Ty::Byte,
                },
                if rotates { vec![int()] } else { vec![] },
                Some(if counts { Ty::Int } else { receiver.clone() }),
            )
        }
        // #1506: cancelling produces no value (it is a statement, as lowering always made it).
        (Ty::Future(_), "cancel") => (Builtin::FutureCancel, vec![], None),
        (Ty::Future(_), "done") => (Builtin::FutureDone, vec![], Some(Ty::Bool)),
        (Ty::Future(_), "cancelled") => (Builtin::FutureCancelled, vec![], Some(Ty::Bool)),
        _ => return None,
    })
}

/// The builtin actions of `receiver`, by name (#1196).
pub fn actions(standard: &Standard, receiver: &Ty) -> Vec<&'static str> {
    NAMES.into_iter().filter(|name| signature(standard, receiver, name).is_some()).collect()
}

/// What a "no builtin action" message adds (#1196): the receiver's actions close to `wanted` (by spelling, by a
/// name of other languages for the same thing, `toUpper` read as `to_upper`), else all of them.
fn known_actions(actions: &[&str], blocks: &[String], wanted: &str) -> String {
    let snake = snake_case(wanted);
    if blocks.contains(&snake) {
        return format!("; \"{snake}\" takes a block: {snake}() -> item {{ … }}");
    }
    let aliases: Vec<&str> =
        ALIASES.iter().filter(|(other, ours)| *other == snake && actions.contains(ours)).map(|(_, ours)| *ours).collect();
    if let [ours, ..] = aliases.as_slice() {
        return format!("; did you mean \"{ours}\"?");
    }
    let mut close: Vec<(usize, &str)> = actions
        .iter()
        .filter_map(|name| {
            let distance = crate::diagnostics::edit_distance(name, &snake);
            let near = distance <= if snake.chars().count() <= 4 { 1 } else { 2 };
            let contained = name.len() >= 4 && snake.len() >= 4 && (name.contains(&*snake) || snake.contains(name));
            (near || contained).then_some((distance, *name))
        })
        .collect();
    close.sort();
    if close.is_empty() {
        let blocks = if blocks.is_empty() { String::new() } else { format!("; with a block: {}", blocks.join(", ")) };
        return if actions.is_empty() { blocks } else { format!("; its builtin actions: {}{blocks}", actions.join(", ")) };
    }
    let mut names: Vec<String> = close.iter().take(3).map(|(_, name)| format!("\"{name}\"")).collect();
    let last = names.pop().unwrap_or_default();
    if names.is_empty() { format!("; did you mean {last}?") } else { format!("; did you mean {} or {last}?", names.join(", ")) }
}

/// Names other languages give the builtin actions (#1196): (theirs, ours).
const ALIASES: [(&str, &str); 20] = [
    ("len", "length"),
    ("size", "length"),
    ("count", "length"),
    ("length", "size"),
    ("len", "size"),
    ("count", "size"),
    ("sort", "ordering"),
    ("sorted", "ordering"),
    ("to_string", "string"),
    ("str", "string"),
    ("at", "item"),
    ("get", "item"),
    ("is_empty", "empty"),
    ("strip", "trim"),
    ("to_lower", "lower"),
    ("to_upper", "upper"),
    ("substring", "slice"),
    ("substr", "slice"),
    // A string has `less` and no `greater`: `a.greater(b)` is `b.less(a)`.
    ("greater", "less"),
    ("greater_or_equal", "less_or_equal"),
];

/// `toUpper` as `to_upper`.
fn snake_case(name: &str) -> String {
    let mut snake = String::new();
    for (index, c) in name.chars().enumerate() {
        if c.is_uppercase() {
            if index > 0 {
                snake.push('_');
            }
            snake.extend(c.to_lowercase());
        } else {
            snake.push(c);
        }
    }
    snake
}

/// One builtin action as `okkama man` shows it (#1196).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltinAction {
    pub name: &'static str,
    /// The parameters, `from is int` (named as the editor's completion names them) or the type alone.
    pub parameters: Vec<String>,
    pub result: String,
    /// One line on what it does, from the editor's completion; may be empty.
    pub summary: String,
    /// The module and type the action needs imported (`compare`, `Order`): an std type it answers or a role its
    /// elements must do.
    pub import: Option<(&'static str, &'static str)>,
    /// What the receiver must be beyond its category, checked after the table (`builtin_call`).
    pub requires: Option<&'static str>,
}

/// A form with a block (`map`, `filter`, …), parsed rather than looked up in the table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockForm {
    pub name: String,
    /// `find() -> item { … }`.
    pub shape: String,
    pub summary: String,
}

/// The page of a builtin type (#1196).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltinPage {
    /// The type as the page writes it: `string`, `@T`, `%K:V`, `Future<T>`, `range`.
    pub shown: &'static str,
    pub actions: Vec<BuiltinAction>,
    pub blocks: Vec<BlockForm>,
}

/// Every name `signature` answers, in order (#1196).
pub fn builtin_names() -> &'static [&'static str] {
    &NAMES
}

/// Stand-ins for the std types that `order` and `cursor` answer: the page names them without loading std.
const PAGE_ORDER: crate::analysis::ty::EnumId = crate::analysis::ty::EnumId(usize::MAX);
const PAGE_CURSOR: crate::analysis::ty::RoleId = crate::analysis::ty::RoleId(usize::MAX);

/// The builtin type `target` names and its page: the actions with their signatures from the table the checker uses,
/// their parameter names and summaries from the editor's completion, and the forms with a block (#1196). `string`,
/// `@T` (any `@…`), `%K:V` (any `%…`), `Future` (any `Future…`), `range`; `array` and `map` too.
pub fn builtin_type_page(target: &str) -> Option<BuiltinPage> {
    use crate::analysis::ty::ParamId;
    let t = || Box::new(Ty::Param(ParamId(0)));
    let (shown, receiver) = match target {
        "int" => ("int", Some(Ty::Int)),
        "byte" => ("byte", Some(Ty::Byte)),
        "float" => ("float", Some(Ty::Float)),
        "rat" => ("rat", Some(Ty::Rat)),
        "string" => ("string", Some(Ty::Str)),
        "char" => ("char", Some(Ty::Char)),
        "bool" => ("bool", Some(Ty::Bool)),
        "range" => ("range", None),
        "array" => ("@T", Some(Ty::Array(t()))),
        "map" => ("%K:V", Some(Ty::Map(t(), Box::new(Ty::Param(ParamId(1)))))),
        other if other.starts_with('@') => ("@T", Some(Ty::Array(t()))),
        other if other.starts_with('%') => ("%K:V", Some(Ty::Map(t(), Box::new(Ty::Param(ParamId(1)))))),
        other if other.starts_with("Future") => ("Future<T>", Some(Ty::Future(Some(t())))),
        _ => return None,
    };
    let completions = crate::ide::builtin_members(shown);
    let standard = Standard { order: Some(PAGE_ORDER), cursor: Some(PAGE_CURSOR), ..Standard::default() };
    let names: &[&str] = if shown == "%K:V" { &["K", "V"] } else { &["T"] };
    let actions = receiver.as_ref().map_or_else(Vec::new, |receiver| {
        actions(&standard, receiver)
            .into_iter()
            .filter_map(|name| {
                let (_, params, result) = signature(&standard, receiver, name)?;
                let completion = completions
                    .iter()
                    .find(|completion| !is_block(completion) && completion.label == name);
                // `(from is int, to is int) is string`: the names the editor gives the parameters.
                let named: Vec<&str> = completion
                    .and_then(|completion| completion.detail.strip_prefix('('))
                    .and_then(|detail| detail.split(')').next())
                    .map(|inside| inside.split(", ").filter(|part| !part.is_empty()).map(|part| part.split(" is ").next().unwrap_or(part)).collect())
                    .unwrap_or_default();
                let parameters = params
                    .iter()
                    .enumerate()
                    .map(|(index, param)| {
                        let ty = match param {
                            Param::Same => shown.to_string(),
                            Param::Exact(ty) => page_type(ty, names),
                            Param::Key => "K".to_string(),
                            Param::Element | Param::Stored => "T".to_string(),
                        };
                        match named.get(index) {
                            Some(name) if named.len() == params.len() => format!("{name} is {ty}"),
                            _ => ty,
                        }
                    })
                    .collect();
                let import = match &result {
                    Some(Ty::Enum(id)) if *id == PAGE_ORDER => Some(("compare", "Order")),
                    Some(Ty::Role(id, _)) if *id == PAGE_CURSOR => Some(("collections/iteration", "Cursor")),
                    _ if name == "ordering" => Some(("compare", "Comparing")),
                    _ => None,
                };
                // The checks `builtin_call` makes after the table.
                let requires = match name {
                    "join" => Some("an array of string"),
                    "ordering" => Some("elements that do Comparing<T>"),
                    _ => None,
                };
                let result = result.as_ref().map_or_else(|| "void".to_string(), |ty| page_type(ty, names));
                let summary = completion.map(|completion| completion.documentation.clone()).unwrap_or_default();
                Some(BuiltinAction { name, parameters, result, summary, import, requires })
            })
            .collect()
    });
    let blocks = completions
        .iter()
        .filter(|completion| is_block(completion))
        .map(|completion| BlockForm {
            name: completion.label.clone(),
            shape: completion.detail.clone(),
            summary: completion.documentation.clone(),
        })
        .collect();
    Some(BuiltinPage { shown, actions, blocks })
}

/// The forms with a block a receiver of `category` takes (`map`, `filter`, …), as the editor completes them.
fn block_forms(category: &str) -> Vec<String> {
    let key = match category {
        "array" => "@T",
        "map" => "%K:V",
        _ => return Vec::new(),
    };
    crate::ide::builtin_members(key)
        .into_iter()
        .filter(is_block)
        .map(|completion| completion.label)
        .collect()
}

/// A completion of a form with a block (`map() -> item { … }`), not of an action.
fn is_block(completion: &crate::ide::Completion) -> bool {
    completion.detail.contains(" -> ")
}

/// A type in a builtin page's notation; `?` for a type the page cannot name (a test keeps pages free of it).
fn page_type(ty: &Ty, names: &[&str]) -> String {
    match ty {
        Ty::Int => "int".into(),
        Ty::Byte => "byte".into(),
        Ty::Float => "float".into(),
        Ty::Rat => "rat".into(),
        Ty::Str => "string".into(),
        Ty::Char => "char".into(),
        Ty::Bool => "bool".into(),
        Ty::Param(id) => names.get(id.0).copied().unwrap_or("?").into(),
        Ty::Array(element) => format!("@{}", page_type(element, names)),
        Ty::Map(key, value) => format!("%{}:{}", page_type(key, names), page_type(value, names)),
        Ty::Enum(id) if *id == PAGE_ORDER => "Order".into(),
        Ty::Role(id, args) if *id == PAGE_CURSOR => format!("Cursor<{}>", page_types(args, names)),
        Ty::Variant(id, args) if matches!(maybe(Ty::Never), Ty::Variant(prelude, _) if prelude == *id) => {
            format!("Maybe<{}>", page_types(args, names))
        }
        Ty::Future(Some(result)) => format!("Future<{}>", page_type(result, names)),
        Ty::Future(None) => "Future".into(),
        _ => "?".into(),
    }
}

fn page_types(types: &[Ty], names: &[&str]) -> String {
    types.iter().map(|ty| page_type(ty, names)).collect::<Vec<_>>().join(", ")
}

impl Checker<'_, '_> {
    /// Категория получателя для сообщений (`Type "string" has no …`).
    fn category(ty: &Ty) -> Option<&'static str> {
        Some(match ty {
            Ty::Array(_) => "array",
            Ty::Map(..) => "map",
            Ty::Str => "string",
            Ty::Int => "int",
            Ty::Float => "float",
            Ty::Rat => "rat",
            Ty::Byte => "byte",
            Ty::Bool => "bool",
            Ty::Char => "char",
            Ty::Future(_) => "Future",
            _ => return None,
        })
    }

    /// Whether a builtin value has `string()` answering a string.
    pub(super) fn builtin_text(&self, receiver: &Ty) -> bool {
        self.builtin_signature(receiver, "string")
            .is_some_and(|(_, params, result)| params.is_empty() && result == Some(Ty::Str))
    }

    /// Сигнатура builtin-действия: параметры и результат (`None` — нет такого).
    fn builtin_signature(&self, receiver: &Ty, name: &str) -> Option<(Builtin, Vec<Param>, Option<Ty>)> {
        signature(&self.reg.standard, receiver, name)
    }

    // #1586: builtin parameters are positional and unnamed; all actions in
    // this table are synchronous. The expanded body still uses builtin_call
    // for receiver constraints, imports and ordinary call legality.
    pub(super) fn builtin_delegation_signature(&self, receiver: &Ty, name: &str) -> Option<(Vec<Ty>, Option<Ty>)> {
        let (_, params, result) = self.builtin_signature(receiver, name)?;
        let params = params.iter().map(|param| param.exact_type(receiver)).collect::<Option<Vec<_>>>()?;
        Some((params, result))
    }

    /// A cap is read with `::`; it has no actions, not even its owner's.
    fn cap_call_message(&self, object: ObjectId, cap: usize, name: &str, receiver: &Ty) -> String {
        let info = &self.reg.objects[object.0];
        let fields: Vec<&str> = info.caps[cap].fields.iter().map(|(field, _, _)| field.as_str()).collect();
        let cap_name = self.type_name(receiver);
        if fields.contains(&name) {
            return format!(
                "\"{name}\" is a computed field of view \"{cap_name}\", not an action: read it with \"::{name}\""
            );
        }
        let exposed = if fields.is_empty() {
            "it exposes no computed fields".to_string()
        } else {
            format!("read its computed fields with \"::\" ({})", fields.join(", "))
        };
        if !info.methods_named(name).is_empty() {
            format!(
                "Action \"{name}\" of \"{}\" is not available through view \"{cap_name}\": a view has no actions; {exposed}",
                info.name
            )
        } else {
            format!("View \"{cap_name}\" has no actions; {exposed}")
        }
    }

    /// `value.name(args)` для builtin-получателя.
    pub(super) fn builtin_call(
        &mut self,
        target: Expr,
        name: &ast::Name,
        args: &[ast::Argument],
        span: Span,
    ) -> Expr {
        let receiver = Self::ty_of(&target).taken();
        if let Ty::Cap(object, _, cap) = &receiver {
            let message = self.cap_call_message(*object, *cap, &name.text, &receiver);
            self.error(name.span, message);
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        let Some(category) = Self::category(&receiver) else {
            self.error(name.span, "Can only call actions on objects");
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        };
        if matches!(name.text.as_str(), "contains" | "index_of")
            && let Ty::Array(element) = &receiver
            && !self.require_comparable(element, span)
        {
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        let Some((op, params, result)) = self.builtin_signature(&receiver, &name.text) else {
            // An action whose result is a std type exists only once that type
            // is loaded (#952): say what to import, not that it is missing.
            let needs = match (&receiver, name.text.as_str()) {
                (Ty::Str | Ty::Char | Ty::Int | Ty::Float | Ty::Rat | Ty::Byte, "order")
                    if self.reg.standard.order.is_none() =>
                {
                    Some(("Order", "compare"))
                }
                (Ty::Array(_), "cursor") if self.reg.standard.cursor.is_none() => Some(("Cursor", "collections/iteration")),
                _ => None,
            };
            // The full type (`@Reading`), not only its category (#300).
            let message = match needs {
                Some((ty, module)) => format!(
                    "Builtin action \"{}\" returns {ty} from the module {module}, which this program does not load: add `import \"{module}\" take {ty};`",
                    name.text
                ),
                None => {
                    let mut hint = known_actions(&actions(&self.reg.standard, &receiver), &block_forms(category), &name.text);
                    if hint.starts_with("; its builtin actions:")
                        && self.reg.standard.order.is_none() && compare_kind(&receiver).is_some()
                    {
                        hint.push_str("; import \"compare\" take Order for order");
                    }
                    format!("Type \"{}\" has no builtin action \"{}\"{hint}", self.type_name(&receiver), name.text)
                }
            };
            self.error(name.span, message);
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        };
        // #1336: a builtin whose signature names a standard declaration (`order` gives `Order`, `cursor` a
        // `Cursor`) needs it loaded.
        if let Some(result) = &result {
            self.rely(result);
        }
        for param in &params {
            if let Param::Exact(ty) = param {
                self.rely(ty);
            }
        }
        if args.iter().any(|arg| arg.name.is_some()) {
            self.error(span, "Builtin actions take positional arguments only");
            return Self::poisoned(span);
        }
        if args.len() != params.len() {
            let message = if let Builtin::Bits { .. } = op {
                format!(
                    "Builtin action \"{}\" takes {} argument(s)",
                    name.text,
                    params.len()
                )
            } else {
                format!(
                    "Builtin action \"{}\" on type \"{category}\" expects {} argument(s), got {}",
                    name.text,
                    params.len(),
                    args.len()
                )
            };
            self.error(span, message);
            for arg in args {
                let _ = self.expr(&arg.value, true, Expected::Free);
            }
            return Self::poisoned(span);
        }
        let mut values = Vec::new();
        let mut diverges = target.diverges;
        for (arg, param) in args.iter().zip(&params) {
            let element = match &receiver {
                Ty::Array(element) if **element != Ty::Never => Some((**element).clone()),
                _ => None,
            };
            let hint = match param {
                Param::Same => Some(receiver.clone()),
                Param::Exact(ty) => Some(ty.clone()),
                Param::Key => None,
                Param::Element | Param::Stored => element.clone(),
            };
            let value = self.value(&arg.value, Expected::required(hint.as_ref()));
            diverges |= value.diverges;
            let actual = Self::ty_of(&value).taken();
            let expected = match param {
                Param::Same | Param::Exact(_) | Param::Element => param.exact_type(&receiver),
                Param::Stored => match element {
                    Some(_) => param.exact_type(&receiver),
                    None => {
                        self.error(
                            span,
                            "Builtin action \"replaced\" needs an element type: an untyped [] has no element to replace",
                        );
                        return Self::poisoned(span);
                    }
                },
                Param::Key => match &receiver {
                    Ty::Map(key, _) if **key != Ty::Never => param.exact_type(&receiver),
                    _ => {
                        if let Some(message) = self.reg.key_problem(&actual) {
                            self.error(arg.value.span, message);
                        }
                        None
                    }
                },
            };
            if let Some(expected) = expected
                && actual != expected && !actual.is_error() && !value.diverges {
                    // A role parameter takes an implementer through `role.wrap`,
                    // as the parameter of an action does (#299).
                    if (matches!(expected, Ty::Role(..)) || matches!(param, Param::Stored))
                        && let Ok(wrapped) = self.try_coerce(value.clone(), &expected, "Argument")
                    {
                        values.push(wrapped);
                        continue;
                    }
                    if receiver == Ty::Str && self.string_asked_with_regex(target.span, &name.text, args, &actual, span) {
                        return Self::poisoned(span);
                    }
                    let message = if let Builtin::Bits { .. } = op {
                        format!("Builtin action \"{}\" requires an int count", name.text)
                    } else {
                        format!(
                            "Cannot pass {} to builtin action \"{}\" parameter of type {}",
                            self.type_name(&actual),
                            name.text,
                            self.type_name(&expected)
                        )
                    };
                    self.error(span, message);
                    return Self::poisoned(span);
                }
            let value = if actual != Self::ty_of(&value) {
                self.coerce(value, &actual, arg.value.span, "Argument")
            } else {
                value
            };
            values.push(value);
        }
        if op == Builtin::ArrayJoin
            && let Ty::Array(element) = &receiver
                && **element != Ty::Str && **element != Ty::Never && !element.is_error() {
                    let message = format!(
                        "Builtin action \"join\" requires an array of string, got {}",
                        self.type_name(&receiver)
                    );
                    self.error(span, message);
                    return Self::poisoned(span);
                }
        // #969: `join` reads no element, so an untyped `[]` is an empty
        // `@string` (the retag of #297), as `contains` and `ordering` accept an
        // untyped `[]`; only element reads (`item`, `first`, `last`,
        // `replaced`) need a type. The receiver is retagged below, so the IR
        // never joins an `array<never>`.
        let receiver = if op == Builtin::ArrayJoin && receiver.is_untagged_array() {
            Ty::Array(Box::new(Ty::Str))
        } else {
            receiver
        };
        if op == Builtin::ArrayOrdering
            && let Ty::Array(element) = &receiver {
                let comparing = self
                    .reg
                    .standard
                    .comparing
                    .map(|role| Ty::Role(role, vec![(**element).clone()]));
                let through_role = comparing.as_ref().is_some_and(|role| self.reg.assignable(element, role));
                let ordered = **element == Ty::Never || element.is_error() || through_role;
                // #1336: `ordering` compares through `Comparing`, which the file may import without naming it.
                if let Some(role) = comparing.filter(|_| through_role) {
                    self.rely(&role);
                }
                if !ordered {
                    // Without the role loaded no element type can qualify (#233).
                    let message = if self.reg.standard.comparing.is_none() {
                        format!(
                            "Builtin action \"ordering\" compares elements through the role Comparing, which this program does not load: add `import \"compare\" take Comparing;` (elements: {})",
                            self.type_name(element)
                        )
                    } else {
                        format!(
                            "Builtin action \"ordering\" requires elements that do Comparing<{0}>, got {0}",
                            self.type_name(element)
                        )
                    };
                    self.error(span, message);
                    return Self::poisoned(span);
                }
            }
        if matches!(
            op,
            Builtin::ArrayItem | Builtin::ArrayFirst | Builtin::ArrayLast
        ) && receiver.is_untagged_array()
        {
            self.error(span, "An empty untyped array has no elements to read");
            return Self::poisoned(span);
        }
        let target = if Self::ty_of(&target) != receiver {
            self.coerce(target, &receiver, span, "Receiver")
        } else {
            target
        };
        Expr {
            kind: ExprKind::Call {
                callee: Callee::Builtin {
                    receiver: Box::new(target),
                    op,
                },
                args: values,
                order: None,
                defaulted: Box::default(),
            },
            ty: result,
            diverges,
            span,
        }
    }

    /// Явное приведение одного значения (`T(x)`, элемент `@T(...)`).
    pub(super) fn convert(
        &mut self,
        value: Expr,
        target: CastTarget,
        value_span: Span,
        position: Option<usize>,
        span: Span,
    ) -> Expr {
        let actual = Self::ty_of(&value).taken();
        let (result, accepted) = match target {
            CastTarget::Int => (
                Ty::Int,
                matches!(actual, Ty::Int | Ty::Byte | Ty::Float | Ty::Rat),
            ),
            CastTarget::Float => (
                Ty::Float,
                matches!(actual, Ty::Int | Ty::Byte | Ty::Float | Ty::Rat),
            ),
            CastTarget::Byte => (
                Ty::Byte,
                matches!(actual, Ty::Int | Ty::Byte | Ty::Float | Ty::Rat),
            ),
            CastTarget::Rat => (
                Ty::Rat,
                matches!(actual, Ty::Int | Ty::Byte | Ty::Float | Ty::Rat),
            ),
            CastTarget::Str => (
                Ty::Str,
                matches!(
                    actual,
                    Ty::Str | Ty::Int | Ty::Byte | Ty::Float | Ty::Rat | Ty::Bool | Ty::Char
                ),
            ),
            CastTarget::Char => (Ty::Char, matches!(actual, Ty::Int | Ty::Char)),
        };
        if !accepted && !actual.is_error() && !value.diverges {
            let name = match target {
                CastTarget::Int => "int",
                CastTarget::Byte => "byte",
                CastTarget::Float => "float",
                CastTarget::Rat => "rat",
                CastTarget::Str => "string",
                CastTarget::Char => "char",
            };
            let message = format!("Cannot convert {} to {name}", self.type_name(&actual));
            let message = match position {
                Some(position) => format!("@{name}() argument {position}: {message}"),
                None => message,
            };
            self.error(value_span, message);
            return Self::poisoned(span);
        }
        let diverges = value.diverges;
        let mut out = Self::typed(
            ExprKind::Cast {
                target,
                value: Box::new(Self::consume(value)),
                position,
            },
            result,
            span,
        );
        out.diverges = diverges;
        out
    }

    /// `@int(...)`, `@string(...)`: операнды и распаковки по порядку.
    pub(super) fn array_cast(
        &mut self,
        target: &ast::Name,
        args: &[ast::Argument],
        span: Span,
    ) -> Expr {
        let element = match target.text.as_str() {
            "int" => CastTarget::Int,
            "byte" => CastTarget::Byte,
            "float" => CastTarget::Float,
            "string" => CastTarget::Str,
            other => {
                self.error(target.span, format!("`@{other}(...)` is not an array cast"));
                return Self::poisoned(span);
            }
        };
        if args.iter().any(|arg| arg.name.is_some()) {
            self.error(span, "Array casts take positional arguments only");
            return Self::poisoned(span);
        }
        let mut parts = Vec::new();
        let mut diverges = false;
        for (index, arg) in args.iter().enumerate() {
            let position = Some(index + 1);
            match &arg.value.kind {
                ast::ExprKind::Unpack { operand, .. } => {
                    let array = self.unpacked(operand, arg.value.span);
                    diverges |= array.diverges;
                    if let Ty::Array(source) = Self::ty_of(&array) {
                        // Элементы приводятся по одному, с номером операнда.
                        let probe =
                            Self::typed(ExprKind::Unreachable, (*source).clone(), operand.span);
                        if *source != Ty::Never {
                            let _ = self.convert(probe, element, operand.span, position, span);
                        }
                    }
                    parts.push(CastPart::Spread(array));
                }
                _ => {
                    let value = self.value(&arg.value, Expected::Free);
                    diverges |= value.diverges;
                    let converted =
                        self.convert(value, element, arg.value.span, position, arg.value.span);
                    parts.push(CastPart::One(converted));
                }
            }
        }
        let element_ty = match element {
            CastTarget::Int => Ty::Int,
            CastTarget::Byte => Ty::Byte,
            CastTarget::Float => Ty::Float,
            CastTarget::Rat => Ty::Rat,
            CastTarget::Str => Ty::Str,
            CastTarget::Char => Ty::Char,
        };
        let mut out = Self::typed(
            ExprKind::ArrayCast { element, parts },
            Ty::array(element_ty),
            span,
        );
        out.diverges = diverges;
        out
    }
}

#[cfg(test)]
mod tests {
    use super::{NAMES, builtin_type_page, is_block};
    use crate::ide::builtin_members;

    const PAGES: [&str; 11] = ["int", "byte", "float", "rat", "string", "char", "bool", "@T", "%K:V", "Future", "range"];

    /// Sorted and unique, for `binary_search`; every name is an action of some builtin type, so the list holds no
    /// name the table dropped (#1196).
    #[test]
    fn every_listed_name_is_an_action_of_a_builtin_type() {
        assert!(NAMES.windows(2).all(|pair| pair[0] < pair[1]), "NAMES sorted and unique");
        let named: Vec<&str> =
            PAGES.iter().flat_map(|target| builtin_type_page(target).expect("a builtin type").actions).map(|action| action.name).collect();
        for name in NAMES {
            assert!(named.contains(&name), "{name} is no builtin type's action");
        }
    }

    /// The editor completes exactly the actions the checker accepts, so neither table drifts from the other (#1196).
    #[test]
    fn completion_offers_the_checked_actions() {
        for target in PAGES {
            let page = builtin_type_page(target).expect("a builtin type");
            let mut checked: Vec<&str> = page.actions.iter().map(|action| action.name).collect();
            let mut completed: Vec<String> = builtin_members(page.shown)
                .into_iter()
                .filter(|completion| !is_block(completion))
                .map(|completion| completion.label)
                .collect();
            checked.sort_unstable();
            completed.sort_unstable();
            completed.dedup();
            assert_eq!(completed, checked, "{target}");
            for action in &page.actions {
                let line = format!("{}({}) is {}", action.name, action.parameters.join(", "), action.result);
                assert!(!line.contains('?'), "{target}: {line}");
            }
        }
    }
}
