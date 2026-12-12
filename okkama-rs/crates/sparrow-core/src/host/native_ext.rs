//! Extension call scopes: scalar bits and call-scoped typed tokens.
#![allow(unsafe_code)]

use super::{Heap, Shape, Slot};
use crate::{Error, natives::Refusal, runtime::Runtime, word::{Repr, Word}};
use okkama_runtime_abi::{NativeFailure, Signature, Type, ext::*};
use std::{borrow::Cow, ffi::c_void, sync::atomic::{AtomicU64, Ordering}};

#[derive(Clone, Copy, Debug)]
pub(crate) enum Callback {
    Sync(okk_sync),
    // Pure builds bind signatures but cannot run pool callbacks.
    #[cfg_attr(not(feature = "host"), allow(dead_code))]
    Async(&'static okk_async),
}

#[derive(Debug)]
pub(crate) struct Binding {
    pub symbol: &'static str,
    callback: Callback,
    params: Box<[Shape]>,
    result: Shape,
    bytes_tag: u64,
    states: Box<[(&'static okk_state_type, Shape)]>,
}

impl Binding {
    pub(crate) fn is_void(&self) -> bool { self.result == Shape::Unknown }

    pub(crate) fn new(host: &mut Heap, program: &okkama_sparrow::Program, function: &okkama_sparrow::Function,
        symbol: &'static str, signature: &Signature, callback: Callback, states: &'static [okk_state_type]) -> Result<Self, Error>
    {
        let module = symbol.split('@').next().unwrap_or("").replace('/', ".");
        let states: Box<[_]> = states.iter().filter_map(|state| {
            // Registration validated the immutable descriptor strings.
            let name = unsafe { std::ffi::CStr::from_ptr(state.name) }.to_str().unwrap();
            program.handles.iter().position(|h| h == &format!("{module}::{name}"))
                .map(|id| (state, Shape::External(id as u32, state as *const _ as usize)))
        }).collect();
        for (_, shape) in &states { host.intern(shape.clone()); }
        let params = signature.params.iter().zip(&function.params).map(|(ty, reg)| {
            value_shape(host, program, function.registers[reg.0 as usize], ty, &states)
        }).collect::<Result<_, _>>()?;
        let result = match function.result {
            Some(ty) => value_shape(host, program, ty, &signature.result, &states)?,
            None => Shape::Unknown,
        };
        let Shape::Array(byte) = host.shape(&Type::bytes()) else { unreachable!() };
        Ok(Self { symbol, callback, params, result, states, bytes_tag: super::ARRAY | ((byte as u64) << 8) })
    }
}

fn value_shape(host: &mut Heap, program: &okkama_sparrow::Program, ty: okkama_sparrow::TypeRef, abi: &Type, states: &[(&okk_state_type, Shape)]) -> Result<Shape, Error> {
    use okkama_sparrow::Type as T;
    let shape = match (&program.types[ty.0 as usize], abi) {
        (T::Handle(id), Type::Handle(_)) => states.iter().find_map(|(_, shape)| {
            matches!(shape, Shape::External(h, _) if h == id).then(|| shape.clone())
        }).ok_or_else(|| Error(format!("extension state {} is not registered", program.handles[*id as usize])))?,
        (T::Rat, Type::Rat) => Shape::Rat,
        (T::Array(t), Type::Array(a)) => {
            let element = value_shape(host, program, *t, a, states)?;
            Shape::Array(host.intern(element))
        }
        (T::Map(k, v), Type::Map(a, b)) => {
            let key = value_shape(host, program, *k, a, states)?;
            let value = value_shape(host, program, *v, b, states)?;
            Shape::Map(host.intern(key), host.intern(value))
        }
        (T::Variant(v), Type::Maybe(a)) => {
            let variant = &program.variants[v.0 as usize];
            let some = variant.cases.iter().find(|(n, _)| n == "some").unwrap().1;
            let none = variant.cases.iter().find(|(n, _)| n == "none").unwrap().1;
            let inner = value_shape(host, program, program.objects[some.0 as usize].fields[0].1, a, states)?;
            if matches!(inner, Shape::Maybe(..)) { return Err(Error("nested Maybe is not in ABI 1".into())); }
            Shape::Maybe(host.intern(inner), some.0, none.0)
        }
        (_, Type::Int | Type::Float | Type::Bool | Type::Byte | Type::Char | Type::Str) => host.shape(abi),
        _ => return Err(Error(format!("extension type {abi:?} is not in this step"))),
    };
    host.intern(shape.clone());
    Ok(shape)
}

mod values;
use values::*;

// Process-wide serials reject tokens from earlier calls, even another runtime.
static SERIAL: AtomicU64 = AtomicU64::new(1);

#[repr(C)]
struct Call<'a> {
    public: okk_call,
    host: &'a mut Heap,
    binding: &'a Binding,
    serial: u64,
    inline: [Slot; 8],
    overflow: Vec<Slot>,
    count: usize,
    views: Vec<Vec<u8>>,
    checked: bool,
    failure: Option<Word>,
    fault: bool,
    stopped: bool,
    scratch: usize,
    shape_start: usize,
    /// An async export's `prepare`: a byte view read here is copied into the job (#1300's count).
    preparing: bool,
}

impl Drop for Call<'_> {
    fn drop(&mut self) {
        self.expire_views();
        // Dynamic shapes describe call-local tokens, never words stored in the VM.
        while self.host.shapes.len() > self.shape_start {
            let shape = self.host.shapes.pop().expect("call shape");
            self.host.shape_index.remove(&shape);
        }
    }
}

impl Call<'_> {
    fn expire_views(&mut self) {
        if self.checked {
            for view in &mut self.views {
                for byte in view { unsafe { std::ptr::write_volatile(byte, 0xDD); } }
            }
            self.checked = false;
        }
    }

    fn token(&mut self, slot: Slot, kind: u64) -> Result<okk_slot, u32> {
        self.reserve(2 * std::mem::size_of::<Slot>())?;
        let index = u32::try_from(self.count).map_err(|_| OKK_RANGE)?;
        if self.count < self.inline.len() { self.inline[self.count] = slot; } else { self.overflow.push(slot); }
        self.count += 1;
        Ok(okk_slot { bits: (self.serial << 32) | u64::from(index), kind })
    }

    fn get(&self, token: okk_slot, kind: u64, tag: u64) -> Result<Slot, u32> {
        if token.kind != kind { return Err(OKK_BAD_KIND); }
        let index = token.bits as u32 as usize;
        if token.bits >> 32 != self.serial || index >= self.count { return Err(OKK_BAD_TOKEN); }
        let slot = if index < self.inline.len() { self.inline[index] } else { self.overflow[index - self.inline.len()] };
        if slot.tag != tag { return Err(OKK_BAD_SHAPE); }
        Ok(slot)
    }

    fn failure(&mut self, code: &str, message: &str) -> Result<(), u32> {
        self.preflight(code.len().saturating_add(message.len()).saturating_add(2 * self.binding.symbol.len()), 2)?;
        let payload = self.host.native_failure_new(NativeFailure {
            domain: self.binding.symbol.split('@').next().unwrap_or("").into(),
            operation: self.binding.symbol.into(), code: code.into(), message: message.into(),
        }).map_err(|_| OKK_PANIC)?;
        self.failure = Some(self.host.failure_new(super::FailureKind::Native(payload)).map_err(|_| OKK_PANIC)?.bits);
        self.reserve(0)
    }
}

pub(crate) fn call(runtime: &mut Runtime, binding: &Binding, arguments: &[Word]) -> Result<(Word, Repr), Refusal> {
    let Callback::Sync(sync) = binding.callback else { return Err(fault(binding, "async callback used synchronously")); };
    let result = super::with_host(runtime, false, |host| invoke(host, binding, arguments, true, |c, a, out| unsafe {
        sync(c, a, out)
    }));
    if matches!(result, Err(Refusal::Fatal(_))) { runtime.poisoned = true; return result; }
    if runtime.limits.interrupted() {
        return Err(Refusal::Exhausted(crate::budget::Exhausted::Interrupted));
    }
    result
}

#[cold]
fn fault(binding: &Binding, reason: impl std::fmt::Display) -> Refusal {
    Refusal::Fatal(format!("internal error in native {}: {reason}", binding.symbol))
}

fn invoke(host: &mut Heap, binding: &Binding, arguments: &[Word], result_required: bool,
    callback: impl FnOnce(*mut okk_call, *const okk_slot, *mut okk_slot) -> u32) -> Result<(Word, Repr), Refusal>
{
    static CHECKED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let checked = *CHECKED.get_or_init(|| crate::env_switch::enabled("OKKAMA_EXT_CHECK"));
    // Tokens carry 32 bits of the call's serial: it only tells this call's tokens from a recent one's, so it
    // goes round (skipping 0) instead of running out after 2^32 calls in a long-lived process.
    let serial = SERIAL.fetch_add(1, Ordering::Relaxed) % u64::from(u32::MAX) + 1;
    let shape_start = host.shapes.len();
    let mut call = Call {
        public: okk_call { host: &HOST }, host, binding, serial,
        inline: [Slot::default(); 8], overflow: Vec::new(), count: 0,
        views: Vec::new(), checked, failure: None, fault: false, stopped: false, scratch: 0, shape_start,
        preparing: !result_required,
    };
    let mut stack = [okk_slot::default(); 8];
    let mut overflow = Vec::new();
    let args = if arguments.len() <= stack.len() { &mut stack[..arguments.len()] } else {
        overflow.resize(arguments.len(), okk_slot::default());
        &mut overflow
    };
    for ((out, &word), shape) in args.iter_mut().zip(arguments).zip(binding.params.iter()) {
        *out = call.export(call.host.slot(word, shape)).map_err(|s| call.refusal(s))?;
    }
    #[cfg(debug_assertions)]
    let collections = call.host.core().stats().collections;
    let mut result = okk_slot::default();
    // No collection or VM re-entry until the callback returns; the result
    // becomes the native result or the driver's settled Future before any safepoint.
    // Derive the pointer from the whole context, not just its public prefix.
    let context = (&mut call as *mut Call<'_>).cast::<okk_call>();
    static TRACE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
    let started = TRACE.on().then(std::time::Instant::now);
    let status = callback(context, args.as_ptr(), &mut result);
    call.expire_views();
    if let Some(started) = started {
        let elapsed = started.elapsed();
        if elapsed > std::time::Duration::from_millis(1) {
            okkama_devtrace::event!("runtime", "slow extension callback", symbol = binding.symbol, micros = elapsed.as_micros());
        }
    }
    #[cfg(debug_assertions)]
    debug_assert_eq!(call.host.core().stats().collections, collections);
    if call.fault { return Err(fault(binding, "invalid host operation or panic")); }
    if call.stopped { return Err(Refusal::Exhausted(crate::budget::Exhausted::Memory)); }
    if status == OKK_FAILED {
        return call.failure.map(|f| Err(Refusal::Raise(f))).unwrap_or_else(|| Err(fault(binding, "OKK_FAILED without fail")));
    }
    if status == OKK_STOPPED && unsafe { (*call.host.rt).limits.interrupted() } {
        return Err(Refusal::Exhausted(crate::budget::Exhausted::Interrupted));
    }
    if status != OKK_OK { return Err(fault(binding, format_args!("status {status}"))); }
    if call.failure.is_some() { return Err(fault(binding, "pending failure with OKK_OK")); }
    if !result_required { return Ok((crate::word::UNBOUND, Repr::Raw)); }
    let slot = call.import_as(result, &binding.result, true).map_err(|s| call.refusal(s))?;
    let word = call.host.word(slot);
    call.reserve(0).map_err(|s| call.refusal(s))?;
    Ok((word, repr(&binding.result)))
}

// A host panic cannot unwind through foreign code. Keep it sticky even if
// the callback ignores the status; rt_native supplies the fatal boundary.
unsafe fn guarded(call: *mut okk_call, body: impl FnOnce(&mut Call<'_>) -> u32) -> u32 {
    let call = unsafe { &mut *call.cast::<Call<'_>>() };
    if call.stopped { return OKK_STOPPED; }
    if call.fault { return OKK_PANIC; }
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(call))) {
        Ok(status) => {
            if matches!(status, OKK_BAD_TOKEN | OKK_BAD_KIND | OKK_BAD_SHAPE | OKK_PANIC) { call.fault = true; }
            if call.reserve(0).is_err() { return OKK_STOPPED; }
            status
        },
        Err(_) => { call.fault = true; OKK_PANIC }
    }
}

unsafe fn input<'a, T>(data: *const T, len: usize) -> Result<&'a [T], u32> {
    if len == 0 { return Ok(&[]); }
    if data.is_null() || !data.is_aligned() || len > isize::MAX as usize / std::mem::size_of::<T>() { return Err(OKK_RANGE); }
    Ok(unsafe { std::slice::from_raw_parts(data, len) })
}

fn output<T>(data: *mut T) -> Result<(), u32> {
    if data.is_null() || !data.is_aligned() { Err(OKK_BAD_SHAPE) } else { Ok(()) }
}

unsafe extern "C" fn text(call: *mut okk_call, value: okk_slot, data: *mut *const u8, len: *mut usize) -> u32 {
    unsafe { guarded(call, |call| {
        if output(data).and(output(len)).is_err() { return OKK_BAD_SHAPE; }
        let slot = match call.get(value, OKK_STRING, super::STR) { Ok(s) => s, Err(s) => return s };
        let length = call.host.core().text(slot.bits).len();
        if call.checked {
            if let Err(s) = call.reserve(length.saturating_add(2 * std::mem::size_of::<Vec<u8>>())) { return s; }
            let view = call.host.core().text(slot.bits).as_bytes().to_vec();
            *data = view.as_ptr(); *len = view.len();
            call.views.push(view);
        } else {
            let view = call.host.core().text(slot.bits);
            *data = view.as_ptr(); *len = view.len();
        }
        OKK_OK
    }) }
}

unsafe extern "C" fn bytes(call: *mut okk_call, value: okk_slot, data: *mut *const u8, len: *mut usize) -> u32 {
    unsafe { guarded(call, |call| {
        if output(data).and(output(len)).is_err() { return OKK_BAD_SHAPE; }
        let slot = match call.byte_slot(value) { Ok(s) => s, Err(s) => return s };
        if (call.checked || !call.host.core().is_bytes(slot.bits))
            && let Err(s) = call.preflight(call.host.core().array_length(slot.bits), 1) { return s; }
        let view = call.host.core().byte_view(slot.bits);
        let view = if call.checked { Cow::Owned(view.into_owned()) } else { view };
        *len = view.len();
        // #1300: a host copy, and in an async prepare the job's own copy of the view.
        if matches!(view, Cow::Owned(_)) { copied(view.len()); }
        if call.preparing { copied(view.len()); }
        match view {
            Cow::Borrowed(view) => *data = view.as_ptr(),
            Cow::Owned(view) => {
                *data = view.as_ptr();
                if let Err(s) = call.reserve(view.len().saturating_add(2 * std::mem::size_of::<Vec<u8>>())) { return s; }
                call.views.push(view);
            }
        }
        OKK_OK
    }) }
}

unsafe extern "C" fn text_new(call: *mut okk_call, data: *const u8, len: usize, result: *mut okk_slot) -> u32 {
    unsafe { guarded(call, |call| {
        if output(result).is_err() { return OKK_BAD_SHAPE; }
        if let Err(s) = call.preflight(len, 1) { return s; }
        let data = match input(data, len) { Ok(d) => d, Err(s) => return s };
        let text = match std::str::from_utf8(data) { Ok(t) => t, Err(_) => return OKK_BAD_TEXT };
        let slot = Slot { bits: call.host.core_mut().allocate_text(text), tag: super::STR };
        match call.token(slot, OKK_STRING) { Ok(s) => { *result = s; OKK_OK }, Err(s) => s }
    }) }
}

unsafe extern "C" fn bytes_new(call: *mut okk_call, data: *const u8, len: usize, result: *mut okk_slot) -> u32 {
    unsafe { guarded(call, |call| {
        if output(result).is_err() { return OKK_BAD_SHAPE; }
        if let Err(s) = call.preflight(len, 1) { return s; }
        let data = match input(data, len) { Ok(d) => d, Err(s) => return s };
        copied(len);
        let slot = Slot { bits: call.host.core_mut().allocate_bytes(data), tag: call.binding.bytes_tag };
        match call.token(slot, OKK_ARRAY) { Ok(s) => { *result = s; OKK_OK }, Err(s) => s }
    }) }
}

unsafe extern "C" fn fail(call: *mut okk_call, code: *const u8, code_len: usize, message: *const u8, message_len: usize) -> u32 {
    unsafe { guarded(call, |call| {
        let Some(total) = code_len.checked_add(message_len) else { return OKK_RANGE; };
        if let Err(s) = call.preflight(total, 2) { return s; }
        let (code, message) = match (input(code, code_len), input(message, message_len)) {
            (Ok(c), Ok(m)) => (c, m), _ => return OKK_RANGE,
        };
        let (Ok(code), Ok(message)) = (std::str::from_utf8(code), std::str::from_utf8(message)) else { return OKK_BAD_TEXT; };
        match call.failure(code, message) { Ok(()) => OKK_OK, Err(status) => status }
    }) }
}

unsafe extern "C" fn interrupted(call: *mut okk_call, result: *mut u32) -> u32 {
    unsafe { guarded(call, |call| {
        if output(result).is_err() { return OKK_BAD_SHAPE; }
        *result = u32::from((*call.host.rt).limits.interrupted());
        OKK_OK
    }) }
}

pub(crate) mod states;
use states::*;

static HOST: okk_host = okk_host {
    text, bytes, text_new, bytes_new, bytes_reserve, bigint_read, bigint_new, rat_parts, rat_new,
    array_len, array_get, array_read, array_new, map_len, map_entries, map_new,
    state_new, state_get, state_release, fail, interrupted,
};

/// #1300: `@byte` values copied on the VM thread for an extension (devtrace `runtime` counters: the copies and their
/// bytes): host copies, `bytes_new`, and byte views an async `prepare` reads, which its job copies. The retained view
/// and the adopted block copy nothing.
fn copied(bytes: usize) {
    okkama_devtrace::count!("runtime", "extension byte copies on the VM thread", 1);
    okkama_devtrace::count!("runtime", "extension bytes copied on the VM thread", bytes);
}

/// What this host offers beyond ABI 1 (#1321), handed to a library's `okkama_extension_attach` by the loader
/// (`ext::load`), and through `ext::extras`. Revision 1 is the cancellation notification (#1289), revision 2 large
/// `@byte` values without a copy on the VM thread (#1300). An entry this host knows but cannot offer on a platform or
/// in a mode stays null: a build without the host has no async calls; `OKKAMA_EXT_CANCEL_WATCH=0` and
/// `OKKAMA_EXT_BYTES_VIEW=0` (both on by default) offer the table without their entries, so extensions take their
/// ABI 1 fallbacks (the old-host path, on one binary).
pub(crate) fn extras() -> &'static okk_extras {
    static TABLE: std::sync::OnceLock<okk_extras> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        let cancel = cfg!(feature = "host") && crate::env_switch::enabled_or("OKKAMA_EXT_CANCEL_WATCH", true);
        let bytes = crate::env_switch::enabled_or("OKKAMA_EXT_BYTES_VIEW", true);
        okk_extras {
            size: std::mem::size_of::<okk_extras>() as u32,
            revision: OKK_EXTRAS_REVISION,
            #[cfg(feature = "host")]
            cancel_watch: cancel.then_some(asynchronous::cancel_watch as _),
            #[cfg(feature = "host")]
            cancel_unwatch: cancel.then_some(asynchronous::cancel_unwatch as _),
            #[cfg(not(feature = "host"))]
            cancel_watch: { let _ = cancel; None },
            #[cfg(not(feature = "host"))]
            cancel_unwatch: None,
            bytes_retain: bytes.then_some(bytes_retain as _),
            bytes_release: bytes.then_some(bytes_release as _),
            bytes_alloc: bytes.then_some(bytes_alloc as _),
            bytes_finish: bytes.then_some(bytes_finish as _),
            bytes_discard: bytes.then_some(bytes_discard as _),
        }
    })
}

#[cfg(feature = "host")]
mod asynchronous;
#[cfg(all(test, feature = "host"))]
pub(crate) use asynchronous::TICKER_SERIAL;

pub(crate) fn start(host: &mut Heap, binding: std::rc::Rc<Binding>, arguments: &[Word]) -> Result<Slot, Refusal> {
    #[cfg(feature = "host")]
    { asynchronous::start(host, binding, arguments) }
    #[cfg(not(feature = "host"))]
    {
        let _ = (host, arguments);
        Err(Refusal::Failure(crate::runtime::FailureKind::Program(format!("native {} requires the host", binding.symbol))))
    }
}

#[cfg(test)]
mod checked_tests {
    use super::*;

    #[test]
    fn ext_checked_views_are_copies_poisoned_without_touching_vm_values() {
        let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(okkama_sparrow::Program::default())).unwrap());
        let text_word = runtime.heap.allocate_text("bird");
        let packed = runtime.heap.allocate_bytes(b"bird");
        let unpacked = runtime.heap.allocate_array(Repr::Raw, &[98, 105, 114, 100]);
        super::super::with_host(&mut runtime, false, |host| {
            let Shape::Array(byte) = host.shape(&Type::bytes()) else { unreachable!() };
            let binding = Binding { symbol: "checked@0::test/0", callback: Callback::Sync(noop), params: Box::new([]),
                result: Shape::Str, bytes_tag: super::super::ARRAY | ((byte as u64) << 8), states: Box::new([]) };
            let shape_start = host.shapes.len();
            for checked in [false, true] {
                let mut call = Call {
                    public: okk_call { host: &HOST }, host, binding: &binding, serial: 1,
                    inline: [Slot::default(); 8], overflow: Vec::new(), count: 0,
                    views: Vec::new(), checked, failure: None, fault: false, stopped: false, scratch: 0, shape_start,
                    preparing: false,
                };
                let context = (&mut call as *mut Call<'_>).cast::<okk_call>();
                for (word, kind, tag, view_fn) in [
                    (text_word, OKK_STRING, super::super::STR, text as unsafe extern "C" fn(_, _, _, _) -> _),
                    (packed, OKK_ARRAY, binding.bytes_tag, bytes),
                    (unpacked, OKK_ARRAY, binding.bytes_tag, bytes),
                ] {
                    let token = call.token(Slot { bits: word, tag }, kind).unwrap();
                    let mut data = std::ptr::null(); let mut len = 0;
                    assert_eq!(unsafe { view_fn(context, token, &mut data, &mut len) }, OKK_OK);
                    assert_eq!(unsafe { std::slice::from_raw_parts(data, len) }, b"bird");
                    if checked {
                        assert!(call.views.iter().any(|view| view.as_ptr() == data));
                        if word == text_word { assert_ne!(data, call.host.core().text(word).as_ptr()); }
                        if word == packed { assert_ne!(data, call.host.core().bytes(word).as_ptr()); }
                    }
                }
                let mut sign = 0; let mut data = std::ptr::null(); let mut len = 0;
                assert_eq!(unsafe { bigint_read(context, okk_slot { bits: 12345, kind: OKK_INT }, &mut sign, &mut data, &mut len) }, OKK_OK);
                call.expire_views();
                if checked { assert!(call.views.iter().flatten().all(|byte| *byte == 0xDD)); }
                else { assert_eq!(call.views[0], b"bird"); }
                assert_eq!(call.host.core().text(text_word), "bird");
                assert_eq!(&*call.host.core().byte_view(packed), b"bird");
                assert_eq!(&*call.host.core().byte_view(unpacked), b"bird");
            }
        });
    }

    unsafe extern "C" fn noop(_: *mut okk_call, _: *const okk_slot, _: *mut okk_slot) -> u32 { OKK_OK }
}
