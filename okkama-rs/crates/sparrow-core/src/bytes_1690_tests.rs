//! #1690: byte arrays share their bytes: a chain of `+` writes into a byte buffer, a long slice is a view.
use super::*;
use crate::heap::{SHARED, SLICE_MIN, TEXT_CHAIN_MIN};
use crate::ops::{concat_arrays, slice_array};

fn runtime() -> Box<Runtime> {
    let program = okkama_sparrow::assemble(
        "sparrow 22\nmodule \"bytes\" \"1.0.0\"\ntype t0 int\nfunction f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
    )
    .unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    runtime.heap.set_stress(true);
    runtime
}

fn pattern(from: usize, count: usize) -> Vec<u8> {
    (from..from + count).map(|n| (n * 31 % 251) as u8).collect()
}

fn collect(runtime: &mut Runtime, roots: &[Word]) {
    runtime.heap.collect(|visit| roots.iter().for_each(|&root| visit(root, Repr::Ref)));
}

fn concat(runtime: &mut Runtime, words: &[Word]) -> Word {
    concat_arrays(runtime, Repr::Raw, true, words)
}

fn slice(runtime: &mut Runtime, array: Word, start: usize, end: usize) -> Word {
    slice_array(runtime, array, word::small(start as i64).unwrap(), word::small(end as i64).unwrap()).unwrap()
}

/// The buffer a version writes into, if it has one.
fn buffer(runtime: &Runtime, array: Word) -> Option<Word> {
    let heap = &runtime.heap;
    (heap.header_of(array) & SHARED != 0).then(|| heap.bytes_shared(array).0).filter(|&storage| heap.is_buffer(storage))
}

/// Every version of a chain keeps its own bytes while later ones are written next to them, and a collection that
/// keeps the last version alone keeps its bytes.
#[test]
fn a_chain_of_appends_shares_one_buffer_until_it_is_full() {
    let mut runtime = runtime();
    let mut expected = pattern(0, 3);
    let mut version = runtime.heap.allocate_bytes(&expected);
    let (mut versions, mut buffers) = (Vec::new(), std::collections::HashSet::new());
    let rounds = if cfg!(miri) { 200 } else { 3000 };
    for round in 0..rounds {
        let more = pattern(round, round % 5);
        let part = runtime.heap.allocate_bytes(&more);
        version = concat(&mut runtime, &[version, part]);
        expected.extend(&more);
        buffers.extend(buffer(&runtime, version));
        if round % 97 == 0 {
            versions.push((version, expected.clone()));
            let roots: Vec<Word> = versions.iter().map(|&(version, _)| version).collect();
            collect(&mut runtime, &roots);
        }
    }
    assert!(!buffers.is_empty() && buffers.len() <= 8, "a buffer doubles: {} of them", buffers.len());
    for (version, expected) in &versions {
        assert_eq!(runtime.heap.bytes(*version), &expected[..]);
    }
    collect(&mut runtime, &[version]);
    runtime.heap.allocate_bytes(&pattern(9, 500));
    assert_eq!(runtime.heap.bytes(version), &expected[..]);
}

/// Two versions made from one: the second does not write over the first, whichever representation they share.
#[test]
fn branches_of_a_chain_do_not_see_each_other() {
    let mut runtime = runtime();
    let base = pattern(0, 2 * TEXT_CHAIN_MIN);
    let first = runtime.heap.allocate_bytes(&base);
    let (a, b) = (runtime.heap.allocate_bytes(b"aaaa"), runtime.heap.allocate_bytes(b"bb"));
    let one = concat(&mut runtime, &[first, a]);
    let two = concat(&mut runtime, &[one, a]);
    assert!(buffer(&runtime, two).is_some());
    let (left, right) = (concat(&mut runtime, &[two, a]), concat(&mut runtime, &[two, b]));
    assert_eq!(buffer(&runtime, left), buffer(&runtime, two));
    assert_ne!(buffer(&runtime, right), buffer(&runtime, two));
    // The flat array the buffer began from is spent: a branch of it copies.
    let other = concat(&mut runtime, &[one, b]);
    assert_eq!(buffer(&runtime, other), None);
    let with = |tail: &[u8]| [&base[..], tail].concat();
    for (array, tail) in [(one, &b"aaaa"[..]), (two, b"aaaaaaaa"), (left, b"aaaaaaaaaaaa"), (right, b"aaaaaaaabb"), (other, b"aaaabb")] {
        assert_eq!(runtime.heap.bytes(array), with(tail));
    }
}

/// `a + a`, and several parts at once, some of them versions of the buffer that is written.
#[test]
fn a_version_is_appended_to_itself() {
    let mut runtime = runtime();
    let base = pattern(0, 4 * TEXT_CHAIN_MIN);
    let first = runtime.heap.allocate_bytes(&base);
    let small = runtime.heap.allocate_bytes(b"xy");
    let marked = concat(&mut runtime, &[first, small]);
    let version = concat(&mut runtime, &[marked, small]);
    let head = slice(&mut runtime, version, 0, 10);
    let all = concat(&mut runtime, &[version, head, version, small]);
    let v = [&base[..], b"xyxy"].concat();
    assert_eq!(runtime.heap.bytes(all), [&v[..], &v[..10], &v[..], b"xy"].concat());
    assert_eq!(runtime.heap.bytes(version), &v[..]);
}

/// A slice shares when it keeps half of its storage, and copies when it is short or keeps less; a slice of a version
/// points at the storage, and `+` to a slice that ends at the frontier may go on in the buffer.
#[test]
fn a_long_slice_is_a_view_of_the_storage() {
    let mut runtime = runtime();
    let base = pattern(0, 4000);
    let array = runtime.heap.allocate_bytes(&base);
    for (start, end, shared) in [(0, 4000, true), (1, 4000, true), (0, 2000, true), (0, 1999, false), (3999, 4000, false), (7, 7, false)] {
        let part = slice(&mut runtime, array, start, end);
        assert_eq!(runtime.heap.header_of(part) & SHARED != 0, shared, "{start}..{end}");
        assert_eq!(runtime.heap.bytes(part), &base[start..end]);
    }
    let short = runtime.heap.allocate_bytes(&base[..SLICE_MIN]);
    let part = slice(&mut runtime, short, 1, SLICE_MIN);
    assert_eq!(runtime.heap.header_of(part) & SHARED, 0);
    // Taking heads off again and again: views, then a copy of what is left, and so on.
    let (mut rest, mut at) = (array, 0);
    while at + 13 <= base.len() {
        let length = runtime.heap.bytes(rest).len();
        rest = slice(&mut runtime, rest, 13, length);
        at += 13;
        collect(&mut runtime, &[rest]);
        assert_eq!(runtime.heap.bytes(rest), &base[at..]);
    }
}

/// Equality and the packed readers see a view as the same bytes.
#[test]
fn a_view_reads_as_its_flat_copy() {
    let mut runtime = runtime();
    let base = pattern(5, 1000);
    let array = runtime.heap.allocate_bytes(&base);
    let view = slice(&mut runtime, array, 100, 900);
    let flat = runtime.heap.allocate_bytes(&base[100..900]);
    assert_eq!(runtime.heap.byte_view(view), runtime.heap.byte_view(flat));
    assert_eq!(runtime.heap.elements(view), runtime.heap.elements(flat));
    assert_eq!(runtime.heap.array_length(view), 800);
    let text = runtime.heap.allocate_bytes("z".repeat(600).as_bytes());
    let part = slice(&mut runtime, text, 50, 600);
    let string = runtime.heap.text_from_bytes(part).unwrap();
    assert_eq!(runtime.heap.text(string), "z".repeat(550));
}

/// #1300: an extension's pin of a view holds the block of its storage.
#[test]
fn a_pin_of_a_view_holds_its_storage() {
    let mut runtime = runtime();
    let base = pattern(0, 100_000);
    let array = runtime.heap.allocate_bytes(&base);
    let view = slice(&mut runtime, array, 10, 99_000);
    let pin = runtime.heap.pin_bytes(view).expect("a large view is pinned");
    let from = runtime.heap.bytes(view).as_ptr();
    collect(&mut runtime, &[]);
    assert_eq!(runtime.heap.stats().large, 1);
    // SAFETY: the pin keeps the block, whose bytes stay where they are.
    assert_eq!(unsafe { std::slice::from_raw_parts(from, 98_990) }, &base[10..99_000]);
    pin.release();
    collect(&mut runtime, &[]);
    collect(&mut runtime, &[]);
    assert_eq!(runtime.heap.stats().large, 0);
}
