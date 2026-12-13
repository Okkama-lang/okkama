//! Failure texts of the checks Sparrow's executors make themselves rather than a shared helper (#1120): one text,
//! one place, for the JIT's emitter and the interpreter alike.

/// An `arr.get` (or `arr.lookup`'s caller) outside the array, with the index and the length (#1470): only the
/// failure path makes it, so the bounds check itself stays a compare and a branch.
#[cold]
pub(crate) fn array_index(heap: &crate::heap::Heap, index: crate::word::Word, length: u64) -> String {
    match heap.integer(index) {
        crate::heap::Integer::Small(index) => okkama_runtime_core::failure::array_index_message(index, length),
        crate::heap::Integer::Big(index) => okkama_runtime_core::failure::array_index_message(index, length),
    }
}

/// `variant.get` of a case that is not the active one.
pub(crate) const INACTIVE_CASE: &str = "Variant payload of an inactive case";

/// `worker.spawn` in a runtime with the host and no worker command (without the host workers are emulated, #1127).
#[cfg(feature = "host")]
pub(crate) const NO_WORKER_COMMAND: &str = "process workers require an explicit worker command";

/// The program error of a reached `unreachable` (#1072).
pub(crate) const UNREACHABLE: &str = "Unreachable code reached";

/// #1475: a call through a role or a bound action on an unfinished object; the compiler's text at a direct call.
#[cold]
pub(crate) fn pending_call(action: &str, object: &str) -> String {
    format!(
        "Action \"{action}\" on object \"{}\" was called before its construction completed",
        okkama_runtime_core::testing::display_name(object)
    )
}

/// #1076: a field read while it still holds the stub of `undef`; `object` is the declared object's name.
#[cold]
pub(crate) fn unbound_field(field: &str, object: &str) -> String {
    format!("Field `{field}` of `{}` is read before it is bound", okkama_runtime_core::testing::display_name(object))
}
