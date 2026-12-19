//! `SPARROW_CORE_STACK_SHIFT` (#1549): run the program that many bytes deeper in the VM thread's stack.
//!
//! A thread's stack starts on a page, so where a runtime function's locals fall within a page depends only on the
//! frames above them and is the same in every run. A local that crosses a page boundary and is read right after its
//! store can cost 20% of a loop. `bench/micro` runs a cell under several shifts, as it does with
//! `SPARROW_CORE_CODE_SHIFT` (#933) for machine code. A diagnostic: unset, no frame is added.

use std::hint::black_box;
use std::mem::MaybeUninit;

/// The largest shift: past one page the offsets repeat.
pub(crate) const MAX_SHIFT: usize = 4095;
/// The stack pointer's alignment on every supported target; a shift is rounded down to it.
const STEP: usize = 16;

/// The shift asked for, or the message of a malformed one.
pub(crate) fn requested() -> Result<Option<usize>, String> {
    crate::env_switch::bytes("SPARROW_CORE_STACK_SHIFT", MAX_SHIFT)
}

/// Run `body` with `shift` more bytes of stack above it, give or take the few registers a compiler saves in a larger
/// frame. Every shift takes the same two frames, so a shift of 0 is the base of the others.
pub(crate) fn run<T>(shift: usize, body: impl FnOnce() -> T) -> T {
    let mut body = Some(body);
    let mut result = None;
    let units = shift.min(MAX_SHIFT) / STEP;
    padded(units / 16, true, &mut || {
        padded(units % 16, false, &mut || result = body.take().map(|body| body()));
    });
    result.expect("both frames run their body once")
}

/// `count` (0 to 15) rows of 256 bytes, or steps of 16.
fn padded(count: usize, rows: bool, body: &mut dyn FnMut()) {
    macro_rules! frames {
        ($($n:literal)*) => {
            match (rows, count) {
                $((true, $n) => frame::<{ $n * 16 * STEP }>(body),
                  (false, $n) => frame::<{ $n * STEP }>(body),)*
                _ => unreachable!("a count of 0 to 15"),
            }
        };
    }
    frames!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15)
}

#[inline(never)]
fn frame<const N: usize>(body: &mut dyn FnMut()) {
    let pad = [MaybeUninit::<u8>::uninit(); N];
    black_box(&pad);
    body();
    black_box(&pad);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The address of a local of the body, under `shift`.
    fn depth(shift: usize) -> usize {
        run(shift, || {
            let local = 0u64;
            std::ptr::from_ref(black_box(&local)) as usize
        })
    }

    #[test]
    fn a_shift_moves_the_stack_by_about_its_bytes() {
        let top = depth(0);
        for shift in [16, 32, 240, 256, 272, 1360, 2720, 4080, MAX_SHIFT] {
            let moved = top - depth(shift);
            assert!(moved.abs_diff(shift) <= 64 && moved.is_multiple_of(STEP), "{shift}: {moved}");
        }
    }

    #[test]
    fn the_result_and_a_panic_pass_through() {
        assert_eq!(run(1360, || 7), 7);
        assert!(std::panic::catch_unwind(|| run(1360, || panic!("through"))).is_err());
    }
}
