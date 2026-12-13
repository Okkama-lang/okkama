//! #1186: int arrays without pointers are collector leaves (`heap::SMALLS`), and a builder starts with the room its
//! site's last builder finished with.
use super::*;
use crate::heap::{BUILDER_CAPACITY, SMALLS};

fn runtime() -> Box<Runtime> {
    let program = okkama_sparrow::assemble(
        "sparrow 20\nmodule \"smalls\" \"1.0.0\"\ntype t0 int\nfunction f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
    )
    .unwrap();
    let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
    runtime.heap.set_stress(true);
    // Statistics on: the collector counts the elements it traces.
    runtime.heap.allocations = Some(Box::default());
    runtime
}

fn smalls(runtime: &mut Runtime, count: i64) -> Word {
    let items: Vec<Word> = (0..count).map(|n| word::small(n * 7 % 1009).unwrap()).collect();
    runtime.heap.allocate_array(Repr::Int, &items)
}

/// What a fresh scan says: every element a tagged small int.
fn all_small(runtime: &Runtime, array: Word) -> bool {
    runtime.heap.elements(array).iter().all(|&word| word & 1 == 1)
}

fn collect(runtime: &mut Runtime, roots: &[Word]) {
    runtime.heap.collect(|visit| roots.iter().for_each(|&root| visit(root, Repr::Ref)));
}

/// A big integer in an int array keeps it traced at every collection, and alive: under stress a freed big integer
/// is poisoned and its cell reused.
#[test]
fn an_int_array_with_a_big_integer_is_traced_at_every_collection_and_keeps_it() {
    let mut runtime = runtime();
    for at in [0usize, 500, 999] {
        let mut items: Vec<Word> = (0..1000).map(|n| word::small(n).unwrap()).collect();
        let big: num_bigint::BigInt = "123456789012345678901234567890".parse().unwrap();
        items[at] = runtime.heap.big(big.clone());
        let array = runtime.heap.allocate_array(Repr::Int, &items);
        for _ in 0..4 {
            collect(&mut runtime, &[array]);
            runtime.heap.allocate_text("garbage that reuses freed cells");
            assert!(!runtime.heap.is_smalls(array));
        }
        let element = runtime.heap.elements(array)[at];
        assert_eq!(runtime.heap.integer(element).to_string(), big.to_string());
    }
}

/// An array of small ints is scanned once, marked SMALLS, and a leaf from then on: no element is traced.
#[test]
fn an_array_of_small_ints_is_scanned_once() {
    let mut runtime = runtime();
    let array = smalls(&mut runtime, 1000);
    let before = runtime.heap.stats();
    collect(&mut runtime, &[array]);
    assert!(runtime.heap.is_smalls(array));
    for _ in 0..3 {
        collect(&mut runtime, &[array]);
    }
    let after = runtime.heap.stats();
    assert_eq!(after.elements_scanned - before.elements_scanned, 1000, "one scan");
    assert_eq!(after.elements_traced - before.elements_traced, 0, "never traced");
    assert!(all_small(&runtime, array));
}

/// The switch off: nothing is marked small, the array is traced at every collection.
#[test]
fn the_switch_off_traces_as_before() {
    let mut runtime = runtime();
    runtime.heap.set_smalls(false);
    let array = smalls(&mut runtime, 300);
    for _ in 0..3 {
        collect(&mut runtime, &[array]);
    }
    assert!(!runtime.heap.is_smalls(array));
    assert_eq!(runtime.heap.stats().elements_scanned, 0);
    assert!(runtime.heap.stats().elements_traced >= 900);
}

/// A buffer of shared arrays is written past its frontier: never scanned, never small. A view of it is not small
/// either; the birth marker refuses both.
#[test]
fn a_buffer_is_never_smalls() {
    let mut runtime = runtime();
    let items: Vec<Word> = (0..100).map(|n| word::small(n).unwrap()).collect();
    let buffer = runtime.heap.allocate_buffer(Repr::Int, &[&items], 256, 0);
    let view = runtime.heap.allocate_view(Repr::Int, buffer, 0, 100);
    runtime.heap.mark_smalls(buffer);
    runtime.heap.mark_smalls(view);
    collect(&mut runtime, &[view]);
    assert!(!runtime.heap.is_smalls(buffer) && !runtime.heap.is_smalls(view));
    assert_eq!(runtime.heap.header_of(buffer) & SMALLS, 0);
}

/// The birth sites give exactly what a fresh scan gives.
#[test]
fn inherited_smalls_equal_a_fresh_scan() {
    let mut runtime = runtime();
    let left = smalls(&mut runtime, 300);
    let right = smalls(&mut runtime, 40);
    collect(&mut runtime, &[left, right]);
    assert!(runtime.heap.is_smalls(left) && runtime.heap.is_smalls(right));
    let big = runtime.heap.big("98765432109876543210".parse().unwrap());
    let mut results = vec![
        concat_arrays(&mut runtime, Repr::Int, false, &[left, right]),
        slice_array(&mut runtime, left, word::small(10).unwrap(), word::small(20).unwrap()).unwrap(),
        remove_at(&mut runtime, left, word::small(3).unwrap()).unwrap(),
        replace_at(&mut runtime, right, word::small(3).unwrap(), word::small(-5).unwrap()).unwrap(),
        replace_at(&mut runtime, right, word::small(3).unwrap(), big).unwrap(),
    ];
    results.push(runtime.heap.empty_array(Repr::Int as u64));
    for (index, &array) in results.iter().enumerate() {
        let flat = runtime.heap.header_of(array) & (crate::heap::SHARED | crate::heap::TRIE) == 0;
        assert_eq!(runtime.heap.is_smalls(array), flat && all_small(&runtime, array), "result {index}");
    }
    assert!(!runtime.heap.is_smalls(results[4]), "a big integer replaced in");
    assert!(runtime.heap.is_smalls(results[0]) && runtime.heap.is_smalls(results[1]));
}

/// The small-int sort reports that its items were all small: the sorted array is born SMALLS.
#[test]
fn the_small_int_sort_says_when_its_items_are_small() {
    let mut runtime = runtime();
    let mut items: Vec<Word> = (0..100).rev().map(|n| word::small(n).unwrap()).collect();
    runtime.heap.set_stress(false);
    assert!(crate::intrinsics::sort_natural(&runtime, &mut items, crate::intrinsics::NaturalOrder::Int).unwrap());
    let big = runtime.heap.big("98765432109876543210".parse().unwrap());
    items.push(big);
    assert!(!crate::intrinsics::sort_natural(&runtime, &mut items, crate::intrinsics::NaturalOrder::Int).unwrap());
}

/// The room a builder has after its first push (through the helper machine code calls for it).
fn capacity(runtime: &mut Runtime, builder: Word) -> u64 {
    let mut ctx = Ctx { status: crate::runtime::OK, stack_limit: 0, failure: word::UNBOUND, runtime: &mut *runtime, entry_frame: 0, scratch: word::UNBOUND };
    rt_builder_push(&mut ctx, builder, word::small(0).unwrap());
    // SAFETY: a builder has four words.
    unsafe { *((builder + BUILDER_CAPACITY as Word) as *const u64) }
}

/// A site that made 100 000 elements twice starts its next builder with room for them, which then finishes in
/// place without a move; a site that then makes 3 does not keep the room of 100 000.
#[test]
fn a_site_learns_the_length_of_its_last_builder() {
    let mut runtime = runtime();
    runtime.heap.set_stress(false);
    let site = runtime.jit.cold.builder_site(0, 0);
    let fill = |runtime: &mut Runtime, builder: Word, count: usize| {
        for n in 0..count {
            runtime.heap.builder_push(builder, word::small(n as i64).unwrap());
        }
    };
    for _ in 0..2 {
        let first = builder_learned(&mut runtime, Repr::Int, site);
        assert!(capacity(&mut runtime, first) < 100, "no two lengths agreed yet");
        fill(&mut runtime, first, 100_000 - 1);
        builder_finish(&mut runtime, first, false).unwrap();
    }
    let moved = runtime.heap.stats().large_moves;
    let second = builder_learned(&mut runtime, Repr::Int, site);
    let room = capacity(&mut runtime, second);
    assert!(room >= 100_000, "room for the last length: {room}");
    fill(&mut runtime, second, 100_000 - 1);
    let array = builder_finish(&mut runtime, second, false).unwrap();
    assert_eq!(runtime.heap.array_length(array), 100_000);
    assert_eq!(runtime.heap.stats().large_moves, moved, "grown in place: never moved");
    let third = builder_learned(&mut runtime, Repr::Int, site);
    assert!(capacity(&mut runtime, third) >= 100_000);
    fill(&mut runtime, third, 2);
    builder_finish(&mut runtime, third, false).unwrap();
    assert!(runtime.heap.stats().hinted_unused >= 99_997, "the room it did not use is counted");
    let fourth = builder_learned(&mut runtime, Repr::Int, site);
    let room = capacity(&mut runtime, fourth);
    assert!(room < 100, "the last length, not the largest: {room}");
    // An empty builder takes no room: no push.
    let empty = builder_learned(&mut runtime, Repr::Int, site);
    assert_eq!(runtime.heap.builder_capacity(empty), 0);
    // Another site learns nothing from this one; site 0 never learns.
    let other = runtime.jit.cold.builder_site(0, 1);
    assert_ne!(other, site);
    let fresh = builder_learned(&mut runtime, Repr::Int, other);
    assert!(capacity(&mut runtime, fresh) < 100);
    let unsited = builder_new(&mut runtime, Repr::Int);
    fill(&mut runtime, unsited, 5000);
    builder_finish(&mut runtime, unsited, false).unwrap();
    assert_eq!(runtime.jit.cold.hints[0], 0);
}

/// A site whose lengths alternate between long and short never gives a short result a long room.
#[test]
fn a_site_whose_lengths_disagree_gets_no_room() {
    let mut runtime = runtime();
    runtime.heap.set_stress(false);
    let site = runtime.jit.cold.builder_site(3, 7);
    for length in [100_000usize, 3, 100_000, 3, 100_000] {
        let builder = builder_learned(&mut runtime, Repr::Int, site);
        assert!(capacity(&mut runtime, builder) < 100, "before a length of {length}");
        for n in 1..length {
            runtime.heap.builder_push(builder, word::small(n as i64).unwrap());
        }
        builder_finish(&mut runtime, builder, false).unwrap();
    }
    assert_eq!(runtime.heap.stats().hinted_unused, 0);
}

/// #1492: a learned room the memory budget kept a builder from reserving is not counted as hinted room unused.
#[test]
fn a_room_the_budget_refused_is_not_counted_as_unused() {
    let mut runtime = runtime();
    runtime.heap.set_stress(false);
    let site = runtime.jit.cold.builder_site(5, 9);
    for _ in 0..2 {
        let builder = builder_learned(&mut runtime, Repr::Int, site);
        for n in 0..100_000 {
            runtime.heap.builder_push(builder, word::small(n).unwrap());
        }
        builder_finish(&mut runtime, builder, false).unwrap();
    }
    // The two arrays above are held: under a budget of 1 MiB the room of 100 000 elements cannot be reserved.
    runtime.limits = crate::budget::Limits {
        memory: Some(1 << 20),
        memory_scope: crate::budget::MemoryScope::Runtime,
        ..crate::budget::Limits::default()
    };
    let refused = builder_learned(&mut runtime, Repr::Int, site);
    let room = capacity(&mut runtime, refused);
    assert!(room < 100_000, "the budget kept the room: {room}");
    for n in 1..5000 {
        runtime.heap.builder_push(refused, word::small(n).unwrap());
    }
    builder_finish(&mut runtime, refused, false).unwrap();
    assert_eq!(runtime.heap.stats().hinted_unused, 0, "no room was reserved, so none went unused");
}
