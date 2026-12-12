// SPDX-License-Identifier: MIT OR Apache-2.0
//! Macro support, not an independent extension API.
use super::*;
/// The C names the macros' output uses.
pub use okkama_ext_abi as abi;
use std::{cell::{RefCell, Ref, RefMut}, ffi::c_void, panic::{catch_unwind, AssertUnwindSafe}};

pub fn guard(body: impl FnOnce() -> Result<(), u32>) -> u32 {
    match catch_unwind(AssertUnwindSafe(body)) {
        Ok(Ok(())) => OKK_OK,
        Ok(Err(status)) => status,
        Err(payload) => { std::mem::forget(payload); OKK_PANIC }
    }
}
pub fn status(status: u32) -> Result<(), u32> { if status == OKK_OK { Ok(()) } else { Err(status) } }

/// The body of the `okkama_extension_attach` export that `extension!` generates (#1321).
///
/// # Safety
/// `extras` is null or the host's extras table (okkama_ext.h).
pub unsafe fn attach(extras: *const okk_extras) -> u32 { unsafe { crate::extras::attach(extras) } }

pub struct Call { raw: *mut okk_call }
impl Call {
    /// # Safety
    /// The host owns a valid ABI-1 call scope for this entire value's lifetime.
    pub unsafe fn new(raw: *mut okk_call) -> Self { Self { raw } }
    fn host(&self) -> &okk_host { unsafe { &*(*self.raw).host } }
    pub fn fail(&self, failure: Failure) -> u32 {
        let s = unsafe { (self.host().fail)(self.raw, failure.code.as_ptr(), failure.code.len(), failure.message.as_ptr(), failure.message.len()) };
        if s == OKK_OK { OKK_FAILED } else { s }
    }
    pub fn read<T: Read>(&self, slot: okk_slot) -> Result<T, u32> { T::read(self, slot) }
    pub fn write<T: Write>(&self, value: T) -> Result<okk_slot, u32> { value.write(self) }
    pub fn text(&self, slot: okk_slot) -> Result<&str, u32> {
        let mut ptr = std::ptr::null(); let mut len = 0;
        status(unsafe { (self.host().text)(self.raw, slot, &mut ptr, &mut len) })?;
        std::str::from_utf8(unsafe { view(ptr, len) }).map_err(|_| OKK_BAD_TEXT)
    }
    pub fn bytes(&self, slot: okk_slot) -> Result<&[u8], u32> {
        let mut ptr = std::ptr::null(); let mut len = 0;
        status(unsafe { (self.host().bytes)(self.raw, slot, &mut ptr, &mut len) })?;
        Ok(unsafe { view(ptr, len) })
    }
}
unsafe fn view<'a>(ptr: *const u8, len: usize) -> &'a [u8] {
    if len == 0 { &[] } else { unsafe { std::slice::from_raw_parts(ptr, len) } }
}
pub trait Read: Sized {
    const BY_VALUE: () = ();
    fn read(call: &Call, slot: okk_slot) -> Result<Self, u32>;
    fn read_vec(c: &Call, s: okk_slot) -> Result<Vec<Self>, u32> {
        let mut len = 0;
        status(unsafe { (c.host().array_len)(c.raw, s, &mut len) })?;
        let mut slots = vec![okk_slot::default(); len];
        status(unsafe { (c.host().array_read)(c.raw, s, 0, slots.as_mut_ptr(), len) })?;
        slots.into_iter().map(|s| Self::read(c, s)).collect()
    }
}
pub trait Write: Sized {
    fn write(self, call: &Call) -> Result<okk_slot, u32>;
    fn write_vec(values: Vec<Self>, c: &Call) -> Result<okk_slot, u32> {
        let slots = values.into_iter().map(|v| v.write(c)).collect::<Result<Vec<_>, _>>()?;
        let mut out = okk_slot::default();
        status(unsafe { (c.host().array_new)(c.raw, slots.as_ptr(), slots.len(), &mut out) })?;
        Ok(out)
    }
}

macro_rules! scalar {
    ($ty:ty, $kind:ident, $decode:expr, $encode:expr) => {
        impl Read for $ty {
            fn read(_: &Call, slot: okk_slot) -> Result<Self, u32> {
                if slot.kind != $kind { return Err(OKK_BAD_KIND); }
                ($decode)(slot.bits)
            }
        }
        impl Write for $ty {
            fn write(self, _: &Call) -> Result<okk_slot, u32> { Ok(okk_slot { kind: $kind, bits: ($encode)(self) }) }
        }
    };
}
scalar!(bool, OKK_BOOL, |b| match b { 0 => Ok(false), 1 => Ok(true), _ => Err(OKK_RANGE) }, u64::from);
impl Read for u8 {
    fn read(_: &Call, slot: okk_slot) -> Result<Self, u32> {
        if slot.kind != OKK_BYTE { return Err(OKK_BAD_KIND); }
        u8::try_from(slot.bits).map_err(|_| OKK_RANGE)
    }
    fn read_vec(c: &Call, s: okk_slot) -> Result<Vec<Self>, u32> { c.bytes(s).map(<[u8]>::to_vec) }
}
impl Write for u8 {
    fn write(self, _: &Call) -> Result<okk_slot, u32> { Ok(okk_slot { kind: OKK_BYTE, bits: self.into() }) }
    fn write_vec(values: Vec<Self>, c: &Call) -> Result<okk_slot, u32> { values.as_slice().write(c) }
}
scalar!(char, OKK_CHAR, |b| u32::try_from(b).ok().and_then(char::from_u32).ok_or(OKK_RANGE), |c: char| c as u64);
impl Read for i64 {
    fn read(c: &Call, slot: okk_slot) -> Result<Self, u32> {
        if slot.kind == OKK_INT { return Ok(slot.bits as i64); }
        if slot.kind != OKK_BIGINT { return Err(OKK_BAD_KIND); }
        Err(c.fail(Failure::new("out_of_range", "integer does not fit i64")))
    }
}
impl Write for i64 {
    fn write(self, _: &Call) -> Result<okk_slot, u32> { Ok(okk_slot { bits: self as u64, kind: OKK_INT }) }
}
impl Read for f64 {
    fn read(_: &Call, slot: okk_slot) -> Result<Self, u32> {
        if slot.kind != OKK_FLOAT { return Err(OKK_BAD_KIND); }
        Ok(f64::from_bits(slot.bits))
    }
}
impl Write for f64 {
    fn write(self, c: &Call) -> Result<okk_slot, u32> {
        if !self.is_finite() { return Err(c.fail(Failure::new("not_finite", "float result is not finite"))); }
        Ok(okk_slot { bits: self.to_bits(), kind: OKK_FLOAT })
    }
}
impl Read for BigInt {
    fn read(c: &Call, slot: okk_slot) -> Result<Self, u32> {
        let mut sign = 0; let mut ptr = std::ptr::null(); let mut len = 0;
        status(unsafe { (c.host().bigint_read)(c.raw, slot, &mut sign, &mut ptr, &mut len) })?;
        let sign = match sign { -1 => num_bigint::Sign::Minus, 0 => num_bigint::Sign::NoSign, 1 => num_bigint::Sign::Plus, _ => return Err(OKK_RANGE) };
        Ok(BigInt::from_bytes_be(sign, unsafe { view(ptr, len) }))
    }
}
impl Write for BigInt { fn write(self, c: &Call) -> Result<okk_slot, u32> { self.write_ref(c) } }
impl Read for String { fn read(c: &Call, s: okk_slot) -> Result<Self, u32> { c.text(s).map(str::to_owned) } }
impl Write for &str {
    fn write(self, c: &Call) -> Result<okk_slot, u32> {
        let mut out = okk_slot::default();
        status(unsafe { (c.host().text_new)(c.raw, self.as_ptr(), self.len(), &mut out) })?;
        Ok(out)
    }
}
impl Write for String { fn write(self, c: &Call) -> Result<okk_slot, u32> { self.as_str().write(c) } }
impl Write for &[u8] {
    fn write(self, c: &Call) -> Result<okk_slot, u32> {
        let mut out = okk_slot::default();
        status(unsafe { (c.host().bytes_new)(c.raw, self.as_ptr(), self.len(), &mut out) })?;
        Ok(out)
    }
}
// #1300: a retained view when the host offers one, a copy otherwise.
impl Read for crate::HeldBytes {
    fn read(c: &Call, slot: okk_slot) -> Result<Self, u32> {
        match crate::HeldBytes::retain(c.raw, slot)? {
            Some(view) => Ok(view),
            None => Ok(crate::HeldBytes::copied(c.bytes(slot)?.to_vec())),
        }
    }
}
// #1300: the host adopts its block; a vector is copied as `Vec<u8>` is.
impl Write for crate::HostBytes {
    fn write(self, c: &Call) -> Result<okk_slot, u32> {
        match self.take() {
            Ok((block, len)) => {
                let finish = crate::extras::get::<crate::bytes::BytesFinish>().expect("the host's table does not change");
                let mut out = okk_slot::default();
                status(unsafe { finish(c.raw, block, len, &mut out) })?;
                Ok(out)
            }
            Err(vec) => vec.as_slice().write(c),
        }
    }
}
impl<T: Read> Read for Vec<T> {
    fn read(c: &Call, s: okk_slot) -> Result<Self, u32> { T::read_vec(c, s) }
}
impl<T: Write> Write for Vec<T> {
    fn write(self, c: &Call) -> Result<okk_slot, u32> { T::write_vec(self, c) }
}
impl<K: Read + Ord, V: Read> Read for BTreeMap<K, V> {
    fn read(c: &Call, s: okk_slot) -> Result<Self, u32> {
        let mut len = 0;
        status(unsafe { (c.host().map_len)(c.raw, s, &mut len) })?;
        let mut keys = vec![okk_slot::default(); len]; let mut values = keys.clone();
        status(unsafe { (c.host().map_entries)(c.raw, s, keys.as_mut_ptr(), values.as_mut_ptr(), len) })?;
        keys.into_iter().zip(values).map(|(k, v)| Ok((K::read(c, k)?, V::read(c, v)?))).collect()
    }
}
impl<K: Write, V: Write> Write for BTreeMap<K, V> {
    fn write(self, c: &Call) -> Result<okk_slot, u32> {
        let (mut keys, mut values) = (Vec::new(), Vec::new());
        for (k, v) in self { keys.push(k.write(c)?); values.push(v.write(c)?); }
        let mut out = okk_slot::default();
        status(unsafe { (c.host().map_new)(c.raw, keys.as_ptr(), values.as_ptr(), keys.len(), &mut out) })?;
        Ok(out)
    }
}
impl<T: Read> Read for Option<T> {
    fn read(c: &Call, s: okk_slot) -> Result<Self, u32> {
        if s.kind == OKK_NONE { Ok(None) } else { T::read(c, s).map(Some) }
    }
}
impl<T: Write> Write for Option<T> {
    fn write(self, c: &Call) -> Result<okk_slot, u32> { match self { Some(v) => v.write(c), None => Ok(okk_slot::default()) } }
}
impl Write for () { fn write(self, _: &Call) -> Result<okk_slot, u32> { Ok(okk_slot::default()) } }
impl<T: Write> Write for Result<T, Failure> {
    fn write(self, c: &Call) -> Result<okk_slot, u32> { self.map_err(|e| c.fail(e))?.write(c) }
}

/// # Safety
/// Only `#[state]` and `extension!` implement this: the descriptor's drop must
/// destroy exactly `Payload<Self>`, and its identity must be in the state table.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is neither an ABI value type nor a state of this extension",
    note = "write ABI value types as themselves (i64, f64, bool, u8, char, String, Vec, BTreeMap, Option): a type alias is not resolved by #[native]",
    note = "a state is a #[state] type listed in extension!(…)"
)]
pub unsafe trait State: Sized + 'static {
    const SHARED: bool;
    fn descriptor() -> &'static okk_state_type;
    /// Native memory the value owns beyond its box, from `#[state(bytes = method)]` (#1301).
    fn native_bytes(&self) -> usize { 0 }
}
/// # Safety
/// The state macro sets `State::SHARED` and stores an Arc of a Send + Sync value.
pub unsafe trait SharedState: State + Send + Sync {}
pub enum Payload<T> { Plain(RefCell<Option<T>>), Shared(RefCell<Option<Arc<T>>>) }
impl Call {
    fn payload<T: State>(&self, slot: okk_slot) -> Result<&Payload<T>, u32> {
        let mut ptr = std::ptr::null_mut();
        status(unsafe { (self.host().state_get)(self.raw, slot, T::descriptor(), &mut ptr) })?;
        Ok(unsafe { &*ptr.cast::<Payload<T>>() })
    }
    fn busy(&self) -> u32 { self.fail(Failure::new("state_borrowed", "state has an outstanding borrow or shared job")) }
    pub fn borrow<T: State>(&self, s: okk_slot) -> Result<Ref<'_, T>, u32> {
        match self.payload::<T>(s)? {
            Payload::Plain(p) => Ref::filter_map(p.try_borrow().map_err(|_| self.busy())?, |v| v.as_ref()).map_err(|_| self.busy()),
            Payload::Shared(p) => Ref::filter_map(p.try_borrow().map_err(|_| self.busy())?, |v| v.as_deref()).map_err(|_| self.busy()),
        }
    }
    pub fn borrow_mut<T: State>(&self, s: okk_slot) -> Result<RefMut<'_, T>, u32> {
        match self.payload::<T>(s)? {
            Payload::Plain(p) => RefMut::filter_map(p.try_borrow_mut().map_err(|_| self.busy())?, |v| v.as_mut()).map_err(|_| self.busy()),
            Payload::Shared(p) => RefMut::filter_map(p.try_borrow_mut().map_err(|_| self.busy())?, |v| v.as_mut().and_then(Arc::get_mut)).map_err(|_| self.busy()),
        }
    }
    pub fn release<T: State>(&self, s: okk_slot) -> Result<(), u32> {
        status(unsafe { (self.host().state_release)(self.raw, s, T::descriptor()) })
    }
    pub fn take<T: State>(&self, s: okk_slot) -> Result<T, u32> {
        let value = match self.payload::<T>(s)? {
            Payload::Plain(p) => p.try_borrow_mut().map_err(|_| self.busy())?.take().ok_or_else(|| self.busy())?,
            Payload::Shared(p) => {
                let mut p = p.try_borrow_mut().map_err(|_| self.busy())?;
                let arc = p.take().ok_or_else(|| self.busy())?;
                match Arc::try_unwrap(arc) { Ok(v) => v, Err(arc) => { *p = Some(arc); return Err(self.busy()); } }
            }
        };
        status(unsafe { (self.host().state_release)(self.raw, s, T::descriptor()) })?;
        Ok(value)
    }
    pub fn state<T: State>(&self, value: T) -> Result<okk_slot, u32> { self.state_kept(value).map_err(|(s, _)| s) }
    /// #1290: as `state`, but a refused `state_new` hands the value back instead of dropping it.
    pub fn state_kept<T: State>(&self, value: T) -> Result<okk_slot, (u32, T)> {
        // #1301: the box and what the value says it owns, once, as the host's ABI 1 takes it (at most u32::MAX).
        // The user's method may panic: the value is still the caller's then, so a `Taken` gives it back (#1290).
        let declared = match catch_unwind(AssertUnwindSafe(|| value.native_bytes())) {
            Ok(declared) => declared,
            Err(payload) => { std::mem::forget(payload); return Err((OKK_PANIC, value)); }
        };
        let bytes = std::mem::size_of::<Payload<T>>().saturating_add(declared).min(u32::MAX as usize);
        let payload = Box::new(if T::SHARED { Payload::Shared(RefCell::new(Some(Arc::new(value)))) }
            else { Payload::Plain(RefCell::new(Some(value))) });
        let ptr = Box::into_raw(payload);
        let mut out = okk_slot::default();
        let s = unsafe { (self.host().state_new)(self.raw, T::descriptor(), ptr.cast(), bytes, &mut out) };
        if s != OKK_OK {
            // A refusal leaves the payload with the caller, unshared: the Arc is still the only one.
            let value = match *unsafe { Box::from_raw(ptr) } {
                Payload::Plain(p) => p.into_inner(),
                Payload::Shared(p) => p.into_inner().and_then(|arc| Arc::try_unwrap(arc).ok()),
            };
            return Err((s, value.expect("a refused state payload is still the caller's")));
        }
        Ok(out)
    }
}
impl<T: SharedState> Read for Shared<T> {
    fn read(c: &Call, s: okk_slot) -> Result<Self, u32> {
        let Payload::Shared(p) = c.payload::<T>(s)? else { return Err(OKK_BAD_KIND); };
        Ok(Shared { inner: p.try_borrow().map_err(|_| c.busy())?.as_ref().ok_or_else(|| c.busy())?.clone() })
    }
}
/// # Safety
/// `ptr` is a unique payload allocated by `Call::state::<T>`.
pub unsafe extern "C" fn drop_state<T>(ptr: *mut c_void) {
    guard(|| { unsafe { drop(Box::from_raw(ptr.cast::<Payload<T>>())); } Ok(()) });
}

pub struct Job<A, R> { pub args: Option<A>, pub result: Option<Result<R, u32>> }
pub fn job<A: Send + 'static, R: Send + 'static>(args: A) -> *mut c_void {
    Box::into_raw(Box::new(Job::<A, R> { args: Some(args), result: None })).cast()
}
pub fn execute<R>(body: impl FnOnce() -> R) -> Result<R, u32> {
    match catch_unwind(AssertUnwindSafe(body)) { Ok(v) => Ok(v), Err(p) => { std::mem::forget(p); Err(OKK_PANIC) } }
}
/// # Safety
/// `raw` is the `okk_cancel` the host passed to this execute (or null), valid until execute returns; the
/// `Cancel` is only lent to the function for that call.
pub unsafe fn cancel(raw: *const okk_cancel) -> Cancel { Cancel { raw, watch: std::sync::OnceLock::new() } }
/// #1289: the watcher's counters, for tests.
pub use super::watch::{host_watches, registered as watcher_registered, threads as watcher_threads, ticks as watcher_ticks};

/// #1290: writes a value from a reference, so that a refused host allocation leaves it with the caller.
pub trait WriteRef {
    fn write_ref(&self, call: &Call) -> Result<okk_slot, u32>;
    fn write_ref_slice(values: &[Self], c: &Call) -> Result<okk_slot, u32> where Self: Sized {
        let slots = values.iter().map(|v| v.write_ref(c)).collect::<Result<Vec<_>, _>>()?;
        let mut out = okk_slot::default();
        status(unsafe { (c.host().array_new)(c.raw, slots.as_ptr(), slots.len(), &mut out) })?;
        Ok(out)
    }
}
macro_rules! copied { ($($ty:ty),*) => { $(impl WriteRef for $ty { fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> { (*self).write(c) } })* }; }
copied!(bool, char, i64, f64);
impl WriteRef for u8 {
    fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> { (*self).write(c) }
    fn write_ref_slice(values: &[Self], c: &Call) -> Result<okk_slot, u32> { values.write(c) }
}
impl WriteRef for BigInt {
    fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> {
        let (sign, bytes) = self.to_bytes_be();
        let sign = match sign { num_bigint::Sign::Minus => -1, num_bigint::Sign::NoSign => 0, num_bigint::Sign::Plus => 1 };
        let mut out = okk_slot::default();
        status(unsafe { (c.host().bigint_new)(c.raw, sign, bytes.as_ptr(), bytes.len(), &mut out) })?;
        Ok(out)
    }
}
impl WriteRef for String { fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> { self.as_str().write(c) } }
impl<T: WriteRef> WriteRef for Vec<T> { fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> { T::write_ref_slice(self, c) } }
impl<K: WriteRef, V: WriteRef> WriteRef for BTreeMap<K, V> {
    fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> {
        let (mut keys, mut values) = (Vec::new(), Vec::new());
        for (k, v) in self { keys.push(k.write_ref(c)?); values.push(v.write_ref(c)?); }
        let mut out = okk_slot::default();
        status(unsafe { (c.host().map_new)(c.raw, keys.as_ptr(), values.as_ptr(), keys.len(), &mut out) })?;
        Ok(out)
    }
}
impl<T: WriteRef> WriteRef for Option<T> {
    fn write_ref(&self, c: &Call) -> Result<okk_slot, u32> { match self { Some(v) => v.write_ref(c), None => Ok(okk_slot::default()) } }
}

/// #1290: a value that can be offered to the host and comes back whole when the host refuses it.
#[diagnostic::on_unimplemented(
    message = "`{Self}` cannot be the value of a Taken",
    note = "a Taken holds an ABI value (i64, f64, bool, u8, char, BigInt, String, Vec, BTreeMap, Option) or one #[state]; a collection of states cannot be handed back whole"
)]
pub trait Deliver: Sized {
    fn deliver(self, call: &Call) -> Result<okk_slot, (u32, Self)>;
}
macro_rules! by_reference {
    ($([$($generics:tt)*] $ty:ty),*) => { $(impl<$($generics)*> Deliver for $ty {
        fn deliver(self, c: &Call) -> Result<okk_slot, (u32, Self)> { self.write_ref(c).map_err(|s| (s, self)) }
    })* };
}
by_reference!([] bool, [] u8, [] char, [] i64, [] f64, [] BigInt, [] String, [T: WriteRef] Vec<T>, [K: WriteRef, V: WriteRef] BTreeMap<K, V>);
impl<T: Deliver> Deliver for Option<T> {
    fn deliver(self, c: &Call) -> Result<okk_slot, (u32, Self)> {
        match self { Some(v) => v.deliver(c).map_err(|(s, v)| (s, Some(v))), None => Ok(okk_slot::default()) }
    }
}

/// #1290: a function result that carries a `Taken`: `Taken<T>` or `Result<Taken<T>, Failure>`. A refused write
/// returns what is still undelivered.
pub trait Delivery: Sized {
    fn deliver(self, call: &Call) -> Result<okk_slot, (u32, Option<Self>)>;
}
impl<T: Deliver> Delivery for Taken<T> {
    fn deliver(mut self, c: &Call) -> Result<okk_slot, (u32, Option<Self>)> {
        let value = self.value.take().expect("a Taken holds its value until it is delivered");
        match value.deliver(c) {
            Ok(slot) => Ok(slot),
            Err((s, value)) => { self.value = Some(value); Err((s, Some(self))) }
        }
    }
}
impl<T: Deliver> Delivery for Result<Taken<T>, Failure> {
    fn deliver(self, c: &Call) -> Result<okk_slot, (u32, Option<Self>)> {
        match self {
            Ok(taken) => Delivery::deliver(taken, c).map_err(|(s, kept)| (s, kept.map(Ok))),
            Err(failure) => Err((c.fail(failure), None)),
        }
    }
}
/// A sync function's `Taken` result: what the host refused is dropped here, which gives it back.
pub fn deliver_now<R: Delivery>(c: &Call, result: R) -> Result<okk_slot, u32> { result.deliver(c).map_err(|(s, _)| s) }
/// A blocking function's `complete`: the value stays in the job until the host has accepted it, so the job's drop
/// gives back exactly what did not reach the program (#1290).
pub fn complete_taken<R: Delivery>(c: &Call, result: &mut Option<Result<R, u32>>) -> Result<okk_slot, u32> {
    let value = result.take().ok_or(OKK_PANIC)??;
    value.deliver(c).map_err(|(s, kept)| { *result = kept.map(Ok); s })
}
