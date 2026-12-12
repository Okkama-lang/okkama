// SPDX-License-Identifier: MIT OR Apache-2.0
//! Safe Rust functions over ABI-1 call scopes. The macros own the foreign boundary.
//! Use `#[native(blocking)]` for work exceeding one millisecond. Blocking inputs
//! are copied; only `Shared<T>` may retain a state while the VM releases it.
//! A by-value Box state argument calls `state_release` and moves the payload.
//! By-value shared `T` is a compile error: use `#[native(release)]` with `Shared<T>`.
//! Release functions take the state first (`&T` or `&mut T` for Box states), call
//! the function, then always release it, including on Failure or panic. The original
//! failure/panic status is reported after release. Shared release drops the host's
//! Arc; jobs keep their clones and the payload drops once after the last clone.
//! Conflicting borrows fail with `state_borrowed`; shared `&mut T` requires a
//! unique Arc. A job's Arc survives host release or teardown.
//! Panics become `OKK_PANIC`; void drop callbacks contain panics but cannot report
//! a status. Compile extensions with unwinding enabled (`panic = "abort"` aborts).
//! `rat` awaits an available rational dependency; nested `Option` is not ABI 1.
//! A blocking function may take `cancel: &Cancel` last to see the host's cancellation request.
//! `cancel.on_cancel`, `cancel.fd()` and `cancel.wait()` are told by a host that offers the notification (0.7.10 and
//! later), otherwise through one watcher thread per extension.
//! A function that takes a value from a source returns `Taken<T>`: the value goes back if it is not delivered.
//! [`extras::revision`] tells what a newer host offers beyond ABI 1 (#1321), and `None` on an older one.
//! A large `@byte` crosses without a copy on the VM thread as a [`HeldBytes`] argument and a [`HostBytes`] result (#1300),
//! on a host that offers it; `&[u8]` and `Vec<u8>` copy as before.
//!
//! A state declares the native memory it owns with `#[state(bytes = method)]` (also with `shared`), a method
//! `fn(&self) -> usize`; the host counts it, with the payload's box, as the state's `bytes` while the state is
//! alive (#1301). It is read once, when the state is created (ABI 1 cannot report growth), and cut to `u32::MAX`.
//! The method runs on the VM thread (for a blocking function, in `complete`): keep it cheap, do not block or panic.
//! A shared state stops counting at release even while a job still holds its `Arc`. Under a memory budget a state
//! left to the collector counts until a collection, so release states explicitly.
//!
//! ```
//! use okkama_ext::{extension, native, state};
//!
//! #[state(shared, bytes = held)]
//! struct Picture { pixels: Vec<u8> }
//! impl Picture { fn held(&self) -> usize { self.pixels.capacity() } }
//!
//! #[native]
//! fn blank(width: i64, height: i64) -> Picture { Picture { pixels: vec![0; (width * height * 4) as usize] } }
//!
//! extension!("pictures", [blank], states: [Picture]);
//! # fn main() {}
//! ```
//!
//! Another signature does not compile:
//!
//! ```compile_fail,E0308
//! use okkama_ext::{extension, native, state};
//!
//! #[state(bytes = held)]
//! struct Picture { pixels: Vec<u8> }
//! impl Picture { fn held(&self) -> u64 { self.pixels.capacity() as u64 } }
//!
//! #[native]
//! fn blank() -> Picture { Picture { pixels: Vec::new() } }
//!
//! extension!("pictures", [blank], states: [Picture]);
//! # fn main() {}
//! ```

pub use okkama_ext_macros::{extension, native, state};
// ABI 1 is the SDK's implementation, not its API (#1238): extensions use the macros, and the C names stay in
// okkama-ext-abi, so its releases do not widen or break okkama-ext's.
use okkama_ext_abi::*;
pub use num_bigint::BigInt;
use std::{collections::BTreeMap, sync::Arc};

#[derive(Debug, Clone)]
pub struct Failure { code: String, message: String }
impl Failure {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }
}

/// An independently owned reference to a `#[state(shared)]` payload.
#[derive(Debug)]
pub struct Shared<T> { inner: Arc<T> }
impl<T> Clone for Shared<T> { fn clone(&self) -> Self { Self { inner: self.inner.clone() } } }
impl<T> std::ops::Deref for Shared<T> {
    type Target = T;
    fn deref(&self) -> &T { &self.inner }
}

/// The host's cancellation request for one `#[native(blocking)]` call (#1257). Take it as the function's last
/// parameter, `cancel: &Cancel`; it is not part of the Okkama signature. `requested()` turns true when the task is
/// cancelled, a `Within`/`Before` limit cancels it, the run times out or is interrupted, or the runtime tears down,
/// and never turns false again. It is a request: the host waits for the function to return either way and then
/// discards its result, so the operation's outcome is unknown to the caller. Stop waiting, make remote state
/// definite if you can (cancel the statement, close the connection) and return. The borrow lasts for the call:
/// threads that poll it (it is `Sync`) must be joined before the function returns.
///
/// To be *told* instead of polling (#1289), register: `on_cancel` (a callback guard), `fd` (a descriptor for
/// `poll(2)`, unix) or `wait` (a future for any async runtime). A host that offers the notification (the extras'
/// revision 1) tells the call itself, at once for a task cancellation and within 2 ms for a run interruption; on an
/// older host the extension's one watcher thread polls, and each fires within [`CANCEL_TICK`] of the request. All
/// registrations end when the function returns.
pub struct Cancel { raw: *const okk_cancel, watch: std::sync::OnceLock<Arc<watch::Entry>> }
impl Drop for Cancel {
    // The call ends: the watcher stops reading the host's flag before execute returns.
    fn drop(&mut self) { if let Some(entry) = self.watch.get() { entry.close(); } }
}
// The host's flag is read with atomics from any thread while execute runs (okkama_ext.h).
unsafe impl Sync for Cancel {}
impl Cancel {
    /// Whether the host has asked this call to stop.
    pub fn requested(&self) -> bool {
        !self.raw.is_null() && unsafe { ((*self.raw).cancelled)(self.raw) } != 0
    }
}
impl std::fmt::Debug for Cancel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cancel").field("requested", &self.requested()).finish()
    }
}

// This SDK speaks ABI 1 only; a new wire ABI is a new SDK minor version (docs/extensions.md, Versions).
const _: () = assert!(OKKAMA_EXT_ABI == 1);

/// A value a function *took* from a source (a consumer poll, a queue pop, a stream read), with the way to put it
/// back (#1290). Return `Taken<T>` or `Result<Taken<T>, Failure>` from a `#[native]` or `#[native(blocking)]`
/// function; the Okkama signature is `T`'s. When the value does not reach the program, the SDK calls `give_back`
/// with it, exactly once; when it does, `give_back` is dropped unused. The value reached the program when the
/// result was published: a blocking function's `complete` (or a sync function's return) wrote it and returned OK.
/// It did not when the host discarded the result after a cancellation (also one that arrived after the function
/// returned), when it refused an allocation while the value was written, or when the job was dropped at teardown.
///
/// `give_back` runs on the VM thread or the pool thread, without host access, as part of dropping the job: keep
/// it short, do not block on the Okkama program and do not panic. It also runs when a `Taken` is dropped anywhere
/// else undelivered, for example when the function panics after taking the value. A value given back may reorder
/// with concurrent pulls from the same source, and at process exit the give-back may not run at all: keep a
/// durable position (committed offsets, acknowledgements) for crashes and exits, as without it.
pub struct Taken<T> { value: Option<T>, give_back: Option<Box<dyn FnOnce(T) + Send>> }
impl<T> Taken<T> {
    /// The taken `value` and the function that returns it to its source if the program never receives it.
    pub fn new(value: T, give_back: impl FnOnce(T) + Send + 'static) -> Self {
        Self { value: Some(value), give_back: Some(Box::new(give_back)) }
    }
    /// The value, for inspection before it is returned.
    pub fn get(&self) -> &T { self.value.as_ref().expect("a Taken holds its value until it is delivered") }
}
impl<T> Drop for Taken<T> {
    fn drop(&mut self) {
        if let (Some(value), Some(give_back)) = (self.value.take(), self.give_back.take()) { give_back(value); }
    }
}
impl<T: std::fmt::Debug> std::fmt::Debug for Taken<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Taken").field("value", &self.value).finish_non_exhaustive()
    }
}

pub mod extras;
mod bytes;
pub use bytes::{HostBytes, HostBytesError, HeldBytes};

mod watch;
#[cfg(unix)]
pub use watch::CancelFd;
pub use watch::{CancelGuard, CancelWait, TICK as CANCEL_TICK};

#[doc(hidden)]
pub mod __private;

#[cfg(test)]
extern crate self as okkama_ext;
#[cfg(test)]
mod tests;
