//! #1185: the heap's own memory. Long arrays and builder buffers are marked a slice at a time, so the mark work list
//! stays short. The collected heap is the same either way.
use super::*;

/// Object 0: `Item { name: ref, index: int }`.
fn layouts() -> Layouts {
    Layouts { objects: vec![vec![Repr::Ref, Repr::Int]], closures: vec![], frames: vec![] }
}

fn stressed(slices: bool) -> Heap {
    let mut heap = Heap::new(layouts());
    heap.set_stress(true);
    heap.set_mark_slices(slices);
    heap
}

/// `count` texts, each naming its index.
fn texts(heap: &mut Heap, count: usize) -> Vec<Word> {
    (0..count).map(|n| heap.allocate_text(&format!("item {n}"))).collect()
}

/// `count` items, each holding a text that names its index: objects, so marking queues them.
fn items(heap: &mut Heap, count: usize) -> Vec<Word> {
    (0..count)
        .map(|n| {
            let name = heap.allocate_text(&format!("item {n}"));
            heap.object_new(0, &[name, word::small(n as i64).unwrap()])
        })
        .collect()
}

fn name(heap: &Heap, item: Word) -> &str {
    heap.text(heap.field(item, 0))
}

#[test]
#[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
fn a_long_array_is_marked_a_slice_at_a_time() {
    let count = 40 * MARK_SLICE + 7;
    let mut live = Vec::new();
    for slices in [true, false] {
        let mut heap = stressed(slices);
        let items = items(&mut heap, count);
        let array = heap.allocate_array(Repr::Ref, &items);
        // Garbage between collections: a wrongly unmarked element would be poisoned and reused.
        for _ in 0..3 {
            heap.collect(|visit| visit(array, Repr::Ref));
            texts(&mut heap, 100);
        }
        for (n, &item) in items.iter().enumerate() {
            assert_eq!(name(&heap, item), format!("item {n}"), "slices {slices}");
        }
        let stats = heap.stats();
        live.push(stats.live_bytes);
        let whole = count * size_of::<Word>();
        if slices {
            assert!(stats.peaks.mark_bytes < whole / 8, "slices: {} bytes of mark work list", stats.peaks.mark_bytes);
        } else {
            assert!(stats.peaks.mark_bytes >= whole, "whole: {} bytes of mark work list", stats.peaks.mark_bytes);
        }
    }
    assert_eq!(live[0], live[1], "the same heap survives either way");
}

#[test]
#[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
fn a_long_builder_buffer_is_marked_a_slice_at_a_time() {
    let count = 20 * MARK_SLICE + 3;
    let mut heap = stressed(true);
    let builder = heap.allocate_builder(Repr::Ref, 0);
    for item in items(&mut heap, count) {
        heap.builder_push(builder, item);
    }
    // A word past the length looks like a pointer to a cell that dies: slices stop at the length.
    let dead = heap.allocate_text("dead");
    let (length, capacity, buffer) = Heap::builder_parts(builder);
    assert!(capacity > length);
    unsafe { *((buffer + 8 + length as Word * 8) as *mut u64) = dead };
    for _ in 0..3 {
        heap.collect(|visit| visit(builder, Repr::Ref));
        texts(&mut heap, 100);
    }
    for (n, &item) in heap.builder_items(builder).iter().enumerate() {
        assert_eq!(name(&heap, item), format!("item {n}"));
    }
    assert!(heap.stats().peaks.mark_bytes < count * size_of::<Word>() / 4, "{:?}", heap.stats().peaks);
    let array = heap.builder_finish(builder, false);
    heap.collect(|visit| visit(array, Repr::Ref));
    assert_eq!(heap.array_length(array), count);
}

/// An array of arrays: runs nest, and each inner array's elements are marked.
#[test]
#[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
fn nested_long_arrays_are_all_marked() {
    let mut heap = stressed(true);
    let inner: Vec<Word> = (0..4)
        .map(|_| {
            let items = items(&mut heap, 2 * MARK_SLICE + 1);
            heap.allocate_array(Repr::Ref, &items)
        })
        .collect();
    // The outer array is long too: its run's elements become runs of their own.
    let repeated: Vec<Word> = (0..MARK_SLICE + 3).map(|n| inner[n % inner.len()]).collect();
    let outer = heap.allocate_array(Repr::Ref, &repeated);
    heap.collect(|visit| visit(outer, Repr::Ref));
    texts(&mut heap, 100);
    heap.collect(|visit| visit(outer, Repr::Ref));
    for &array in &inner {
        for n in 0..2 * MARK_SLICE + 1 {
            // SAFETY: element `n` of a live array of references.
            let item = unsafe { *((array + 8 + n as Word * 8) as *const u64) };
            assert_eq!(name(&heap, item), format!("item {n}"));
        }
    }
}
