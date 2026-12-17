//! The values that cross into a worker (OKW3 transfer values, #586): encoded by the static types of the entry's
//! parameters and result, decoded into another runtime. Process workers send them through a pipe (`worker.rs`); a
//! build without the host emulates workers in the same instance (`worker_emulated.rs`, #1127) and sends them
//! through memory, so what crosses, and what is refused, is the same.
//!
//! What comes back is the worker's **reply** (#1507): its result, or the failure it ended with and that failure's
//! causes. A thrown error and a `NativeFailure` cross with their type and fields, so `await` throws in the parent what
//! the worker threw. What has no value to rebuild (a panic, a runtime failure, a worker that died or answered
//! nonsense) is a `NativeFailure` of the domain `core.worker`.
use crate::heap::Integer;
use crate::ops::MapValue;
use crate::program::Kind;
use crate::runtime::{FailureKind, Runtime, Stop};
use crate::word::{UNBOUND, Word};
use okkama_sparrow::{Type, TypeRef};

pub(crate) const NOT_TRANSFERABLE: &str = "spawn cannot transfer objects, closures, Futures or native handles";

pub(crate) fn text(out: &mut Vec<u8>, value: &str) -> Result<(), String> {
    count(out, value.len())?;
    out.extend_from_slice(value.as_bytes());
    Ok(())
}

pub(crate) fn count(out: &mut Vec<u8>, value: usize) -> Result<(), String> {
    let value = u32::try_from(value).map_err(|_| "spawn value exceeds wire length".to_owned())?;
    out.extend_from_slice(&value.to_be_bytes());
    Ok(())
}

/// Append `value` of static type `ty`.
pub(crate) fn encode(runtime: &Runtime, out: &mut Vec<u8>, value: Word, ty: TypeRef) -> Result<(), String> {
    // One frame per open container (#452): scratch is bounded by depth, and
    // a map is read through its iterator instead of a copy of its entries.
    enum Frame<'a> {
        Items(std::borrow::Cow<'a, [Word]>, usize, TypeRef),
        Entries(crate::maps::Iter<'a>, TypeRef, TypeRef, Option<Word>),
    }
    let program = &runtime.loaded.program;
    let mut frames: Vec<Frame> = Vec::new();
    let mut next = Some((value, ty));
    loop {
        let (value, ty) = match next.take() {
            Some(item) => item,
            None => match frames.last_mut() {
                None => break,
                Some(Frame::Items(elements, at, element)) => match elements.get(*at) {
                    Some(&value) => {
                        *at += 1;
                        (value, *element)
                    }
                    None => {
                        frames.pop();
                        continue;
                    }
                },
                Some(Frame::Entries(entries, key, item, pending)) => match pending.take() {
                    Some(value) => (value, *item),
                    None => match entries.next() {
                        Some((_, &(k, v))) => {
                            *pending = Some(v);
                            (k, *key)
                        }
                        None => {
                            frames.pop();
                            continue;
                        }
                    },
                },
            },
        };
        match program.ty(ty) {
            Some(Type::Int) => {
                out.push(1);
                let digits = match runtime.heap.integer(value) {
                    Integer::Small(n) => n.to_string(),
                    Integer::Big(n) => n.to_string(),
                };
                text(out, &digits)?;
            }
            Some(Type::Float) => {
                out.push(2);
                out.extend_from_slice(&value.to_be_bytes());
            }
            Some(Type::Str) => {
                out.push(3);
                text(out, runtime.heap.text(value))?;
            }
            Some(Type::Char) => {
                out.push(4);
                out.extend_from_slice(&(value as u32).to_be_bytes());
            }
            Some(Type::Byte) => {
                out.push(5);
                out.push(value as u8);
            }
            Some(Type::Bool) => {
                out.push(6);
                out.push(u8::from(value != 0));
            }
            Some(Type::Array(element)) => {
                let elements = runtime.heap.elements(value);
                out.push(7);
                count(out, elements.len())?;
                frames.push(Frame::Items(elements, 0, *element));
            }
            Some(Type::Map(key, item)) => {
                let map = runtime.heap.payload::<MapValue>(value).ok_or_else(|| NOT_TRANSFERABLE.to_owned())?;
                out.push(8);
                count(out, map.entries.len())?;
                frames.push(Frame::Entries(map.entries.iter(), *key, *item, None));
            }
            _ => return Err(NOT_TRANSFERABLE.into()),
        }
    }
    Ok(())
}

/// The domain of a worker's failures that are not the program's own errors.
const DOMAIN: &str = "core.worker";
/// The causes of a failure that cross with it, at most.
const CAUSES: usize = 64;

const FAILED: u8 = 0;
const RESULT: u8 = 1;
/// The kinds of a failure record.
const REFUSED: u8 = 0;
const THROWN: u8 = 1;
const NATIVE: u8 = 2;

/// A longer text than the wire carries is cut, not lost.
fn cut_text(out: &mut Vec<u8>, value: &str) {
    let end = value.char_indices().nth(1 << 20).map_or(value.len(), |(at, _)| at);
    text(out, &value[..end]).expect("at most four megabytes");
}

/// The reply of a run that reached `outcome`; `result` is the entry's result type.
pub(crate) fn reply(runtime: &Runtime, outcome: Result<Word, Stop>, result: Option<TypeRef>) -> Vec<u8> {
    match outcome {
        Ok(value) => {
            let mut out = vec![RESULT];
            let encoded = match result {
                Some(ty) => encode(runtime, &mut out, value, ty),
                None => {
                    out.push(0);
                    Ok(())
                }
            };
            encoded.map_or_else(|message| refusal("untransferable", &message), |()| out)
        }
        Err(Stop::Engine(report)) => refusal("runtime", report.0.strip_prefix("RuntimeError: ").unwrap_or(&report.0)),
        Err(Stop::Failure(failure, _)) => {
            let mut records = Vec::new();
            let mut next = Some(failure);
            while let Some(failure) = next.filter(|_| records.len() < CAUSES) {
                let Some(record) = runtime.failure(failure) else { break };
                records.push(failure_record(runtime, &record.kind));
                next = record.cause;
            }
            let mut out = vec![FAILED];
            count(&mut out, records.len()).expect("a few records");
            out.extend(records.concat());
            out
        }
    }
}

/// The reply that says the worker's run could not be made or its result cannot cross.
pub(crate) fn refusal(code: &str, message: &str) -> Vec<u8> {
    let mut out = vec![FAILED];
    count(&mut out, 1).expect("one");
    refused(&mut out, code, message);
    out
}

fn refused(out: &mut Vec<u8>, code: &str, message: &str) {
    out.push(REFUSED);
    cut_text(out, code);
    cut_text(out, message);
}

fn failure_record(runtime: &Runtime, kind: &FailureKind) -> Vec<u8> {
    let mut out = Vec::new();
    match kind {
        FailureKind::Cancelled => refused(&mut out, "cancelled", "Operation was cancelled"),
        FailureKind::Program(message) => refused(&mut out, "runtime", message),
        FailureKind::Panic(message) => refused(&mut out, "panic", message),
        FailureKind::Native(object) => {
            out.push(NATIVE);
            for field in 0..4 {
                cut_text(&mut out, runtime.heap.text(runtime.heap.field(*object, field)));
            }
        }
        FailureKind::Thrown(object) => {
            if let Err(message) = thrown(runtime, &mut out, *object) {
                out.clear();
                refused(&mut out, "untransferable", &message);
            }
        }
    }
    out
}

/// A thrown error: the case it is, by descriptor and name, and its payload. A payload is made of strings, numbers,
/// bools and enums with such payloads (the compiler admits nothing else in an error), so every error crosses.
fn thrown(runtime: &Runtime, out: &mut Vec<u8>, object: Word) -> Result<(), String> {
    let refused = || "the thrown value cannot leave the worker".to_owned();
    let program = &runtime.loaded.program;
    let header = runtime.heap.header_of(object);
    if crate::heap::kind(header) != crate::heap::OBJECT {
        return Err(refused());
    }
    out.push(THROWN);
    text(out, &program.objects[crate::heap::payload(header) as usize].name)?;
    // Enums nest: a work list, not recursion.
    let mut next = vec![(object, None)];
    while let Some((value, ty)) = next.pop() {
        match ty.map(|ty| program.ty(ty)) {
            None | Some(Some(Type::Variant(_))) => {
                let descriptor = crate::heap::payload(runtime.heap.header_of(value));
                out.extend_from_slice(&descriptor.to_be_bytes());
                let fields = program.objects[descriptor as usize].fields.iter().enumerate();
                next.extend(fields.rev().map(|(index, (_, ty))| (runtime.heap.field(value, index), Some(*ty))));
            }
            Some(Some(Type::Rat)) => text(out, &runtime.rational(value).to_string())?,
            Some(Some(Type::Enum(_))) => out.extend_from_slice(&value.to_be_bytes()),
            Some(Some(Type::Int | Type::Float | Type::Byte | Type::Bool | Type::Str)) => {
                encode(runtime, out, value, ty.expect("a field's type"))?;
            }
            Some(_) => return Err(refused()),
        }
    }
    Ok(())
}

/// An error [`thrown`] wrote, as a new object of this program.
fn read_thrown(runtime: &mut Runtime, reader: &mut Reader) -> Result<Word, String> {
    struct Case {
        descriptor: usize,
        types: Vec<TypeRef>,
        fields: Vec<Word>,
    }
    let invalid = || "invalid worker response error".to_owned();
    let case = |runtime: &Runtime, descriptor: usize| {
        let declared = runtime.loaded.program.objects.get(descriptor).ok_or_else(invalid)?;
        let types: Vec<TypeRef> = declared.fields.iter().map(|(_, ty)| *ty).collect();
        Ok::<_, String>(Case { descriptor, fields: Vec::with_capacity(types.len()), types })
    };
    let name = reader.text()?;
    let descriptor = reader.count()?;
    if runtime.loaded.program.objects.get(descriptor).is_none_or(|object| object.name != name) {
        return Err(format!("the worker threw {name}, which this program does not declare"));
    }
    let mut open = vec![case(runtime, descriptor)?];
    loop {
        let top = open.last_mut().expect("the error's case");
        let Some(&ty) = top.types.get(top.fields.len()) else {
            let done = open.pop().expect("a complete case");
            let object = runtime.heap.object_new(done.descriptor as u32, &done.fields);
            match open.last_mut() {
                Some(outer) => outer.fields.push(object),
                None => return Ok(object),
            }
            continue;
        };
        let value = match runtime.loaded.program.ty(ty) {
            Some(&Type::Variant(variant)) => {
                let descriptor = reader.count()?;
                let cases = &runtime.loaded.program.variants[variant.0 as usize].cases;
                if !cases.iter().any(|(_, case)| case.0 as usize == descriptor) {
                    return Err(invalid());
                }
                open.push(case(runtime, descriptor)?);
                continue;
            }
            Some(Type::Rat) => {
                let value = reader.text()?;
                let (num, den) = value.split_once('/').unwrap_or((value, "1"));
                let int = |text: &str| okkama_runtime_core::IntValue::parse(text).ok_or_else(invalid);
                let value = okkama_runtime_core::rat::Rat::new(&int(num)?, &int(den)?).map_err(|_| invalid())?;
                runtime.rational_new(value)
            }
            Some(Type::Enum(_)) => u64::from_be_bytes(reader.take(8)?.try_into().expect("eight bytes")),
            _ => reader.value(runtime, ty)?,
        };
        open.last_mut().expect("the case").fields.push(value);
    }
}

/// The other side of [`reply`]: the result, or the failure the parent's `await` ends with.
pub(crate) fn settled(runtime: &mut Runtime, reply: &[u8], result: Option<TypeRef>) -> Result<Word, Word> {
    read_reply(runtime, reply, result).unwrap_or_else(|message| Err(failed(runtime, "transport", &message)))
}

/// A `NativeFailure` of `core.worker`.
pub(crate) fn failed(runtime: &mut Runtime, code: &str, message: &str) -> Word {
    let kind = runtime.native_failure(DOMAIN, code, "spawn", message);
    runtime.failure_new(kind)
}

fn read_reply(runtime: &mut Runtime, reply: &[u8], result: Option<TypeRef>) -> Result<Result<Word, Word>, String> {
    let mut reader = Reader::new(reply);
    let settled = match (reader.take(1)?[0], result) {
        (RESULT, Some(ty)) => Ok(reader.value(runtime, ty)?),
        (RESULT, None) => match reader.take(1)?[0] {
            // A void entry answers with an unbound value.
            0 => Ok(UNBOUND),
            _ => return Err("invalid worker response value".into()),
        },
        (FAILED, _) => {
            let records = reader.count()?;
            if !(1..=CAUSES).contains(&records) {
                return Err("invalid worker response failure".into());
            }
            let mut failures = Vec::with_capacity(records);
            for _ in 0..records {
                let kind = read_failure(runtime, &mut reader)?;
                failures.push(runtime.failure_new(kind));
            }
            for pair in failures.windows(2) {
                runtime.heap.payload_mut::<crate::runtime::Failure>(pair[0]).expect("a failure").cause = Some(pair[1]);
            }
            Err(failures[0])
        }
        _ => return Err("invalid worker response status".into()),
    };
    reader.finish()?;
    Ok(settled)
}

fn read_failure(runtime: &mut Runtime, reader: &mut Reader) -> Result<FailureKind, String> {
    Ok(match reader.take(1)?[0] {
        REFUSED => {
            let (code, message) = (reader.text()?, reader.text()?);
            runtime.native_failure(DOMAIN, code, "spawn", message)
        }
        NATIVE => {
            let [domain, code, operation, message] = [reader.text()?, reader.text()?, reader.text()?, reader.text()?];
            runtime.native_failure(domain, code, operation, message)
        }
        THROWN => FailureKind::Thrown(read_thrown(runtime, reader)?),
        _ => return Err("invalid worker response failure".into()),
    })
}

pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }
    pub(crate) fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let end = self
            .at
            .checked_add(count)
            .filter(|&end| end <= self.bytes.len())
            .ok_or_else(|| "truncated spawn value".to_owned())?;
        let value = &self.bytes[self.at..end];
        self.at = end;
        Ok(value)
    }
    pub(crate) fn count(&mut self) -> Result<usize, String> {
        Ok(u32::from_be_bytes(self.take(4)?.try_into().expect("four bytes")) as usize)
    }
    pub(crate) fn text(&mut self) -> Result<&'a str, String> {
        let count = self.count()?;
        std::str::from_utf8(self.take(count)?).map_err(|_| "invalid spawn text".to_owned())
    }
    pub(crate) fn finish(&self) -> Result<(), String> {
        if self.at == self.bytes.len() { Ok(()) } else { Err("trailing spawn data".into()) }
    }

    /// One value of static type `ty`; its tags must match the type.
    pub(crate) fn value(&mut self, runtime: &mut Runtime, ty: TypeRef) -> Result<Word, String> {
        struct Container {
            ty: TypeRef,
            length: usize,
            values: Vec<Word>,
        }
        let mismatch = || "spawn value does not match the declared type".to_owned();
        let mut stack: Vec<Container> = Vec::new();
        let mut expected = ty;
        loop {
            let tag = self.take(1)?[0];
            let program = &runtime.loaded.program;
            let declared = program.ty(expected).cloned();
            let mut value = match (tag, declared) {
                (1, Some(Type::Int)) => {
                    let text = self.text()?;
                    let digits = text.strip_prefix('-').unwrap_or(text);
                    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                        return Err("invalid spawn integer".into());
                    }
                    let n = num_bigint::BigInt::parse_bytes(text.as_bytes(), 10)
                        .ok_or_else(|| "invalid spawn integer".to_owned())?;
                    runtime.heap.big(n)
                }
                (2, Some(Type::Float)) => {
                    let bits = u64::from_be_bytes(self.take(8)?.try_into().expect("eight bytes"));
                    if !f64::from_bits(bits).is_finite() {
                        return Err("invalid spawn float".into());
                    }
                    bits
                }
                (3, Some(Type::Str)) => {
                    let text = self.text()?;
                    runtime.heap.allocate_text(text)
                }
                (4, Some(Type::Char)) => {
                    let bits = self.count()? as u32;
                    char::from_u32(bits).ok_or_else(|| "invalid spawn character".to_owned())?;
                    u64::from(bits)
                }
                (5, Some(Type::Byte)) => u64::from(self.take(1)?[0]),
                (6, Some(Type::Bool)) => match self.take(1)?[0] {
                    flag @ (0 | 1) => u64::from(flag),
                    _ => return Err("invalid spawn boolean".into()),
                },
                (7, Some(Type::Array(_))) | (8, Some(Type::Map(..))) => {
                    let pairs = if tag == 8 { 2 } else { 1 };
                    // Every value takes at least one byte: reject lengths the
                    // remaining input cannot hold before reserving anything.
                    let length = self
                        .count()?
                        .checked_mul(pairs)
                        .filter(|&n| n <= self.bytes.len() - self.at)
                        .ok_or_else(|| "truncated spawn container".to_owned())?;
                    if length > 0 {
                        stack.push(Container { ty: expected, length, values: Vec::new() });
                        expected = element_type(runtime, expected, 0);
                        continue;
                    }
                    build(runtime, expected, &[])
                }
                (0..=8, _) => return Err(mismatch()),
                _ => return Err(format!("invalid spawn value tag {tag}")),
            };
            loop {
                let Some(container) = stack.last_mut() else {
                    return Ok(value);
                };
                container.values.push(value);
                if container.values.len() < container.length {
                    expected = element_type(runtime, container.ty, container.values.len());
                    break;
                }
                let container = stack.pop().expect("completed container");
                value = build(runtime, container.ty, &container.values);
            }
        }
    }
}

/// The type of the `index`th value inside a container of type `ty` (maps
/// alternate keys and values).
fn element_type(runtime: &Runtime, ty: TypeRef, index: usize) -> TypeRef {
    match runtime.loaded.program.ty(ty) {
        Some(Type::Array(element)) => *element,
        Some(Type::Map(key, item)) => {
            if index.is_multiple_of(2) {
                *key
            } else {
                *item
            }
        }
        _ => unreachable!("containers are arrays or maps"),
    }
}

fn build(runtime: &mut Runtime, ty: TypeRef, values: &[Word]) -> Word {
    let program = &runtime.loaded.program;
    match program.ty(ty).cloned() {
        Some(Type::Array(element)) => match Kind::of(program, element) {
            Kind::Byte => {
                let bytes: Vec<u8> = values.iter().map(|&b| b as u8).collect();
                runtime.heap.allocate_bytes(&bytes)
            }
            kind => runtime.heap.allocate_array(kind.repr(), values),
        },
        Some(Type::Map(key, item)) => {
            let key_kind = Kind::of(program, key);
            let key_type = program.ty(key).cloned();
            let mut map = MapValue {
                key: key_kind.repr(),
                value: Kind::of(program, item).repr(),
                building: false,
                entries: Default::default(),
                owned: Default::default(),
            };
            for pair in values.as_chunks::<2>().0 {
                let k = runtime.key(pair[0], key_kind, key_type.as_ref());
                map.entries.insert(k, (pair[0], pair[1]));
            }
            runtime.heap.allocate_payload(Box::new(map))
        }
        _ => unreachable!("containers are arrays or maps"),
    }
}

