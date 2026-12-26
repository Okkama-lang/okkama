//! `runtime/debug` (#1717): what a value of an `any` is, read by `crate::dump` straight from the core's words; and
//! `any` arguments of the bridged origin natives (`runtime/format`), converted through their program types.
use crate::dump::{Bounds, Values};
use crate::host::*;
use crate::ops::AnyBox;
use crate::word::Word;
use okkama_runtime_abi::{Native, NativeFailure};
use okkama_runtime_core::Value;
use okkama_sparrow::{Type as T, TypeRef};
use std::rc::Rc;

pub(crate) fn handles(native: Native) -> bool {
    native.module() == "runtime/debug"
}

impl Heap {
    /// The value of an `any` box and its static type.
    fn boxed(&self, slot: Slot) -> Result<(Word, TypeRef), Error> {
        let any = self.core().payload::<AnyBox>(slot.bits).ok_or_else(|| Error("expected any".into()))?;
        Ok((any.value, any.ty))
    }

    pub(crate) fn native_debug(&mut self, native: Native, args: &[Slot]) -> Result<Outcome, Error> {
        let (word, ty) = self.boxed(args[0])?;
        let values = Values { heap: self.core(), program: self.program() };
        let text = match native {
            Native::DebugDataKind => values.kind(word, ty).to_string(),
            Native::DebugDataType => values.type_name(word, ty),
            Native::DebugDataText => {
                let bound = |slot: Slot| Ok::<_, Error>(self.integer(slot)?.to_i64().map_or(usize::MAX, |n| n.max(0) as usize));
                let depth = bound(args[1])?.min(crate::dump::DEEPEST);
                values.text(word, ty, Bounds { depth, items: bound(args[2])?, lines: args[3].bits != 0 })
            }
            Native::DebugDataDump => match values.primitive(word, ty) {
                Ok(text) => text,
                Err(refused) => {
                    let payload = self.native_failure_new(NativeFailure {
                        domain: "core.debug".into(),
                        code: "unsupported_type".into(),
                        operation: native.symbol().into(),
                        message: format!(
                            "data_dump does not support {refused}, including inside arrays or maps. \
                             Use Dump of \"debug\" to see any value."
                        ),
                    })?;
                    return self.failure_new(FailureKind::Native(payload)).map(Outcome::Failure);
                }
            },
            Native::DebugDataSize => return Ok(Outcome::Value(Slot::small(values.size(word, ty) as i64))),
            Native::DebugDataNames => {
                let names = values.names(word, ty);
                let names = names.into_iter().map(|name| self.allocate_text(name)).collect::<Result<_, _>>()?;
                return self.allocate_array(names).map(Outcome::Value);
            }
            _ => return Err(Error("unsupported debug native".into())),
        };
        self.allocate_text(text).map(Outcome::Value)
    }

    /// The origin value of an `any` box: the scalars that `runtime/format` prints.
    pub(crate) fn any_to_origin(&self, slot: Slot) -> Result<Value, Error> {
        let (word, ty) = self.boxed(slot)?;
        let shape = match self.program().ty(ty) {
            Some(T::Int) => (Shape::Int, okkama_runtime_abi::Type::Int),
            Some(T::Float) => (Shape::Float, okkama_runtime_abi::Type::Float),
            Some(T::Bool) => (Shape::Bool, okkama_runtime_abi::Type::Bool),
            Some(T::Byte) => (Shape::Byte, okkama_runtime_abi::Type::Byte),
            Some(T::Char) => (Shape::Char, okkama_runtime_abi::Type::Char),
            Some(T::Str) => (Shape::Str, okkama_runtime_abi::Type::Str),
            Some(T::Rat) => {
                let rational = self.core().payload::<crate::ops::Rational>(word).ok_or_else(|| Error("expected a rat".into()))?;
                return Ok(Value::Rat(Rc::new(rational.0.clone())));
            }
            _ => return Err(Error("only a number, bool, char or string can be formatted".into())),
        };
        self.to_origin(self.slot(word, &shape.0), &shape.1)
    }
}

#[cfg(test)]
mod tests {
    use crate::ops::AnyBox;
    use crate::program::Loaded;
    use crate::runtime::Runtime;
    use crate::word::Repr;
    use okkama_sparrow::TypeRef;

    fn runtime() -> Box<Runtime> {
        let program = okkama_sparrow::assemble(r#"sparrow 22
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
            assert!(error.contains("Use Dump of \"debug\""), "{error}");
            assert!(error.contains("domain: core.debug"), "{error}");
            assert!(error.contains("code: unsupported_type"), "{error}");
            assert!(error.contains("operation: runtime/debug@1::data_dump/1"), "{error}");
            assert!(runtime.uncaught.as_ref().unwrap().message.contains("Use Dump of \"debug\""));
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

    fn text(runtime: &mut Runtime, value: u64, ty: u32, lines: bool) -> String {
        let argument = boxed(runtime, value, ty);
        let (depth, items) = (runtime.heap.int(8), runtime.heap.int(100));
        let native = okkama_runtime_abi::Native::DebugDataText;
        let crate::host::Result2::Value(word, _) = crate::host::call(runtime, native, &[argument, depth, items, u64::from(lines)])
        else { panic!("data_text") };
        runtime.heap.text(word).to_owned()
    }

    #[test]
    fn a_field_not_bound_yet_is_shown_as_such() {
        // #1076: a constructor's field not bound yet holds the stub of `undef` (0 for an `int`).
        let mut runtime = runtime();
        let object = runtime.heap.object_new(0, &[crate::word::UNBOUND]);
        assert_eq!(text(&mut runtime, object, 3, true), "O { n: <not bound> }");
    }

    #[test]
    fn eighty_columns_fit_on_a_line_and_eighty_one_do_not() {
        let mut runtime = runtime();
        // `@int (1) [` and `]` leave 69 columns for the number.
        for (digits, lines) in [(69, 1), (70, 3)] {
            let number = "7".repeat(digits);
            let word = runtime.heap.big(number.parse().unwrap());
            let array = runtime.heap.allocate_array(Repr::Int, &[word]);
            let shown = text(&mut runtime, array, 5, true);
            assert_eq!(shown.lines().count(), lines, "{shown}");
            assert_eq!(text(&mut runtime, array, 5, false), format!("@int (1) [{number}]"));
        }
    }

    #[test]
    fn what_is_not_looked_into_is_refused_by_kind() {
        // Classified by type: the words are not values and must not be read.
        for (ty, kind) in [(6, "future"), (7, "failure"), (8, "native"), (9, "action")] {
            let mut runtime = runtime();
            let argument = boxed(&mut runtime, crate::word::UNBOUND, ty);
            let crate::host::Result2::Raise(failure) = crate::host::call(
                &mut runtime, okkama_runtime_abi::Native::DebugDataDump, &[argument],
            ) else { panic!("expected structured native failure for {kind}") };
            let message = runtime.describe(std::ptr::null_mut(), failure);
            assert!(message.contains(&format!("does not support {kind} values")), "{message}");
            assert!(message.contains("Use Dump of \"debug\""));
        }
    }
}
