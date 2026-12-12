// SPDX-License-Identifier: MIT OR Apache-2.0
//! Extension ABI 1 and its optional extras (#1321). Keep the layout and prototypes identical to
//! `include/okkama_ext.h`.
//!
//! The C ABI between an Okkama host and a native extension, and nothing else: no dependencies, no compiler or VM
//! types (#1238). Rust extensions use it through `okkama-ext`; C extensions include the header. `tests/header.rs`
//! compiles the header against these definitions (sizes, offsets, constants, callback prototypes).
#![allow(non_camel_case_types, unsafe_code)]

use core::ffi::{c_char, c_void};

pub const OKKAMA_EXT_ABI: u32 = 1;
/// Minimum stack available to a VM-thread callback, in bytes.
pub const OKKAMA_EXT_STACK: usize = 768 * 1024;

// Integers, not Rust enums: an untrusted discriminant must remain representable.
pub const OKK_NONE: u64 = 0;
pub const OKK_INT: u64 = 1;
pub const OKK_FLOAT: u64 = 2;
pub const OKK_BOOL: u64 = 3;
pub const OKK_BYTE: u64 = 4;
pub const OKK_CHAR: u64 = 5;
pub const OKK_BIGINT: u64 = 6;
pub const OKK_RAT: u64 = 7;
pub const OKK_STRING: u64 = 8;
pub const OKK_ARRAY: u64 = 9;
pub const OKK_MAP: u64 = 10;
pub const OKK_STATE: u64 = 11;

pub const OKK_OK: u32 = 0;
pub const OKK_FAILED: u32 = 1;
pub const OKK_PANIC: u32 = 2;
pub const OKK_STOPPED: u32 = 3;
pub const OKK_BAD_TOKEN: u32 = 4;
pub const OKK_BAD_KIND: u32 = 5;
pub const OKK_BAD_SHAPE: u32 = 6;
pub const OKK_BAD_TEXT: u32 = 7;
pub const OKK_RANGE: u32 = 8;
/// This host has not implemented the operation yet.
pub const OKK_UNSUPPORTED: u32 = 9;

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct okk_slot { pub bits: u64, pub kind: u64 }

#[repr(C)]
#[derive(Debug)]
pub struct okk_call { pub host: *const okk_host }

#[repr(C)]
#[derive(Debug)]
/// Valid until execute returns, from any thread; sticky task cancellation or run interruption.
pub struct okk_cancel { pub cancelled: unsafe extern "C" fn(*const okk_cancel) -> u32 }

pub type okk_sync = unsafe extern "C" fn(*mut okk_call, *const okk_slot, *mut okk_slot) -> u32;

#[repr(C)]
#[derive(Debug)]
/// prepare/complete run in separate VM-thread call scopes; execute has no VM access.
/// OK prepare transfers the job, including null; on any other status the extension
/// must leave it null or free it itself. Jobs own copied inputs and state references.
/// drop runs exactly once, after complete or instead of it, on the VM or pool thread,
/// never concurrently with execute. See the header for the full threading contract.
pub struct okk_async {
    pub prepare: unsafe extern "C" fn(*mut okk_call, *const okk_slot, *mut *mut c_void) -> u32,
    pub execute: unsafe extern "C" fn(*mut c_void, *const okk_cancel),
    pub complete: unsafe extern "C" fn(*mut okk_call, *mut c_void, *mut okk_slot) -> u32,
    pub drop: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
#[derive(Debug)]
pub struct okk_export {
    pub symbol: *const c_char,
    pub signature: *const c_char,
    pub params: *const c_char,
    pub sync: Option<okk_sync>,
    pub r#async: *const okk_async,
}

#[repr(C)]
#[derive(Debug)]
/// Short native object name in the export module; drop runs on its runtime's VM thread.
pub struct okk_state_type {
    pub name: *const c_char,
    pub drop: unsafe extern "C" fn(*mut c_void),
}

#[repr(C)]
#[derive(Debug)]
pub struct okk_extension {
    pub abi: u32,
    pub size: u32,
    pub name: *const c_char,
    pub exports: *const okk_export,
    pub export_count: u32,
    pub states: *const okk_state_type,
    pub state_count: u32,
}

// Descriptor data is immutable. Dereferencing its pointers requires the
// embedding's unsafe registration contract, including transitive lifetimes.
unsafe impl Sync for okk_export {}
unsafe impl Sync for okk_state_type {}
unsafe impl Sync for okk_extension {}

/// Views and output buffers last until the callback returns. Input buffers
/// are copied. All pointers must address the stated length; null is allowed
/// only for an empty buffer. A call and its tokens belong to its VM thread.
/// BAD_TOKEN/KIND/SHAPE poison the call even when ignored. BAD_TEXT and RANGE
/// are recoverable data errors; returning them from the callback is a fault.
/// Allocation past the run's budget sets sticky STOPPED, without poison.
#[repr(C)]
#[derive(Debug)]
pub struct okk_host {
    pub text: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut *const u8, *mut usize) -> u32,
    pub bytes: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut *const u8, *mut usize) -> u32,
    pub text_new: unsafe extern "C" fn(*mut okk_call, *const u8, usize, *mut okk_slot) -> u32,
    pub bytes_new: unsafe extern "C" fn(*mut okk_call, *const u8, usize, *mut okk_slot) -> u32,
    /// Zeroed writable bytes and their ARRAY token; writable until callback return.
    pub bytes_reserve: unsafe extern "C" fn(*mut okk_call, usize, *mut *mut u8, *mut okk_slot) -> u32,
    /// INT or BIGINT to sign (-1/0/1) and unsigned big-endian magnitude view.
    pub bigint_read: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut i32, *mut *const u8, *mut usize) -> u32,
    /// Leading zeroes accepted; sign zero requires zero magnitude. Normalize to INT when possible.
    pub bigint_new: unsafe extern "C" fn(*mut okk_call, i32, *const u8, usize, *mut okk_slot) -> u32,
    /// Reduced numerator and positive denominator as INT/BIGINT slots.
    pub rat_parts: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut okk_slot, *mut okk_slot) -> u32,
    /// Reduce two int slots; zero denominator returns RANGE.
    pub rat_new: unsafe extern "C" fn(*mut okk_call, okk_slot, okk_slot, *mut okk_slot) -> u32,
    /// Element count of any ARRAY token.
    pub array_len: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut usize) -> u32,
    /// One element; out-of-bounds index returns RANGE.
    pub array_get: unsafe extern "C" fn(*mut okk_call, okk_slot, usize, *mut okk_slot) -> u32,
    /// Copy count slots starting at the index; check the whole range first.
    pub array_read: unsafe extern "C" fn(*mut okk_call, okk_slot, usize, *mut okk_slot, usize) -> u32,
    /// Copy elements of one shape; an empty array fits every element type.
    pub array_new: unsafe extern "C" fn(*mut okk_call, *const okk_slot, usize, *mut okk_slot) -> u32,
    /// Entry count of a MAP token.
    pub map_len: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut usize) -> u32,
    /// Copy the first count key/value pairs in key order; excess count returns RANGE.
    pub map_entries: unsafe extern "C" fn(*mut okk_call, okk_slot, *mut okk_slot, *mut okk_slot, usize) -> u32,
    /// Copy keys and values of one shape each; repeated keys return RANGE.
    pub map_new: unsafe extern "C" fn(*mut okk_call, *const okk_slot, *const okk_slot, usize, *mut okk_slot) -> u32,
    /// Success transfers payload ownership until release, dead-cell sweep or teardown.
    /// Failure leaves ownership with the caller; bytes charges collector pressure.
    pub state_new: unsafe extern "C" fn(*mut okk_call, *const okk_state_type, *mut c_void, usize, *mut okk_slot) -> u32,
    /// Type pointers must identify this extension's registered state types.
    /// Closed states set NativeFailure already_closed and return FAILED.
    pub state_get: unsafe extern "C" fn(*mut okk_call, okk_slot, *const okk_state_type, *mut *mut c_void) -> u32,
    pub state_release: unsafe extern "C" fn(*mut okk_call, okk_slot, *const okk_state_type) -> u32,
    pub fail: unsafe extern "C" fn(*mut okk_call, *const u8, usize, *const u8, usize) -> u32,
    pub interrupted: unsafe extern "C" fn(*mut okk_call, *mut u32) -> u32,
}

// Extras (#1321): optional additions next to ABI 1, by name. Neither the descriptor nor the host table changes;
// an extension without `okkama_extension_attach` is plain ABI 1. The rules are in the header, next to okk_extras.

/// The newest extras revision these definitions describe: 0 has no entries, 1 adds the cancellation notification,
/// 2 large `@byte` values without a copy on the VM thread.
pub const OKK_EXTRAS_REVISION: u32 = 2;

/// Revision 1's `cancel_watch` callback (#1289): told once that a call's cancellation was requested.
pub type okk_notify = unsafe extern "C" fn(*mut c_void);

#[repr(C)]
#[derive(Debug)]
/// The extras a host offers beyond ABI 1, as `okkama_extension_attach` receives them: a header, then function
/// pointers only, appended only, never moved, never removed (a null entry is not offered). The table is the host's and
/// lives as long as the process. An entry is present when its offset plus a pointer is within `size` and the
/// pointer is not null: never copy the table or read it as this type, since an older host builds a smaller one.
pub struct okk_extras {
    /// Bytes of this table as this host built it.
    pub size: u32,
    /// The number of the last revision this host implements; 0: no entries.
    pub revision: u32,
    /// Revision 1 (#1289). Any thread, while `execute` of the call that got `cancel` runs. Ask to be told when the
    /// cancellation is requested. `notify(data)` is called at most once: at once, inside this call, when it is
    /// already requested; otherwise on the thread that requests it. It must be short, must not block and must not
    /// call the host; it must not call `cancel_watch` or `cancel_unwatch` (it runs under the registration's lock, so
    /// either would hang; the host refuses them there). OK: registered, or already told. UNSUPPORTED: this call
    /// cannot notify; poll as before. RANGE: a null `cancel` or `notify`, or a call from inside a `notify`; nothing
    /// registered. One registration per call; a second replaces the first.
    pub cancel_watch: Option<unsafe extern "C" fn(*const okk_cancel, Option<okk_notify>, *mut c_void) -> u32>,
    /// Revision 1 (#1289). Any thread. Ends the registration. When it returns, `notify` is not running and will not
    /// run. The extension calls it before `execute` returns if it registered.
    pub cancel_unwatch: Option<unsafe extern "C" fn(*const okk_cancel)>,
    /// Revision 2 (#1300). VM thread, in `prepare` or a sync callback. Keep `value`, an immutable `@byte`, readable
    /// after this callback returns: `data` and `len` stay valid until `bytes_release(pin)`. UNSUPPORTED when the value
    /// is small or not flat bytes (or in checked mode): copy it as before. The value stays alive while pinned.
    pub bytes_retain: Option<unsafe extern "C" fn(*mut okk_call, okk_slot, *mut *const u8, *mut usize, *mut *mut c_void) -> u32>,
    /// Revision 2 (#1300). Any thread, exactly once per pin, also after the runtime ended. After it the bytes may
    /// not be read.
    pub bytes_release: Option<unsafe extern "C" fn(*mut c_void)>,
    /// Revision 2 (#1300). Any thread. A writable block of `len` bytes (uninitialised) and its handle. UNSUPPORTED
    /// for a small `len`: use `bytes_new`. RANGE past the length limit (4 GiB) or when no memory is left.
    pub bytes_alloc: Option<unsafe extern "C" fn(usize, *mut *mut u8, *mut *mut c_void) -> u32>,
    /// Revision 2 (#1300). VM thread, in `complete` or a sync callback. The first `used` bytes of the block become
    /// the `@byte`, without a copy. The block is consumed whatever the status; RANGE when `used` exceeds its
    /// length, STOPPED past the run's memory budget.
    pub bytes_finish: Option<unsafe extern "C" fn(*mut okk_call, *mut c_void, usize, *mut okk_slot) -> u32>,
    /// Revision 2 (#1300). Any thread. Give back a block that will not be finished.
    pub bytes_discard: Option<unsafe extern "C" fn(*mut c_void)>,
}

/// `okkama_extension_attach`, an extension's optional export: a host that knows it calls it once per process for
/// the library, on the thread that loads it, after the descriptor is accepted and before any other callback of the
/// library. It returns `OKK_OK`; any other status refuses the library.
pub type okk_attach = unsafe extern "C" fn(*const okk_extras) -> u32;

// ABI 1 is frozen (#1238): these layouts are what released hosts and extensions were built with, and every build
// of this crate, on every target, checks them. Changing one is a new wire ABI: a new OKKAMA_EXT_ABI, never ABI 1.
// `P` is the pointer size (8 on 64-bit, 4 on 32-bit targets); u64's alignment is the target's own.
const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    const P: usize = size_of::<usize>();
    assert!(OKKAMA_EXT_ABI == 1);
    assert!(size_of::<okk_slot>() == 16 && align_of::<okk_slot>() == align_of::<u64>());
    assert!(offset_of!(okk_slot, bits) == 0 && offset_of!(okk_slot, kind) == 8);
    assert!(size_of::<okk_call>() == P && offset_of!(okk_call, host) == 0);
    assert!(size_of::<okk_cancel>() == P && offset_of!(okk_cancel, cancelled) == 0);
    assert!(size_of::<okk_async>() == 4 * P);
    assert!(offset_of!(okk_async, prepare) == 0 && offset_of!(okk_async, execute) == P);
    assert!(offset_of!(okk_async, complete) == 2 * P && offset_of!(okk_async, drop) == 3 * P);
    assert!(size_of::<okk_export>() == 5 * P);
    assert!(offset_of!(okk_export, symbol) == 0 && offset_of!(okk_export, signature) == P);
    assert!(offset_of!(okk_export, params) == 2 * P && offset_of!(okk_export, sync) == 3 * P);
    assert!(offset_of!(okk_export, r#async) == 4 * P);
    assert!(size_of::<okk_state_type>() == 2 * P);
    assert!(offset_of!(okk_state_type, name) == 0 && offset_of!(okk_state_type, drop) == P);
    // abi and size share the first 8 bytes; each u32 count is followed by padding up to the next pointer.
    assert!(offset_of!(okk_extension, abi) == 0 && offset_of!(okk_extension, size) == 4);
    assert!(offset_of!(okk_extension, name) == 8 && offset_of!(okk_extension, exports) == 8 + P);
    assert!(offset_of!(okk_extension, export_count) == 8 + 2 * P);
    assert!(offset_of!(okk_extension, states) == 8 + 3 * P && offset_of!(okk_extension, state_count) == 8 + 4 * P);
    assert!(size_of::<okk_extension>() == 8 + 5 * P);
    // The host table: 21 callbacks in this order.
    assert!(size_of::<okk_host>() == 21 * P);
    assert!(offset_of!(okk_host, text) == 0 && offset_of!(okk_host, bytes) == P);
    assert!(offset_of!(okk_host, text_new) == 2 * P && offset_of!(okk_host, bytes_new) == 3 * P);
    assert!(offset_of!(okk_host, bytes_reserve) == 4 * P && offset_of!(okk_host, bigint_read) == 5 * P);
    assert!(offset_of!(okk_host, bigint_new) == 6 * P && offset_of!(okk_host, rat_parts) == 7 * P);
    assert!(offset_of!(okk_host, rat_new) == 8 * P && offset_of!(okk_host, array_len) == 9 * P);
    assert!(offset_of!(okk_host, array_get) == 10 * P && offset_of!(okk_host, array_read) == 11 * P);
    assert!(offset_of!(okk_host, array_new) == 12 * P && offset_of!(okk_host, map_len) == 13 * P);
    assert!(offset_of!(okk_host, map_entries) == 14 * P && offset_of!(okk_host, map_new) == 15 * P);
    assert!(offset_of!(okk_host, state_new) == 16 * P && offset_of!(okk_host, state_get) == 17 * P);
    assert!(offset_of!(okk_host, state_release) == 18 * P && offset_of!(okk_host, fail) == 19 * P);
    assert!(offset_of!(okk_host, interrupted) == 20 * P);
    // The extras header (#1321) is the same under every revision; entries start at 8, one pointer each, and are
    // only ever appended. Revision 0 has none; each later entry gets its offset asserted here.
    assert!(OKK_EXTRAS_REVISION == 2);
    assert!(offset_of!(okk_extras, size) == 0 && offset_of!(okk_extras, revision) == 4);
    // Revision 1 (#1289).
    assert!(offset_of!(okk_extras, cancel_watch) == 8 && offset_of!(okk_extras, cancel_unwatch) == 8 + P);
    // Revision 2 (#1300).
    assert!(offset_of!(okk_extras, bytes_retain) == 8 + 2 * P && offset_of!(okk_extras, bytes_release) == 8 + 3 * P);
    assert!(offset_of!(okk_extras, bytes_alloc) == 8 + 4 * P && offset_of!(okk_extras, bytes_finish) == 8 + 5 * P);
    assert!(offset_of!(okk_extras, bytes_discard) == 8 + 6 * P);
    assert!(size_of::<okk_extras>() == 8 + 7 * P);
};
