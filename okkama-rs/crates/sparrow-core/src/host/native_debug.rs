//! `any` values for the bridged origin natives, and the parts of a value for
//! `runtime/debug` (`data_keys`, `data_items`).
//!
//! An `any` box holds a word and its program type. Its value converts to an
//! origin value through that type (objects, arrays and maps recursively), so
//! the origin `runtime/debug` describes it with the same texts as on the
//! other engines. Parts stay core words: each is boxed as `any` with its own
//! static type, and a role- or `any`-typed part resolves when it is inspected.
use crate::heap;
use crate::host::*;
use crate::ops::{AnyBox, MapValue};
use crate::program::Kind;
use crate::word::{UNBOUND, Word};
use okkama_runtime_core::Value;
use okkama_runtime_abi::Native;
use okkama_runtime_core::testing::{display_name, literal, variant_name};
use okkama_runtime_core::heap::{ArrayHeap, Closure, Map, MapKey, ObjectHeap};
use okkama_sparrow::{Type as T, TypeRef};
use std::rc::Rc;

/// Nesting beyond this is shown as a native value instead of recursing.
const DEPTH: usize = 64;

/// How much of what an enum carries is shown: levels and items, as `Dumper` has them unless told.
const SHOWN_DEPTH: usize = 8;
const SHOWN_ITEMS: usize = 100;

/// An answer of [`Heap::debug_case`].
pub(crate) enum CaseAnswer {
    Text(String),
    Zero,
}

/// A value resolved from a word and its static type.
enum Node {
    Scalar(Word, Shape),
    /// A Sparrow rat: a payload around the origin's own Rat (#489, #508).
    Rat(Word),
    Enum(u32, u32),
    Array(Word, TypeRef),
    Map(Word, TypeRef, TypeRef),
    Object(Word, u32),
    /// A case of an enum with data (#1716): the enum, the case, and the object that holds what it carries.
    Case(u32, usize, Word),
    Range(Word),
    Action,
    Opaque,
}

impl Heap {
    /// Program enum and object names for the origin `runtime/debug`.
    pub(crate) fn origin_names(&mut self) {
        let program = self.program();
        let objects = program
            .objects
            .iter()
            .map(|o| (o.name.clone(), o.fields.iter().map(|(name, _)| name.clone()).collect()))
            .collect();
        // The enums with data follow the plain ones: `value_to_origin` counts on it.
        let plain = program.enums.iter().map(|e| (e.name.rsplit("::").next().unwrap_or(&e.name).to_string(), e.cases.clone()));
        let with_data = program.variants.iter().map(|variant| {
            (display_name(&variant.name), variant.cases.iter().map(|(name, _)| name.clone()).collect())
        });
        let enums = plain.chain(with_data).collect();
        self.origin.objects = objects;
        self.origin.enums = enums;
    }

    fn node(&self, word: Word, ty: TypeRef) -> Node {
        let program = self.program();
        match program.ty(ty) {
            Some(T::Int) => Node::Scalar(word, Shape::Int),
            Some(T::Float) => Node::Scalar(word, Shape::Float),
            Some(T::Bool) => Node::Scalar(word, Shape::Bool),
            Some(T::Byte) => Node::Scalar(word, Shape::Byte),
            Some(T::Char) => Node::Scalar(word, Shape::Char),
            Some(T::Str) => Node::Scalar(word, Shape::Str),
            Some(T::Rat) => Node::Rat(word),
            Some(T::Enum(e)) => Node::Enum(e.0, word as u32),
            Some(T::Array(element)) => Node::Array(word, *element),
            Some(T::Map(key, item)) => Node::Map(word, *key, *item),
            Some(T::Object(o) | T::Successor(o)) => Node::Object(word, o.0),
            Some(T::Variant(variant)) => self.case(word, Some(variant.0)).unwrap_or(Node::Opaque),
            Some(T::Range) => Node::Range(word),
            Some(T::Fn { .. }) => Node::Action,
            Some(T::Any) => match self.core().payload::<AnyBox>(word) {
                Some(any) => self.node(any.value, any.ty),
                None => Node::Opaque,
            },
            Some(T::Role(_)) if word != UNBOUND => {
                let header = self.core().header_of(word);
                match heap::kind(header) {
                    heap::OBJECT => self.case(word, None).unwrap_or(Node::Object(word, heap::payload(header))),
                    heap::CLOSURE => Node::Action,
                    _ => Node::Opaque,
                }
            }
            _ => Node::Opaque,
        }
    }

    /// The case of enum `variant` (of any enum without one) that the object at `word` holds.
    fn case(&self, word: Word, variant: Option<u32>) -> Option<Node> {
        let object = heap::payload(self.core().header_of(word));
        let variants = &self.program().variants;
        let position = |variant: u32| {
            let case = variants.get(variant as usize)?.cases.iter().position(|(_, case)| case.0 == object)?;
            Some(Node::Case(variant, case, word))
        };
        match variant {
            Some(variant) => position(variant),
            None => (0..variants.len() as u32).find_map(position),
        }
    }

    /// `data_kind`, `data_type`, `data_size` and `data_leaf` of a range or of a case of an enum with data (#1716), which
    /// have no origin value; `None` for the others.
    pub(crate) fn debug_case(&self, native: Native, slot: Slot) -> Option<CaseAnswer> {
        let any = self.core().payload::<AnyBox>(slot.bits)?;
        let (word, ty) = (any.value, any.ty);
        let (kind, name) = match self.node(word, ty) {
            Node::Case(variant, ..) => ("enum", display_name(&self.program().variants[variant as usize].name)),
            Node::Range(_) => ("range", "range".to_string()),
            _ => return None,
        };
        Some(match native {
            Native::DebugDataKind => CaseAnswer::Text(kind.into()),
            Native::DebugDataType => CaseAnswer::Text(name),
            Native::DebugDataSize => CaseAnswer::Zero,
            Native::DebugDataLeaf => {
                let mut out = String::new();
                self.line(word, ty, 0, &mut out);
                CaseAnswer::Text(out)
            }
            _ => return None,
        })
    }

    /// A value on one line, as `Dumper` writes the parts of what an enum carries.
    fn line(&self, word: Word, ty: TypeRef, depth: usize, out: &mut String) {
        let integer = |word: Word| match self.core().integer(word) {
            heap::Integer::Small(value) => value.to_string(),
            heap::Integer::Big(value) => value.to_string(),
        };
        let program = self.program();
        let node = self.node(word, ty);
        if depth >= SHOWN_DEPTH && matches!(node, Node::Array(..) | Node::Map(..) | Node::Object(..) | Node::Case(..)) {
            out.push_str("...");
            return;
        }
        let between = |index: usize, out: &mut String| if index > 0 { out.push_str(", ") };
        match node {
            Node::Scalar(word, Shape::Int) => out.push_str(&integer(word)),
            Node::Scalar(word, Shape::Bool) => out.push_str(if word == 0 { "false" } else { "true" }),
            Node::Scalar(word, Shape::Byte) => out.push_str(&format!("byte({})", word as u8)),
            Node::Scalar(word, Shape::Char) => {
                let text = literal(&char::from_u32(word as u32).unwrap_or(char::REPLACEMENT_CHARACTER).to_string());
                out.push_str(&format!("'{}'", &text[1..text.len() - 1]));
            }
            Node::Scalar(word, Shape::Float) => {
                let value = f64::from_bits(word);
                let text = crate::scalar::float_text(value);
                let whole = value.is_finite() && !text.contains(['.', 'e']);
                out.push_str(&text);
                out.push_str(if whole { ".0" } else { "" });
            }
            Node::Scalar(word, _) => out.push_str(&literal(self.core().text(word))),
            Node::Rat(word) => {
                let rational = self.core().payload::<crate::ops::Rational>(word);
                out.push_str(&rational.map_or_else(String::new, |rational| rational.0.to_string()));
            }
            Node::Enum(declaration, case) => {
                let declared = &program.enums[declaration as usize];
                out.push_str(&variant_name(&declared.name, declared.cases.get(case as usize).map_or("?", |name| name)));
            }
            Node::Range(word) => {
                if let Some(range) = self.core().payload::<crate::ops::RangeValue>(word) {
                    let dots = if range.inclusive { "..=" } else { ".." };
                    out.push_str(&format!("{}{dots}{}", integer(range.start), integer(range.end)));
                }
            }
            Node::Array(word, element) => {
                out.push('[');
                for (index, &item) in self.core().elements(word).iter().take(SHOWN_ITEMS).enumerate() {
                    between(index, out);
                    self.line(item, element, depth + 1, out);
                }
                self.rest(heap::payload(self.core().header_of(word)) as usize, out);
                out.push(']');
            }
            Node::Map(word, key, item) => {
                out.push('{');
                if let Some(map) = self.core().payload::<MapValue>(word) {
                    for (index, &(k, v)) in map.entries.values().take(SHOWN_ITEMS).enumerate() {
                        between(index, out);
                        self.line(k, key, depth + 1, out);
                        out.push_str(": ");
                        self.line(v, item, depth + 1, out);
                    }
                    self.rest(map.entries.len(), out);
                }
                out.push('}');
            }
            Node::Object(word, descriptor) => {
                out.push_str(&display_name(&program.objects[descriptor as usize].name));
                out.push_str(" {");
                self.fields(word, descriptor, true, depth, out);
                out.push('}');
            }
            Node::Case(variant, case, word) => {
                let declared = &program.variants[variant as usize];
                let (name, object) = &declared.cases[case];
                out.push_str(&variant_name(&declared.name, name));
                if !program.objects[object.0 as usize].fields.is_empty() {
                    out.push('(');
                    self.fields(word, object.0, false, depth, out);
                    out.push(')');
                }
            }
            Node::Action => out.push_str("<action>"),
            Node::Opaque => out.push_str("<native>"),
        }
    }

    /// `, ... 5 more` for the items past [`SHOWN_ITEMS`].
    fn rest(&self, count: usize, out: &mut String) {
        if count > SHOWN_ITEMS {
            out.push_str(&format!(", ... {} more", count - SHOWN_ITEMS));
        }
    }

    fn fields(&self, word: Word, object: u32, named: bool, depth: usize, out: &mut String) {
        let program = self.program();
        let fields = program.objects[object as usize].fields.iter().enumerate();
        for (position, (index, (name, ty))) in fields.filter(|(_, (name, _))| !crate::ops::is_once_slot(name)).enumerate() {
            if position > 0 {
                out.push_str(", ");
            }
            if named {
                out.push_str(&format!("{name}: "));
            }
            let value = self.core().field(word, index);
            if value == crate::word::unbound(Kind::of(program, *ty).repr()) {
                out.push_str("<not bound>");
            } else {
                self.line(value, *ty, depth + 1, out);
            }
        }
    }

    /// The origin value of an `any` box (`slot` holds the box).
    pub(crate) fn any_to_origin(&self, slot: Slot) -> Result<Value, Error> {
        let any = self.core().payload::<AnyBox>(slot.bits).ok_or_else(|| Error("expected any".into()))?;
        self.value_to_origin(any.value, any.ty, 0, false)
    }

    /// data_dump needs only an unsupported value's category and type, never its fields.
    pub(crate) fn dump_to_origin(&self, slot: Slot) -> Result<Value, Error> {
        let any = self.core().payload::<AnyBox>(slot.bits).ok_or_else(|| Error("expected any".into()))?;
        self.value_to_origin(any.value, any.ty, 0, true)
    }

    fn value_to_origin(&self, word: Word, ty: TypeRef, depth: usize, dumping: bool) -> Result<Value, Error> {
        if depth > DEPTH {
            return Ok(Value::Handle(Rc::new(())));
        }
        let program = self.program();
        if dumping {
            match program.ty(ty) {
                Some(T::Any) => {
                    if let Some(any) = self.core().payload::<AnyBox>(word) {
                        return self.value_to_origin(any.value, any.ty, depth, true);
                    }
                }
                // Category-only stand-ins; no future is started or failure payload inspected.
                Some(T::Future(_)) => return Ok(Value::Future(okkama_runtime_core::sched::resolved(Ok(Value::Undef)))),
                Some(T::Failure) => return Ok(Value::Failure(okkama_runtime_core::sched::cancelled_failure())),
                _ => {}
            }
        }
        Ok(match self.node(word, ty) {
            Node::Scalar(word, shape) => {
                let abi = match shape {
                    Shape::Int => okkama_runtime_abi::Type::Int,
                    Shape::Float => okkama_runtime_abi::Type::Float,
                    Shape::Bool => okkama_runtime_abi::Type::Bool,
                    Shape::Byte => okkama_runtime_abi::Type::Byte,
                    Shape::Char => okkama_runtime_abi::Type::Char,
                    _ => okkama_runtime_abi::Type::Str,
                };
                let slot = self.slot(word, &shape);
                self.to_origin(slot, &abi)?
            }
            Node::Rat(word) => match self.core().payload::<crate::ops::Rational>(word) {
                Some(rational) => Value::Rat(Rc::new(rational.0.clone())),
                None => Value::Handle(Rc::new(())),
            },
            Node::Enum(declaration, case) => Value::Enum { declaration: declaration as usize, case: case as usize },
            Node::Array(word, element) => {
                let items = self.core().elements(word).to_vec();
                ArrayHeap.allocate(items.into_iter().map(|w| self.value_to_origin(w, element, depth + 1, dumping)).collect::<Result<_, _>>()?)
            }
            Node::Map(word, key, item) => {
                let map = self.core().payload::<MapValue>(word).ok_or_else(|| Error("expected map".into()))?;
                let mut entries = std::collections::BTreeMap::new();
                for &(k, v) in map.entries.values() {
                    let k = self.value_to_origin(k, key, depth + 1, dumping)?;
                    let k = MapKey::from_value(&k).map_err(|e| Error(e.message))?;
                    entries.insert(k, self.value_to_origin(v, item, depth + 1, dumping)?);
                }
                Value::Map(Rc::new(Map::new(entries)))
            }
            Node::Object(word, descriptor) => {
                if dumping {
                    return Ok(ObjectHeap.allocate(descriptor as usize, Vec::new()));
                }
                let fields = &program.objects[descriptor as usize].fields;
                let mut values = Vec::with_capacity(fields.len());
                for (index, (_, field)) in fields.iter().enumerate() {
                    let value = self.core().field(word, index);
                    // A field not bound yet (#1076), whatever its representation.
                    values.push(if value == crate::word::unbound(Kind::of(program, *field).repr()) {
                        Value::Undef
                    } else {
                        self.value_to_origin(value, *field, depth + 1, dumping)?
                    });
                }
                ObjectHeap.allocate(descriptor as usize, values)
            }
            // Only for the type of an array or map around it (`@Status`); its own questions go to `debug_case`.
            Node::Case(variant, case, _) if !dumping || program.objects[program.variants[variant as usize].cases[case].1.0 as usize].fields.is_empty() => {
                Value::Enum { declaration: program.enums.len() + variant as usize, case }
            }
            Node::Case(..) | Node::Range(_) => Value::Handle(Rc::new(())),
            Node::Action => Value::Fn(Rc::new(Closure { function: 0, captures: Vec::new(), worker: None })),
            Node::Opaque => Value::Handle(Rc::new(())),
        })
    }

    /// `data_keys` / `data_items`: the parts of an `any` value as `@any`.
    pub(crate) fn debug_parts(&mut self, keys: bool, slot: Slot) -> Result<Slot, Error> {
        let any = self.core().payload::<AnyBox>(slot.bits).ok_or_else(|| Error("expected any".into()))?;
        let (word, ty) = (any.value, any.ty);
        let program = self.program();
        let parts: Vec<(Word, TypeRef)> = match self.node(word, ty) {
            Node::Array(word, element) if !keys => self.core().elements(word).iter().map(|&w| (w, element)).collect(),
            Node::Map(word, key, item) => {
                let map = self.core().payload::<MapValue>(word).ok_or_else(|| Error("expected map".into()))?;
                map.entries.values().map(|&(k, v)| if keys { (k, key) } else { (v, item) }).collect()
            }
            Node::Object(word, descriptor) if !keys => {
                let declared = &program.objects[descriptor as usize];
                let mut parts = Vec::with_capacity(declared.fields.len());
                for (index, (name, field)) in declared.fields.iter().enumerate() {
                    let value = self.core().field(word, index);
                    // An `any` cannot hold a field not bound yet (#1076): its reader would take the stub for a value.
                    if value == crate::word::unbound(Kind::of(program, *field).repr()) {
                        return Err(Error(format!("field `{name}` of `{}` is not bound yet", declared.name)));
                    }
                    parts.push((value, *field));
                }
                parts
            }
            _ => Vec::new(),
        };
        let mut boxed = Vec::with_capacity(parts.len());
        for (word, ty) in parts {
            let program = self.program();
            let repr = Kind::of(program, ty).repr();
            let value = if matches!(program.ty(ty), Some(T::Any)) {
                word
            } else {
                self.core_mut().allocate_payload(Box::new(AnyBox { value: word, ty, repr }))
            };
            boxed.push(Slot { bits: value, tag: OBJECT });
        }
        self.allocate_array(boxed)
    }
}

#[cfg(test)]
mod data_dump_tests {
    use crate::ops::AnyBox;
    use crate::program::Loaded;
    use crate::runtime::Runtime;
    use crate::word::Repr;
    use okkama_sparrow::TypeRef;

    fn runtime() -> Box<Runtime> {
        let program = okkama_sparrow::assemble(r#"sparrow 21
module "data-dump-965" "1.0.0"
type t0 int
type t1 str
type t2 any
type t3 object obj0
type t4 array t3
type t5 array t0
type t6 future t0
type t7 failure
type t8 handle 0
type t9 fn [] -> t0
type t10 map t0 t3
type t11 map t3 t0
handle "TestHandle"
object obj0 "O" { field "n" t0 }
object obj1 "NativeFailure" builtin {
 field "domain" t1
 field "code" t1
 field "operation" t1
 field "message" t1
}
function f0 "data_dump" native "runtime/debug@1::data_dump/1" {
 registers [t2]
 params [r0]
 result t1
}
function f1 "dump" {
 registers [t2, t1]
 params [r0]
 result t1
 0: call r1, f0, [r0]
 1: ret r1
}
"#).unwrap();
        Box::new(Runtime::new(Loaded::new(program)).unwrap())
    }

    fn boxed(runtime: &mut Runtime, value: u64, ty: u32) -> u64 {
        runtime.heap.allocate_payload(Box::new(AnyBox { value, ty: TypeRef(ty), repr: Repr::Ref }))
    }

    #[test]
    fn data_dump_object_diagnostic_reaches_runtime_error() {
        for nesting in 0..4 {
            let mut runtime = runtime();
            let three = runtime.heap.int(3);
            let object = runtime.heap.object_new(0, &[three]);
            let (value, ty) = match nesting {
                0 => (object, 3),
                1 => (runtime.heap.allocate_array(Repr::Ref, &[object]), 4),
                _ => {
                    use crate::ops::{Key, MapValue};
                    let (key, words, key_repr, value_repr, ty) = if nesting == 2 {
                        (Key::Small(3), (three, object), Repr::Int, Repr::Ref, 10)
                    } else {
                        (Key::Object(0, vec![Key::Small(3)].into()), (object, three), Repr::Ref, Repr::Int, 11)
                    };
                    let map = MapValue {
                        key: key_repr, value: value_repr, building: false,
                        entries: crate::maps::Entries::BTree([(key, words)].into()),
                        owned: std::cell::Cell::new(None),
                    };
                    (runtime.heap.allocate_payload(Box::new(map)), ty)
                }
            };
            let argument = boxed(&mut runtime, value, ty);
            let error = runtime.run_function_with(1, &[argument], crate::STACK_BYTES).unwrap_err().to_string();
            assert!(error.contains("data_dump does not support object values (O)"), "{error}");
            assert!(error.contains("debug/dumper::Dumper"), "{error}");
            assert!(error.contains("domain: core.debug"), "{error}");
            assert!(error.contains("code: unsupported_type"), "{error}");
            assert!(error.contains("operation: runtime/debug@1::data_dump/1"), "{error}");
            assert!(runtime.uncaught.as_ref().unwrap().message.contains("debug/dumper::Dumper"));
        }
    }

    #[test]
    fn data_dump_supported_array_survives_bridge() {
        let mut runtime = runtime();
        let one = runtime.heap.int(1);
        let two = runtime.heap.int(2);
        let array = runtime.heap.allocate_array(Repr::Int, &[one, two]);
        let argument = boxed(&mut runtime, array, 5);
        let result = runtime.run_function_with(1, &[argument], crate::STACK_BYTES).unwrap();
        assert_eq!(runtime.heap.text(result), "[1, 2]");
    }

    #[test]
    fn a_field_not_bound_yet_is_no_value_of_the_data_natives() {
        // #1076: a constructor's field not bound yet holds the stub of `undef` (0 for an `int`).
        let mut runtime = runtime();
        let object = runtime.heap.object_new(0, &[crate::word::UNBOUND]);
        let argument = boxed(&mut runtime, object, 3);
        // The parts of an `any` would carry the stub on as a value: refused.
        let crate::host::Result2::Refused(message) = crate::host::call(&mut runtime, okkama_runtime_abi::Native::DebugDataItems, &[argument])
        else { panic!("data_items of an unbound field") };
        assert!(message.contains("field `n` of `O` is not bound yet"), "{message}");
        // Read as a whole, the field is undefined, not an integer at address 0.
        let crate::host::Result2::Value(kind, _) = crate::host::call(&mut runtime, okkama_runtime_abi::Native::DebugDataKind, &[argument])
        else { panic!("data_kind of an object with an unbound field") };
        assert_eq!(runtime.heap.text(kind), "object");
    }

    #[test]
    fn data_dump_bridge_preserves_unsupported_categories() {
        // The bridge must classify these by type without dereferencing or running them.
        for (ty, kind) in [(6, "future"), (7, "failure"), (8, "native"), (9, "action")] {
            let mut runtime = runtime();
            let argument = boxed(&mut runtime, crate::word::UNBOUND, ty);
            let crate::host::Result2::Raise(failure) = crate::host::call(
                &mut runtime, okkama_runtime_abi::Native::DebugDataDump, &[argument],
            ) else { panic!("expected structured native failure for {kind}") };
            let message = runtime.describe(std::ptr::null_mut(), failure);
            assert!(message.contains(&format!("does not support {kind} values")), "{message}");
            assert!(message.contains("debug/dumper::Dumper"));
        }
    }
}
