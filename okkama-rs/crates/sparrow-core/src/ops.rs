//! Exact semantics of value instructions, where machine code has no inline
//! path or its fast path misses.
//!
//! Machine code stores the words used by the instruction (in `visit` order) and
//! calls [`rt_exec`]; the helper re-reads the instruction, knows the static type
//! of every register and returns the defined word. The behaviour and failure
//! texts follow the previous engine.
#![allow(unsafe_code)]

use crate::heap::{self, Integer, Payload};
use crate::program::Kind;
use crate::runtime::{Ctx, FailureKind, Runtime};
use crate::word::{self, Repr, UNBOUND, Word};
use num_bigint::BigInt;
use num_traits::{Signed, ToPrimitive};
use okkama_runtime_core::IntValue;
use okkama_runtime_core::bignum::Big;
use okkama_runtime_core::rat::Rat;
use okkama_sparrow::{Access, Cmp, Constant, Data, Instruction as I, StrFn, Type, TypeRef};
use std::cmp::Ordering;
use std::rc::Rc;

type Outcome = Result<Word, String>;

// ---- payload values ----

#[derive(Debug)]
/// A `rat`: the engines' shared exact fraction, whose small parts are
/// machine integers (#326).
pub struct Rational(pub Rat);
#[derive(Debug)]
pub struct RangeValue {
    pub start: Word,
    pub end: Word,
    pub inclusive: bool,
}
#[derive(Debug)]
pub struct AnyBox {
    pub value: Word,
    pub ty: TypeRef,
    pub repr: Repr,
}
#[derive(Debug)]
pub struct MapValue {
    pub key: Repr,
    pub value: Repr,
    /// #1183: a map builder (`mbuilder.new`), whose entries `mbuilder.put` changes in place; `mbuilder.finish`
    /// makes a finished map. A walk pushes a building map's values every time and never indexes, summarizes or
    /// marks it [`crate::heap::INERT`]. In the padding after the two `Repr` bytes (`MapValue` does not grow).
    pub building: bool,
    pub entries: crate::maps::Entries,
    /// The Rust memory estimate (#331), computed once: a finished map does
    /// not change, and a builder adds each new entry's share as it goes.
    pub owned: std::cell::Cell<Option<usize>>,
}

macro_rules! payload {
    ($($ty:ty => |$this:ident, $visit:ident| $body:block $(, owns |$owner:ident| $bytes:block)?)*) => {$(
        impl Payload for $ty {
            fn trace(&self, $visit: &mut dyn FnMut(Word, Repr)) {
                let $this = self;
                $body
            }
            $(fn external_bytes(&self) -> usize {
                let $owner = self;
                $bytes
            })?
            fn as_any(&self) -> &dyn std::any::Any {
                self
            }
            fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
                self
            }
        }
    )*};
}
payload! {
    Rational => |_this, _visit| {}, owns |this| { rational_bytes(&this.0) }
    RangeValue => |this, visit| { visit(this.start, Repr::Int); visit(this.end, Repr::Int); }
    AnyBox => |this, visit| { visit(this.value, this.repr); }
    MapValue => |this, visit| {
        this.entries.trace(|&(key, value)| {
            visit(key, this.key);
            visit(value, this.value);
        });
    }, owns |this| {
        // A persistent map's nodes and their keys are counted exactly by the
        // heap (`maps::node_memory`), shared ones once.
        if this.entries.is_persistent() {
            return 0;
        }
        this.owned.get().unwrap_or_else(|| {
            let bytes = this.entries.len() * MAP_ENTRY_BYTES + this.entries.keys().map(Key::owned_bytes).sum::<usize>();
            this.owned.set(Some(bytes));
            bytes
        })
    }
}

/// Bytes of B-tree nodes per map entry (#331): an entry's size twice. A
/// counting allocator measured 1.5–1.95 times (random and ascending keys,
/// 10³–10⁵ entries, Rust 1.97's `BTreeMap`); the estimate errs high.
pub const MAP_ENTRY_BYTES: usize = 2 * std::mem::size_of::<(Key, (Word, Word))>();

/// What a fraction owns outside itself: the digits of a part beyond 64 bits.
fn rational_bytes(value: &Rat) -> usize {
    let part = |n: &IntValue| if n.to_i64().is_some() { 0 } else { 48 + n.as_big().bits().div_ceil(64) as usize * 8 };
    part(value.numerator()) + part(value.denominator())
}

/// Map keys own immutable data; order follows the previous engine. An
/// object key (#212) is its declaration and its fields as keys, so equality
/// and order are structural, like `==`; the entry keeps the object's word.
#[derive(Debug, Clone)]
pub enum Key {
    /// An `int` that fits in 64 bits: no allocation to make, copy or free
    /// (#331). Always this form when the value fits, so equal keys are
    /// equal variants.
    Small(i64),
    /// An `int` outside 64 bits.
    Int(BigInt),
    Float(f64),
    Raw(u64),
    /// A string, and its first 8 bytes as a big-endian number, zeros past
    /// the end ([`Key::text`]): strings whose numbers differ order by them
    /// alone, inline, without reading either text.
    Str(u64, Rc<str>),
    /// A `rat` field of an object key.
    Rat(Rc<Rat>),
    Object(u32, Fields),
}

/// The field keys of an object key. Every walk over a key's depth (compare, sizes, build, drop) keeps its own
/// stack instead of recursing (#1130): a key nested deeper than a small machine stack (wasm32's) stays usable.
#[derive(Debug, Clone)]
pub struct Fields(Rc<[Key]>);

impl std::ops::Deref for Fields {
    type Target = [Key];
    fn deref(&self) -> &[Key] {
        &self.0
    }
}

impl From<Vec<Key>> for Fields {
    fn from(keys: Vec<Key>) -> Self {
        Self(keys.into())
    }
}

impl Drop for Fields {
    /// The last owner of nested object keys takes them apart level by level: a nested `Fields` is moved out of
    /// its parent before the parent is freed, so no drop reaches more than one level down.
    #[inline]
    fn drop(&mut self) {
        if self.0.iter().any(|key| matches!(key, Key::Object(..))) {
            self.take_apart();
        }
    }
}

impl Fields {
    /// The walk of [`Fields::drop`] over nested levels, out of line.
    #[cold]
    #[inline(never)]
    fn take_apart(&mut self) {
        let mut pending: Vec<Rc<[Key]>> = Vec::new();
        let take = |keys: &mut Rc<[Key]>, pending: &mut Vec<Rc<[Key]>>| {
            if let Some(keys) = Rc::get_mut(keys) {
                for key in keys.iter_mut() {
                    if let Key::Object(_, fields) = key {
                        pending.push(std::mem::replace(&mut fields.0, Rc::from([])));
                    }
                }
            }
        };
        take(&mut self.0, &mut pending);
        while let Some(mut keys) = pending.pop() {
            take(&mut keys, &mut pending);
        }
    }
}
impl Key {
    /// The key of an `int`: small when it fits in 64 bits.
    pub fn int(value: Integer<'_>) -> Self {
        match value {
            Integer::Small(n) => Self::Small(n),
            Integer::Big(n) => n.to_i64().map_or_else(|| Self::Int(n.clone()), Self::Small),
        }
    }

    /// The key of a string.
    pub fn text(text: Rc<str>) -> Self {
        Self::Str(Self::prefix(&text), text)
    }

    /// The first 8 bytes of a text as a big-endian number, zeros past its
    /// end: the number [`Key::Str`] keeps.
    #[inline]
    pub fn prefix(text: &str) -> u64 {
        let mut first = [0; 8];
        let length = text.len().min(8);
        first[..length].copy_from_slice(&text.as_bytes()[..length]);
        u64::from_be_bytes(first)
    }

    /// How this key compares with the string key of `text`, whose
    /// [`Key::prefix`] is `prefix`, without making that key (#343): the order
    /// of `self.cmp(&Key::text(text))`.
    #[inline]
    pub fn cmp_text(&self, prefix: u64, text: &str) -> Ordering {
        match self {
            Self::Str(own, _) if *own != prefix => own.cmp(&prefix),
            Self::Str(_, own) => (**own).cmp(text),
            other => other.rank().cmp(&3),
        }
    }

    /// Rust memory this key owns beyond the enum itself (#331). Data shared
    /// through `Rc` (copies of one map share their keys) counts its share
    /// only, so a map and its copies do not each pay for it in full.
    pub fn owned_bytes(&self) -> usize {
        match self {
            // A `BigInt` keeps its digits in a vector of its own.
            Self::Int(n) => n.bits().div_ceil(64) as usize * 8,
            Self::Small(_) | Self::Float(_) | Self::Raw(_) => 0,
            Self::Str(_, text) => (text.len() + 16) / std::rc::Rc::strong_count(text),
            Self::Rat(value) => rational_bytes(value) / std::rc::Rc::strong_count(value),
            Self::Object(_, fields) => Self::owned_object_bytes(fields),
        }
    }

    /// `owned_bytes` of an object key: each level's own bytes and its fields', divided by that level's owners,
    /// computed bottom-up on an explicit stack (#1130).
    #[cold]
    #[inline(never)]
    fn owned_object_bytes(fields: &Fields) -> usize {
        // (the level, the next field to visit, the bytes summed so far)
        let mut stack: Vec<(&Fields, usize, usize)> = vec![(fields, 0, 0)];
        loop {
            let (level, next, sum) = stack.last_mut().expect("a level");
            match level.get(*next) {
                Some(Self::Object(_, inner)) => {
                    *next += 1;
                    stack.push((inner, 0, 0));
                }
                Some(leaf) => {
                    *next += 1;
                    *sum += leaf.owned_bytes();
                }
                None => {
                    let (level, _, sum) = stack.pop().expect("a level");
                    let own = (16 + level.len() * std::mem::size_of::<Key>() + sum) / Rc::strong_count(&level.0);
                    match stack.last_mut() {
                        Some((_, _, parent)) => *parent += own,
                        None => return own,
                    }
                }
            }
        }
    }

    /// Rust memory this key's data takes, shared or not: what a persistent
    /// map node counts for its keys, the same when it takes them on and when
    /// it lets them go.
    pub fn data_bytes(&self) -> usize {
        match self {
            Self::Small(_) | Self::Float(_) | Self::Raw(_) => 0,
            Self::Int(n) => n.bits().div_ceil(64) as usize * 8,
            Self::Str(_, text) => text.len() + 16,
            Self::Rat(value) => rational_bytes(value),
            Self::Object(_, fields) => Self::object_data_bytes(fields),
        }
    }

    /// `data_bytes` of an object key: a sum over every level, walked on an explicit stack (#1130).
    #[cold]
    #[inline(never)]
    fn object_data_bytes(fields: &Fields) -> usize {
        let mut total = 0;
        let mut pending = vec![fields];
        while let Some(level) = pending.pop() {
            total += 16 + level.len() * std::mem::size_of::<Key>();
            for key in level.iter() {
                match key {
                    Self::Object(_, inner) => pending.push(inner),
                    leaf => total += leaf.data_bytes(),
                }
            }
        }
        total
    }
}
impl Ord for Key {
    /// Small integers and strings that differ in their first bytes, the
    /// common keys, compare inline; the rest out of line.
    #[inline]
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Small(a), Self::Small(b)) => a.cmp(b),
            (Self::Str(a, _), Self::Str(b, _)) if a != b => a.cmp(b),
            _ => self.cmp_other(other),
        }
    }
}
impl Key {
    #[inline(never)]
    fn cmp_other(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Small(a), Self::Small(b)) => a.cmp(b),
            (Self::Int(a), Self::Int(b)) => a.cmp(b),
            // A wide key lies beyond every small one, on its sign's side.
            (Self::Small(_), Self::Int(b)) => if b.is_positive() { Ordering::Less } else { Ordering::Greater },
            (Self::Int(a), Self::Small(_)) => if a.is_positive() { Ordering::Greater } else { Ordering::Less },
            (Self::Float(a), Self::Float(b)) => a.partial_cmp(b).expect("finite float key"),
            (Self::Raw(a), Self::Raw(b)) => a.cmp(b),
            (Self::Str(_, a), Self::Str(_, b)) => a.cmp(b),
            (Self::Rat(a), Self::Rat(b)) => a.compare(b),
            (Self::Object(a, x), Self::Object(b, y)) => a.cmp(b).then_with(|| Self::cmp_fields(x, y)),
            _ => self.rank().cmp(&other.rank()),
        }
    }

    /// Two object keys' fields in order, as `Iterator::cmp` of the fields would compare them, with nested object
    /// keys compared on an explicit stack of the levels still open (#1130). Out of line, so `cmp_other` stays as
    /// small as before for the keys that reach it most (strings sharing their first 8 bytes).
    #[cold]
    #[inline(never)]
    fn cmp_fields(x: &[Key], y: &[Key]) -> Ordering {
        let mut open: Vec<(&[Key], &[Key])> = vec![(x, y)];
        while let Some((x, y)) = open.last_mut() {
            match (x.split_first(), y.split_first()) {
                (None, None) => {
                    open.pop();
                }
                (None, Some(_)) => return Ordering::Less,
                (Some(_), None) => return Ordering::Greater,
                (Some((a, rest_x)), Some((b, rest_y))) => {
                    (*x, *y) = (rest_x, rest_y);
                    match (a, b) {
                        (Self::Object(da, fa), Self::Object(db, fb)) => match da.cmp(db) {
                            Ordering::Equal => open.push((fa, fb)),
                            order => return order,
                        },
                        // Not two object keys: no nesting to open.
                        _ => match a.cmp(b) {
                            Ordering::Equal => {}
                            order => return order,
                        },
                    }
                }
            }
        }
        Ordering::Equal
    }
}
impl Key {
    fn rank(&self) -> u8 {
        match self {
            Self::Small(_) | Self::Int(_) => 0,
            Self::Float(_) => 1,
            Self::Raw(_) => 2,
            Self::Str(..) => 3,
            Self::Rat(_) => 4,
            Self::Object(..) => 5,
        }
    }
}
impl PartialOrd for Key {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Key {
    #[inline]
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Key {}

// ---- conversions between words and Rust values ----

impl Runtime {
    pub fn big_value(&self, word: Word) -> BigInt {
        match self.heap.integer(word) {
            Integer::Small(n) => BigInt::from(n),
            Integer::Big(n) => n.clone(),
        }
    }
    /// An `int` word as the shared integer type: small ones need no digits.
    pub fn int_value(&self, word: Word) -> IntValue {
        match self.heap.integer(word) {
            Integer::Small(n) => IntValue::from_i64(n),
            Integer::Big(n) => IntValue::from_big(Big::from_bigint(n.clone())),
        }
    }
    pub fn small_or_big(&self, word: Word) -> Option<i64> {
        match self.heap.integer(word) {
            Integer::Small(n) => Some(n),
            Integer::Big(n) => n.to_i64(),
        }
    }
    pub fn rational(&self, word: Word) -> &Rat {
        &self.heap.payload::<Rational>(word).expect("rational value").0
    }
    pub fn rational_new(&mut self, value: Rat) -> Word {
        self.heap.allocate_payload(Box::new(Rational(value)))
    }
    pub fn text_new(&mut self, text: &str) -> Word {
        self.heap.allocate_text(text)
    }
    /// A string of `parts` in order, copied once; `ascii` when the caller knows they are (#1149).
    pub(crate) fn text_new_of(&mut self, parts: &[&str], ascii: bool) -> Word {
        self.heap.allocate_text_with(parts, ascii)
    }
    fn ty(&self, function: usize, register: okkama_sparrow::Register) -> Option<&Type> {
        let source = &self.loaded.program.functions[function];
        self.loaded.program.ty(source.registers[register.0 as usize])
    }
    pub(crate) fn kind_of(&self, ty: TypeRef) -> Kind {
        Kind::of(&self.loaded.program, ty)
    }
    /// A map key (#242): a value whose type is not a key type — an array, a
    /// map, an object holding one — is refused instead of being compared by
    /// identity; a generic map could otherwise reach one at run time. So is
    /// an object with a field not bound yet (#1076), and one that holds itself
    /// (#1476).
    pub(crate) fn checked_key(&self, word: Word, kind: Kind, ty: Option<&Type>) -> Result<Key, String> {
        self.key_check(word, kind, ty).map(|()| self.key(word, kind, ty)).map_err(KeyRefusal::text)
    }

    /// The value `map` holds under `key`: a string key is looked up by its
    /// text in place (#343), any other is made and checked first.
    pub(crate) fn lookup(&self, map: Word, key: Word, kind: Kind, ty: Option<&Type>) -> Result<Option<Word>, String> {
        let entries = &self.heap.payload::<MapValue>(map).ok_or("map value expected")?.entries;
        let found = match (kind, ty) {
            (Kind::Int | Kind::Float | Kind::Raw | Kind::Byte, _) => entries.get(&self.key(key, kind, ty)),
            (_, Some(Type::Str)) => entries.get_text(self.heap.text(key)),
            _ => match self.key_check(key, kind, ty) {
                Ok(()) => entries.get(&self.key(key, kind, ty)),
                // Every key a map holds is finite, so a value that holds itself equals none of them (#1476): it is
                // absent, as `m[k] else d` (no failure path) and `has` answer, and `get` fails as for any absent key.
                Err(KeyRefusal::Cyclic) => None,
                Err(refusal) => return Err(refusal.text()),
            },
        };
        Ok(found.map(|entry| entry.1))
    }

    #[cfg(test)]
    fn is_key(&self, word: Word, kind: Kind, ty: Option<&Type>) -> bool {
        self.key_check(word, kind, ty).is_ok()
    }

    fn key_check(&self, word: Word, kind: Kind, ty: Option<&Type>) -> Result<(), KeyRefusal> {
        match (kind, ty) {
            (Kind::Int | Kind::Float | Kind::Raw | Kind::Byte, _) | (_, Some(Type::Str | Type::Rat)) => Ok(()),
            (_, Some(Type::Object(_) | Type::Variant(_))) if heap::kind(self.heap.header_of(word)) == heap::OBJECT => self.object_key_check(word),
            _ => Err(KeyRefusal::NotKey),
        }
    }

    /// Whether every field of object `word` keys by, nested objects included: their fields are visited on an
    /// explicit stack (#1130), so a key's depth does not use the machine stack.
    ///
    /// A value is a finite tree but for one case: a constructor that stores `self` in a field (early self) makes
    /// an object that holds itself, `Node -> Link.via(Node)` (#1476), and walking it never ends. The plain walk
    /// keeps no record of where an object came from; past `PLAIN_WALK` objects it hands over to
    /// `object_key_path_check`, which keeps the path and refuses a cycle. Shallow keys pay nothing for it.
    #[cold]
    #[inline(never)]
    fn object_key_check(&self, word: Word) -> Result<(), KeyRefusal> {
        const PLAIN_WALK: usize = 1 << 12;
        let mut pending = vec![word];
        let mut walked = 0usize;
        while let Some(object) = pending.pop() {
            walked += 1;
            if walked > PLAIN_WALK {
                return self.object_key_path_check(word);
            }
            self.object_fields_check(object, &mut pending)?;
        }
        Ok(())
    }

    /// The fields of `object` that are not objects key by; the nested objects go on `children`.
    fn object_fields_check(&self, object: Word, children: &mut Vec<Word>) -> Result<(), KeyRefusal> {
        let program = &self.loaded.program;
        let declaration = heap::payload(self.heap.header_of(object));
        for (index, &(ref name, field)) in program.objects[declaration as usize].fields.iter().enumerate() {
            if is_once_slot(name) {
                continue;
            }
            // A field not bound yet (#1076) holds no value to key by.
            let (value, kind) = (self.heap.field(object, index), self.kind_of(field));
            if value == word::unbound(kind.repr()) {
                return Err(KeyRefusal::NotKey);
            }
            match (kind, program.ty(field)) {
                (_, Some(Type::Object(_) | Type::Variant(_))) if heap::kind(self.heap.header_of(value)) == heap::OBJECT => children.push(value),
                (kind, ty) => self.key_check(value, kind, ty)?,
            }
        }
        Ok(())
    }

    /// `object_key_check` with the path from `word` kept (#1476): a depth-first walk on an explicit stack of the
    /// objects open, each with the nested objects it has still to visit. An object met again while it is open
    /// holds itself. An object shared by two fields is closed before the second visit, so it is no cycle.
    #[cold]
    #[inline(never)]
    fn object_key_path_check(&self, word: Word) -> Result<(), KeyRefusal> {
        let mut on_path: crate::word::FastSet<Word> = Default::default();
        let mut open: Vec<(Word, Vec<Word>)> = Vec::new();
        let enter = |object: Word, open: &mut Vec<(Word, Vec<Word>)>, on_path: &mut crate::word::FastSet<Word>| {
            let mut children = Vec::new();
            self.object_fields_check(object, &mut children)?;
            children.reverse();
            on_path.insert(object);
            open.push((object, children));
            Ok(())
        };
        enter(word, &mut open, &mut on_path)?;
        while let Some((object, children)) = open.last_mut() {
            match children.pop() {
                Some(child) if on_path.contains(&child) => return Err(KeyRefusal::Cyclic),
                Some(child) => enter(child, &mut open, &mut on_path)?,
                None => {
                    on_path.remove(object);
                    open.pop();
                }
            }
        }
        Ok(())
    }

    pub(crate) fn key(&self, word: Word, kind: Kind, ty: Option<&Type>) -> Key {
        match (kind, ty) {
            (Kind::Int, _) => Key::int(self.heap.integer(word)),
            (Kind::Float, _) => Key::Float(f64::from_bits(word)),
            (Kind::Raw | Kind::Byte, _) => Key::Raw(word),
            (_, Some(Type::Str)) => Key::text(Rc::from(self.heap.text(word))),
            (_, Some(Type::Rat)) => Key::Rat(Rc::new(self.rational(word).clone())),
            (_, Some(Type::Object(_) | Type::Variant(_))) if heap::kind(self.heap.header_of(word)) == heap::OBJECT => self.object_key(word),
            _ => Key::Raw(word),
        }
    }

    /// The key of object `word`: its declaration and its fields' keys, nested objects built on an explicit stack
    /// of the objects still open (#1130).
    #[cold]
    #[inline(never)]
    fn object_key(&self, word: Word) -> Key {
        let program = &self.loaded.program;
        // (the object, its declaration, the next field to read, the field keys made so far)
        let open_object = |object: Word| {
            let declaration = heap::payload(self.heap.header_of(object));
            (object, declaration, 0usize, Vec::new())
        };
        let mut open = vec![open_object(word)];
        loop {
            let (object, declaration, next, keys) = open.last_mut().expect("an open object");
            let fields = &program.objects[*declaration as usize].fields;
            match fields.get(*next) {
                Some((name, _)) if is_once_slot(name) => *next += 1,
                Some(&(_, field)) => {
                    let (value, kind, ty) = (self.heap.field(*object, *next), self.kind_of(field), program.ty(field));
                    *next += 1;
                    match (kind, ty) {
                        (_, Some(Type::Object(_) | Type::Variant(_))) if heap::kind(self.heap.header_of(value)) == heap::OBJECT => {
                            open.push(open_object(value));
                        }
                        (kind, ty) => keys.push(self.key(value, kind, ty)),
                    }
                }
                None => {
                    let (_, declaration, _, keys) = open.pop().expect("an open object");
                    let key = Key::Object(declaration, keys.into());
                    match open.last_mut() {
                        Some((_, _, _, parent)) => parent.push(key),
                        None => return key,
                    }
                }
            }
        }
    }
}

/// Why a value cannot key a map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeyRefusal {
    /// Its type is not a key type, or a field is not bound yet (#1076).
    NotKey,
    /// An object that holds itself (#1476).
    Cyclic,
}

impl KeyRefusal {
    fn text(self) -> String {
        match self {
            KeyRefusal::NotKey => "map key must be a scalar, enum, variant, string or value object".into(),
            KeyRefusal::Cyclic => {
                "map key must be a finite value: this object holds itself (its constructor stored self in a field)".into()
            }
        }
    }
}

fn integer_word(runtime: &mut Runtime, value: BigInt) -> Word {
    runtime.heap.big(value)
}

fn finite(value: f64) -> Outcome {
    if value.is_finite() {
        Ok(value.to_bits())
    } else {
        Err("Float value must contain a finite number".into())
    }
}

fn bool_word(value: bool) -> Word {
    Word::from(value)
}

fn compare_flag(op: Cmp, order: Ordering) -> Word {
    bool_word(match op {
        Cmp::Eq => order.is_eq(),
        Cmp::Ne => !order.is_eq(),
        Cmp::Lt => order.is_lt(),
        Cmp::Le => !order.is_gt(),
        Cmp::Gt => order.is_gt(),
        Cmp::Ge => !order.is_lt(),
    })
}

pub(crate) fn slice_bounds(runtime: &Runtime, length: usize, start: Word, end: Word)
    -> Result<std::ops::Range<usize>, String>
{
    let (start, end) = (runtime.big_value(start), runtime.big_value(end));
    if start.is_negative() {
        return Err("Slice start must not be negative".into());
    }
    if start > end {
        return Err("Slice start must be less than or equal to slice end".into());
    }
    if end > BigInt::from(length) {
        return Err("Slice end must not exceed length".into());
    }
    Ok(start.to_usize().expect("validated")..end.to_usize().expect("validated"))
}

// ---- shared arrays (#246) ----

/// Which persistent array representations are on (#246, #250), so that one
/// binary measures each: `OKKAMA_ARRAYS=flat` copies as before, `shared`
/// keeps append chains in shared buffers but no tries, anything else (the
/// default) has both.
fn arrays_mode() -> &'static str {
    static MODE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    MODE.get_or_init(|| std::env::var("OKKAMA_ARRAYS").unwrap_or_default())
}

pub(crate) fn shared_arrays() -> bool {
    arrays_mode() != "flat"
}

pub(crate) fn trie_arrays() -> bool {
    !matches!(arrays_mode(), "flat" | "shared")
}

/// Tries that are only read flatten themselves (`Heap::trie_read`) unless
/// `OKKAMA_ARRAYS=trie` keeps them tries, so that both can be measured.
fn flattening_tries() -> bool {
    arrays_mode() != "trie"
}

/// `a + b + …` when `a` continues a chain of appends: written in place at
/// the frontier of `a`'s buffer when `a` ends there and there is room, else
/// into a new buffer twice the size. `None` for anything else, which is
/// copied flat as before (and marked [`crate::heap::APPENDED`] when `a` is
/// large, so that the next append starts a chain).
fn append_shared(runtime: &mut Runtime, repr: Repr, words: &[Word], size: usize) -> Option<Word> {
    use crate::heap::{PREPENDED, SHARED, payload};
    if !shared_arrays() || words.len() < 2 {
        return None;
    }
    let first = words[0];
    let header = runtime.heap.header_of(first);
    // A version made by an append or a prepend: a chain either way, also
    // one that alternates ends.
    if !continues_chain(runtime, first, header) {
        return None;
    }
    let length = payload(header) as usize;
    // The appended parts are copied out first: one of them may be a version
    // of the very buffer written below.
    let rest: Vec<Word> = words[1..].iter().flat_map(|&w| runtime.heap.elements(w).into_owned()).collect();
    if header & SHARED != 0 {
        let (buffer, start) = runtime.heap.shared(first);
        let (used, capacity) = runtime.heap.buffer_room(buffer);
        if start + length == used && used + rest.len() <= capacity {
            runtime.heap.buffer_extend(buffer, &rest);
            return Some(runtime.heap.allocate_view(repr, buffer, start, size));
        }
    }
    // A new buffer twice the size; a chain that has grown at the front too
    // keeps a quarter of the room there, so that alternating ends does not
    // copy at every turn.
    let head = runtime.heap.elements(first).into_owned();
    let capacity = (2 * size).next_power_of_two();
    let both = header & PREPENDED != 0 || (header & SHARED != 0 && runtime.heap.shared(first).1 > 0);
    let front = if both { (capacity - size) / 4 } else { 0 };
    let buffer = runtime.heap.allocate_buffer(repr, &[&head, &rest], capacity, front);
    Some(runtime.heap.allocate_view(repr, buffer, front, size))
}

/// Text buffers for chains of `+` on strings (#255) unless
/// `OKKAMA_STRINGS=flat`, which keeps every concatenation a copy.
pub(crate) fn shared_strings() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("OKKAMA_STRINGS").map_or(true, |v| v != "flat"))
}

/// The failure text of a `+` whose result would pass the 4 GiB a string can hold (#985).
#[cold]
fn concat_limit() -> String {
    "concatenation: the result would pass the 4 GiB a string can hold".to_string()
}

/// `Some(message)` when `left + right` would be longer than a string can be (#985).
pub(crate) fn concat_too_long(runtime: &Runtime, left: Word, right: Word) -> Option<String> {
    concat_passes_limit(runtime.heap.header_of(left), runtime.heap.header_of(right)).then(concat_limit)
}

/// #1177: `a + b + c …` in one string. A part of [`TEXT_CHAIN_MIN`](crate::heap::TEXT_CHAIN_MIN) bytes or more,
/// or one in a chain of text buffers (`SHARED`, `APPENDED`, `PREPENDED`), takes the pairwise path of `str.concat`
/// (`s = s + a + b` in a loop keeps its amortized appends); otherwise the string is allocated once and each part
/// copied once, marked `APPENDED` when all but the last part reach `TEXT_CHAIN_MIN` (the mark the last pairwise
/// `+` would give). Err: past the 4 GiB a string holds (the pairwise text); Ok(None): `fits` refused the size.
/// Nothing collects in between: the parts are read before the caller's safepoint.
pub(crate) fn concat_parts(runtime: &mut Runtime, parts: &[Word], fits: impl Fn(&Runtime, usize) -> bool) -> Result<Option<Word>, String> {
    use crate::heap::{APPENDED, ASCII, PREPENDED, TEXT_CHAIN_MIN, payload};
    let (mut total, mut ascii, mut chained) = (0u64, true, false);
    for &part in parts {
        let header = runtime.heap.header_of(part);
        let length = payload(header);
        total += u64::from(length);
        ascii &= header & ASCII != 0;
        chained |= length as usize >= TEXT_CHAIN_MIN || header & (APPENDED | PREPENDED) != 0 || runtime.heap.text_chain(part);
    }
    if total > u64::from(u32::MAX) {
        return Err(concat_limit());
    }
    if chained {
        let mut text = parts[0];
        for &part in &parts[1..] {
            match concat_text(runtime, text, part, &fits) {
                Some(word) => text = word,
                None => return Ok(None),
            }
        }
        return Ok(Some(text));
    }
    let size = total as usize;
    if !fits(runtime, size) {
        return Ok(None);
    }
    let mut short: [&str; 16] = [""; 16];
    let mut long: Vec<&str> = Vec::new();
    // SAFETY: allocation neither moves nor collects the parts.
    let texts: &[&str] = if parts.len() <= short.len() {
        for (slot, &part) in short.iter_mut().zip(parts) {
            *slot = unsafe { &*(runtime.heap.text(part) as *const str) };
        }
        &short[..parts.len()]
    } else {
        long.extend(parts.iter().map(|&part| unsafe { &*(runtime.heap.text(part) as *const str) }));
        &long
    };
    let last = texts.last().map_or(0, |text| text.len());
    let string = runtime.heap.allocate_text_with(texts, ascii);
    if shared_strings() && 2 * size <= u32::MAX as usize && size - last >= TEXT_CHAIN_MIN {
        runtime.heap.mark(string, APPENDED);
    }
    Ok(Some(string))
}

/// Would two strings with these headers make one longer than `u32::MAX` bytes?
fn concat_passes_limit(left: u64, right: u64) -> bool {
    use crate::heap::payload;
    u64::from(payload(left)) + u64::from(payload(right)) > u64::from(u32::MAX)
}

#[cfg(test)]
mod concat_limit_tests {
    use super::concat_passes_limit;
    use crate::heap::{STRING, header};
    use crate::word::Repr;

    /// #985: `+` fails before it builds a string past 4 GiB; up to the limit it goes on.
    #[test]
    fn a_concatenation_past_four_gib_is_refused() {
        let text = |bytes: u32| header(STRING, Repr::Raw, bytes);
        assert!(!concat_passes_limit(text(u32::MAX - 1), text(1)));
        assert!(concat_passes_limit(text(u32::MAX), text(1)));
        assert!(concat_passes_limit(text(u32::MAX), text(u32::MAX)));
        assert!(!concat_passes_limit(text(3), text(4)));
    }
}

/// `left + right` on strings (#255): bytes the size of a new allocation,
/// checked against the memory budget first, or `None` when it would exceed
/// it.
///
/// A chain of appends writes at the high end of a text buffer when `left`
/// ends there and there is room, a chain of prepends right before the low
/// end when `right` starts there. A chain that outgrows its buffer moves to
/// one twice the size (three quarters of the room in front for prepends, a
/// quarter for a chain that has grown at both ends), but only when the part
/// added is at most half the other: `s + s`, or a version made from an
/// older one (a branch), is copied flat as before, and so is everything
/// shorter than [`TEXT_CHAIN_MIN`](crate::heap::TEXT_CHAIN_MIN). A flat
/// string made by `+` from a long part is marked
/// [`APPENDED`](crate::heap::APPENDED) or [`PREPENDED`](crate::heap::PREPENDED):
/// its next `+` starts a buffer, and loses the mark, so that more versions
/// made from it (branches) copy instead of each taking a buffer twice its
/// size (x86-64 made that +80…375%).
pub(crate) fn concat_text(runtime: &mut Runtime, left: Word, right: Word, fits: impl Fn(&Runtime, usize) -> bool) -> Option<Word> {
    use crate::heap::{APPENDED, ASCII, PREPENDED, TEXT_CHAIN_MIN, payload};
    let (lh, rh) = (runtime.heap.header_of(left), runtime.heap.header_of(right));
    let (ll, rl) = (payload(lh) as usize, payload(rh) as usize);
    let (size, ascii) = (ll + rl, lh & rh & ASCII != 0);
    let chains = shared_strings() && 2 * size <= u32::MAX as usize;
    // #1176: a slice is SHARED over a flat string too; only a version in a text buffer continues a chain.
    let (left_chain, right_chain) = (runtime.heap.text_chain(left), runtime.heap.text_chain(right));
    let chained = |header: u64, chain: bool| header & (APPENDED | PREPENDED) != 0 || chain;
    // A new buffer for a chain that outgrew its own: the share of the room
    // it keeps in front, as a fraction.
    let mut grow = None;
    // A flat string a buffer is started from: no longer a chain's start.
    let mut spent = None;
    if chains && chained(lh, left_chain) && ll >= rl {
        if left_chain {
            let (buffer, start) = runtime.heap.text_shared(left);
            let (_, high, capacity) = runtime.heap.text_buffer_room(buffer);
            if start + ll == high && high + rl <= capacity {
                let text = runtime.heap.text(right) as *const str;
                // SAFETY: `right` stays where it is; the write lies outside it.
                runtime.heap.text_buffer_write(buffer, unsafe { &*text }, false);
                return Some(runtime.heap.allocate_text_view(buffer, start, size, ascii));
            }
            if start + ll == high && 2 * rl <= ll {
                grow = Some(if start > 0 { (1, 4) } else { (0, 1) });
            }
        } else if 2 * rl <= ll {
            grow = Some(if lh & PREPENDED != 0 { (1, 4) } else { (0, 1) });
            spent = Some(left);
        }
    } else if chains && chained(rh, right_chain) && rl > ll {
        if right_chain {
            let (buffer, start) = runtime.heap.text_shared(right);
            let (low, _, _) = runtime.heap.text_buffer_room(buffer);
            if start == low && start >= ll {
                let text = runtime.heap.text(left) as *const str;
                // SAFETY: as above.
                runtime.heap.text_buffer_write(buffer, unsafe { &*text }, true);
                return Some(runtime.heap.allocate_text_view(buffer, start - ll, size, ascii));
            }
            if start == low && 2 * ll <= rl {
                grow = Some((3, 4));
            }
        } else if 2 * ll <= rl {
            grow = Some((3, 4));
            spent = Some(right);
        }
    }
    let (l, r) = (runtime.heap.text(left) as *const str, runtime.heap.text(right) as *const str);
    // SAFETY: allocation neither moves nor collects the parts.
    let parts: [&str; 2] = unsafe { [&*l, &*r] };
    if let Some((share, of)) = grow {
        let capacity = (2 * size).next_power_of_two();
        if !fits(runtime, capacity) {
            return None;
        }
        let front = (capacity - size) * share / of;
        if let Some(string) = spent {
            runtime.heap.unmark(string, APPENDED | PREPENDED);
        }
        let buffer = runtime.heap.allocate_text_buffer(&parts, capacity, front);
        return Some(runtime.heap.allocate_text_view(buffer, front, size, ascii));
    }
    if !fits(runtime, size) {
        return None;
    }
    let string = runtime.heap.allocate_text_with(&parts, ascii);
    if chains && ll >= TEXT_CHAIN_MIN {
        runtime.heap.mark(string, APPENDED);
    } else if chains && rl >= TEXT_CHAIN_MIN {
        runtime.heap.mark(string, PREPENDED);
    }
    Some(string)
}

/// Was `array` made by an append or a prepend (a flat copy marked so, or a
/// view of a buffer)? A view of a plain array — a slice (#249) or a
/// flattened trie — is not: concatenating it is a one-off and copies once.
fn continues_chain(runtime: &Runtime, array: Word, header: u64) -> bool {
    use crate::heap::{APPENDED, PREPENDED, SHARED};
    header & (APPENDED | PREPENDED) != 0 || (header & SHARED != 0 && runtime.heap.is_buffer(runtime.heap.shared(array).0))
}

/// A slice (and `take`, `drop`, which lower to it) that shares its origin's
/// storage (#249): a view of the flat array, or of the buffer of a view,
/// when the slice keeps at least half of that storage (a quarter of a
/// buffer's room), so a slice never keeps alive more than twice (four
/// times) what it holds. Views always point at the
/// storage itself, never at another view. Smaller slices, short ones and
/// slices of tries are copied, as before. `rest = items.drop(1)` in a loop
/// shares until half is left, copies that half once, and so on: O(n) in all.
fn slice_shared(runtime: &mut Runtime, array: Word, repr: Repr, range: std::ops::Range<usize>) -> Option<Word> {
    use crate::heap::{CHAIN_MIN, SHARED, TRIE, payload};
    let header = runtime.heap.header_of(array);
    if !shared_arrays() || range.len() < CHAIN_MIN || header & TRIE != 0 {
        return None;
    }
    let (storage, start, kept) = if header & SHARED != 0 {
        let (buffer, start) = runtime.heap.shared(array);
        // Of a view over a flat array, what that array holds; of one in a
        // buffer half of its room (#1703): a new buffer has up to four times
        // the room of its elements, and `queue.drop(1) + [x]` must stay in it.
        let kept = if runtime.heap.is_buffer(buffer) {
            runtime.heap.buffer_room(buffer).1 / 2
        } else {
            payload(runtime.heap.header_of(buffer)) as usize
        };
        (buffer, start, kept)
    } else {
        (array, 0, payload(header) as usize)
    };
    if 2 * range.len() < kept {
        return None;
    }
    Some(runtime.heap.allocate_view(repr, storage, start + range.start, range.len()))
}

/// A slice of a byte array (#1690), with the rule of [`slice_shared`]: a view when it keeps at least half of the
/// storage (a quarter of a buffer's room) and is not short, else a copy.
fn slice_bytes(runtime: &mut Runtime, array: Word, range: std::ops::Range<usize>) -> Word {
    use crate::heap::{SHARED, SLICE_MIN, payload};
    if shared_arrays() && range.len() >= SLICE_MIN {
        let header = runtime.heap.header_of(array);
        let (storage, start) = if header & SHARED != 0 { runtime.heap.bytes_shared(array) } else { (array, 0) };
        let kept = if runtime.heap.is_buffer(storage) {
            runtime.heap.buffer_room(storage).1 / 2
        } else {
            payload(runtime.heap.header_of(storage)) as usize
        };
        if 2 * range.len() >= kept {
            return runtime.heap.allocate_byte_view(storage, start + range.start, range.len());
        }
    }
    let bytes = runtime.heap.bytes(array)[range].to_vec();
    runtime.heap.allocate_bytes(&bytes)
}

/// `… + [x] + items` when `items` continues a chain of prepends (#247): the
/// mirror of [`append_shared`]. Written in place right before `items` when
/// it starts at its buffer's lowest written slot and there is room, else
/// into a new buffer twice the size with three quarters of its room in
/// front. `None` for anything else.
fn prepend_shared(runtime: &mut Runtime, repr: Repr, words: &[Word], size: usize) -> Option<Word> {
    use crate::heap::{SHARED, payload};
    if !shared_arrays() || words.len() < 2 {
        return None;
    }
    let last = words[words.len() - 1];
    let header = runtime.heap.header_of(last);
    if !continues_chain(runtime, last, header) {
        return None;
    }
    let length = payload(header) as usize;
    let front: Vec<Word> = words[..words.len() - 1].iter().flat_map(|&w| runtime.heap.elements(w).into_owned()).collect();
    if header & SHARED != 0 {
        let (buffer, start) = runtime.heap.shared(last);
        if runtime.heap.buffer_front_free(buffer, start, front.len(), repr) {
            runtime.heap.buffer_prepend(buffer, start, &front);
            return Some(runtime.heap.allocate_view(repr, buffer, start - front.len(), size));
        }
    }
    let tail = runtime.heap.elements(last).into_owned();
    let capacity = (2 * size).next_power_of_two();
    let room = (capacity - size) * 3 / 4;
    let buffer = runtime.heap.allocate_buffer(repr, &[&front, &tail], capacity, room);
    debug_assert_eq!(length, tail.len());
    Some(runtime.heap.allocate_view(repr, buffer, room, size))
}

/// `a + b + …` on byte arrays: a chain of appends writes at the frontier of a byte buffer (#1690), with the rules of
/// strings ([`concat_text`]): a long result of `+` is marked, the next `+` to it takes a buffer twice the size when
/// what is added is at most half of it, and the mark is spent, so that later versions made from the same array copy.
fn concat_bytes(runtime: &mut Runtime, words: &[Word], size: usize) -> Word {
    use crate::heap::{APPENDED, SHARED, TEXT_CHAIN_MIN, payload};
    let first = words[0];
    let header = runtime.heap.header_of(first);
    let length = payload(header) as usize;
    let added = size - length;
    let chains = shared_arrays() && 2 * size <= u32::MAX as usize && words.iter().all(|&w| runtime.heap.is_bytes(w));
    if chains && length >= added {
        let storage = (header & SHARED != 0).then(|| runtime.heap.bytes_shared(first)).filter(|&(storage, _)| runtime.heap.is_buffer(storage));
        let mut grows = header & APPENDED != 0;
        if let Some((buffer, start)) = storage {
            let (used, capacity) = runtime.heap.buffer_room(buffer);
            grows = start + length == used;
            if grows && used + added <= capacity {
                for &part in &words[1..] {
                    runtime.heap.byte_buffer_extend(buffer, part);
                }
                return runtime.heap.allocate_byte_view(buffer, start, size);
            }
        }
        let capacity = (2 * size).next_power_of_two();
        if grows && 2 * added <= length && !runtime.would_exceed(capacity as u64) {
            let buffer = {
                let parts: Vec<*const [u8]> = words.iter().map(|&w| runtime.heap.bytes(w) as *const [u8]).collect();
                // SAFETY: allocation neither moves nor collects the parts.
                let parts: Vec<&[u8]> = parts.iter().map(|&part| unsafe { &*part }).collect();
                runtime.heap.allocate_byte_buffer(&parts, capacity)
            };
            runtime.heap.unmark(first, APPENDED);
            return runtime.heap.allocate_byte_view(buffer, 0, size);
        }
    }
    let mut packed = Vec::with_capacity(size);
    for &w in words {
        packed.extend_from_slice(&runtime.heap.byte_view(w));
    }
    let array = runtime.heap.allocate_bytes(&packed);
    if chains && length >= TEXT_CHAIN_MIN {
        runtime.heap.mark(array, APPENDED);
    }
    array
}

/// `a + b + …` on arrays (#826): a chain of appends
/// (#246) or prepends (#247) writes into a shared buffer; anything else is
/// copied flat once, for the sum of the parts' lengths, and marked so that
/// the next append or prepend to a long result starts a chain. A byte array
/// (`@byte`) is packed and has buffers of its own ([`concat_bytes`]).
pub(crate) fn concat_arrays(runtime: &mut Runtime, repr: Repr, bytes: bool, words: &[Word]) -> Word {
    let size: usize = words.iter().map(|&w| crate::heap::payload(runtime.heap.header_of(w)) as usize).sum();
    if bytes {
        return concat_bytes(runtime, words, size);
    }
    if let Some(array) = append_shared(runtime, repr, words, size) {
        return array;
    }
    if let Some(array) = prepend_shared(runtime, repr, words, size) {
        return array;
    }
    let mut items = Vec::with_capacity(size);
    for &w in words {
        items.extend_from_slice(&runtime.heap.elements(w));
    }
    let array = runtime.heap.allocate_array(repr, &items);
    // #1186: small ints from parts that hold only small ints.
    if words.iter().all(|&w| runtime.heap.is_smalls(w)) {
        runtime.heap.mark_smalls(array);
    }
    if shared_arrays() && words.len() > 1 {
        let first = crate::heap::payload(runtime.heap.header_of(words[0])) as usize;
        let last = crate::heap::payload(runtime.heap.header_of(words[words.len() - 1])) as usize;
        if first < crate::heap::CHAIN_MIN && last >= crate::heap::CHAIN_MIN {
            runtime.heap.mark(array, crate::heap::PREPENDED);
        }
        if first >= crate::heap::CHAIN_MIN {
            runtime.heap.mark_appended(array);
        }
    }
    array
}

/// `array.slice(start, end)` (and `take`, `drop`): a
/// view of the origin's storage when it keeps at least half of it (#249),
/// else a copy of the range.
pub(crate) fn slice_array(runtime: &mut Runtime, array: Word, start: Word, end: Word) -> Result<Word, String> {
    let length = crate::heap::payload(runtime.heap.header_of(array)) as usize;
    let range = slice_bounds(runtime, length, start, end)?;
    if runtime.heap.is_bytes(array) {
        return Ok(slice_bytes(runtime, array, range));
    }
    let repr = element_repr(runtime, array);
    if let Some(view) = slice_shared(runtime, array, repr, range.clone()) {
        return Ok(view);
    }
    let items: Vec<Word> = runtime.heap.elements(array)[range.clone()].to_vec();
    let slice = runtime.heap.allocate_array(repr, &items);
    // #1186: a copied range of small ints.
    if runtime.heap.is_smalls(array) {
        runtime.heap.mark_smalls(slice);
    }
    // #1152: the slice's structure index from its parent's, when the parent has one.
    runtime.inherit_slice_structure(array, range, slice);
    Ok(slice)
}

/// The position `index` inside `array`, or `array.get`'s failure.
fn position_inside(runtime: &Runtime, array: Word, index: Word) -> Result<usize, String> {
    let length = crate::heap::payload(runtime.heap.header_of(array)) as usize;
    word::small_value(index)
        .and_then(|i| usize::try_from(i).ok())
        .filter(|&i| i < length)
        .ok_or_else(|| crate::texts::array_index(&runtime.heap, index, length as u64))
}

/// `array.removed(index)`: a copy without one element
/// (#251); `array.get`'s bounds.
pub(crate) fn remove_at(runtime: &mut Runtime, array: Word, index: Word) -> Result<Word, String> {
    let at = position_inside(runtime, array, index)?;
    if runtime.heap.is_bytes(array) {
        let mut bytes = runtime.heap.bytes(array).to_vec();
        bytes.remove(at);
        return Ok(runtime.heap.allocate_bytes(&bytes));
    }
    let repr = element_repr(runtime, array);
    let mut items = runtime.heap.elements(array).into_owned();
    items.remove(at);
    let copy = runtime.heap.allocate_array(repr, &items);
    // #1186: small ints less one.
    if runtime.heap.is_smalls(array) {
        runtime.heap.mark_smalls(copy);
    }
    Ok(copy)
}

/// `array.replaced(index, item)`: a copy with one
/// element replaced; a chain of replacements in a large array becomes a
/// trie, which copies one path per replacement instead of the array (#250).
/// `array.get`'s bounds.
pub(crate) fn replace_at(runtime: &mut Runtime, array: Word, index: Word, item: Word) -> Result<Word, String> {
    let at = position_inside(runtime, array, index)?;
    if runtime.heap.is_bytes(array) {
        let mut bytes = runtime.heap.bytes(array).to_vec();
        bytes[at] = item as u8;
        return Ok(runtime.heap.allocate_bytes(&bytes));
    }
    let repr = element_repr(runtime, array);
    let header = runtime.heap.header_of(array);
    if trie_arrays() && header & crate::heap::TRIE != 0 {
        return Ok(runtime.heap.trie_set(array, at, item));
    }
    // #1186: small ints with one small int replaced.
    let smalls = runtime.heap.is_smalls(array) && item & 1 == 1;
    let mut items = runtime.heap.elements(array).into_owned();
    items[at] = item;
    let length = items.len();
    if trie_arrays() && length >= crate::heap::TRIE_MIN {
        if header & crate::heap::REPLACED != 0 {
            return Ok(runtime.heap.trie_from(repr, &items));
        }
        let copy = runtime.heap.allocate_array(repr, &items);
        runtime.heap.mark(copy, crate::heap::REPLACED);
        if smalls {
            runtime.heap.mark_smalls(copy);
        }
        return Ok(copy);
    }
    let copy = runtime.heap.allocate_array(repr, &items);
    if smalls {
        runtime.heap.mark_smalls(copy);
    }
    Ok(copy)
}

// ---- structural equality ----

/// A new array for register `dst` of `function`: byte arrays (`@byte`) are
/// packed, whatever produced the words.
pub(crate) fn new_array(runtime: &mut Runtime, function: usize, dst: okkama_sparrow::Register, repr: Repr, items: &[Word]) -> Word {
    let program = &runtime.loaded.program;
    let ty = program.functions[function].registers[dst.0 as usize];
    if let Some(Type::Array(element)) = program.ty(ty)
        && Kind::of(program, *element) == Kind::Byte {
            let bytes: Vec<u8> = items.iter().map(|&w| w as u8).collect();
            return runtime.heap.allocate_bytes(&bytes);
        }
    runtime.heap.allocate_array(repr, items)
}

pub(crate) fn equal(runtime: &Runtime, left: Word, right: Word, ty: TypeRef) -> Result<bool, String> {
    let program = &runtime.loaded.program;
    let mut pending = vec![(left, right, ty)];
    // Visited pairs, only once a composite value is entered.
    let mut seen: crate::word::FastSet<(Word, Word)> = Default::default();
    while let Some((a, b, ty)) = pending.pop() {
        let kind = runtime.kind_of(ty);
        match kind {
            Kind::Int => {
                if runtime.big_value(a) != runtime.big_value(b) {
                    return Ok(false);
                }
                continue;
            }
            // Numerically, as scalar `==` (#314): `-0.0 == 0.0`.
            Kind::Float => {
                if f64::from_bits(a) != f64::from_bits(b) {
                    return Ok(false);
                }
                continue;
            }
            Kind::Raw | Kind::Byte => {
                if a != b {
                    return Ok(false);
                }
                continue;
            }
            Kind::Ref => {}
        }
        if a == UNBOUND || b == UNBOUND {
            return Err("cannot compare internal or undefined values".into());
        }
        match program.ty(ty) {
            Some(Type::Any) => {
                if a == b {
                    continue;
                }
                return Err("Cannot compare any without narrowing".into());
            }
            Some(Type::Str) => {
                if runtime.heap.text(a) != runtime.heap.text(b) {
                    return Ok(false);
                }
            }
            Some(Type::Rat) => {
                if runtime.rational(a) != runtime.rational(b) {
                    return Ok(false);
                }
            }
            Some(Type::Range) => {
                let (x, y) = (
                    runtime.heap.payload::<RangeValue>(a).expect("range"),
                    runtime.heap.payload::<RangeValue>(b).expect("range"),
                );
                if x.inclusive != y.inclusive
                    || runtime.big_value(x.start) != runtime.big_value(y.start)
                    || runtime.big_value(x.end) != runtime.big_value(y.end)
                {
                    return Ok(false);
                }
            }
            Some(Type::Array(_)) if runtime.heap.is_bytes(a) && runtime.heap.is_bytes(b) => {
                if runtime.heap.bytes(a) != runtime.heap.bytes(b) {
                    return Ok(false);
                }
            }
            Some(Type::Array(element)) => {
                let (x, y) = (runtime.heap.elements(a), runtime.heap.elements(b));
                if x.len() != y.len() {
                    return Ok(false);
                }
                // Scalar elements compare in place, without the pair stack.
                match runtime.kind_of(*element) {
                    Kind::Float => {
                        if !x.iter().zip(y.iter()).all(|(&x, &y)| f64::from_bits(x) == f64::from_bits(y)) {
                            return Ok(false);
                        }
                    }
                    Kind::Raw | Kind::Byte => {
                        if x != y {
                            return Ok(false);
                        }
                    }
                    Kind::Int | Kind::Ref => {
                        if a != b && seen.insert((a, b)) {
                            pending.extend(x.iter().zip(y.iter()).rev().map(|(&x, &y)| (x, y, *element)));
                        }
                    }
                }
            }
            Some(Type::Map(_, value)) => {
                let (x, y) = (
                    runtime.heap.payload::<MapValue>(a).expect("map"),
                    runtime.heap.payload::<MapValue>(b).expect("map"),
                );
                if x.entries.len() != y.entries.len() {
                    return Ok(false);
                }
                if a != b && seen.insert((a, b)) {
                    // Scalar values compare in place, as array elements do.
                    let kind = runtime.kind_of(*value);
                    for ((k, (_, v)), (k2, (_, v2))) in x.entries.iter().zip(y.entries.iter()) {
                        if k != k2 {
                            return Ok(false);
                        }
                        match kind {
                            Kind::Float if f64::from_bits(*v) != f64::from_bits(*v2) => return Ok(false),
                            Kind::Raw | Kind::Byte if v != v2 => return Ok(false),
                            Kind::Float | Kind::Raw | Kind::Byte => {}
                            Kind::Int | Kind::Ref => pending.push((*v, *v2, *value)),
                        }
                    }
                }
            }
            Some(Type::Object(_) | Type::Successor(_) | Type::Role(_) | Type::Variant(_)) => {
                let (ha, hb) = (runtime.heap.header_of(a), runtime.heap.header_of(b));
                if heap::kind(ha) != heap::OBJECT || heap::kind(hb) != heap::OBJECT {
                    if a != b {
                        return Ok(false);
                    }
                    continue;
                }
                if heap::payload(ha) != heap::payload(hb) {
                    return Ok(false);
                }
                // The runtime holds this object's state, not its fields (#956).
                if runtime.held.get(heap::payload(ha) as usize).copied().unwrap_or(false) {
                    if a != b {
                        return Ok(false);
                    }
                    continue;
                }
                if a != b && seen.insert((a, b)) {
                    let fields = &program.objects[heap::payload(ha) as usize].fields;
                    for (index, (name, field)) in fields.iter().enumerate().rev() {
                        // A `once let` slot is a cache, not part of the value (#491).
                        if is_once_slot(name) {
                            continue;
                        }
                        let (x, y) = (runtime.heap.field(a, index), runtime.heap.field(b, index));
                        let unbound = |w: Word| match runtime.kind_of(*field) {
                            Kind::Float | Kind::Raw | Kind::Byte => w == word::UNBOUND_RAW,
                            _ => w == UNBOUND,
                        };
                        if unbound(x) || unbound(y) {
                            return Err("cannot compare unbound object fields".into());
                        }
                        pending.push((x, y, *field));
                    }
                }
            }
            _ => {
                // Handles, futures, closures: identity (ranges compare structurally above).
                if a != b {
                    return Ok(false);
                }
            }
        }
    }
    Ok(true)
}

/// A hidden `once let` slot (#491): the compiler names them `$once0`, `$once1`, …
/// They cache an answer, so equality, map keys and dumps leave them out.
pub(crate) fn is_once_slot(name: &str) -> bool {
    name.starts_with("$once")
}

// ---- the helper ----

/// Positional `builder.new` entry point; shares `builder_new` and its accounting with the generic path.
#[inline(never)]
pub extern "C" fn rt_builder_new(ctx: *mut Ctx, repr: u64) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let word = builder_new(runtime, Repr::from_bits(repr));
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

#[inline(never)]
pub extern "C" fn rt_builder_finish(ctx: *mut Ctx, builder: Word, packed: u64) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    // An array past the length limit fails the program (#1033): no panic in a direct helper.
    let outcome = builder_finish(runtime, builder, packed != 0);
    exec_outcome(runtime, ctx, frame, outcome, |_| Repr::Ref)
}

/// #344 integration: the existing Rat/IntValue representation and exact
/// constructor, without a second rational representation or instruction decode.
#[inline(never)]
pub extern "C" fn rt_rat_new(ctx: *mut Ctx, left: Word, right: Word) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let outcome = rat_new(runtime, left, right);
    exec_outcome(runtime, ctx, frame, outcome, |_| Repr::Ref)
}

/// Read the concrete payload through Rust's checked downcast and Entries::len,
/// never by assuming an offset in a Rust enum or BTreeMap. Heap::int preserves
/// the tagged-small / BigInt rule even for a theoretical very large map.
#[inline(never)]
pub extern "C" fn rt_map_len(ctx: *mut Ctx, map: Word) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let word = map_len(runtime, map);
    runtime.safepoint(frame, ctx, &[(word, Repr::Int)]);
    word
}

/// #1171: a builder is a heap cell (`heap::BUILDER`); its first push makes its buffer.
pub(crate) fn builder_new(runtime: &mut Runtime, repr: Repr) -> Word {
    runtime.heap.allocate_builder(repr, 0)
}

/// #1186: a builder of the `builder.new` site `site`. It starts empty, as `builder_new`'s: its first push
/// (`rt_builder_push`, where a builder without room goes) makes the room the site learned. A builder that stays
/// empty (a filter that keeps nothing, the common case) allocates nothing.
pub(crate) fn builder_learned(runtime: &mut Runtime, repr: Repr, site: u32) -> Word {
    runtime.heap.allocate_builder_at(repr, 0, site)
}

/// #1186: a builder without room yet (its first push): the room its site learned (0: none), bounded by the cap as
/// `builder.sized`'s is. Loads and tests only: `rt_builder_push` keeps its frame.
#[inline]
fn learned_room(runtime: &Runtime, builder: Word) -> usize {
    let site = runtime.heap.builder_site(builder);
    if site == 0 {
        return 0;
    }
    (hint_of(runtime, site) as i64).min(SIZED_LIMIT) as usize
}

/// #1186: the first push of a builder whose site learned `room`, bounded by the memory budget as `builder.sized`'s
/// is. The room is a hint only: the result is the same with any room. Out of line: the budget's registers and
/// the second call would otherwise be saved by every push (reduce-build: +26 instructions a builder).
#[inline(never)]
fn push_learned(runtime: &mut Runtime, builder: Word, item: Word, room: usize) -> Word {
    if !runtime.would_exceed((room as u64 + 1) * 8) {
        runtime.heap.builder_reserve(builder, room);
    }
    runtime.heap.builder_push(builder, item);
    builder
}

/// #1186: a hint entry's flag: the site's last two lengths agreed within a factor of two. Only then is the last length
/// a hint: a site that alternates between long and short results (a helper called on a large array, then a small
/// one) would otherwise give a short result the long one's room (10-app: 1.7 million unused elements in 20
/// repetitions). The rest of the entry is the last length (at most `SIZED_LIMIT` is ever used).
#[cfg(feature = "jit")]
const HINT_AGREED: u32 = 1 << 31;

/// #1186: the learned length of `site` (0: none, the last two lengths did not agree, or no JIT).
fn hint_of(runtime: &Runtime, site: u32) -> u32 {
    #[cfg(feature = "jit")]
    {
        let entry = runtime.jit.cold.hints.get(site as usize).copied().unwrap_or(0);
        if entry & HINT_AGREED != 0 { entry & !HINT_AGREED } else { 0 }
    }
    #[cfg(not(feature = "jit"))]
    {
        let _ = (runtime, site);
        0
    }
}

/// #1186: `site`'s builder finished with `length` elements: the next one starts with that room. Hinted room the
/// builder did not use is counted. Out of line, and reached by long results only (`builder_finish`): inlined, it
/// made `builder_finish` too large for `rt_builder_finish`, and every finish paid the frame of the heap's part
/// (reduce-build: +52 instructions an iteration).
#[inline(never)]
fn learn(runtime: &mut Runtime, site: u32, length: usize, capacity: usize) {
    if site == 0 {
        return;
    }
    #[cfg(feature = "jit")]
    {
        // The common case, without touching the table: a short result in a builder that took no long room. (A
        // builder that took a long room is the case where a short result must clear its site's entry.)
        if length < HINT_MIN && capacity < HINT_MIN {
            return;
        }
        let Some(entry) = runtime.jit.cold.hints.get_mut(site as usize) else { return };
        let old = *entry;
        // The room the builder took at its first push (the agreed last length) and did not use. An empty builder
        // took none, and neither did one whose first push the memory budget kept from reserving it (#1492): its
        // capacity never reached the room.
        if old & HINT_AGREED != 0 && length > 0 {
            let room = u64::from(old & !HINT_AGREED).min(SIZED_LIMIT as u64);
            if capacity as u64 >= room {
                runtime.heap.memory.hinted_unused += room.saturating_sub(length as u64);
            }
        }
        // A short result is cheap to grow to: nothing learned, and a site that made a long one before forgets it
        // (a short result must not get the long room). The common case in real code costs one comparison.
        if length < HINT_MIN {
            if old != 0 {
                *entry = 0;
            }
            return;
        }
        let last = u64::from(old & !HINT_AGREED);
        let length = (length as u64).min(u64::from(!HINT_AGREED));
        let agreed = length <= 2 * last && last <= 2 * length;
        *entry = length as u32 | if agreed { HINT_AGREED } else { 0 };
    }
    #[cfg(not(feature = "jit"))]
    let _ = (runtime, length, capacity);
}

/// #1186: results shorter than this are not learned: a builder grows to them through a few small cells, and the
/// table is not written for the many short builders of real code (10-app: 330 000 a repetition).
const HINT_MIN: usize = 64;

#[inline(never)]
pub extern "C" fn rt_builder_learned(ctx: *mut Ctx, repr: u64, site: u64) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let word = builder_learned(runtime, Repr::from_bits(repr), site as u32);
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

/// #1171: the most room `builder.sized` makes before the first push (32 MiB of words); past it the builder grows
/// as it is filled. A larger count still works: a map over a huge range keeps failing at the length limit, without
/// claiming its memory up front.
const SIZED_LIMIT: i64 = 1 << 22;

/// `builder.sized`: a builder with room for `count` elements (a small int between 0 and [`SIZED_LIMIT`]; anything
/// else is no hint). #1206: a room that would cross the memory budget is no hint either — the count is only a hint,
/// so it must not stop a run that never needs that memory; the builder then grows under the budget as it is filled.
pub(crate) fn builder_sized(runtime: &mut Runtime, repr: Repr, count: Word) -> Word {
    let mut room = crate::word::small_value(count).map_or(0, |count| count.clamp(0, SIZED_LIMIT)) as usize;
    // The buffer's words: the elements and its header.
    if room > 0 && runtime.would_exceed((room as u64 + 1) * 8) {
        room = 0;
    }
    runtime.heap.allocate_builder(repr, room)
}

#[inline(never)]
pub extern "C" fn rt_builder_sized(ctx: *mut Ctx, repr: u64, count: Word) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let word = builder_sized(runtime, Repr::from_bits(repr), count);
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

/// #1519: a copy of `builder`, for a small-int version that enters a running loop: a restart needs the builder as the
/// interpreter left it.
#[inline(never)]
pub extern "C" fn rt_builder_copy(ctx: *mut Ctx, builder: Word) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let word = runtime.heap.copy_builder(builder);
    runtime.safepoint(frame, ctx, &[(word, Repr::Ref)]);
    word
}

#[inline]
pub(crate) fn builder_finish(runtime: &mut Runtime, object: Word, packed: bool) -> Outcome {
    let length = runtime.heap.builder_length(object);
    let capacity = runtime.heap.builder_capacity(object);
    // #1186: a short result in a builder that took no long room learns nothing (`learn`'s first rule, tested here).
    if length >= HINT_MIN || capacity >= HINT_MIN {
        let site = runtime.heap.builder_site(object);
        learn(runtime, site, length, capacity);
    }
    // An array or byte array holds at most 2^32 - 1 elements (#985): `map` or `filter` over a huge
    // range fails the program here, before the heap's length check would panic (#1033).
    if crate::heap::passes_length_limit(length) {
        return Err(array_limit());
    }
    // #1111: an empty result (a filter that kept nothing, the common case in real code) is the shared empty array
    // of its representation (#1168): no allocation and no copy.
    if length == 0 {
        let repr = crate::heap::element_repr(runtime.heap.header_of(object));
        return Ok(runtime.heap.empty_array(if packed { crate::runtime::ARRAY_BYTES } else { repr as u64 }));
    }
    Ok(runtime.heap.builder_finish(object, packed))
}

/// The failure text of an array that would pass the 2^32 - 1 elements an array can hold (#1033).
#[cold]
fn array_limit() -> String {
    "array: the result would pass the 4294967295 elements an array can hold".to_string()
}

fn rat_new(runtime: &mut Runtime, left: Word, right: Word) -> Outcome {
    let ratio = Rat::new(&runtime.int_value(left), &runtime.int_value(right))?;
    Ok(runtime.rational_new(ratio))
}

fn map_len(runtime: &mut Runtime, map: Word) -> Word {
    let length = runtime.heap.payload::<MapValue>(map).expect("map").entries.len();
    runtime.heap.int(length as i64)
}

/// `builder.push`: append a word to a builder (no collection here: a full buffer is replaced by one twice as big,
/// which the next safepoint counts). Returns the builder.
#[inline(never)]
pub extern "C" fn rt_builder_push(ctx: *mut Ctx, builder: Word, item: Word) -> Word {
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    // #1186: machine code pushes inline while there is room; a builder's first push comes here.
    if runtime.heap.builder_capacity(builder) == 0 {
        let room = learned_room(runtime, builder);
        if room > 1 {
            return push_learned(runtime, builder, item, room);
        }
    }
    runtime.heap.builder_push(builder, item);
    builder
}

/// Element `position` (in bounds) of a trie array (#250), for machine code.
#[inline(never)]
pub extern "C" fn rt_trie_get(ctx: *mut Ctx, array: Word, position: u64) -> Word {
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    // #1526: a loop that read the header before it goes on calling after the trie has flattened itself.
    if runtime.heap.header_of(array) & crate::heap::TRIE == 0 {
        return runtime.heap.elements(array)[position as usize];
    }
    if flattening_tries() {
        runtime.heap.trie_read(array, position as usize)
    } else {
        runtime.heap.trie_get(array, position as usize)
    }
}

/// #1233: what `builder.range` adds, known before a single element is built: the elements from `first`, how many
/// (saturated at `u64::MAX`), and how many of them are big integers (past the inline ones), each at most `big_bytes`:
/// its cell, its box and its digits. `first` is None for inline endpoints, whose elements are all inline from `small_first`.
pub(crate) struct RangeSize {
    pub(crate) small_first: i64,
    pub(crate) first: Option<BigInt>,
    pub(crate) count: u64,
    pub(crate) big: u64,
    pub(crate) big_bytes: u64,
}

impl RangeSize {
    /// The elements of `start..end` (or `start..=end`); None when the start is past the end (the range fails).
    pub(crate) fn of(runtime: &Runtime, start: Word, end: Word, inclusive: bool) -> Option<Self> {
        let saturated = |n: &BigInt| n.to_u64().unwrap_or(if n.is_negative() { 0 } else { u64::MAX });
        if let (Some(first), Some(last)) = (word::small_value(start), word::small_value(end)) {
            if first > last {
                return None;
            }
            // Inline endpoints, the usual case: every element is inline, and the count fits in a u64.
            let count = (last as i128 - first as i128 + i128::from(inclusive)) as u64;
            return Some(Self { small_first: first, first: None, count, big: 0, big_bytes: 0 });
        }
        let (first, end) = (runtime.big_value(start), runtime.big_value(end));
        if first > end {
            return None;
        }
        let stop = if inclusive { end } else { end - 1 };
        let total: BigInt = (&stop - &first + 1u8).max(BigInt::ZERO);
        // The inline elements are those between SMALL_MIN and SMALL_MAX; the rest are big.
        let low = (&first).max(&BigInt::from(word::SMALL_MIN)).clone();
        let high = (&stop).min(&BigInt::from(word::SMALL_MAX)).clone();
        let big = saturated(&(&total - (high - low + 1u8).max(BigInt::ZERO)));
        let count = saturated(&total);
        let widest = first.abs().max(stop.abs());
        // A two-word cell, the boxed BigInt (a vector and a sign) and its 64-bit digits, rounded up.
        let big_bytes = 16 + std::mem::size_of::<BigInt>() as u64 + widest.bits().div_ceil(64) * 8;
        Some(Self { small_first: 0, first: Some(first), count, big, big_bytes })
    }

    /// The bytes adding the range to `builder` allocates: the buffer's growth and the big integers.
    pub(crate) fn bytes(&self, runtime: &Runtime, builder: Word) -> u64 {
        let growth = usize::try_from(self.count).map_or(u64::MAX, |count| runtime.heap.builder_growth(builder, count));
        growth.saturating_add(self.big.saturating_mul(self.big_bytes))
    }

    /// The builder's length with the range added, when it stays within the length limit of an array (#1033).
    pub(crate) fn fits(&self, runtime: &Runtime, builder: Word) -> Option<usize> {
        let total = usize::try_from(self.count).ok()?.checked_add(runtime.heap.builder_length(builder))?;
        // Below usize::MAX too: on 32-bit targets the length limit is usize::MAX itself.
        (!heap::passes_length_limit(total) && total < usize::MAX).then_some(total)
    }
}

/// Execute instruction `pc` of `function` with its used words at `uses`.
///
/// SAFETY: called from machine code with its context; `uses` holds one word
/// per `Access::Use` of the instruction, in `visit` order.
#[inline(never)]
pub extern "C" fn rt_exec(
    ctx: *mut Ctx,
    function: u64,
    pc: u64,
    uses: *const Word,
    registers: *const okkama_sparrow::Register,
    count: u64,
) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let function = function as usize;
    // SAFETY: the functions' code is never mutated while machine code runs
    // (`global` swaps only `program.globals[i].data`, another Vec), so the
    // instruction stays valid while the runtime is borrowed mutably.
    let instruction: &I = unsafe { &*(&runtime.loaded.program.functions[function].code[pc as usize] as *const I) };
    runtime.count(|_| format!("exec {}", instruction.mnemonic()));
    // Direction-specific denominators for #537. Other cvt forms still use
    // rt_exec, so the aggregate exec-cvt count is not a guard-miss count.
    if runtime.stats.is_some()
        && let I::Convert { dst, source } = instruction
    {
        let direction = match (runtime.ty(function, *source), runtime.ty(function, dst.0)) {
            (Some(Type::Int), Some(Type::Float)) => Some("generic cvt int.float"),
            (Some(Type::Float), Some(Type::Int)) => Some("generic cvt float.int"),
            _ => None,
        };
        if let Some(direction) = direction {
            runtime.count(|_| direction.into());
        }
    }
    // The instruction's uses in visit order, as the call site recorded them
    // when it was compiled, and one word for each.
    // SAFETY: the table lives with the machine code; the caller spilled one
    // word per register.
    let registers = unsafe { std::slice::from_raw_parts(registers, count as usize) };
    let words = unsafe { std::slice::from_raw_parts(uses, count as usize) };
    let operands = Operands::new(registers, words);
    let value = |register: &okkama_sparrow::Register| operands.value(register);
    if runtime.limits.memory.is_some()
        && let Some(bytes) = result_bytes(runtime, instruction, &value)
            && runtime.would_exceed(bytes) {
                return runtime.exhaust(ctx, crate::budget::Exhausted::Memory);
            }
    let outcome = match instruction {
        // Spawning runs the worker's driver now: it needs the context.
        I::WorkerSpawn { entry, args, direct, .. } => {
            let arguments: Vec<Word> = args.iter().map(value).collect();
            match runtime.limits.permits_workers() {
                Err(message) => Err(message),
                Ok(()) => crate::worker::spawn(runtime, &mut *ctx, value(entry), &arguments, *direct),
            }
        }
        // The init of a constant runs machine code: it needs the context.
        I::GlobalGet { global, .. } => crate::intrinsics::global(ctx, runtime, *global as usize),
        // A panic (a heap length past 4 GiB, #985) must not unwind through
        // machine code: it stops the run and poisons the runtime, as a native's
        // does (H-14, #1009).
        _ => match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            execute(runtime, function, instruction, &operands)
        })) {
            Ok(outcome) => outcome,
            Err(payload) => {
                runtime.poisoned = true;
                let message = format!("internal error in {}: {}", instruction.mnemonic(), crate::runtime::panic_text(&*payload));
                return crate::runtime::fatal(ctx, runtime, message);
            }
        },
    };
    // #529: a container made from summarized parts is summarized at birth; #1183: from parts that reach no
    // identity, inert at birth.
    if let Ok(result) = outcome
        && runtime.resources.enabled
        && matches!(instruction, I::ArraySlice { .. } | I::ArrayConcat { .. } | I::MapNew { .. } | I::MapMerge { .. })
    {
        let types = &runtime.loaded.program.functions[function].registers;
        let parts: Vec<(Word, Repr)> = registers.iter().zip(words)
            .map(|(register, &word)| (word, runtime.kind_of(types[register.0 as usize]).repr()))
            .collect();
        runtime.inherit_summary(result, &parts);
        runtime.inherit_inert(result, &parts);
    }
    exec_outcome(runtime, ctx, frame, outcome, |runtime| def_repr(runtime, function, instruction))
}

fn exec_outcome(runtime: &mut Runtime, ctx: &mut Ctx, frame: u64, outcome: Outcome, repr: impl FnOnce(&Runtime) -> Repr) -> Word {
    match outcome {
        Ok(word) => {
            if runtime.heap.needs_collection() {
                let repr = repr(runtime);
                runtime.safepoint(frame, ctx, &[(word, repr)]);
            }
            word
        }
        Err(message) => {
            ctx.failure = runtime.failure_new(FailureKind::Program(message));
            ctx.status = crate::runtime::FAILED;
            0
        }
    }
}

/// The words of an instruction's uses, in the order the call site recorded
/// them (the instruction's visit order, with one word per occurrence of a register).
pub(crate) struct Operands<'a> {
    registers: &'a [okkama_sparrow::Register],
    words: &'a [Word],
}
impl<'a> Operands<'a> {
    pub(crate) fn new(registers: &'a [okkama_sparrow::Register], words: &'a [Word]) -> Self {
        Self { registers, words }
    }
    /// The word of `register`, searched: an instruction has a few uses.
    pub(crate) fn value(&self, register: &okkama_sparrow::Register) -> Word {
        self.words[self.registers.iter().position(|r| r == register).expect("used register")]
    }
    /// The word of `register`, the use at `index` in visit order: one
    /// comparison for an instruction with many uses, which a search would
    /// make quadratic (#449); a search if the order differs.
    pub(crate) fn nth(&self, index: usize, register: &okkama_sparrow::Register) -> Word {
        match self.registers.get(index) {
            Some(r) if r == register => self.words[index],
            _ => self.value(register),
        }
    }
}

/// The size of the result of an instruction whose result can be much larger
/// than its operands (#72) — a join, a replacement — before it is built,
/// so a memory budget stops it instead of the allocation it would make.
fn result_bytes(runtime: &Runtime, instruction: &I, value: &dyn Fn(&okkama_sparrow::Register) -> Word) -> Option<u64> {
    let text = |register| runtime.heap.text(value(register));
    match instruction {
        I::ArrayJoin { array, separator, .. } => {
            let elements = runtime.heap.elements(value(array));
            let parts: u64 = elements.iter().map(|&element| runtime.heap.text(element).len() as u64).sum();
            Some(parts + text(separator).len() as u64 * elements.len().saturating_sub(1) as u64)
        }
        I::StrReplace { text: source, pattern, replacement, .. } => {
            Some(replace_bytes(text(source), text(pattern), text(replacement)))
        }
        // The results that can be much larger than their inputs are measured
        // before they are built (#1009): `repeat` up to its 1 GiB limit, and
        // `replace_first` by one replacement.
        I::StrFn { op: StrFn::Repeat, args, .. } => {
            let count = runtime.small_or_big(value(&args[1])).unwrap_or(i64::MAX).max(0) as u64;
            Some((text(&args[0]).len() as u64).saturating_mul(count))
        }
        I::StrReplaceFirst { text: source, replacement, .. } => {
            Some(text(source).len() as u64 + text(replacement).len() as u64)
        }
        // #1234: a word per character (up to eight times the text's bytes), and the text's copy meanwhile.
        I::StrFn { op: StrFn::Characters, args, .. } => {
            let source = text(&args[0]);
            Some(8 * (source.chars().count() as u64 + 1) + source.len() as u64)
        }
        // #1233: a range's elements and big integers, before any is built. A range past the length limit or with
        // its start past its end is not measured: the instruction fails without allocating. Below the heap watch's
        // probing step a range is not measured either: probing is a system call (mimalloc's process info), and the
        // watch bounds such growth as it bounds any other allocation.
        I::BuilderRange { builder, start, end, inclusive, .. } => {
            let size = RangeSize::of(runtime, value(start), value(end), *inclusive)?;
            size.fits(runtime, value(builder))?;
            Some(size.bytes(runtime, value(builder))).filter(|&bytes| bytes >= crate::budget::PROBE_BYTES as u64)
        }
        _ => None,
    }
}

fn def_repr(runtime: &Runtime, function: usize, instruction: &I) -> Repr {
    let mut repr = Repr::Raw;
    instruction.visit(&mut |access| {
        if let Access::Def(register) = access {
            repr = runtime.loaded.functions[function].kinds[register.0 as usize].repr();
        }
    });
    repr
}

fn execute(runtime: &mut Runtime, function: usize, instruction: &I, operands: &Operands<'_>) -> Outcome {
    let value = |register: &okkama_sparrow::Register| operands.value(register);
    // SAFETY: as in rt_exec, the loaded program is immutable during execution.
    let kinds: &[Kind] = unsafe { &*(runtime.loaded.functions[function].kinds.as_slice() as *const [Kind]) };
    match instruction {
        I::IntAnd { left, right, .. }
        | I::IntOr { left, right, .. }
        | I::IntXor { left, right, .. }
        | I::IntShl { left, right, .. }
        | I::IntShr { left, right, .. }
        | I::IntUshr { left, right, .. } => {
            let op = match instruction {
                I::IntAnd { .. } => Bitwise::And,
                I::IntOr { .. } => Bitwise::Or,
                I::IntXor { .. } => Bitwise::Xor,
                I::IntShl { .. } => Bitwise::Shl,
                I::IntShr { .. } => Bitwise::Shr,
                _ => Bitwise::Ushr,
            };
            int_bitwise(runtime, op, value(left), value(right))
        }
        I::ByteAnd { left, right, .. }
        | I::ByteOr { left, right, .. }
        | I::ByteXor { left, right, .. }
        | I::ByteShl { left, right, .. }
        | I::ByteShr { left, right, .. }
        | I::ByteUshr { left, right, .. } => {
            let op = match instruction {
                I::ByteAnd { .. } => Bitwise::And,
                I::ByteOr { .. } => Bitwise::Or,
                I::ByteXor { .. } => Bitwise::Xor,
                I::ByteShl { .. } => Bitwise::Shl,
                I::ByteShr { .. } => Bitwise::Shr,
                _ => Bitwise::Ushr,
            };
            byte_bitwise(runtime, op, value(left), value(right))
        }
        I::ByteNot { operand, .. } => Ok(Word::from(!(value(operand) as u8))),
        I::Bits { op, byte, value: source, count, .. } => {
            bit_action(runtime, *op, *byte, value(source), count.map(|count| value(&count)))
        }
        I::RangeNew { start, end, inclusive, .. } => {
            let (start, end) = (value(start), value(end));
            if runtime.big_value(start) > runtime.big_value(end) {
                return Err("Range start must be less than or equal to range end".into());
            }
            Ok(runtime.heap.allocate_payload(Box::new(RangeValue { start, end, inclusive: *inclusive })))
        }
        I::RangePart { range, end, .. } => {
            let range = runtime.heap.payload::<RangeValue>(value(range)).expect("range");
            let (start, bound, inclusive) = (range.start, range.end, range.inclusive);
            if !*end {
                Ok(start)
            } else if !inclusive {
                Ok(bound)
            } else {
                let next = runtime.big_value(bound) + 1;
                Ok(integer_word(runtime, next))
            }
        }
        I::StrUtf8 { text, .. } => {
            // SAFETY of the copy: the text is a live heap string.
            let bytes = runtime.heap.text(value(text)).as_bytes().to_vec();
            Ok(runtime.heap.allocate_bytes(&bytes))
        }
        I::StrFn { op, args, .. } => str_fn(runtime, *op, args.iter().map(value).collect()),
        I::StrReplaceFirst { text, pattern, replacement, .. } => {
            str_replace(runtime, value(text), value(pattern), value(replacement), true)
        }
        I::IntNot { operand, .. } => int_not(runtime, value(operand)),
        I::IntNeg { operand, .. } => {
            let n = -runtime.big_value(value(operand));
            Ok(integer_word(runtime, n))
        }
        I::IntAbs { operand, .. } => int_abs(runtime, value(operand)),
        I::Sign { operand, .. } => sign(runtime, kinds[operand.0 as usize], value(operand)),
        I::FloatMod { left, right, .. } | I::FloatPow { left, right, .. } => {
            let op = if matches!(instruction, I::FloatMod { .. }) {
                crate::scalar::FLOAT_MOD
            } else {
                crate::scalar::FLOAT_POW
            };
            crate::scalar::float_binary(op, f64::from_bits(value(left)), f64::from_bits(value(right)))
                .map(f64::to_bits)
                .map_err(Into::into)
        }
        I::FloatSqrt { operand, .. } => float_sqrt(value(operand)),
        I::Convert { dst, source } => convert(runtime, function, *source, dst.0, value(source)),
        I::ByteFrom { source, context, .. } => byte_from(runtime, kinds[source.0 as usize], value(source), context.as_deref()),
        I::RatNew { left, right, .. } => rat_new(runtime, value(left), value(right)),
        I::RatAdd { left, right, .. }
        | I::RatSub { left, right, .. }
        | I::RatMul { left, right, .. }
        | I::RatDiv { left, right, .. }
        | I::RatMod { left, right, .. } => {
            let op = match instruction {
                I::RatAdd { .. } => RatArith::Add,
                I::RatSub { .. } => RatArith::Sub,
                I::RatMul { .. } => RatArith::Mul,
                I::RatDiv { .. } => RatArith::Div,
                _ => RatArith::Mod,
            };
            rat_arith(runtime, op, value(left), value(right))
        }
        I::RatNeg { operand, .. } | I::RatAbs { operand, .. } => {
            rat_unary(runtime, matches!(instruction, I::RatNeg { .. }), value(operand))
        }
        I::RatCmp { op, left, right, .. } => {
            let order = runtime.rational(value(left)).compare(runtime.rational(value(right)));
            Ok(compare_flag(*op, order))
        }
        I::RatPart { value: source, denominator, .. } => Ok(rat_part(runtime, value(source), *denominator)),
        I::StrCmp { op, left, right, .. } => {
            let order = runtime.heap.text(value(left)).cmp(runtime.heap.text(value(right)));
            Ok(compare_flag(*op, order))
        }
        I::StrLen { text, .. } => {
            let length = runtime.heap.char_count(value(text));
            Ok(runtime.heap.int(length as i64))
        }
        I::StrSlice { text, start, end, .. } => str_slice(runtime, value(text), value(start), value(end)),
        I::StrSplit { text, separator, .. } => Ok(str_split(runtime, value(text), value(separator))),
        I::StrReplace { text, pattern, replacement, .. } => {
            str_replace(runtime, value(text), value(pattern), value(replacement), false)
        }
        I::StrTrim { text, .. } => Ok(str_trim(runtime, value(text))),
        I::StrChomp { text, .. } => Ok(str_chomp(runtime, value(text))),
        I::EnumCase { ty, case, .. } => Ok((u64::from(ty.0) << 32) | u64::from(*case)),
        I::EnumCmp { op, left, right, .. } => Ok(compare_flag(*op, value(left).cmp(&value(right)))),
        I::ValCmp { op, left, right, .. } => {
            let ty = runtime.loaded.program.functions[function].registers[left.0 as usize];
            let equal = equal(runtime, value(left), value(right), ty)?;
            Ok(bool_word(if matches!(op, Cmp::Ne) { !equal } else { equal }))
        }
        I::Undef { dst } => Ok(if matches!(kinds[dst.0 .0 as usize], Kind::Float | Kind::Raw | Kind::Byte) {
            word::UNBOUND_RAW
        } else {
            UNBOUND
        }),
        I::AnyBox { source, .. } => {
            let ty = runtime.loaded.program.functions[function].registers[source.0 as usize];
            let repr = kinds[source.0 as usize].repr();
            let boxed = AnyBox { value: value(source), ty, repr };
            Ok(runtime.heap.allocate_payload(Box::new(boxed)))
        }
        I::ArraySlice { array, start, end, .. } => slice_array(runtime, value(array), value(start), value(end)),
        I::ArrayRemove { array, index, .. } => remove_at(runtime, value(array), value(index)),
        I::ArrayReplace { array, index, value: item, .. } => replace_at(runtime, value(array), value(index), value(item)),
        I::ArrayJoin { array, separator, .. } => runtime
            .heap
            .allocate_join(value(array), value(separator))
            .ok_or_else(|| "join: the result would pass the 4 GiB a string can hold".to_string()),
        I::BuilderNew { dst } => {
            let repr = match runtime.ty(function, dst.0) {
                Some(Type::Builder(element)) => runtime.kind_of(*element).repr(),
                _ => return Err("builder.new needs a builder type".into()),
            };
            Ok(builder_new(runtime, repr))
        }
        I::BuilderSized { dst, count } => {
            let repr = match runtime.ty(function, dst.0) {
                Some(Type::Builder(element)) => runtime.kind_of(*element).repr(),
                _ => return Err("builder.sized needs a builder type".into()),
            };
            Ok(builder_sized(runtime, repr, value(count)))
        }
        I::BuilderPush { builder, value: item, .. } => {
            let (builder, item) = (value(builder), value(item));
            runtime.heap.builder_push(builder, item);
            Ok(builder)
        }
        I::BuilderAppend { builder, array, .. } => {
            let builder = value(builder);
            // Straight from the source, with no staging copy (#448): a trie's
            // elements come as an owned vector, a flat or shared array's are
            // its slots, which growing the builder's own vector leaves alone.
            let (owned, first, count) = match runtime.heap.elements(value(array)) {
                std::borrow::Cow::Owned(items) => (Some(items), std::ptr::null(), 0),
                std::borrow::Cow::Borrowed(slots) => (None, slots.as_ptr(), slots.len()),
            };
            match owned {
                Some(items) => runtime.heap.builder_extend(builder, &items),
                None => {
                    // SAFETY: see above; heap objects are neither moved nor freed here (a new buffer is another
                    // cell, and the source is an array value, never a builder's buffer).
                    let slots = unsafe { std::slice::from_raw_parts(first, count) };
                    runtime.heap.builder_extend(builder, slots);
                }
            }
            Ok(builder)
        }
        I::BuilderRange { builder, start, end, inclusive, .. } => {
            let builder = value(builder);
            let Some(size) = RangeSize::of(runtime, value(start), value(end), *inclusive) else {
                return Err("Range start must be less than or equal to range end".into());
            };
            // #1233: the whole array is checked before anything is built: past the length limit the range fails
            // as the array would at its finish, and `rt_exec` measured the bytes against the memory budget
            // (`result_bytes`). The builder then grows once, by that measure, and is written in place: inline
            // runs with no BigInt (#448), big integers one by one, never through a staging vector.
            if size.fits(runtime, builder).is_none() {
                return Err(array_limit());
            }
            let mut left = size.count as usize;
            runtime.heap.builder_reserve(builder, left);
            let Some(mut n) = size.first else {
                let from = size.small_first;
                runtime.heap.builder_fill(builder, left, |k| word::small(from + k as i64).expect("between inline endpoints"));
                return Ok(builder);
            };
            while left > 0 {
                match n.to_i64().filter(|n| (word::SMALL_MIN..=word::SMALL_MAX).contains(n)) {
                    Some(from) => {
                        // In u64: the distance to SMALL_MAX may pass a 32-bit usize (wasm32).
                        let run = (left as u64).min((word::SMALL_MAX - from) as u64 + 1) as usize;
                        runtime.heap.builder_fill(builder, run, |k| word::small(from + k as i64).expect("an inline run"));
                        n += run;
                        left -= run;
                    }
                    None => {
                        let item = integer_word(runtime, n.clone());
                        runtime.heap.builder_push(builder, item);
                        n += 1;
                        left -= 1;
                    }
                }
            }
            Ok(builder)
        }
        I::BuilderFinish { dst, builder } => {
            let packed = matches!(runtime.ty(function, dst.0), Some(Type::Array(element)) if runtime.kind_of(*element) == Kind::Byte);
            builder_finish(runtime, value(builder), packed)
        }
        I::MapNew { dst, entries } if entries.is_empty() => {
            // #1168: one shared empty map per key and value representation.
            let map = map_for(runtime, function, dst.0)?;
            Ok(runtime.heap.empty_map(map.key, map.value))
        }
        I::MapNew { dst, entries } => {
            let mut map = map_for(runtime, function, dst.0)?;
            let (key_kind, key_type) = map_key(runtime, function, dst.0);
            // What the entries own, counted as they go in, so the heap does
            // not walk the keys again to charge them (#325).
            let mut owned = 0;
            // Uses in visit order: each entry's key, then its value.
            // A literal names each key once (#954): a key equal to an earlier
            // one, by the map's own key order, fails the literal. Every key
            // and value was evaluated before, once, left to right; the map is
            // not published, so no partial map escapes.
            for (index, (key, item)) in entries.iter().enumerate() {
                let (key, item) = (operands.nth(2 * index, key), operands.nth(2 * index + 1, item));
                let k = runtime.checked_key(key, key_kind, key_type)?;
                let bytes = MAP_ENTRY_BYTES + k.owned_bytes();
                if !map.entries.upsert(k, (key, item)) {
                    return Err(duplicate_literal_key(runtime, key, key_kind, key_type, index));
                }
                owned += bytes;
            }
            map.owned.set(Some(owned));
            Ok(runtime.heap.allocate_payload(Box::new(map)))
        }
        I::ArrayConcat { dst, parts } => {
            let words: Vec<Word> = parts.iter().map(value).collect();
            let element = match runtime.ty(function, dst.0) {
                Some(Type::Array(element)) => *element,
                _ => return Err("arr.concat needs an array type".into()),
            };
            let kind = runtime.kind_of(element);
            Ok(concat_arrays(runtime, kind.repr(), kind == Kind::Byte, &words))
        }
        I::ArrayDiff { dst, array, removed } => {
            let element = match runtime.ty(function, dst.0) {
                Some(Type::Array(element)) => *element,
                _ => return Err("arr.diff needs an array type".into()),
            };
            let kind = runtime.kind_of(element);
            let ty = runtime.loaded.program.ty(element).cloned();
            let mut excluded = Vec::new();
            for part in removed {
                excluded.extend_from_slice(&runtime.heap.elements(value(part)));
            }
            let items = runtime.heap.elements(value(array)).into_owned();
            // Scalars and strings compare by key (a float key is numeric, so
            // `-0.0` and `0.0` are one, #314); other elements deeply.
            let keyed = matches!(kind, Kind::Int | Kind::Float | Kind::Raw | Kind::Byte) || ty == Some(Type::Str);
            let mut kept = Vec::with_capacity(items.len());
            if keyed {
                let keys: Vec<Key> = excluded.iter().map(|&w| runtime.key(w, kind, ty.as_ref())).collect();
                if keys.len() <= 8 {
                    // A few removed keys (`xs - [x]`): a scan with the keys' own equality is cheaper than a tree,
                    // and leaves no tree build for the inliner to place (0.7.3 micro regression, array-minus).
                    kept.extend(items.into_iter().filter(|&w| !keys.contains(&runtime.key(w, kind, ty.as_ref()))));
                } else {
                    let keys: std::collections::BTreeSet<Key> = keys.into_iter().collect();
                    kept.extend(items.into_iter().filter(|&w| !keys.contains(&runtime.key(w, kind, ty.as_ref()))));
                }
            } else {
                for item in items {
                    let mut found = false;
                    for &other in &excluded {
                        if equal(runtime, item, other, element)? {
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        kept.push(item);
                    }
                }
            }
            if kind == Kind::Byte {
                let bytes: Vec<u8> = kept.iter().map(|&w| w as u8).collect();
                return Ok(runtime.heap.allocate_bytes(&bytes));
            }
            Ok(new_array(runtime, function, dst.0, kind.repr(), &kept))
        }
        I::MapMerge { dst, parts } => {
            // The first part as it is (O(1) for a persistent map), then each
            // later part's entries: the rightmost value wins, the leftmost key
            // word stays (#254).
            let mut map = map_for(runtime, function, dst.0)?;
            // A large standard map a version is made from turns persistent
            // in place, so that this and later versions share its nodes.
            for part in parts {
                runtime.heap.payload_mut::<MapValue>(value(part)).expect("map").entries.make_persistent();
            }
            let mut parts = parts.iter().map(|part| &runtime.heap.payload::<MapValue>(value(part)).expect("map").entries);
            if let Some(first) = parts.next() {
                map.entries = first.clone();
            }
            for entries in parts {
                map.entries.merge(entries);
            }
            Ok(runtime.heap.allocate_payload(Box::new(map)))
        }
        I::MapDiff { dst, map: base, removed } => {
            let mut map = map_for(runtime, function, dst.0)?;
            runtime.heap.payload_mut::<MapValue>(value(base)).expect("map").entries.make_persistent();
            map.entries = runtime.heap.payload::<MapValue>(value(base)).expect("map").entries.clone();
            for part in removed {
                let entries = &runtime.heap.payload::<MapValue>(value(part)).expect("map").entries;
                for key in entries.keys() {
                    map.entries.remove(key);
                }
            }
            Ok(runtime.heap.allocate_payload(Box::new(map)))
        }
        I::MapBuilderNew { dst } => Ok({
            let map = MapValue { building: true, ..map_for(runtime, function, dst.0)? };
            runtime.heap.allocate_payload(Box::new(map))
        }),
        I::MapBuilderFrom { dst, map: source } => {
            let map = map_for(runtime, function, dst.0)?;
            let source = runtime.heap.payload_mut::<MapValue>(value(source)).expect("map");
            source.entries.make_persistent();
            let map = MapValue { building: true, entries: source.entries.clone(), ..map };
            Ok(runtime.heap.allocate_payload(Box::new(map)))
        }
        I::MapBuilderPut { builder: register, key, value: item, .. } => {
            let (key_kind, key_type) = map_key(runtime, function, *register);
            let (builder, key, item) = (value(register), value(key), value(item));
            let k = runtime.checked_key(key, key_kind, key_type)?;
            let map = runtime.heap.payload_mut::<MapValue>(builder).expect("map builder");
            // A new entry of a standard map is Rust memory the builder took
            // on (#331); persistent map nodes count themselves.
            let charged = (!map.entries.is_persistent()).then(|| MAP_ENTRY_BYTES + k.owned_bytes());
            let fresh = map.entries.upsert(k, (key, item));
            if let (true, Some(bytes)) = (fresh, charged) {
                map.owned.set(map.owned.get().map(|owned| owned + bytes));
                runtime.heap.charge_external(bytes);
            }
            Ok(builder)
        }
        I::MapBuilderInsert { builder: register, key, value: item, entry, .. } => {
            let (key_kind, key_type) = map_key(runtime, function, *register);
            let (builder, key, item) = (value(register), value(key), value(item));
            let k = runtime.checked_key(key, key_kind, key_type)?;
            let map = runtime.heap.payload_mut::<MapValue>(builder).expect("map builder");
            let charged = (!map.entries.is_persistent()).then(|| MAP_ENTRY_BYTES + k.owned_bytes());
            // A literal names each key once (#954), also with guards (#1569).
            let fresh = map.entries.upsert(k, (key, item));
            if fresh && let Some(bytes) = charged {
                map.owned.set(map.owned.get().map(|owned| owned + bytes));
                runtime.heap.charge_external(bytes);
            }
            if !fresh {
                let (key_kind, key_type) = map_key(runtime, function, *register);
                return Err(duplicate_literal_key(runtime, key, key_kind, key_type, *entry as usize));
            }
            Ok(builder)
        }
        I::WorkerBind { action, entry, fields, .. } => {
            let fields = fields.iter().map(|r| (value(r), kinds[r.0 as usize].repr())).collect();
            Ok(crate::worker::bind(runtime, value(action), value(entry), fields))
        }
        I::MapBuilderFinish { builder, .. } => {
            let map = runtime.heap.payload_mut::<MapValue>(value(builder)).expect("map builder");
            let owned = map.owned.replace(Some(0));
            let finished =
                MapValue { key: map.key, value: map.value, building: false, entries: std::mem::take(&mut map.entries), owned: owned.into() };
            // The entries were charged as the builder took them.
            Ok(runtime.heap.allocate_payload_moved(Box::new(finished)))
        }
        I::MapLen { map, .. } => Ok(map_len(runtime, value(map))),
        I::MapHas { map, key, .. } | I::MapGet { map, key, .. } => {
            let (key_kind, key_type) = map_key(runtime, function, *map);
            let key_word = value(key);
            let found = runtime.lookup(value(map), key_word, key_kind, key_type)?;
            if matches!(instruction, I::MapHas { .. }) {
                return Ok(bool_word(found.is_some()));
            }
            found.ok_or_else(|| format!("Map key not found: {}", key_text(runtime, key_word, key_kind, key_type)))
        }
        I::MapKeys { dst, map } | I::MapValues { dst, map } => {
            let map = runtime.heap.payload::<MapValue>(value(map)).expect("map");
            let keys = matches!(instruction, I::MapKeys { .. });
            let repr = if keys { map.key } else { map.value };
            let items: Vec<Word> = map.entries.values().map(|(k, v)| if keys { *k } else { *v }).collect();
            Ok(new_array(runtime, function, dst.0, repr, &items))
        }
        _ => Err(format!("{} has no runtime path in sparrow-core yet", instruction.mnemonic())),
    }
}

/// `map.lookup`: the value stored under `key`, if any.
pub fn map_find(runtime: &Runtime, function: usize, pc: usize, map: Word, key: Word) -> Option<Word> {
    let I::MapLookup { map: register, .. } = &runtime.loaded.program.functions[function].code[pc] else {
        return None;
    };
    let (key_kind, key_type) = map_key(runtime, function, *register);
    // A key the map cannot hold is refused by the type checker before any run:
    // `m[k] else d` has no failure path, so a refusal here would read as
    // "absent" while `map.get` fails (#1009).
    let found = runtime.lookup(map, key, key_kind, key_type);
    debug_assert!(found.is_ok(), "a type-checked map key");
    found.ok().flatten()
}

fn element_repr(runtime: &Runtime, array: Word) -> Repr {
    Repr::from_bits((runtime.heap.header_of(array) >> 9) & 3)
}

/// The kind and type of a map's keys, borrowed from the program (#343).
fn map_key(runtime: &Runtime, function: usize, map: okkama_sparrow::Register) -> (Kind, Option<&Type>) {
    match runtime.ty(function, map) {
        Some(Type::Map(key, _) | Type::MapBuilder(key, _)) => (runtime.kind_of(*key), runtime.loaded.program.ty(*key)),
        _ => (Kind::Raw, None),
    }
}

/// The value of a constant carried as data (#506), built as its init
/// function would build it: the same scalar words, arrays with the element's
/// representation (bytes packed), maps through the same keys. Allocation
/// does not collect, so the words built so far need no rooting; the caller
/// roots the result.
pub(crate) fn materialize(runtime: &mut Runtime, data: &Data, ty: TypeRef) -> Result<Word, String> {
    Ok(match data {
        Data::Scalar(constant) => match constant {
            Constant::Int(text) => {
                let n: BigInt = text.parse().map_err(|_| "invalid integer constant")?;
                runtime.heap.big(n)
            }
            Constant::Bool(value) => Word::from(*value),
            Constant::Byte(value) => Word::from(*value),
            Constant::Char(value) => Word::from(u32::from(*value)),
            Constant::Float(bits) => *bits,
            Constant::Str(text) => runtime.text_new(text),
        },
        Data::Array(items) => {
            let Some(&Type::Array(element)) = runtime.loaded.program.ty(ty) else {
                return Err("array data needs an array type".into());
            };
            let kind = runtime.kind_of(element);
            let mut words = Vec::with_capacity(items.len());
            for item in items {
                words.push(materialize(runtime, item, element)?);
            }
            if kind == Kind::Byte {
                let bytes: Vec<u8> = words.iter().map(|&word| word as u8).collect();
                runtime.heap.allocate_bytes(&bytes)
            } else {
                runtime.heap.allocate_array(kind.repr(), &words)
            }
        }
        Data::Map(entries) => {
            let Some(&Type::Map(key, value)) = runtime.loaded.program.ty(ty) else {
                return Err("map data needs a map type".into());
            };
            let (key_kind, key_type) = (runtime.kind_of(key), runtime.loaded.program.ty(key).cloned());
            let mut map = MapValue {
                key: key_kind.repr(),
                value: runtime.kind_of(value).repr(),
                building: false,
                entries: Default::default(),
                owned: Default::default(),
            };
            let mut owned = 0;
            for (k, v) in entries {
                let (k, v) = (materialize(runtime, k, key)?, materialize(runtime, v, value)?);
                let checked = runtime.checked_key(k, key_kind, key_type.as_ref())?;
                let bytes = MAP_ENTRY_BYTES + checked.owned_bytes();
                if map.entries.upsert(checked, (k, v)) {
                    owned += bytes;
                }
            }
            map.owned.set(Some(owned));
            runtime.heap.allocate_payload(Box::new(map))
        }
    })
}

fn map_for(runtime: &Runtime, function: usize, register: okkama_sparrow::Register) -> Result<MapValue, String> {
    match runtime.ty(function, register) {
        Some(Type::Map(key, value) | Type::MapBuilder(key, value)) => Ok(MapValue {
            key: runtime.kind_of(*key).repr(),
            value: runtime.kind_of(*value).repr(),
            building: false,
            entries: Default::default(),
            owned: Default::default(),
        }),
        _ => Err("map instruction needs a map type".into()),
    }
}

/// The failure of a map literal whose entry `index` repeats an earlier key
/// (#954). Kept out of line: `execute` is one large function whose hot paths
/// are sensitive to code size.
#[cold]
#[inline(never)]
fn duplicate_literal_key(runtime: &Runtime, key: Word, kind: Kind, ty: Option<&Type>, index: usize) -> String {
    format!("Duplicate key in map literal: {} (entry {} repeats an earlier key)", key_text(runtime, key, kind, ty), index + 1)
}

fn key_text(runtime: &Runtime, word: Word, kind: Kind, ty: Option<&Type>) -> String {
    match (kind, ty) {
        (_, Some(Type::Enum(e))) => {
            let cases = &runtime.loaded.program.enums[e.0 as usize].cases;
            format!("\"{}\"", cases.get(word as u32 as usize).map_or("?", String::as_str))
        }
        (_, Some(Type::Str)) => format!("\"{}\"", runtime.heap.text(word)),
        (_, Some(Type::Char)) => format!("\"{}\"", char::from_u32(word as u32).unwrap_or('?')),
        (_, Some(Type::Bool)) => if word != 0 { "true" } else { "false" }.to_string(),
        (_, Some(Type::Rat)) => runtime.rational(word).to_string(),
        // An object key is named by its type, not printed (#954): its fields
        // need not have a text. A variant key is named by its enum and case as
        // the source writes them, `Reading.value` (#289, #1463), never by the
        // case's internal layout object.
        (_, Some(Type::Object(_) | Type::Variant(_))) if heap::kind(runtime.heap.header_of(word)) == heap::OBJECT => {
            use okkama_runtime_core::testing::{display_name, variant_name};
            let program = &runtime.loaded.program;
            let descriptor = heap::payload(runtime.heap.header_of(word)) as usize;
            let case = program.variants.iter().find_map(|variant| {
                let (case, _) = variant.cases.iter().find(|(_, object)| object.0 as usize == descriptor)?;
                Some(variant_name(&variant.name, case))
            });
            let name = case.unwrap_or_else(|| program.objects.get(descriptor).map_or("?".into(), |object| display_name(&object.name)));
            format!("a {name} key")
        }
        (Kind::Float, _) => crate::scalar::float_text(f64::from_bits(word)),
        (Kind::Raw | Kind::Byte, _) => word.to_string(),
        _ => runtime.big_value(word).to_string(),
    }
}

/// Decimal text of an integer word (inline integers without a BigInt). An integer of more than
/// 4 GiB of digits fails the program, before the heap's length check would panic (#1033).
fn int_text(runtime: &mut Runtime, word: Word) -> Outcome {
    // #1111: a tagged-small int is written into a stack buffer and copied once into the heap, without the Rust
    // String `to_string` allocates and frees for every number.
    if let crate::heap::Integer::Small(n) = runtime.heap.integer(word) {
        let mut buffer = [0u8; 20];
        let digits = small_decimal_text(n, &mut buffer);
        if crate::heap::passes_length_limit(digits.len()) {
            return Err("int text: the result would pass the 4 GiB a string can hold".to_string());
        }
        // SAFETY: ASCII digits and an optional minus sign.
        return Ok(runtime.text_new_of(&[unsafe { std::str::from_utf8_unchecked(digits) }], true));
    }
    let text = match runtime.heap.integer(word) {
        crate::heap::Integer::Small(n) => n.to_string(),
        crate::heap::Integer::Big(n) => n.to_string(),
    };
    if crate::heap::passes_length_limit(text.len()) {
        return Err("int text: the result would pass the 4 GiB a string can hold".to_string());
    }
    Ok(runtime.text_new(&text))
}

/// The decimal text of `n` in the tail of `buffer` (#1111): two digits per step from a table, then the sign; what
/// `i64::to_string` gives, for every i64 (a tagged-small int has at most 19 digits and a sign).
pub(crate) fn small_decimal_text(n: i64, buffer: &mut [u8; 20]) -> &[u8] {
    const PAIRS: &[u8; 200] = b"0001020304050607080910111213141516171819202122232425262728293031323334353637383940414243444546474849\
5051525354555657585960616263646566676869707172737475767778798081828384858687888990919293949596979899";
    let mut value = n.unsigned_abs();
    let mut at = buffer.len();
    while value >= 100 {
        let pair = (value % 100) as usize * 2;
        value /= 100;
        at -= 2;
        buffer[at..at + 2].copy_from_slice(&PAIRS[pair..pair + 2]);
    }
    if value >= 10 {
        let pair = value as usize * 2;
        at -= 2;
        buffer[at..at + 2].copy_from_slice(&PAIRS[pair..pair + 2]);
    } else {
        at -= 1;
        buffer[at] = b'0' + value as u8;
    }
    if n < 0 {
        at -= 1;
        buffer[at] = b'-';
    }
    &buffer[at..]
}

#[cfg(test)]
mod small_decimal_text_tests {
    /// #1111: the stack formatter gives what `to_string` gives, on edges and a spread of values.
    #[test]
    fn small_decimal_text_equals_to_string() {
        let mut values = vec![0, 1, -1, 9, 10, -10, 99, 100, -100, 101, 999, 1000, i64::MAX, i64::MIN, i64::MAX - 1, i64::MIN + 1];
        values.extend([crate::word::SMALL_MAX, crate::word::SMALL_MIN]);
        let mut x: i64 = 0x2545_f491_4f6c_dd1d;
        for _ in 0..10_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            values.push(x >> (x as u64 % 60));
        }
        for n in values {
            let mut buffer = [0u8; 20];
            assert_eq!(super::small_decimal_text(n, &mut buffer), n.to_string().as_bytes(), "{n}");
        }
    }
}

/// `cvt` of an int to a string.
#[inline(never)]
pub extern "C" fn rt_int_text(ctx: *mut Ctx, word: Word) -> Word {
    let frame = crate::runtime::frame_pointer!();
    // #1333: derive (checked and held in debug builds) before the context is borrowed.
    let (runtime, _held) = unsafe { crate::runtime::derive(ctx) };
    let ctx = unsafe { &mut *ctx };
    let outcome = int_text(runtime, word);
    exec_outcome(runtime, ctx, frame, outcome, |_| Repr::Ref)
}

/// The types `cvt` knows. A copy of `Type` itself costs a call: it may own a function's parameters (#1172).
#[derive(Clone, Copy)]
enum Scalar {
    Int,
    Bool,
    Byte,
    Float,
    Rat,
    Char,
    Str,
}

impl Scalar {
    fn of(ty: Option<&Type>) -> Option<Self> {
        Some(match ty? {
            Type::Int => Self::Int,
            Type::Bool => Self::Bool,
            Type::Byte => Self::Byte,
            Type::Float => Self::Float,
            Type::Rat => Self::Rat,
            Type::Char => Self::Char,
            Type::Str => Self::Str,
            _ => return None,
        })
    }
}

/// `cvt` between scalar types.
fn convert(runtime: &mut Runtime, function: usize, source: okkama_sparrow::Register, dst: okkama_sparrow::Register, word: Word) -> Outcome {
    let from = Scalar::of(runtime.ty(function, source));
    let to = Scalar::of(runtime.ty(function, dst));
    match (from, to) {
        (Some(Scalar::Int), Some(Scalar::Str)) => int_text(runtime, word),
        (Some(Scalar::Bool), Some(Scalar::Str)) => Ok(runtime.text_new(if word != 0 { "true" } else { "false" })),
        (Some(Scalar::Byte), Some(Scalar::Str)) => Ok(runtime.text_new(&word.to_string())),
        (Some(Scalar::Float), Some(Scalar::Str)) => Ok(runtime.text_new(&crate::scalar::float_text(f64::from_bits(word)))),
        (Some(Scalar::Rat), Some(Scalar::Str)) => {
            let text = runtime.rational(word).to_string();
            Ok(runtime.text_new(&text))
        }
        (Some(Scalar::Int), Some(Scalar::Rat)) => {
            let n = runtime.int_value(word);
            Ok(runtime.rational_new(Rat::from_int(&n)))
        }
        (Some(Scalar::Byte), Some(Scalar::Rat)) => Ok(runtime.rational_new(Rat::from_int(&IntValue::from_i64(word as i64)))),
        (Some(Scalar::Float), Some(Scalar::Rat)) => Ok(runtime.rational_new(Rat::from_float(f64::from_bits(word)))),
        (Some(Scalar::Rat), Some(Scalar::Int)) => {
            let n = runtime.rational(word).to_int();
            Ok(match n.to_i64() {
                Some(small) => runtime.heap.int(small),
                None => integer_word(runtime, n.as_big().as_bigint().clone()),
            })
        }
        (Some(Scalar::Rat), Some(Scalar::Float)) => runtime.rational(word).to_float().map(f64::to_bits),
        (Some(Scalar::Byte), Some(Scalar::Int)) => Ok(runtime.heap.int(word as i64)),
        // `char` ↔ text and code point (#231).
        (Some(Scalar::Char), Some(Scalar::Int)) => Ok(runtime.heap.int(word as i64)),
        (Some(Scalar::Char), Some(Scalar::Str)) => {
            let text = char::from_u32(word as u32).map(String::from).unwrap_or_default();
            Ok(runtime.text_new(&text))
        }
        (Some(Scalar::Int), Some(Scalar::Char)) => {
            let code = runtime.int_value(word);
            Ok(u64::from(u32::from(okkama_runtime_core::strings::character(&code)?)))
        }
        (Some(Scalar::Int), Some(Scalar::Float)) => {
            let n = runtime.big_value(word).to_f64().unwrap_or(f64::INFINITY);
            finite(n)
        }
        (Some(Scalar::Byte), Some(Scalar::Float)) => finite(word as f64),
        (Some(Scalar::Float), Some(Scalar::Int)) => {
            let n = f64::from_bits(word);
            let truncated = n.trunc();
            if !(-9223372036854775808.0..9223372036854775808.0).contains(&truncated) {
                return Err(format!(
                    "Cannot convert float value {} to int: expected signed-64 range",
                    // Nonfinite low-level arguments must fail, not panic in
                    // the finite-only formatter at an extern-C boundary.
                    if n.is_finite() { crate::scalar::float_text(n) } else { n.to_string() }
                ));
            }
            Ok(runtime.heap.int(truncated as i64))
        }
        _ => Err("unsupported scalar conversion".into()),
    }
}

// ---- scalar semantics of the instructions ----

/// The two-operand bit operations of int and byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bitwise {
    And,
    Or,
    Xor,
    Shl,
    Shr,
    Ushr,
}

/// `int` bit operations on signed 64-bit operands; a shift count must be in 0..63.
pub(crate) fn int_bitwise(runtime: &mut Runtime, op: Bitwise, left: Word, right: Word) -> Outcome {
    let shift = matches!(op, Bitwise::Shl | Bitwise::Shr | Bitwise::Ushr);
    let r = if shift {
        runtime.small_or_big(right).filter(|n| (0..64).contains(n)).ok_or("Shift count must be in 0..63")?
    } else {
        runtime.small_or_big(right).ok_or("Bitwise operand is outside signed-64 range")?
    };
    let l = runtime.small_or_big(left).ok_or("Bitwise operand is outside signed-64 range")?;
    let result = match op {
        Bitwise::And => l & r,
        Bitwise::Or => l | r,
        Bitwise::Xor => l ^ r,
        Bitwise::Shl => l << r,
        Bitwise::Shr => l >> r,
        Bitwise::Ushr => ((l as u64) >> r) as i64,
    };
    Ok(runtime.heap.int(result))
}

/// `byte` bit operations; a shift counts in `int` and must be in 0..7. A byte has no sign, so `>>>`
/// shifts as `>>` does.
pub(crate) fn byte_bitwise(runtime: &Runtime, op: Bitwise, left: Word, right: Word) -> Outcome {
    let l = left as u8;
    let result = match op {
        Bitwise::And => l & right as u8,
        Bitwise::Or => l | right as u8,
        Bitwise::Xor => l ^ right as u8,
        Bitwise::Shl | Bitwise::Shr | Bitwise::Ushr => {
            let count = runtime.small_or_big(right)
                .filter(|n| (0..8).contains(n))
                .ok_or("Shift count must be in 0..7")?;
            if op == Bitwise::Shl { l << count } else { l >> count }
        }
    };
    Ok(Word::from(result))
}

/// The bit actions of int and byte (`bit_count()`, `rotate_left(n)`, …); `count` is an int word.
pub(crate) fn bit_action(
    runtime: &mut Runtime,
    op: okkama_sparrow::BitOp,
    byte: bool,
    source: Word,
    count: Option<Word>,
) -> Outcome {
    use okkama_sparrow::BitOp;
    let word = if byte {
        source as i64
    } else {
        runtime.small_or_big(source).ok_or("Bitwise operand is outside signed-64 range")?
    };
    let rotation = || -> Result<u32, String> {
        count
            .and_then(|count| runtime.small_or_big(count))
            .filter(|n| (0..if byte { 8 } else { 64 }).contains(n))
            .map(|n| n as u32)
            .ok_or_else(|| if byte { "Shift count must be in 0..7" } else { "Shift count must be in 0..63" }.into())
    };
    let result = if byte {
        let w = word as u8;
        i64::from(match op {
            BitOp::BitCount => w.count_ones() as u8,
            BitOp::LeadingZeros => w.leading_zeros() as u8,
            BitOp::TrailingZeros => w.trailing_zeros() as u8,
            BitOp::RotateLeft => w.rotate_left(rotation()?),
            BitOp::RotateRight => w.rotate_right(rotation()?),
            BitOp::ReverseBits => w.reverse_bits(),
            BitOp::SwapBytes => w,
        })
    } else {
        match op {
            BitOp::BitCount => i64::from(word.count_ones()),
            BitOp::LeadingZeros => i64::from(word.leading_zeros()),
            BitOp::TrailingZeros => i64::from(word.trailing_zeros()),
            BitOp::RotateLeft => word.rotate_left(rotation()?),
            BitOp::RotateRight => word.rotate_right(rotation()?),
            BitOp::ReverseBits => word.reverse_bits(),
            BitOp::SwapBytes => word.swap_bytes(),
        }
    };
    Ok(if byte && !op.counts() { result as u8 as Word } else { runtime.heap.int(result) })
}

pub(crate) fn int_not(runtime: &mut Runtime, value: Word) -> Outcome {
    let n = runtime.small_or_big(value).ok_or("Bitwise operand is outside signed-64 range")?;
    Ok(runtime.heap.int(!n))
}

pub(crate) fn int_abs(runtime: &mut Runtime, value: Word) -> Outcome {
    let n = runtime.big_value(value).abs();
    Ok(integer_word(runtime, n))
}

/// `sign()` of an int, float or rat: -1, 0 or 1 (0 for both float zeros).
pub(crate) fn sign(runtime: &mut Runtime, kind: Kind, word: Word) -> Outcome {
    let sign = match kind {
        Kind::Int => match runtime.big_value(word).sign() {
            num_bigint::Sign::Minus => -1,
            num_bigint::Sign::NoSign => 0,
            num_bigint::Sign::Plus => 1,
        },
        Kind::Float => {
            let n = f64::from_bits(word);
            if n > 0.0 { 1 } else if n < 0.0 { -1 } else { 0 }
        }
        _ => runtime.rational(word).sign(),
    };
    Ok(runtime.heap.int(sign))
}

pub(crate) fn float_sqrt(bits: Word) -> Outcome {
    let n = f64::from_bits(bits);
    if n < 0.0 {
        return Err(format!("Can't take sqrt of {}", crate::scalar::float_text(n)));
    }
    finite(n.sqrt())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RatArith {
    Add,
    Sub,
    Mul,
    Div,
    Mod,
}

/// Exact rational arithmetic; a zero divisor fails.
pub(crate) fn rat_arith(runtime: &mut Runtime, op: RatArith, left: Word, right: Word) -> Outcome {
    // Borrowed operands: the result is computed before the runtime
    // is borrowed again to allocate it (#326).
    let result = {
        let (a, b) = (runtime.rational(left), runtime.rational(right));
        match op {
            RatArith::Add => a.add(b),
            RatArith::Sub => a.sub(b),
            RatArith::Mul => a.mul(b),
            RatArith::Div => a.div(b)?,
            RatArith::Mod => a.modulo(b)?,
        }
    };
    Ok(runtime.rational_new(result))
}

pub(crate) fn rat_unary(runtime: &mut Runtime, negate: bool, value: Word) -> Outcome {
    let n = runtime.rational(value);
    let result = if negate { n.neg() } else { n.abs() };
    Ok(runtime.rational_new(result))
}

/// The numerator or denominator of a rat as an `int` (#743); the denominator of the canonical form is positive.
pub(crate) fn rat_part(runtime: &mut Runtime, value: Word, denominator: bool) -> Word {
    let ratio = runtime.rational(value);
    let part = if denominator { ratio.denominator() } else { ratio.numerator() };
    if let Some(small) = part.to_i64() {
        return runtime.heap.int(small);
    }
    let part = part.to_big().as_bigint().clone();
    integer_word(runtime, part)
}

/// Code points `start..end`; a negative start, a reversed range or an end past the length fails.
pub(crate) fn str_slice(runtime: &mut Runtime, text: Word, start: Word, end: Word) -> Outcome {
    // Code points map to bytes from the last position reached (#52).
    let count = runtime.heap.char_count(text);
    let range = slice_bounds(runtime, count, start, end)?;
    let first = runtime.heap.char_offset(text, range.start);
    let last = runtime.heap.char_offset(text, range.end);
    Ok(runtime.heap.substring(text, first, last))
}

#[cfg(test)]
#[path = "strings_1149_tests.rs"]
mod strings_1149_tests;

/// #1149: the byte offsets of the non-overlapping matches of a non-empty `pattern` in `source`, left to right, as
/// `str::match_indices` gives them. A short text is searched directly (its first byte, then a compare): building
/// std's two-way searcher costs more than the search on a line-sized text.
fn match_starts(source: &str, pattern: &str, mut each: impl FnMut(usize) -> bool) {
    debug_assert!(!pattern.is_empty());
    if source.len() <= SHORT_TEXT {
        let (haystack, needle) = (source.as_bytes(), pattern.as_bytes());
        let mut at = 0;
        while at + needle.len() <= haystack.len() {
            match haystack[at..=haystack.len() - needle.len()].iter().position(|&byte| byte == needle[0]) {
                None => return,
                Some(offset) => {
                    let start = at + offset;
                    if &haystack[start..start + needle.len()] == needle {
                        if !each(start) {
                            return;
                        }
                        at = start + needle.len();
                    } else {
                        at = start + 1;
                    }
                }
            }
        }
        return;
    }
    for (start, _) in source.match_indices(pattern) {
        if !each(start) {
            return;
        }
    }
}

/// Texts up to this many bytes are searched directly ([`match_starts`]).
const SHORT_TEXT: usize = 256;

/// The parts between separators; an empty separator splits into code points.
pub(crate) fn str_split(runtime: &mut Runtime, text: Word, separator: Word) -> Word {
    // Byte ranges of the parts, then one copy per part; both vectors are the runtime's, kept across calls (#1149).
    let mut ranges = std::mem::take(&mut runtime.scratch_ranges);
    ranges.clear();
    {
        let (source, separator) = (runtime.heap.text(text), runtime.heap.text(separator));
        if separator.is_empty() {
            ranges.extend(source.char_indices().map(|(i, c)| (i, i + c.len_utf8())));
        } else {
            let mut start = 0;
            let mut chars = separator.chars();
            match (chars.next(), chars.next()) {
                // #1149: a one-character separator is searched as a character (memchr), not as a pattern.
                (Some(separator), None) => {
                    let width = separator.len_utf8();
                    for (at, _) in source.match_indices(separator) {
                        ranges.push((start, at));
                        start = at + width;
                    }
                }
                _ => match_starts(source, separator, |at| {
                    ranges.push((start, at));
                    start = at + separator.len();
                    true
                }),
            }
            ranges.push((start, source.len()));
        }
    }
    let mut words = std::mem::take(&mut runtime.scratch_words);
    words.clear();
    words.extend(ranges.iter().map(|&(a, b)| runtime.heap.substring(text, a, b)));
    let array = runtime.heap.allocate_array(Repr::Ref, &words);
    runtime.scratch_ranges = ranges;
    runtime.scratch_words = words;
    array
}

/// The size of `source` with every `pattern` replaced, known before it is built (#72).
pub(crate) fn replace_bytes(source: &str, pattern: &str, replacement: &str) -> u64 {
    let count = if pattern.is_empty() { source.chars().count() + 1 } else { source.matches(pattern).count() };
    source.len() as u64 + count as u64 * replacement.len() as u64
}

/// Every (or only the first) occurrence of `pattern` replaced.
pub(crate) fn str_replace(runtime: &mut Runtime, text: Word, pattern: Word, replacement: Word, first: bool) -> Outcome {
    let ascii = runtime.heap.is_ascii_text(text) && runtime.heap.is_ascii_text(replacement);
    let (source, pattern, replacement) =
        (runtime.heap.text(text), runtime.heap.text(pattern), runtime.heap.text(replacement));
    if pattern.is_empty() {
        let replaced = if first { source.replacen(pattern, replacement, 1) } else { source.replace(pattern, replacement) };
        return Ok(runtime.text_new(&replaced));
    }
    // #1149: the match offsets (in a vector the runtime keeps across calls), then the pieces and the replacements
    // written once into the new string.
    let mut starts = std::mem::take(&mut runtime.scratch_offsets);
    starts.clear();
    match_starts(source, pattern, |at| {
        starts.push(at);
        !first
    });
    let (source, width, replacement) = (source as *const str, pattern.len(), replacement as *const str);
    // SAFETY: the strings stay where they are while the result is allocated (allocation neither moves nor collects).
    let (source, replacement) = unsafe { (&*source, &*replacement) };
    let bytes = source.len() - starts.len() * width + starts.len() * replacement.len();
    let result = runtime.heap.allocate_text_filled(bytes, ascii, |to| {
        let (mut from, mut at) = (0, 0);
        for &start in &starts {
            for piece in [&source.as_bytes()[from..start], replacement.as_bytes()] {
                // SAFETY: `to` has room for every piece and replacement, in order.
                unsafe { crate::heap::copy_text(piece, to.as_mut_ptr().add(at)) };
                at += piece.len();
            }
            from = start + width;
        }
        let rest = &source.as_bytes()[from..];
        // SAFETY: as above, the last piece ends the string.
        unsafe { crate::heap::copy_text(rest, to.as_mut_ptr().add(at)) };
        debug_assert_eq!(at + rest.len(), to.len());
    });
    // A result made of non-ASCII-flagged texts may still be ASCII: look, as a flat string's allocation does.
    if !ascii && runtime.heap.text(result).is_ascii() {
        runtime.heap.mark(result, crate::heap::ASCII);
    }
    runtime.scratch_offsets = starts;
    Ok(result)
}

/// Unicode whitespace removed from both ends.
pub(crate) fn str_trim(runtime: &mut Runtime, text: Word) -> Word {
    let trimmed = runtime.heap.text(text).trim_matches(char::is_whitespace).to_owned();
    runtime.text_new(&trimmed)
}

/// One trailing `\r\n` or `\n` removed.
pub(crate) fn str_chomp(runtime: &mut Runtime, text: Word) -> Word {
    let source = runtime.heap.text(text);
    let chomped = source.strip_suffix("\r\n").or_else(|| source.strip_suffix('\n')).unwrap_or(source).to_owned();
    runtime.text_new(&chomped)
}

/// `str.fn` (#210, #231): the same contracts as the IR engine's
/// `okkama_runtime_core::strings`.
pub(crate) fn str_fn(runtime: &mut Runtime, op: StrFn, args: Vec<Word>) -> Outcome {
    use okkama_runtime_core::strings;
    let text = runtime.heap.text(args[0]);
    match op {
        StrFn::Find | StrFn::FindLast => {
            let part = runtime.heap.text(args[1]);
            let found = if op == StrFn::Find { strings::find(text, part) } else { strings::find_last(text, part) };
            Ok(runtime.heap.int(found.map_or(-1, |index| index as i64)))
        }
        StrFn::Format => {
            let formatted = okkama_runtime_core::interpolation::format(text, runtime.heap.text(args[1]))?;
            Ok(runtime.text_new(&formatted))
        }
        StrFn::StartsWith => Ok(bool_word(text.starts_with(runtime.heap.text(args[1])))),
        StrFn::EndsWith => Ok(bool_word(text.ends_with(runtime.heap.text(args[1])))),
        StrFn::TrimStart | StrFn::TrimEnd | StrFn::Lower | StrFn::Upper => {
            let result = match op {
                StrFn::TrimStart => strings::trim_start(text).to_owned(),
                StrFn::TrimEnd => strings::trim_end(text).to_owned(),
                StrFn::Lower => text.to_lowercase(),
                _ => text.to_uppercase(),
            };
            Ok(runtime.text_new(&result))
        }
        // #1234: written in place, the result's only copy (a host String first made the transient twice its size).
        StrFn::Repeat => {
            let count = runtime.int_value(args[1]);
            let part = runtime.heap.text(args[0]).to_owned();
            let times = strings::repeat_times(part.len(), &count)?;
            if part.is_empty() || times == 0 {
                return Ok(runtime.text_new(""));
            }
            Ok(runtime.heap.allocate_text_filled(part.len() * times, part.is_ascii(), |to| {
                for chunk in to.chunks_exact_mut(part.len()) {
                    chunk.copy_from_slice(part.as_bytes());
                }
            }))
        }
        // #1234: the codes go straight into the array (a host vector first doubled the transient); measured first.
        StrFn::Characters => {
            let text = text.to_owned();
            let count = text.chars().count();
            Ok(runtime.heap.allocate_array_filled(Repr::Raw, count, |codes| {
                for (code, c) in codes.iter_mut().zip(text.chars()) {
                    *code = u64::from(u32::from(c));
                }
            }))
        }
    }
}

pub(crate) fn byte_from(runtime: &mut Runtime, kind: Kind, word: Word, context: Option<&str>) -> Outcome {
    let (name, text) = match kind {
        Kind::Float => {
            let n = f64::from_bits(word);
            if (0.0..=255.0).contains(&n.trunc()) {
                return Ok(n.trunc() as Word);
            }
            ("float", crate::scalar::float_text(n))
        }
        Kind::Int => {
            if let Some(byte) = runtime.small_or_big(word).and_then(|n| u8::try_from(n).ok()) {
                return Ok(Word::from(byte));
            }
            ("int", runtime.big_value(word).to_string())
        }
        _ => {
            let n = runtime.rational(word);
            if let Some(byte) = n.to_int().to_i64().and_then(|n| u8::try_from(n).ok()) {
                return Ok(Word::from(byte));
            }
            ("rat", n.to_string())
        }
    };
    let message = format!("Cannot convert {name} value {text} to byte: expected 0..255");
    Err(match context {
        Some(c) => format!("{c}: {message}"),
        None => message,
    })
}

#[cfg(test)]
#[path = "key_depth_tests.rs"]
mod key_depth_tests;

#[cfg(test)]
#[path = "bytes_1690_tests.rs"]
mod bytes_1690_tests;
#[cfg(test)]
#[path = "queue_1703_tests.rs"]
mod queue_1703_tests;
#[cfg(test)]
#[path = "strings_1177_tests.rs"]
mod strings_1177_tests;

#[cfg(all(test, feature = "jit"))]
#[path = "smalls_1186_tests.rs"]
mod smalls_1186_tests;

#[cfg(test)]
#[path = "strings_1176_tests.rs"]
mod strings_1176_tests;
