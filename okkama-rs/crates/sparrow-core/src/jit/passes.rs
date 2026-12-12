//! #1404 (Part B): Cranelift's own passes in retired instructions, for the attribution of codegen. Under
//! `OKKAMA_DEV=jit` a compiling thread installs this profiler in Cranelift's timing hooks: each pass's own count
//! (its children excluded) is added to the devtrace counter `codegen pass: <description>`. The counter is the
//! process's, so the split is exact only with `SPARROW_CORE_COMPILE_THREADS=0`; every read adds a system call, so
//! the shares are the evidence, not the sums.

use cranelift_codegen::timing::{Pass, Profiler};
use std::any::Any;
use std::cell::{Cell, RefCell};

thread_local! {
    /// The passes running on this thread: the pass, its first count and the counts of its finished children.
    static RUNNING: RefCell<Vec<PassCount>> = const { RefCell::new(Vec::new()) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

struct PassCount {
    pass: Pass,
    start: Option<u64>,
    children: Option<u64>,
}

struct Counting;

/// The end of a pass, when dropped (Cranelift drops them in LIFO order).
struct Running;

impl Profiler for Counting {
    fn start_pass(&self, pass: Pass) -> Box<dyn Any> {
        let start = okkama_devtrace::instructions::retired();
        RUNNING.with(|running| running.borrow_mut().push(PassCount { pass, start, children: Some(0) }));
        Box::new(Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let end = okkama_devtrace::instructions::retired();
        RUNNING.with(|running| {
            let mut running = running.borrow_mut();
            let Some(PassCount { pass, start, children }) = running.pop() else { return };
            let total = interval(start, end, Some(0));
            if let Some(parent) = running.last_mut() {
                parent.children = parent.children.zip(total).and_then(|(children, total)| children.checked_add(total));
            }
            let phase = format!("codegen pass: {}", pass.description());
            if let Some(count) = interval(start, end, children) {
                okkama_devtrace::count("jit", &phase, count);
            } else {
                okkama_devtrace::event("jit", "instruction counter unavailable", &[
                    ("phase", phase), ("instructions", "no counter".into()),
                ]);
            }
        });
    }
}

/// Count this thread's passes from now on, once, when the `jit` trace is on.
pub(super) fn install() {
    static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("jit");
    if GATE.on() && !INSTALLED.with(Cell::get) {
        INSTALLED.with(|installed| installed.set(true));
        drop(cranelift_codegen::timing::set_thread_profiler(Box::new(Counting)));
    }
}

/// Exclusive instructions, only when both reads and every child's count are available.
fn interval(start: Option<u64>, end: Option<u64>, children: Option<u64>) -> Option<u64> {
    end?.checked_sub(start?)?.checked_sub(children?)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_missing_counter_is_not_zero_work() {
        assert_eq!(super::interval(Some(10), Some(30), Some(5)), Some(15));
        assert_eq!(super::interval(Some(10), Some(10), Some(0)), Some(0));
        assert_eq!(super::interval(None, Some(30), Some(0)), None);
        assert_eq!(super::interval(Some(10), None, Some(0)), None);
        assert_eq!(super::interval(Some(10), Some(30), None), None);
        assert_eq!(super::interval(Some(30), Some(10), Some(0)), None);
        assert_eq!(super::interval(Some(10), Some(30), Some(21)), None);
    }
}
