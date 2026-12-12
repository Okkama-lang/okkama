// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a newer host offers beyond ABI 1 (#1321).
//!
//! A host that has extras (Okkama 0.7.10 and later) hands its table to the extension's `okkama_extension_attach`
//! export, which [`extension!`](crate::extension) generates, once, before any other callback of the library; an
//! older host never does. [`revision`] tells which: `None` on an older host. Every extra is optional, and the SDK
//! keeps its ABI-1 path for each one a host does not offer. Revision 1 (#1289) is the cancellation notification,
//! which [`Cancel`](crate::Cancel)'s `on_cancel`, `fd` and `wait` use instead of the extension's watcher thread.
//! Revision 2 (#1300) is the large `@byte` without a copy on the VM thread, which [`HeldBytes`](crate::HeldBytes)
//! and [`HostBytes`](crate::HostBytes) use.
use okkama_ext_abi::{okk_extras, OKK_OK};
use std::{ffi::c_void, ptr::NonNull, sync::atomic::{AtomicPtr, Ordering}};

static TABLE: AtomicPtr<okk_extras> = AtomicPtr::new(std::ptr::null_mut());
/// `size` and `revision`, the part of the table every revision has; entries start after it.
const HEADER: usize = 8;

/// The host's table, if it attached one that passes the checks.
fn table() -> Option<NonNull<okk_extras>> { NonNull::new(TABLE.load(Ordering::Acquire)) }

/// The revision of the extras the loading host implements (2 for Okkama 0.7.10), or
/// `None` when the host has none: an Okkama before 0.7.10. Ask in any callback, from any thread: a host attaches
/// before the first one. A revision higher than this SDK knows is fine; the SDK uses only the entries it knows.
pub fn revision() -> Option<u32> { table().map(|t| unsafe { t.as_ptr().cast::<u32>().add(1).read() }) }

/// The size in bytes of the host's extras table (the 8-byte header and one pointer per entry), or `None` when the
/// host has none.
pub fn size() -> Option<usize> { table().map(|t| unsafe { t.as_ptr().cast::<u32>().read() } as usize) }

/// An entry of the extras table: where it is and what it is. Each later revision's entries implement it, with the
/// offset the header gives them and their C function type.
///
/// # Safety
/// `OFFSET` is the entry's byte offset in `okk_extras` and `Fn` its function pointer type.
pub(crate) unsafe trait Entry { const OFFSET: usize; type Fn: Copy; }

/// The entry `E` if the host offers it (okkama_ext.h, rule 1): its table reaches past the entry and the pointer is
/// not null. `None` on a host without extras, on one whose table ends before `E` (an older revision), and on one
/// that leaves `E` null.
pub(crate) fn get<E: Entry>() -> Option<E::Fn> {
    const { assert!(size_of::<E::Fn>() == size_of::<*const c_void>()) };
    let entry = unsafe { entry(table()?, E::OFFSET) }?;
    Some(unsafe { std::mem::transmute_copy::<*mut c_void, E::Fn>(&entry.as_ptr()) })
}

/// The pointer at `offset` in `table`, if `size` covers it and it is not null. Entries are read one by one through
/// raw pointers, never through the table's Rust type, which an older host's smaller table does not fill.
///
/// # Safety
/// `table` addresses at least its own `size` bytes, as the host built it.
unsafe fn entry(table: NonNull<okk_extras>, offset: usize) -> Option<NonNull<c_void>> {
    const WIDTH: usize = size_of::<*const c_void>();
    let size = unsafe { table.as_ptr().cast::<u32>().read() } as usize;
    if offset < HEADER || !offset.is_multiple_of(WIDTH) || offset.checked_add(WIDTH)? > size {
        return None;
    }
    let at = table.as_ptr().cast::<u8>().wrapping_add(offset).cast::<*mut c_void>();
    NonNull::new(unsafe { at.read_unaligned() })
}

/// Whether `table` is one to keep: not null, aligned for its header, and at least that header (8 bytes). Not the size
/// of this SDK's `okk_extras`: an older host's table is smaller, and entries are read one by one.
///
/// # Safety
/// A non-null, aligned `table` addresses at least its header.
unsafe fn usable(table: *const okk_extras) -> bool {
    !table.is_null() && (table as usize).is_multiple_of(align_of::<u32>())
        && unsafe { table.cast::<u32>().read() } as usize >= HEADER
}

/// `okkama_extension_attach`'s body. It keeps the first usable table (the host attaches once) and always returns
/// `OKK_OK`: an extra is optional, so the SDK never refuses a host; a table that fails the checks is ignored, and
/// the extension stays on ABI 1.
///
/// # Safety
/// `table` is null or the host's table, as okkama_ext.h describes it.
pub(crate) unsafe fn attach(table: *const okk_extras) -> u32 {
    if unsafe { usable(table) } {
        let _ = TABLE.compare_exchange(std::ptr::null_mut(), table.cast_mut(), Ordering::AcqRel, Ordering::Acquire);
    }
    OKK_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" fn offered() {}
    type Probe = Option<unsafe extern "C" fn()>;
    const P: usize = size_of::<*const c_void>();
    /// The entries this SDK knows end here; the tests' own entries come after them.
    const KNOWN: usize = size_of::<okk_extras>();
    const SLOTS: usize = (KNOWN - HEADER) / P + 4;

    /// A table of a later revision than this SDK knows, as a newer host would build it: the header, this SDK's
    /// entries (null here), then four more. Read through a pointer to `okk_extras`, as the host hands it over; its
    /// `size` says how much is the host's.
    #[repr(C)]
    struct Later { size: u32, revision: u32, entries: [Probe; SLOTS] }
    impl Later {
        /// After the known entries: First offered, Second known but null, Third and Fourth offered.
        fn new(size: usize) -> Self {
            let mut entries = [None; SLOTS];
            let first = (KNOWN - HEADER) / P;
            entries[first] = Some(offered as unsafe extern "C" fn());
            entries[first + 2] = Some(offered);
            entries[first + 3] = Some(offered);
            Self { size: size as u32, revision: 99, entries }
        }
        fn table(&self) -> NonNull<okk_extras> { NonNull::from(self).cast() }
    }
    // Entries after this SDK's, for the tests only.
    struct First; struct Second; struct Third; struct Fourth; struct Fifth;
    unsafe impl Entry for First { const OFFSET: usize = KNOWN; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Second { const OFFSET: usize = KNOWN + P; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Third { const OFFSET: usize = KNOWN + 2 * P; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Fourth { const OFFSET: usize = KNOWN + 3 * P; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Fifth { const OFFSET: usize = KNOWN + 4 * P; type Fn = unsafe extern "C" fn(); }

    fn at(table: &Later, offset: usize) -> Option<usize> {
        unsafe { entry(table.table(), offset) }.map(|p| p.as_ptr() as usize)
    }

    #[test]
    fn a_table_needs_its_header() {
        let check = |size| { let t = Later::new(size); unsafe { usable(t.table().as_ptr()) } };
        assert!(check(8) && check(4096));
        assert!(!check(7) && !check(0), "shorter than the header");
        assert!(unsafe { !usable(std::ptr::null()) });
        let bytes = [0u64; 3];
        assert!(unsafe { !usable(bytes.as_ptr().cast::<u8>().wrapping_add(1).cast()) }, "misaligned");
    }

    /// Rule 1 in both directions: an extension that knows more entries than the host's table holds finds the
    /// missing ones absent (nothing past `size` is read, even when memory is there), and a table longer than the
    /// extension knows serves the entries it does know.
    #[test]
    fn an_entry_is_present_only_inside_the_hosts_size_and_not_null() {
        let offered = offered as unsafe extern "C" fn() as usize;
        let full = Later::new(KNOWN + 4 * P);
        assert_eq!(at(&full, First::OFFSET), Some(offered));
        assert_eq!(at(&full, Second::OFFSET), None, "known but not offered");
        assert_eq!((at(&full, Third::OFFSET), at(&full, Fourth::OFFSET)), (Some(offered), Some(offered)));
        assert_eq!(at(&full, Fifth::OFFSET), None, "past the table");
        for odd in [0, 4, 9, usize::MAX - 3] { assert_eq!(at(&full, odd), None, "offset {odd}"); }
        // Older hosts: the same memory, a smaller size.
        assert_eq!(at(&Later::new(8), First::OFFSET), None, "revision 0");
        let middle = Later::new(KNOWN + P);
        assert_eq!((at(&middle, First::OFFSET), at(&middle, Third::OFFSET)), (Some(offered), None));
        assert_eq!(at(&Later::new(KNOWN + P - 1), First::OFFSET), None, "a size that ends inside the entry");
    }

    /// The typed accessor over the table a host attached. The only test in this binary that attaches: the table
    /// is the process's. This SDK's entries are null in it, so the other tests keep to their ABI 1 paths.
    #[test]
    fn get_answers_by_the_attached_table() {
        assert_eq!((revision(), get::<First>().is_some()), (None, false), "no host table yet: not offered");
        static TABLE_OF_A_LATER_HOST: std::sync::OnceLock<Later> = std::sync::OnceLock::new();
        let table = TABLE_OF_A_LATER_HOST.get_or_init(|| Later::new(KNOWN + 2 * P));
        assert_eq!(unsafe { attach(table.table().as_ptr()) }, OKK_OK);
        assert_eq!((revision(), size()), (Some(99), Some(KNOWN + 2 * P)));
        // The entry the table offers, read through the accessor. Compared with the table's own word, not with
        // `offered as usize`: Rust does not promise one address per function (on Linux the two differ).
        assert_eq!(get::<First>().map(|f| f as usize), at(table, First::OFFSET));
        assert!(get::<Second>().is_none() && get::<Third>().is_none() && get::<Fourth>().is_none());
    }
}
