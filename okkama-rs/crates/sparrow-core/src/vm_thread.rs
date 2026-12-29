//! The VM thread and its machine stack (R2, #1664): the largest the system grants, from `STACK_BYTES` down.
//!
//! The stack is a reservation, but not a free one everywhere: Linux's heuristic overcommit refuses a private writable
//! mapping larger than RAM and swap together, strict overcommit and an address space limit refuse more. A run takes
//! its depth limits from `stack_bytes`, the size its thread has, so deep recursion ends in "Stack overflow" on a
//! smaller stack too.

use std::cell::Cell;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{Builder, JoinHandle};

use crate::{Error, STACK_BYTES};

/// The smallest stack worth starting with: well above `STACK_HEADROOM`.
const FLOOR: u64 = 16 << 20;

thread_local! {
    static STACK: Cell<u64> = const { Cell::new(STACK_BYTES) };
}

/// The bytes of machine stack a run on this thread may count on: what `spawn` obtained; on a thread it did not
/// start, `STACK_BYTES`, which the embedding answers for.
pub fn stack_bytes() -> u64 {
    STACK.get()
}

/// Start `body` on a thread with the VM's stack.
pub fn spawn<T: Send + 'static>(name: &str, body: impl FnOnce() -> T + Send + 'static) -> Result<JoinHandle<T>, Error> {
    spawn_with(body, |bytes, body| Builder::new().name(name.into()).stack_size(bytes as usize).spawn(body))
}

type Body<T> = Box<dyn FnOnce() -> T + Send>;

/// `spawn` over `start`, which starts a thread with a stack of so many bytes or refuses.
fn spawn_with<T: Send + 'static>(
    body: impl FnOnce() -> T + Send + 'static,
    mut start: impl FnMut(u64, Body<T>) -> io::Result<JoinHandle<T>>,
) -> Result<JoinHandle<T>, Error> {
    // A refused start drops its closure: the body waits here for the one that runs.
    let body = Arc::new(Mutex::new(Some(body)));
    let mut bytes = STACK_BYTES;
    loop {
        let body = body.clone();
        let run = move || {
            STACK.set(bytes);
            let body = body.lock().unwrap_or_else(PoisonError::into_inner).take();
            body.expect("one thread starts")()
        };
        match start(bytes, Box::new(run)) {
            Ok(thread) => return Ok(thread),
            Err(_) if bytes / 2 >= FLOOR => bytes /= 2,
            Err(error) => {
                return Err(Error(format!(
                    "cannot start the VM thread, even with a stack of {} MiB: {error} (out of memory, or a limit on memory or threads)",
                    bytes >> 20
                )));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A system that grants stacks up to `most` bytes, and the sizes it was asked for.
    fn granting<T: Send + 'static>(most: u64, asked: &mut Vec<u64>) -> impl FnMut(u64, Body<T>) -> io::Result<JoinHandle<T>> {
        move |bytes, body| {
            asked.push(bytes);
            if bytes > most {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            Builder::new().stack_size(bytes as usize).spawn(body)
        }
    }

    #[test]
    fn a_granted_stack_is_the_whole_one() {
        let mut asked = Vec::new();
        let thread = spawn_with(stack_bytes, granting(STACK_BYTES, &mut asked)).unwrap();
        assert_eq!(thread.join().unwrap(), STACK_BYTES);
        assert_eq!(asked, [STACK_BYTES]);
    }

    #[test]
    fn a_refused_stack_is_halved_until_granted_and_the_run_knows_its_size() {
        let mut asked = Vec::new();
        let thread = spawn_with(stack_bytes, granting(STACK_BYTES / 4 + 1, &mut asked)).unwrap();
        assert_eq!(thread.join().unwrap(), STACK_BYTES / 4);
        assert_eq!(asked, [STACK_BYTES, STACK_BYTES / 2, STACK_BYTES / 4]);
    }

    #[test]
    fn a_system_that_refuses_the_floor_gets_a_message_about_memory() {
        let mut asked = Vec::new();
        let error = spawn_with(|| (), granting(0, &mut asked)).unwrap_err();
        assert_eq!(asked.last(), Some(&FLOOR));
        assert!(error.0.starts_with("cannot start the VM thread, even with a stack of 16 MiB: "), "{error}");
        assert!(error.0.contains("out of memory"), "{error}");
    }

    /// Endless recursion on the smallest stack is a failure of the program, on every engine, not a crash of the
    /// process: the depth limit is the thread's, not `STACK_BYTES`.
    #[test]
    fn endless_recursion_on_a_small_stack_is_a_stack_overflow() {
        let run = || {
            let program = okkama_sparrow::assemble(
                "sparrow 22\nmodule \"deep\" \"1.0.0\"\ntype t0 int\n\
                 function f0 \"deep\" {\nregisters [t0]\nparams []\nresult t0\n0: call r0, f0, []\n1: ret r0\n}\n",
            )
            .unwrap();
            let mut runtime = Box::new(crate::runtime::Runtime::new(crate::program::Loaded::new(program)).unwrap());
            runtime.run_function(0, stack_bytes()).unwrap_err().0
        };
        let error = spawn_with(run, granting(FLOOR, &mut Vec::new())).unwrap().join().unwrap();
        assert!(error.contains("Stack overflow"), "{error}");
    }
}
