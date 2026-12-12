// SPDX-License-Identifier: MIT OR Apache-2.0
//! What a newer host offers beyond ABI 1 (#1321).
//!
//! A host that has extras (Okkama 0.7.10 and later) hands its table to the extension's `okkama_extension_attach`
//! export, which [`extension!`](crate::extension) generates, once, before any other callback of the library; an
//! older host never does. [`revision`] tells which: `None` on an older host. Every extra is optional, and the SDK
//! keeps its ABI-1 path for each one a host does not offer. Revision 0, the first, has no entries yet: #1289 and
//! #1300 add the first ones, each with an accessor that answers "not offered" on a host without it.
use okkama_ext_abi::{okk_extras, OKK_OK};
use std::{ffi::c_void, ptr::NonNull, sync::atomic::{AtomicPtr, Ordering}};

static TABLE: AtomicPtr<okk_extras> = AtomicPtr::new(std::ptr::null_mut());

/// The host's table, if it attached one that passes the checks.
fn table() -> Option<NonNull<okk_extras>> { NonNull::new(TABLE.load(Ordering::Acquire)) }

/// The revision of the extras the loading host implements (0 for Okkama 0.7.10, which has no entries yet), or
/// `None` when the host has none: an Okkama before 0.7.10. Ask in any callback, from any thread: a host attaches
/// before the first one. A revision higher than this SDK knows is fine; the SDK uses only the entries it knows.
pub fn revision() -> Option<u32> { table().map(|t| unsafe { (*t.as_ptr()).revision }) }

/// The size in bytes of the host's extras table (the 8-byte header and one pointer per entry), or `None` when the
/// host has none.
pub fn size() -> Option<usize> { table().map(|t| unsafe { (*t.as_ptr()).size } as usize) }

/// An entry of the extras table: where it is and what it is. Each later revision's entries implement it, with the
/// offset the header gives them and their C function type.
///
/// # Safety
/// `OFFSET` is the entry's byte offset in `okk_extras` and `Fn` its function pointer type.
#[cfg_attr(not(test), allow(dead_code))] // Revision 0 has no entries; #1289 and #1300 add the first ones.
pub(crate) unsafe trait Entry { const OFFSET: usize; type Fn: Copy; }

/// The entry `E` if the host offers it (okkama_ext.h, rule 1): its table reaches past the entry and the pointer is
/// not null. `None` on a host without extras, on one whose table ends before `E` (an older revision), and on one
/// that leaves `E` null.
#[cfg_attr(not(test), allow(dead_code))]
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
#[cfg_attr(not(test), allow(dead_code))]
unsafe fn entry(table: NonNull<okk_extras>, offset: usize) -> Option<NonNull<c_void>> {
    const WIDTH: usize = size_of::<*const c_void>();
    let size = unsafe { (*table.as_ptr()).size } as usize;
    if offset < size_of::<okk_extras>() || !offset.is_multiple_of(WIDTH) || offset.checked_add(WIDTH)? > size {
        return None;
    }
    let at = table.as_ptr().cast::<u8>().wrapping_add(offset).cast::<*mut c_void>();
    NonNull::new(unsafe { at.read_unaligned() })
}

/// Whether `table` is one to keep: not null, aligned, and at least its 8-byte header.
///
/// # Safety
/// A non-null, aligned `table` addresses at least its header.
unsafe fn usable(table: *const okk_extras) -> bool {
    !table.is_null() && table.is_aligned() && unsafe { (*table).size } as usize >= size_of::<okk_extras>()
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

    /// A later revision's table, as a newer host would build it: the header, then three entries, the second null
    /// (an entry the host knows but does not offer).
    #[repr(C)]
    struct Later { header: okk_extras, first: Probe, second: Probe, third: Probe }
    // Entries of revisions this SDK does not have, for the tests only.
    struct First; struct Second; struct Third; struct Fourth;
    unsafe impl Entry for First { const OFFSET: usize = 8; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Second { const OFFSET: usize = 8 + P; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Third { const OFFSET: usize = 8 + 2 * P; type Fn = unsafe extern "C" fn(); }
    unsafe impl Entry for Fourth { const OFFSET: usize = 8 + 3 * P; type Fn = unsafe extern "C" fn(); }

    fn later(size: usize) -> Later {
        Later { header: okk_extras { size: size as u32, revision: 3 }, first: Some(offered), second: None, third: Some(offered) }
    }
    fn at(table: &Later, offset: usize) -> Option<usize> {
        unsafe { entry(NonNull::from(&table.header), offset) }.map(|p| p.as_ptr() as usize)
    }

    #[test]
    fn a_table_needs_its_header() {
        let check = |size| unsafe { usable(&okk_extras { size, revision: 0 }) };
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
        let full = later(size_of::<Later>());
        assert_eq!(at(&full, First::OFFSET), Some(offered));
        assert_eq!(at(&full, Second::OFFSET), None, "known but not offered");
        assert_eq!(at(&full, Third::OFFSET), Some(offered));
        assert_eq!(at(&full, Fourth::OFFSET), None, "past the table");
        for odd in [0, 4, 9, usize::MAX - 3] { assert_eq!(at(&full, odd), None, "offset {odd}"); }
        // Older hosts: the same memory, a smaller size.
        assert_eq!((at(&later(8), First::OFFSET), at(&later(8), Third::OFFSET)), (None, None), "revision 0");
        let middle = later(8 + P);
        assert_eq!((at(&middle, First::OFFSET), at(&middle, Third::OFFSET)), (Some(offered), None));
        assert_eq!(at(&later(8 + P - 1), First::OFFSET), None, "a size that ends inside the entry");
    }

    /// The typed accessor over the table a host attached. The only test in this binary that attaches: the table
    /// is the process's.
    #[test]
    fn get_answers_by_the_attached_table() {
        assert_eq!((revision(), get::<First>().is_some()), (None, false), "no host table yet: not offered");
        static TABLE_OF_A_LATER_HOST: Later = Later {
            header: okk_extras { size: (8 + 2 * P) as u32, revision: 2 }, first: Some(offered), second: None, third: Some(offered),
        };
        assert_eq!(unsafe { attach(&TABLE_OF_A_LATER_HOST.header) }, OKK_OK);
        assert_eq!((revision(), size()), (Some(2), Some(8 + 2 * P)));
        assert_eq!(get::<First>().map(|f| f as usize), Some(offered as unsafe extern "C" fn() as usize));
        assert!(get::<Second>().is_none() && get::<Third>().is_none() && get::<Fourth>().is_none());
    }
}
