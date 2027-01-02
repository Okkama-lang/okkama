//! The text of a value for people (`runtime/debug`, #1717): one walk over the core's own words and their program
//! types. Nothing is copied out of the heap, and nothing is read that is not shown.
//!
//! A value that fits in [`WIDTH`] columns stands on one line, a longer one has a line for each part (numbers fill
//! theirs): `Point { x: 1, y: 2 }`, `@int (3) [1, 2, 3]`, `%string:int (1) { "a": 1 }`, `Status.sent(3)`.
use crate::heap;
use crate::ops::{AnyBox, MapValue, RangeValue, Rational, is_once_slot};
use crate::program::Kind;
use crate::word::{UNBOUND, Word, unbound};
#[cfg(not(target_family = "wasm"))]
use okkama_runtime_core::{IntValue, Value};
use okkama_runtime_core::testing::{char_literal, display_name, literal, variant_name};
use okkama_sparrow::{EnumRef, ObjectRef, Program, Type as T, TypeRef, VariantRef};

/// The columns a value may take to stay on one line.
const WIDTH: usize = 80;
/// The deepest nesting that is ever walked; `debug.Dump` takes no more.
pub(crate) const DEEPEST: usize = 64;

/// What a word of a static type is: `any` boxes and role references are looked through.
#[derive(Clone, Copy)]
enum Node {
    Int(Word),
    Float(f64),
    Rat(Word),
    Bool(bool),
    Byte(u8),
    Char(char),
    Str(Word),
    Enum(EnumRef, usize),
    /// A case of an enum with data, and the object that holds its payload.
    Case(VariantRef, usize, Word),
    Array(Word, TypeRef),
    Map(Word, TypeRef, TypeRef),
    Object(Word, ObjectRef),
    Range(Word),
    Action,
    Future,
    Failure,
    Native,
}

/// The value does not fit on the line, or is longer than [`Bounds::limit`].
struct Wide;

#[derive(Clone, Copy, PartialEq)]
enum Layout {
    /// One line, however long.
    Line,
    /// One line of at most [`WIDTH`] columns, else [`Wide`].
    Fitting,
    /// One line where it fits, else a line for each part.
    Lines,
}

/// How much of a value is shown.
pub(crate) struct Bounds {
    /// Nested values deeper than this are `...`.
    pub depth: usize,
    /// Longer arrays and maps show their first items.
    pub items: usize,
    /// Several lines are allowed.
    pub lines: bool,
    /// The text ends with `...` once it has this many bytes. Only for a text on one line.
    pub limit: usize,
}

/// A part of a value: a field, an item, what a case carries, or something of an object that is worked out.
#[cfg(not(target_family = "wasm"))]
pub(crate) enum Part {
    Value(Word, TypeRef),
    /// A field that a constructor has not bound yet.
    Unbound(TypeRef),
    /// A view of an object.
    View(okkama_sparrow::CapRef),
    /// A field of a view: to know it would be to run it.
    Computed(Option<TypeRef>),
}

#[derive(Clone, Copy)]
pub(crate) struct Values<'a> {
    pub heap: &'a heap::Heap,
    pub program: &'a Program,
}

impl Values<'_> {
    fn node(&self, mut word: Word, mut ty: TypeRef) -> (Node, TypeRef) {
        while let Some(T::Any) = self.program.ty(ty) {
            match self.heap.payload::<AnyBox>(word) {
                Some(any) => (word, ty) = (any.value, any.ty),
                None => return (Node::Native, ty),
            }
        }
        let node = match self.program.ty(ty) {
            Some(T::Int) => Node::Int(word),
            Some(T::Float) => Node::Float(f64::from_bits(word)),
            Some(T::Rat) => Node::Rat(word),
            Some(T::Bool) => Node::Bool(word != 0),
            Some(T::Byte) => Node::Byte(word as u8),
            Some(T::Char) => Node::Char(char::from_u32(word as u32).unwrap_or(char::REPLACEMENT_CHARACTER)),
            Some(T::Str) => Node::Str(word),
            Some(T::Enum(e)) => Node::Enum(*e, word as u32 as usize),
            Some(T::Array(element)) => Node::Array(word, *element),
            Some(T::Map(key, value)) => Node::Map(word, *key, *value),
            Some(T::Object(object) | T::Successor(object)) => Node::Object(word, *object),
            Some(T::Range) => Node::Range(word),
            Some(T::Fn { .. }) => Node::Action,
            Some(T::Future(_)) => Node::Future,
            Some(T::Failure) => Node::Failure,
            Some(T::Variant(variant)) => self.case(word, Some(*variant)).unwrap_or(Node::Native),
            Some(T::Role(_)) if word != UNBOUND => match heap::kind(self.heap.header_of(word)) {
                heap::OBJECT => self.case(word, None).unwrap_or_else(|| {
                    Node::Object(word, ObjectRef(heap::payload(self.heap.header_of(word))))
                }),
                heap::CLOSURE => Node::Action,
                _ => Node::Native,
            },
            _ => Node::Native,
        };
        (node, ty)
    }

    /// The case of `variant` (of any enum without one) that the object at `word` holds.
    fn case(&self, word: Word, variant: Option<VariantRef>) -> Option<Node> {
        let object = ObjectRef(heap::payload(self.heap.header_of(word)));
        let position = |variant: VariantRef| {
            let cases = &self.program.variants.get(variant.0 as usize)?.cases;
            Some(Node::Case(variant, cases.iter().position(|(_, case)| *case == object)?, word))
        };
        match variant {
            Some(variant) => position(variant),
            None => (0..self.program.variants.len()).find_map(|index| position(VariantRef(index as u32))),
        }
    }

    /// `int`, `float`, `rat`, `bool`, `byte`, `char`, `string`, `enum`, `array`, `map`, `object`, `range`, `action`,
    /// `future`, `failure` or `native`.
    pub fn kind(&self, word: Word, ty: TypeRef) -> &'static str {
        match self.node(word, ty).0 {
            Node::Int(_) => "int",
            Node::Float(_) => "float",
            Node::Rat(_) => "rat",
            Node::Bool(_) => "bool",
            Node::Byte(_) => "byte",
            Node::Char(_) => "char",
            Node::Str(_) => "string",
            Node::Enum(..) | Node::Case(..) => "enum",
            Node::Array(..) => "array",
            Node::Map(..) => "map",
            Node::Object(..) => "object",
            Node::Range(_) => "range",
            Node::Action => "action",
            Node::Future => "future",
            Node::Failure => "failure",
            Node::Native => "native",
        }
    }

    /// The type of a value as the source writes it, without modules: `Point`, `Box<int>`, `@string`, `%string:int`.
    pub fn type_name(&self, word: Word, ty: TypeRef) -> String {
        match self.node(word, ty) {
            (Node::Object(_, object), _) => display_name(&self.program.objects[object.0 as usize].name),
            (Node::Case(variant, ..), _) => self.variant_type(variant),
            (_, ty) => self.static_name(ty),
        }
    }

    fn static_name(&self, ty: TypeRef) -> String {
        let result = |ty: &Option<TypeRef>| ty.map_or_else(|| "void".to_string(), |ty| self.static_name(ty));
        match self.program.ty(ty) {
            Some(T::Int) => "int".into(),
            Some(T::Float) => "float".into(),
            Some(T::Rat) => "rat".into(),
            Some(T::Bool) => "bool".into(),
            Some(T::Byte) => "byte".into(),
            Some(T::Char) => "char".into(),
            Some(T::Str) => "string".into(),
            Some(T::Any) => "any".into(),
            Some(T::Range) => "range".into(),
            Some(T::Failure) => "failure".into(),
            Some(T::Array(element)) => format!("@{}", self.static_name(*element)),
            Some(T::Map(key, value)) => format!("%{}:{}", self.static_name(*key), self.static_name(*value)),
            Some(T::Object(object) | T::Successor(object)) => display_name(&self.program.objects[object.0 as usize].name),
            Some(T::Role(role)) => display_name(&self.program.roles[role.0 as usize].name),
            Some(T::Enum(e)) => display_name(&self.program.enums[e.0 as usize].name),
            Some(T::Variant(variant)) => self.variant_type(*variant),
            #[cfg(not(target_family = "wasm"))]
            Some(T::Cap(view)) => self.view_name(*view),
            Some(T::Handle(handle)) => display_name(&self.program.handles[*handle as usize]),
            Some(T::Future(value)) => format!("Future<{}>", result(value)),
            Some(T::Fn { params, result: value }) => {
                let params: Vec<String> = params.iter().map(|&ty| self.static_name(ty)).collect();
                format!("({}) is {}", params.join(", "), result(value))
            }
            _ => "native".into(),
        }
    }

    /// `Status`, `Maybe<int>`. The program does not keep the arguments of a generic enum; those of `Maybe` are the type
    /// of what `some` carries.
    fn variant_type(&self, variant: VariantRef) -> String {
        let declared = &self.program.variants[variant.0 as usize];
        let name = display_name(&declared.name);
        let some = declared.cases.iter().find(|(case, _)| name == "Maybe" && case == "some");
        match some.and_then(|(_, object)| self.fields(*object).next()) {
            Some((_, _, ty)) => format!("Maybe<{}>", self.static_name(ty)),
            None => name,
        }
    }

    /// The items of an array or map, the characters of a string, the fields of an object; 0 for other values.
    pub fn size(&self, word: Word, ty: TypeRef) -> usize {
        match self.node(word, ty).0 {
            Node::Array(array, _) => self.length(array),
            Node::Map(map, ..) => self.heap.payload::<MapValue>(map).map_or(0, |map| map.entries.len()),
            Node::Str(text) => self.heap.text(text).chars().count(),
            Node::Object(_, object) => self.fields(object).count(),
            _ => 0,
        }
    }

    /// Whether items of this static type are numbers or as short as one.
    fn is_short(&self, ty: TypeRef) -> bool {
        matches!(
            self.program.ty(ty),
            Some(T::Int | T::Float | T::Rat | T::Bool | T::Byte | T::Char | T::Enum(_))
        )
    }

    fn length(&self, array: Word) -> usize {
        heap::payload(self.heap.header_of(array)) as usize
    }

    /// The names of an object's fields, in declaration order.
    pub fn names(&self, word: Word, ty: TypeRef) -> Vec<String> {
        match self.node(word, ty).0 {
            Node::Object(_, object) => self.fields(object).map(|(_, name, _)| name.to_string()).collect(),
            _ => Vec::new(),
        }
    }

    /// The declared fields: `once let` slots only cache an answer and stay out, as in `==`.
    fn fields(&self, object: ObjectRef) -> impl Iterator<Item = (usize, &str, TypeRef)> {
        let fields = self.program.objects[object.0 as usize].fields.iter().enumerate();
        fields.filter(|(_, (name, _))| !is_once_slot(name)).map(|(index, (name, ty))| (index, name.as_str(), *ty))
    }

    /// The text of a value that has no parts.
    fn scalar(&self, node: Node) -> Option<String> {
        Some(match node {
            Node::Int(word) => self.integer(word),
            Node::Float(value) => float_text(value),
            Node::Rat(word) => self.heap.payload::<Rational>(word).map_or_else(String::new, |rat| rat.0.to_string()),
            Node::Bool(value) => value.to_string(),
            Node::Byte(value) => value.to_string(),
            Node::Char(value) => char_literal(value),
            Node::Str(word) => literal(self.heap.text(word)),
            Node::Enum(e, case) => {
                let declared = &self.program.enums[e.0 as usize];
                variant_name(&declared.name, declared.cases.get(case).map_or("?", |name| name.as_str()))
            }
            Node::Range(word) => {
                let range = self.heap.payload::<RangeValue>(word)?;
                let dots = if range.inclusive { "..=" } else { ".." };
                format!("{}{dots}{}", self.integer(range.start), self.integer(range.end))
            }
            _ => return None,
        })
    }

    fn integer(&self, word: Word) -> String {
        match self.heap.integer(word) {
            heap::Integer::Small(value) => value.to_string(),
            heap::Integer::Big(value) => value.to_string(),
        }
    }

    /// The whole value; one that has no parts is followed by its type.
    pub fn text(&self, word: Word, ty: TypeRef, bounds: Bounds) -> String {
        let mut out = self.alone(word, ty, bounds);
        match self.node(word, ty).0 {
            Node::Array(..) | Node::Map(..) | Node::Object(..) => {}
            Node::Str(text) => out.push_str(&format!(" (string, {} chars)", self.heap.text(text).chars().count())),
            _ => out.push_str(&format!(" ({})", self.type_name(word, ty))),
        }
        out
    }

    /// The value without its type after it: `3`, `"a"`, `Point { x: 1, y: 2 }`.
    pub fn alone(&self, word: Word, ty: TypeRef, bounds: Bounds) -> String {
        let (limit, layout) = (bounds.limit, if bounds.lines { Layout::Lines } else { Layout::Line });
        let mut writer = Writer { values: *self, bounds, layout, out: String::new(), line: 0 };
        // `Fitting` is left before the writer returns, so the text is whole or longer than the limit.
        if writer.value(word, ty, 0, 0).is_err() {
            writer.out.truncate(writer.out.floor_char_boundary(limit));
            writer.out.push_str("...");
        }
        writer.out
    }

    /// `data_dump` (#965): scalars, enums, arrays and maps of them, as literals; the value it refuses otherwise.
    pub fn primitive(&self, word: Word, ty: TypeRef) -> Result<String, String> {
        let mut out = String::new();
        self.primitive_into(word, ty, 0, &mut out)?;
        Ok(out)
    }

    fn primitive_into(&self, word: Word, ty: TypeRef, depth: usize, out: &mut String) -> Result<(), String> {
        let node = self.node(word, ty).0;
        if let Node::Byte(value) = node {
            out.push_str(&format!("byte({value})"));
            return Ok(());
        }
        if let Some(text) = self.scalar(node) {
            out.push_str(&text);
            return Ok(());
        }
        if depth >= DEEPEST {
            return Err(format!("values nested deeper than {DEEPEST}"));
        }
        match node {
            Node::Array(array, element) => {
                out.push('[');
                for (index, &item) in self.heap.elements(array).iter().enumerate() {
                    out.push_str(if index > 0 { ", " } else { "" });
                    self.primitive_into(item, element, depth + 1, out)?;
                }
                out.push(']');
            }
            Node::Map(map, key, value) => {
                out.push('[');
                let entries = self.heap.payload::<MapValue>(map).into_iter().flat_map(|map| map.entries.values());
                for (index, &(k, v)) in entries.enumerate() {
                    out.push_str(if index > 0 { ", " } else { "" });
                    self.primitive_into(k, key, depth + 1, out)?;
                    out.push_str(": ");
                    self.primitive_into(v, value, depth + 1, out)?;
                }
                out.push(']');
            }
            Node::Case(variant, case, word) => {
                let declared = &self.program.variants[variant.0 as usize];
                let (name, object) = &declared.cases[case];
                out.push_str(&variant_name(&declared.name, name));
                for (position, (index, _, ty)) in self.fields(*object).enumerate() {
                    out.push_str(if position > 0 { ", " } else { "(" });
                    self.primitive_into(self.heap.field(word, index), ty, depth + 1, out)?;
                }
                out.push_str(if self.fields(*object).next().is_some() { ")" } else { "" });
            }
            _ => return Err(format!("{} values ({})", self.kind(word, ty), self.type_name(word, ty))),
        }
        Ok(())
    }
}

#[cfg(not(target_family = "wasm"))]
impl Values<'_> {
    /// How many parts a value has.
    pub fn count(&self, word: Word, ty: TypeRef) -> usize {
        match self.node(word, ty) {
            (Node::Str(_), _) => 0,
            (Node::Object(_, object), _) => self.fields(object).count() + self.views(object).count(),
            (Node::Case(variant, case, _), _) => self.fields(self.program.variants[variant.0 as usize].cases[case].1).count(),
            (Node::Native, ty) if let Some(T::Cap(view)) = self.program.ty(ty) => self.computed(*view).len(),
            _ => self.size(word, ty),
        }
    }

    /// `count` parts of a value from part `from` on, each with its name: a field, `[0]`, or the key of a map. A key has at
    /// most `limit` bytes. Then the views of an object, which are its parts too.
    pub fn parts(&self, word: Word, ty: TypeRef, from: usize, count: usize, limit: usize) -> Vec<(String, Part)> {
        let field = |word: Word, (index, name, ty): (usize, &str, TypeRef)| {
            let value = self.heap.field(word, index);
            let bound = value != unbound(Kind::of(self.program, ty).repr());
            (name.to_string(), if bound { Part::Value(value, ty) } else { Part::Unbound(ty) })
        };
        match self.node(word, ty) {
            (Node::Array(array, element), _) if self.heap.is_bytes(array) => {
                let bytes = self.heap.bytes(array).iter().enumerate().skip(from).take(count);
                bytes.map(|(index, &byte)| (format!("[{index}]"), Part::Value(Word::from(byte), element))).collect()
            }
            (Node::Array(array, element), _) => {
                let elements = self.heap.elements(array);
                let items = elements.iter().enumerate().skip(from).take(count);
                items.map(|(index, &item)| (format!("[{index}]"), Part::Value(item, element))).collect()
            }
            (Node::Map(map, key, value), _) => {
                let entries = self.heap.payload::<MapValue>(map).into_iter().flat_map(|map| map.entries.values());
                let name = |word: Word| self.alone(word, key, Bounds { depth: 1, items: 3, lines: false, limit });
                entries.skip(from).take(count).map(|&(k, v)| (name(k), Part::Value(v, value))).collect()
            }
            (Node::Object(word, object), _) => {
                let fields = self.fields(object).map(|declared| field(word, declared));
                let views = self.views(object).map(|(view, name)| (format!("::{name}"), Part::View(view)));
                fields.chain(views).skip(from).take(count).collect()
            }
            (Node::Case(variant, case, word), _) => {
                let object = self.program.variants[variant.0 as usize].cases[case].1;
                self.fields(object).map(|declared| field(word, declared)).skip(from).take(count).collect()
            }
            (Node::Native, ty) if let Some(T::Cap(view)) = self.program.ty(ty) => {
                self.computed(*view).into_iter().skip(from).take(count).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The type and the text of a thrown value. What throws it knows its type, and a failure keeps the value only.
    pub fn thrown(&self, word: Word, bounds: Bounds) -> (String, String) {
        let object = heap::payload(self.heap.header_of(word));
        let holds = |ty: &T| match ty {
            // A role's value shows the object it holds, whatever the role.
            T::Role(_) => true,
            T::Object(of) => of.0 == object,
            T::Variant(variant) => self.case(word, Some(*variant)).is_some(),
            _ => false,
        };
        match self.program.types.iter().position(holds) {
            Some(ty) => (self.type_name(word, TypeRef(ty as u32)), self.alone(word, TypeRef(ty as u32), bounds)),
            None => ("value".to_string(), String::new()),
        }
    }

    /// The value of a scalar that is no enum, for the operators of [`okkama_runtime_core::ops`].
    pub fn plain(&self, word: Word, ty: TypeRef) -> Option<Value> {
        Some(match self.node(word, ty).0 {
            Node::Int(word) => Value::Int(match self.heap.integer(word) {
                heap::Integer::Small(value) => IntValue::from_i64(value),
                heap::Integer::Big(value) => IntValue::from_big(okkama_runtime_core::bignum::Big::from_bigint(value.clone())),
            }),
            Node::Float(value) => Value::Float(value),
            Node::Rat(word) => Value::Rat(std::rc::Rc::new(self.heap.payload::<Rational>(word)?.0.clone())),
            Node::Bool(value) => Value::Bool(value),
            Node::Byte(value) => Value::Byte(value),
            Node::Char(value) => Value::Char(value),
            Node::Str(word) => Value::Str(std::rc::Rc::from(self.heap.text(word))),
            _ => return None,
        })
    }

    /// The case of an enum's value, `Status.paid`, and whether it carries data.
    pub fn case_name(&self, word: Word, ty: TypeRef) -> Option<(String, bool)> {
        match self.node(word, ty).0 {
            node @ Node::Enum(..) => self.scalar(node).map(|name| (name, false)),
            Node::Case(variant, case, _) => {
                let declared = &self.program.variants[variant.0 as usize];
                let (name, object) = &declared.cases[case];
                Some((variant_name(&declared.name, name), self.fields(*object).next().is_some()))
            }
            _ => None,
        }
    }

    pub fn has_fields(&self, word: Word, ty: TypeRef) -> bool {
        matches!(self.node(word, ty).0, Node::Object(..) | Node::Case(..))
    }

    /// The items of an array.
    pub fn items(&self, word: Word, ty: TypeRef) -> Vec<(Word, TypeRef)> {
        match self.node(word, ty).0 {
            Node::Array(array, element) if self.heap.is_bytes(array) => self.heap.bytes(array).iter().map(|&byte| (Word::from(byte), element)).collect(),
            Node::Array(array, element) => self.heap.elements(array).iter().map(|&item| (item, element)).collect(),
            _ => Vec::new(),
        }
    }

    /// The map in a value, and the types of its keys and values.
    pub fn map(&self, word: Word, ty: TypeRef) -> Option<(Word, TypeRef, TypeRef)> {
        match self.node(word, ty).0 {
            Node::Map(map, key, value) => Some((map, key, value)),
            _ => None,
        }
    }

    /// The fields of a view; none of them is run.
    pub fn computed(&self, view: okkama_sparrow::CapRef) -> Vec<(String, Part)> {
        let fields = self.program.caps[view.0 as usize].fields.iter();
        fields.map(|(name, body)| (name.clone(), Part::Computed(self.program.functions[body.0 as usize].result))).collect()
    }

    /// The type a part is declared with, without modules.
    pub fn declared(&self, ty: TypeRef) -> String {
        self.static_name(ty)
    }

    pub fn view_name(&self, view: okkama_sparrow::CapRef) -> String {
        let declared = &self.program.caps[view.0 as usize];
        let owner = display_name(&self.program.objects[declared.owner.0 as usize].name);
        format!("{owner}::{}", view_label(&declared.name))
    }

    fn views(&self, object: ObjectRef) -> impl Iterator<Item = (okkama_sparrow::CapRef, &str)> {
        let views = self.program.caps.iter().enumerate().filter(move |(_, view)| view.owner == object);
        views.map(|(index, view)| (okkama_sparrow::CapRef(index as u32), view_label(&view.name)))
    }

    /// The object in a value, for its owner to say whether it is destroyed.
    pub fn object(&self, word: Word, ty: TypeRef) -> Option<Word> {
        match self.node(word, ty).0 {
            Node::Object(word, _) => Some(word),
            _ => None,
        }
    }
}

/// `Card` of `shop::Order::Card`.
#[cfg(not(target_family = "wasm"))]
fn view_label(name: &str) -> &str {
    name.rsplit("::").next().unwrap_or(name)
}

/// A float always shows that it is one: `42.0`, `0.1`, `1e+20`, `NaN`.
pub(crate) fn float_text(value: f64) -> String {
    let mut text = crate::scalar::float_text(value);
    if value.is_finite() && !text.contains(['.', 'e']) {
        text.push_str(".0");
    }
    text
}

struct Writer<'a> {
    values: Values<'a>,
    bounds: Bounds,
    layout: Layout,
    out: String,
    /// Where the current line begins in `out`.
    line: usize,
}

impl Writer<'_> {
    fn push(&mut self, text: &str) -> Result<(), Wide> {
        // A character takes at most four bytes: a text that cannot fit is not even copied.
        if self.layout == Layout::Fitting && text.len() > 4 * WIDTH {
            return Err(Wide);
        }
        self.out.push_str(text);
        if self.out.len() > self.bounds.limit {
            return Err(Wide);
        }
        let line = &self.out[self.line..];
        if self.layout == Layout::Fitting && line.len() > WIDTH && line.chars().count() > WIDTH {
            return Err(Wide);
        }
        Ok(())
    }

    fn next_line(&mut self, indent: usize) {
        self.out.push('\n');
        self.line = self.out.len();
        self.out.extend(std::iter::repeat_n("    ", indent));
    }

    fn value(&mut self, word: Word, ty: TypeRef, indent: usize, level: usize) -> Result<(), Wide> {
        let values = self.values;
        let node = values.node(word, ty).0;
        // A long text cannot fit: it is not escaped again for every value around it.
        if let Node::Str(text) = node
            && self.layout == Layout::Fitting
            && values.heap.text(text).len() > 4 * WIDTH
        {
            return Err(Wide);
        }
        if let Node::Str(text) = node
            && let text = values.heap.text(text)
            && text.len() > self.bounds.limit
        {
            // Only what is shown is copied; there is more of it than the limit, so this is the end of the text.
            let shown = literal(&text[..text.floor_char_boundary(self.bounds.limit)]);
            return self.push(shown.strip_suffix('"').unwrap_or(&shown)).and(Err(Wide));
        }
        if let Some(text) = values.scalar(node) {
            return self.push(&text);
        }
        let (count, open, close) = match node {
            Node::Array(array, _) => (values.length(array), "[", "]"),
            Node::Map(map, ..) => (values.heap.payload::<MapValue>(map).map_or(0, |map| map.entries.len()), "{", "}"),
            Node::Object(_, object) => (values.fields(object).count(), "{", "}"),
            Node::Case(variant, case, word) => return self.case(variant, case, word, indent, level),
            Node::Action => return self.push("<action>"),
            Node::Future => return self.push("<future>"),
            Node::Failure => return self.push("<failure>"),
            _ => return self.push("<native>"),
        };
        self.push(&values.type_name(word, ty))?;
        self.push(" ")?;
        if !matches!(node, Node::Object(..)) {
            self.push(&format!("({count}) "))?;
        }
        if count == 0 || level >= self.bounds.depth {
            self.push(open)?;
            self.push(if count == 0 { "" } else { "..." })?;
            return self.push(close);
        }
        if self.layout != Layout::Lines {
            return self.parts(node, count, (open, close), indent, level);
        }
        let mark = self.out.len();
        self.layout = Layout::Fitting;
        let fitted = self.parts(node, count, (open, close), indent, level);
        self.layout = Layout::Lines;
        if fitted.is_ok() {
            return Ok(());
        }
        self.out.truncate(mark);
        self.parts(node, count, (open, close), indent, level)
    }

    /// What stands between the brackets, on the same line or on a line for each part.
    fn parts(&mut self, node: Node, count: usize, brackets: (&str, &str), indent: usize, level: usize) -> Result<(), Wide> {
        let values = self.values;
        let lines = self.layout == Layout::Lines;
        let spaced = !matches!(node, Node::Array(..));
        self.push(brackets.0)?;
        let shown = if matches!(node, Node::Object(..)) { count } else { count.min(self.bounds.items) };
        match node {
            Node::Array(array, element) if lines && values.is_short(element) => self.rows(array, element, shown, indent)?,
            Node::Array(array, element) if values.heap.is_bytes(array) => {
                for (index, &byte) in values.heap.bytes(array).iter().take(shown).enumerate() {
                    self.separate(index, spaced, indent)?;
                    self.index(index, lines)?;
                    self.value(Word::from(byte), element, indent + 1, level + 1)?;
                }
            }
            Node::Array(array, element) => {
                for (index, &item) in values.heap.elements(array).iter().take(shown).enumerate() {
                    self.separate(index, spaced, indent)?;
                    self.index(index, lines)?;
                    self.value(item, element, indent + 1, level + 1)?;
                }
            }
            Node::Map(map, key, value) => {
                let entries = values.heap.payload::<MapValue>(map).into_iter().flat_map(|map| map.entries.values());
                for (index, &(k, v)) in entries.take(shown).enumerate() {
                    self.separate(index, spaced, indent)?;
                    self.key(k, key, level + 1)?;
                    self.push(": ")?;
                    self.value(v, value, indent + 1, level + 1)?;
                }
            }
            Node::Object(word, object) => {
                for (position, (index, name, ty)) in values.fields(object).enumerate() {
                    self.separate(position, spaced, indent)?;
                    self.push(name)?;
                    self.push(": ")?;
                    self.field(word, index, ty, indent + 1, level + 1)?;
                }
            }
            _ => {}
        }
        if count > shown {
            self.separate(shown, spaced, indent)?;
            self.push(&format!("... {} more", count - shown))?;
        }
        if lines {
            self.next_line(indent);
        } else if spaced {
            self.push(" ")?;
        }
        self.push(brackets.1)
    }

    /// Numbers and the like fill their lines; each line begins with the index of its first item.
    fn rows(&mut self, array: Word, element: TypeRef, shown: usize, indent: usize) -> Result<(), Wide> {
        let values = self.values;
        let mut column = 0;
        for index in 0..shown {
            let word = if values.heap.is_bytes(array) {
                Word::from(values.heap.bytes(array)[index])
            } else {
                values.heap.elements(array)[index]
            };
            let text = values.scalar(values.node(word, element).0).unwrap_or_default();
            let width = text.chars().count();
            // The comma after the item stays on its line.
            if index == 0 || column + 1 + width + 1 > WIDTH {
                self.separate(index, false, indent)?;
                let head = format!("[{index}] ");
                column = 4 * (indent + 1) + head.len();
                self.push(&head)?;
            } else {
                self.push(", ")?;
                column += 1;
            }
            self.push(&text)?;
            column += width + 1;
        }
        Ok(())
    }

    /// Before part `position`: a comma after the one before it, and its line.
    fn separate(&mut self, position: usize, spaced: bool, indent: usize) -> Result<(), Wide> {
        if position > 0 {
            self.push(",")?;
        }
        if self.layout == Layout::Lines {
            self.next_line(indent + 1);
        } else if position > 0 || spaced {
            self.push(" ")?;
        }
        Ok(())
    }

    fn index(&mut self, index: usize, lines: bool) -> Result<(), Wide> {
        if lines { self.push(&format!("[{index}] ")) } else { Ok(()) }
    }

    /// A key of a map never spreads over lines.
    fn key(&mut self, word: Word, ty: TypeRef, level: usize) -> Result<(), Wide> {
        let layout = self.layout;
        if layout == Layout::Lines {
            self.layout = Layout::Line;
        }
        let written = self.value(word, ty, 0, level);
        self.layout = layout;
        written
    }

    /// A field, or a word that a constructor has not bound yet (#1076).
    fn field(&mut self, word: Word, index: usize, ty: TypeRef, indent: usize, level: usize) -> Result<(), Wide> {
        let value = self.values.heap.field(word, index);
        if value == unbound(Kind::of(self.values.program, ty).repr()) {
            return self.push("<not bound>");
        }
        self.value(value, ty, indent, level)
    }

    /// `Status.sent(3, "note")`. Beyond the depth only what has parts of its own is `...`.
    fn case(&mut self, variant: VariantRef, case: usize, word: Word, indent: usize, level: usize) -> Result<(), Wide> {
        let values = self.values;
        let declared = &values.program.variants[variant.0 as usize];
        let (name, object) = &declared.cases[case];
        self.push(&variant_name(&declared.name, name))?;
        let mut empty = true;
        for (position, (index, _, ty)) in values.fields(*object).enumerate() {
            self.push(if position > 0 { ", " } else { "(" })?;
            empty = false;
            let deep = level >= self.bounds.depth
                && values.scalar(values.node(values.heap.field(word, index), ty).0).is_none();
            if deep {
                self.push("...")?;
            } else {
                self.field(word, index, ty, indent, level + 1)?;
            }
        }
        if empty { Ok(()) } else { self.push(")") }
    }
}
