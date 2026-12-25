//! #1703: an array used as a queue, `queue.drop(1) + [x]`, stays in its buffer until the buffer is full.
use super::*;
use crate::heap::{BUFFER, SHARED};
use crate::ops::{concat_arrays, slice_array};

fn runtime() -> Box<Runtime> {
    let program = okkama_sparrow::assemble(
        "sparrow 22\nmodule \"queue\" \"1.0.0\"\ntype t0 int\nfunction f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
    )
    .unwrap();
    Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap())
}

fn number(n: usize) -> Word {
    word::small(n as i64).unwrap()
}

/// The storage of a version that lives in a buffer.
fn storage(runtime: &Runtime, array: Word, bytes: bool) -> Option<Word> {
    let heap = &runtime.heap;
    if heap.header_of(array) & SHARED == 0 {
        return None;
    }
    let storage = if bytes { heap.bytes_shared(array).0 } else { heap.shared(array).0 };
    (heap.header_of(storage) & BUFFER != 0).then_some(storage)
}

/// Runs `steps` of one in and one out over a queue of `length`, checks the items and answers how many steps moved
/// the queue to other storage.
fn moves(length: usize, steps: usize, bytes: bool) -> usize {
    let mut runtime = runtime();
    let repr = if bytes { Repr::Raw } else { Repr::Int };
    let one = |runtime: &mut Runtime, n: usize| {
        if bytes { runtime.heap.allocate_bytes(&[(n % 251) as u8]) } else { runtime.heap.allocate_array(Repr::Int, &[number(n)]) }
    };
    let mut queue = one(&mut runtime, 0);
    for n in 1..length {
        let next = one(&mut runtime, n);
        queue = concat_arrays(&mut runtime, repr, bytes, &[queue, next]);
    }
    let (mut moved, mut last) = (0, storage(&runtime, queue, bytes));
    for step in 0..steps {
        let rest = slice_array(&mut runtime, queue, number(1), number(length)).unwrap();
        let next = one(&mut runtime, length + step);
        queue = concat_arrays(&mut runtime, repr, bytes, &[rest, next]);
        let now = storage(&runtime, queue, bytes);
        moved += usize::from(now.is_none() || now != last);
        last = now;
        if step % 512 == 0 {
            runtime.heap.collect(|visit| visit(queue, Repr::Ref));
        }
    }
    if bytes {
        let expected: Vec<u8> = (steps..steps + length).map(|n| (n % 251) as u8).collect();
        assert_eq!(runtime.heap.bytes(queue), &expected[..]);
    } else {
        let expected: Vec<Word> = (steps..steps + length).map(number).collect();
        assert_eq!(&runtime.heap.elements(queue)[..], &expected[..]);
    }
    moved
}

#[test]
fn a_queue_moves_once_in_as_many_steps_as_it_has_items() {
    let steps = if cfg!(miri) { 1200 } else { 20_000 };
    for bytes in [false, true] {
        // Short arrays and bytes are copied: that costs less than a buffer.
        let lengths: &[usize] = if bytes { &[258, 300, 511, 513] } else { &[34, 130, 255, 256, 257, 511] };
        for &length in lengths {
            let moved = moves(length, steps, bytes);
            assert!(moved <= 2 * steps / length + 2, "{moved} moves of {length} items in {steps} steps, bytes: {bytes}");
        }
    }
}
