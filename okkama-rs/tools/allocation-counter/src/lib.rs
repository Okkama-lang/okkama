//! Diagnostic Rust allocation requests, delegated unchanged to MiMalloc.
//! Excludes C allocations and allocator internals. Bytes are requested traffic,
//! not resident memory. Reallocation records the entire new requested size.
use std::alloc::{GlobalAlloc, Layout};
use std::cell::Cell;
use std::marker::PhantomData;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static ALLOCS: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);
static REALLOCS: AtomicU64 = AtomicU64::new(0);
static REALLOC_BYTES: AtomicU64 = AtomicU64::new(0);
static FREES: AtomicU64 = AtomicU64::new(0);

// Exclusive categories: rest, Region methods outside collect, collect.
static SCOPES: [[AtomicU64; 5]; 3] = [const { [const { AtomicU64::new(0) }; 5] }; 3];
thread_local! { static SCOPE: Cell<usize> = const { Cell::new(0) }; }

#[derive(Debug)]
pub struct Scope { previous: usize, _thread: PhantomData<Rc<()>> }

/// Synchronous scopes only: never hold across a coroutine yield/await.
pub fn enter(scope: usize) -> Scope {
    assert!(scope < 3);
    Scope { previous: SCOPE.with(|value| value.replace(scope)), _thread: PhantomData }
}

impl Drop for Scope {
    fn drop(&mut self) { SCOPE.with(|value| value.set(self.previous)); }
}

fn record(column: usize, amount: u64) {
    let scope = SCOPE.try_with(Cell::get).unwrap_or(0);
    SCOPES[scope][column].fetch_add(amount, Relaxed);
    let stage = STAGE.try_with(|s| s.get().0).unwrap_or(0);
    STAGES[stage][column].fetch_add(amount, Relaxed);
}

#[derive(Debug)]
pub struct Counting;
// SAFETY: every operation forwards its pointer and layout unchanged to the same
// underlying allocator. Counter updates do not allocate, unwind or dereference.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size() as u64, Relaxed);
        record(0, 1); record(1, layout.size() as u64);
        unsafe { mimalloc::MiMalloc.alloc(layout) }
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        ALLOCS.fetch_add(1, Relaxed);
        BYTES.fetch_add(layout.size() as u64, Relaxed);
        record(0, 1); record(1, layout.size() as u64);
        unsafe { mimalloc::MiMalloc.alloc_zeroed(layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        REALLOCS.fetch_add(1, Relaxed);
        REALLOC_BYTES.fetch_add(size as u64, Relaxed);
        record(2, 1); record(3, size as u64);
        unsafe { mimalloc::MiMalloc.realloc(ptr, layout, size) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        FREES.fetch_add(1, Relaxed);
        record(4, 1);
        unsafe { mimalloc::MiMalloc.dealloc(ptr, layout) }
    }
}

#[derive(Debug)]
pub struct Report;
impl Drop for Report {
    fn drop(&mut self) {
        let counts = [ALLOCS.load(Relaxed), BYTES.load(Relaxed), REALLOCS.load(Relaxed),
                      REALLOC_BYTES.load(Relaxed), FREES.load(Relaxed)];
        let scopes: [[u64; 5]; 3] = std::array::from_fn(|row|
            std::array::from_fn(|col| SCOPES[row][col].load(Relaxed)));
        let stages: [[u64; 7]; 15] = std::array::from_fn(|row|
            std::array::from_fn(|col| STAGES[row][col].load(Relaxed)));
        eprintln!("allocation_stats {counts:?}");
        eprintln!("allocation_scopes {scopes:?}");
        eprintln!("sqlite_stages {stages:?}");
        if !instructions_available() {
            eprintln!("sqlite_instructions unavailable on this machine (column 5 of sqlite_stages is 0)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_scope_is_exclusive_and_restored_on_unwind() {
        assert_eq!(SCOPE.with(Cell::get), 0);
        let region = enter(1);
        let _ = std::panic::catch_unwind(|| {
            let _collect = enter(2);
            assert_eq!(SCOPE.with(Cell::get), 2);
            panic!("exercise scope cleanup");
        });
        assert_eq!(SCOPE.with(Cell::get), 1);
        drop(region);
        assert_eq!(SCOPE.with(Cell::get), 0);
    }

    #[test]
    fn preserves_alignment_zeroing_and_reallocation_contents() {
        unsafe {
            let layout = Layout::from_size_align(128, 64).unwrap();
            let ptr = Counting.alloc_zeroed(layout);
            assert!(!ptr.is_null());
            assert_eq!(ptr as usize % 64, 0);
            assert!(std::slice::from_raw_parts(ptr, 128).iter().all(|b| *b == 0));
            ptr.write_bytes(0x5a, 128);
            let grown = Counting.realloc(ptr, layout, 4096);
            assert!(!grown.is_null());
            assert_eq!(grown as usize % 64, 0);
            assert!(std::slice::from_raw_parts(grown, 128).iter().all(|b| *b == 0x5a));
            Counting.dealloc(grown, Layout::from_size_align(4096, 64).unwrap());
            let plain = Counting.alloc(layout);
            assert!(!plain.is_null());
            assert_eq!(plain as usize % 64, 0);
            Counting.dealloc(plain, layout);
        }
    }
}

// Separate from GC/region scopes: SQLite stages are exclusive on each thread.
static STAGES: [[AtomicU64; 7]; 15] = [const { [const { AtomicU64::new(0) }; 7] }; 15];
thread_local! { static STAGE: Cell<(usize, u64)> = const { Cell::new((0, 0)) }; }

#[derive(Debug)]
pub struct Stage { previous: Option<usize>, _thread: PhantomData<Rc<()>> }

/// Diagnostic synchronous scope. Never keep this guard across an await.
/// macOS instructions use XNU THSC_CPI, not a time-based estimate. This private
/// interface is linked only into the opt-in diagnostic allocator build.
pub fn stage(index: usize) -> Stage {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = *ON.get_or_init(|| okkama_devtrace::env_switch::enabled("OKKAMA_SQLITE_AUDIT"));
    if !on { return Stage { previous: None, _thread: PhantomData }; }
    stage_active(index)
}

fn stage_active(index: usize) -> Stage {
    assert!((1..15).contains(&index));
    let now = instructions();
    let previous = STAGE.with(|s| {
        let (previous, start) = s.replace((index, now));
        if previous != 0 { STAGES[previous][5].fetch_add(now.saturating_sub(start), Relaxed); }
        previous
    });
    STAGES[index][6].fetch_add(1, Relaxed);
    Stage { previous: Some(previous), _thread: PhantomData }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(previous) = self.previous {
            let now = instructions();
            STAGE.with(|s| {
                let (index, start) = s.replace((previous, now));
                STAGES[index][5].fetch_add(now.saturating_sub(start), Relaxed);
            });
        }
    }
}

/// The thread's retired instructions, or `None` where the OS does not give them: other systems, and macOS
/// machines without the private counter (CI's virtual machines refuse `thread_selfcounts`).
#[cfg(target_os = "macos")]
fn counted_instructions() -> Option<u64> {
    unsafe extern "C" { fn thread_selfcounts(kind: u32, data: *mut u64, size: usize) -> i32; }
    let mut counts = [0u64; 2];
    // SAFETY: THSC_CPI writes exactly two aligned u64s into this live buffer.
    (unsafe { thread_selfcounts(1, counts.as_mut_ptr(), std::mem::size_of_val(&counts)) } == 0).then_some(counts[0])
}

#[cfg(not(target_os = "macos"))]
fn counted_instructions() -> Option<u64> { None }

/// Whether the stages' instruction column means anything on this machine; where it does not, it stays 0.
pub fn instructions_available() -> bool {
    counted_instructions().is_some()
}

fn instructions() -> u64 {
    counted_instructions().unwrap_or(0)
}

#[cfg(test)]
mod stage_tests {
    use super::*;
    #[test]
    fn synchronous_stages_restore_the_parent_after_unwind() {
        assert_eq!(STAGE.with(|s| s.get().0), 0);
        let parent = stage_active(1);
        let _ = std::panic::catch_unwind(|| {
            let _child = stage_active(2);
            assert_eq!(STAGE.with(|s| s.get().0), 2);
            panic!("stage cleanup");
        });
        assert_eq!(STAGE.with(|s| s.get().0), 1);
        drop(parent);
        assert_eq!(STAGE.with(|s| s.get().0), 0);
        #[cfg(target_os = "macos")]
        assert!(!instructions_available() || STAGES[1][5].load(Relaxed) > 0);
    }
}
