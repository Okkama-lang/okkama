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
pub struct Cancel { raw: *const okk_cancel }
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

#[doc(hidden)]
pub mod __private;

#[cfg(test)]
extern crate self as okkama_ext;
#[cfg(test)]
mod tests;
