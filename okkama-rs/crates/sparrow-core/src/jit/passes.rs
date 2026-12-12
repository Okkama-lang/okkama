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
    static RUNNING: RefCell<Vec<(Pass, u64, u64)>> = const { RefCell::new(Vec::new()) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

struct Counting;

/// The end of a pass, when dropped (Cranelift drops them in LIFO order).
struct Running;

impl Profiler for Counting {
    fn start_pass(&self, pass: Pass) -> Box<dyn Any> {
        let start = okkama_devtrace::instructions::retired().unwrap_or(0);
        RUNNING.with(|running| running.borrow_mut().push((pass, start, 0)));
        Box::new(Running)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let end = okkama_devtrace::instructions::retired().unwrap_or(0);
        RUNNING.with(|running| {
            let mut running = running.borrow_mut();
            let Some((pass, start, children)) = running.pop() else { return };
            let total = end.saturating_sub(start);
            if let Some(parent) = running.last_mut() {
                parent.2 += total;
            }
            okkama_devtrace::count("jit", &format!("codegen pass: {}", pass.description()), total.saturating_sub(children));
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
