//! Allocation accounting and memory scope shared with Sparrow.
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::sync::atomic::{AtomicIsize, AtomicUsize, Ordering};

/// What a memory budget measures (#269).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MemoryScope {
    /// What the process allocator holds, through the embedder's probe:
    /// every thread's memory counts. The CLIs run one runtime per process.
    #[default]
    Process,
    /// This runtime's own memory, so that runtimes in one process keep
    /// budgets of their own. Sparrow measures its heap. Memory a runtime
    /// cannot see, such as native libraries' and other threads', does not count.
    Runtime,
}

/// Net bytes allocated through [`Counted`], by every thread and by this one.
static NET: AtomicIsize = AtomicIsize::new(0);

thread_local! {
    static THREAD_NET: Cell<isize> = const { Cell::new(0) };
}

/// Net bytes past which [`Counted`] aborts the process ([`cap_counted_bytes`]); none by default.
static CAP: AtomicUsize = AtomicUsize::new(usize::MAX);

/// #1233: abort the process once [`Counted`] holds more than `bytes` net — for test binaries whose programs a
/// regression could let grow without bound, so that they fail instead of exhausting the machine.
pub fn cap_counted_bytes(bytes: usize) {
    CAP.store(bytes, Ordering::Relaxed);
}

/// A counting global allocator for embedders without a probe of their own
/// (and tests): [`counted_bytes`] is its process probe and
/// [`thread_counted_bytes`] measures allocations on this thread.
/// It costs an atomic and a thread-local add per call, so the CLIs
/// use their allocator's statistics instead.
#[derive(Debug)]
pub struct Counted<A>(pub A);

#[inline]
fn count(bytes: isize) {
    let now = NET.fetch_add(bytes, Ordering::Relaxed).saturating_add(bytes);
    if bytes > 0 && now > 0 && now as usize > CAP.load(Ordering::Relaxed) {
        std::process::abort();
    }
    // A thread being torn down has no counter left to keep.
    let _ = THREAD_NET.try_with(|net| net.set(net.get() + bytes));
}

// SAFETY: every call forwards to the wrapped allocator unchanged.
#[allow(unsafe_code)]
unsafe impl<A: GlobalAlloc> GlobalAlloc for Counted<A> {
    #[inline]
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { self.0.alloc(layout) };
        // Only memory actually handed out counts (#986).
        if !pointer.is_null() {
            count(layout.size() as isize);
        }
        pointer
    }

    #[inline]
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { self.0.alloc_zeroed(layout) };
        if !pointer.is_null() {
            count(layout.size() as isize);
        }
        pointer
    }

    #[inline]
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        count(-(layout.size() as isize));
        unsafe { self.0.dealloc(pointer, layout) }
    }

    #[inline]
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let moved = unsafe { self.0.realloc(pointer, layout, size) };
        // A failed realloc leaves the old block in place: nothing changed.
        if !moved.is_null() {
            count(size as isize - layout.size() as isize);
        }
        moved
    }
}

/// The process probe of [`Counted`].
pub fn counted_bytes() -> usize {
    NET.load(Ordering::Relaxed).max(0) as usize
}

/// Net bytes this thread has allocated through [`Counted`]; a thread that
/// frees what another allocated can go below zero, read as 0.
pub fn thread_counted_bytes() -> usize {
    THREAD_NET.with(Cell::get).max(0) as usize
}
