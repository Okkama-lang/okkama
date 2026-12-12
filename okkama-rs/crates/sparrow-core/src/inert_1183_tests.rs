//! #1183: the INERT header bit. A container whose structure index is empty is inert for good: no table entry, no
//! watch, skipped by every walk. What must hold: the predicate is the old one plus the bit; only immutable
//! containers become inert; a reused cell is not inert; every birth path gives what a fresh scan gives; a map
//! builder's values are walked every time and it is never indexed, summarized or inert.
use super::*;
use crate::ops::{AnyBox, MapValue};

/// `Vault` (obj0) has a destroy: `created` gives each one a resource identity.
fn runtime() -> Runtime {
    heap::INERT_OVERRIDE.with(|inert| inert.set(Some(true)));
    let program = okkama_sparrow::assemble(
        "sparrow 20\nmodule \"inert\" \"1.0.0\"\ntype t0 int\ntype t1 object obj0\n\
         object obj0 \"Vault\" {\n field \"n\" t0\n destroy f1\n}\n\
         function f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\n\
         function f1 \"Vault.destroy\" {\n registers [t1]\n params [r0]\n result void\n 0: ret _\n}\n\
         entry f0\n",
    )
    .unwrap();
    let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
    runtime.resources.enabled = true;
    runtime
}

fn vault(runtime: &mut Runtime) -> Word {
    let vault = runtime.heap.object_new(0, &[crate::word::small(1).unwrap()]);
    runtime.created(0, vault);
    vault
}

fn inert(runtime: &Runtime, container: Word) -> bool {
    runtime.heap.header_of(container) & heap::INERT != 0
}

fn map(runtime: &mut Runtime, values: &[Word], building: bool) -> Word {
    let mut entries = crate::maps::Entries::default();
    for (n, &value) in values.iter().enumerate() {
        entries.upsert(crate::ops::Key::Small(n as i64), (crate::word::small(n as i64).unwrap(), value));
    }
    runtime.heap.allocate_payload(Box::new(MapValue { key: Repr::Int, value: Repr::Ref, building, entries, owned: Default::default() }))
}

/// The table gives what the five hand-written tests gave, with an inert container left out.
#[test]
fn the_predicate_is_the_old_kind_test_plus_the_bit() {
    let h = |kind: u8, repr: Repr, bits: u64| heap::header(kind, repr, 3) | bits;
    for (header, expected) in [
        (h(heap::OBJECT, Repr::Raw, 0), false),
        (h(heap::OBJECT, Repr::Raw, heap::IDENTITY), true),
        (h(heap::OBJECT, Repr::Raw, heap::IDENTITY | heap::INERT), true),
        (h(heap::ARRAY, Repr::Ref, 0), true),
        (h(heap::ARRAY, Repr::Ref, heap::SHARED | heap::SUMMARY), true),
        (h(heap::ARRAY, Repr::Ref, heap::INERT), false),
        (h(heap::ARRAY, Repr::Ref, heap::PACKED), false),
        (h(heap::ARRAY, Repr::Raw, 0), false),
        (h(heap::ARRAY, Repr::Int, 0), false),
        (h(heap::CLOSURE, Repr::Raw, 0), true),
        (h(heap::CLOSURE, Repr::Raw, heap::INERT), false),
        (h(heap::PAYLOAD, Repr::Raw, 0), true),
        (h(heap::PAYLOAD, Repr::Raw, heap::INERT), false),
        (h(heap::BUILDER, Repr::Ref, 0), true),
        (h(heap::FRAME, Repr::Raw, heap::SUMMARY), true),
        (h(heap::STRING, Repr::Raw, heap::ASCII), false),
        (h(heap::BIGINT, Repr::Raw, 0), false),
        (h(heap::FREE, Repr::Raw, 0), false),
    ] {
        assert_eq!(heap::interesting(header), expected, "{header:#x}");
    }
}

/// Only containers that never change are eligible: not a buffer, a byte or scalar array, a builder, a map builder,
/// a frame, an object or another payload.
#[test]
fn only_immutable_containers_can_be_inert() {
    let mut runtime = runtime();
    let text = runtime.heap.allocate_text("leaf");
    let eligible = |runtime: &Runtime, cell: Word| runtime.heap.inert_eligible(cell);
    let array = runtime.heap.allocate_array(Repr::Ref, &[text]);
    assert!(eligible(&runtime, array));
    let closure = runtime.heap.closure_new(0, &[]);
    assert!(eligible(&runtime, closure));
    let finished = map(&mut runtime, &[text], false);
    assert!(eligible(&runtime, finished));
    let boxed = runtime.heap.allocate_payload(Box::new(AnyBox { value: text, ty: okkama_sparrow::TypeRef(0), repr: Repr::Ref }));
    assert!(eligible(&runtime, boxed));
    let buffer = runtime.heap.allocate_buffer(Repr::Ref, &[&[text]], 4, 0);
    let bytes = runtime.heap.allocate_bytes(b"abc");
    let ints = runtime.heap.allocate_array(Repr::Int, &[crate::word::small(1).unwrap()]);
    let builder = runtime.heap.allocate_builder(Repr::Ref, 4);
    let building = map(&mut runtime, &[text], true);
    let object = runtime.heap.object_new(0, &[0]);
    let other = runtime.heap.allocate_payload(Box::new(RegionValue::default()));
    for (cell, what) in [
        (buffer, "buffer"),
        (bytes, "bytes"),
        (ints, "int array"),
        (builder, "builder"),
        (building, "map builder"),
        (object, "object"),
        (other, "region payload"),
        (text, "string"),
    ] {
        assert!(!eligible(&runtime, cell), "{what} is eligible");
    }
}

/// A walk makes an empty container inert instead of remembering its empty index, and later walks skip it; a
/// container with a child that may reach an identity is remembered as before.
#[test]
fn a_walk_makes_an_empty_container_inert_and_later_walks_skip_it() {
    let mut runtime = runtime();
    let text = runtime.heap.allocate_text("leaf");
    let flat = runtime.heap.allocate_array(Repr::Ref, &[text, text, 0]);
    let closure = runtime.heap.closure_new(0, &[]);
    let finished = map(&mut runtime, &[text], false);
    for container in [flat, closure, finished] {
        assert!(runtime.resource_graph(&[container], None).is_empty());
        assert!(inert(&runtime, container));
        assert!(!runtime.resources.structure.contains_key(&container), "an empty index was remembered");
        // Skipped before the visited set: nothing is left marked.
        assert!(runtime.resource_graph(&[container], None).is_empty());
        assert_eq!(runtime.heap.header_of(container) & heap::VISITED, 0);
    }
    let vault = vault(&mut runtime);
    let holder = runtime.heap.allocate_array(Repr::Ref, &[text, vault]);
    assert_eq!(runtime.resource_graph(&[holder], None), vec![vault]);
    assert!(!inert(&runtime, holder));
    assert_eq!(&*runtime.resources.structure[&holder], &[(vault, Repr::Ref)]);
    // An inert child is left out of its parent's index.
    let outer = runtime.heap.allocate_array(Repr::Ref, &[flat, holder]);
    runtime.resource_graph(&[outer], None);
    assert_eq!(&*runtime.resources.structure[&outer], &[(holder, Repr::Ref)]);
}

/// The bit lives as long as its object: it survives a collection, and a cell reused after its object died starts
/// without it (every allocation writes the whole header).
#[test]
fn the_bit_survives_a_collection_and_dies_with_its_object() {
    let mut runtime = runtime();
    let text = runtime.heap.allocate_text("leaf");
    let kept = runtime.heap.allocate_array(Repr::Ref, &[text]);
    assert!(runtime.heap.set_inert(kept));
    let dead: Vec<Word> = (0..64).map(|_| runtime.heap.allocate_array(Repr::Ref, &[text])).collect();
    for &array in &dead {
        assert!(runtime.heap.set_inert(array));
    }
    runtime.heap.collect(|visit| {
        visit(kept, Repr::Ref);
        visit(text, Repr::Ref);
    });
    assert!(inert(&runtime, kept), "a collection cleared the bit");
    let reused: Vec<Word> = (0..256).map(|_| runtime.heap.allocate_array(Repr::Ref, &[text])).collect();
    assert!(reused.iter().any(|cell| dead.contains(cell)), "no dead cell was reused");
    assert!(reused.iter().all(|&cell| !inert(&runtime, cell)), "a reused cell kept INERT");
}

/// Birth: a slice, a concatenation, a new or merged map is inert when no part may reach an identity, and then
/// equals a fresh scan; one part that may (any part, not only the first) keeps the result walkable.
#[test]
fn a_container_made_from_parts_is_inert_exactly_when_no_part_may_reach_an_identity() {
    let mut runtime = runtime();
    let text = runtime.heap.allocate_text("leaf");
    let vault = vault(&mut runtime);
    let quiet: Vec<Word> = (0..3).map(|_| runtime.heap.allocate_array(Repr::Ref, &[text, text])).collect();
    for &part in &quiet {
        assert!(runtime.heap.set_inert(part));
    }
    let loud = runtime.heap.allocate_array(Repr::Ref, &[text, vault]);
    let parts = |words: &[Word]| words.iter().map(|&word| (word, Repr::Ref)).collect::<Vec<_>>();
    // Concatenations: all quiet, then a loud part in each position.
    let all = crate::ops::concat_arrays(&mut runtime, Repr::Ref, false, &quiet);
    runtime.inherit_inert(all, &parts(&quiet));
    assert!(inert(&runtime, all));
    for position in 0..3 {
        let mut words = quiet.clone();
        words[position] = loud;
        let result = crate::ops::concat_arrays(&mut runtime, Repr::Ref, false, &words);
        runtime.inherit_inert(result, &parts(&words));
        assert!(!inert(&runtime, result), "a loud part at {position} was ignored");
        assert_eq!(runtime.resource_graph(&[result], None), vec![vault]);
    }
    // map.new: its values; a key or value that is an identity keeps it walkable.
    let quiet_map = map(&mut runtime, &[text, quiet[0]], false);
    runtime.inherit_inert(quiet_map, &[(text, Repr::Ref), (quiet[0], Repr::Ref)]);
    assert!(inert(&runtime, quiet_map));
    let loud_map = map(&mut runtime, &[text, vault], false);
    runtime.inherit_inert(loud_map, &[(text, Repr::Ref), (vault, Repr::Ref)]);
    assert!(!inert(&runtime, loud_map));
    // map.merge: its part maps.
    let merged = map(&mut runtime, &[text, quiet[0], vault], false);
    runtime.inherit_inert(merged, &[(quiet_map, Repr::Ref), (loud_map, Repr::Ref)]);
    assert!(!inert(&runtime, merged));
    // Slices of an inert array, copied and viewed, are inert; a scan of each finds nothing.
    let long: Vec<Word> = (0..200).map(|_| text).collect();
    let parent = runtime.heap.allocate_array(Repr::Ref, &long);
    assert!(runtime.heap.set_inert(parent));
    let small = |n: i64| crate::word::small(n).unwrap();
    for (start, end) in [(0, 150), (10, 20)] {
        let slice = crate::ops::slice_array(&mut runtime, parent, small(start), small(end)).unwrap();
        runtime.inherit_inert(slice, &[(parent, Repr::Ref), (small(start), Repr::Int), (small(end), Repr::Int)]);
        assert!(inert(&runtime, slice), "{start}..{end}");
        let elements = runtime.heap.elements(slice).into_owned();
        assert!(runtime.array_structure(&elements, Repr::Ref).0.is_empty());
    }
}

/// #1152 with the bit: a copied slice whose part of the parent's index is empty is inert; one with children
/// inherits them as before.
#[test]
fn a_copied_slice_with_an_empty_inherited_index_is_inert() {
    let mut runtime = runtime();
    let text = runtime.heap.allocate_text("leaf");
    let vault = vault(&mut runtime);
    let filler: Vec<Word> = (0..40).map(|n| if n == 7 { vault } else { text }).collect();
    let parent = runtime.heap.allocate_array(Repr::Ref, &filler);
    runtime.resource_graph(&[parent], None);
    assert_eq!(&*runtime.resources.positions[&parent], &[7]);
    let small = |n: i64| crate::word::small(n).unwrap();
    let quiet = crate::ops::slice_array(&mut runtime, parent, small(8), small(30)).unwrap();
    assert!(inert(&runtime, quiet));
    assert!(!runtime.resources.structure.contains_key(&quiet));
    let loud = crate::ops::slice_array(&mut runtime, parent, small(0), small(10)).unwrap();
    assert!(!inert(&runtime, loud));
    assert_eq!(&*runtime.resources.structure[&loud], &[(vault, Repr::Ref)]);
}

/// A map builder's entries change in place: a walk finds what it holds now, every time, and never indexes,
/// summarizes or marks it.
#[test]
fn a_map_builder_is_walked_every_time_and_never_indexed() {
    let mut runtime = runtime();
    let text = runtime.heap.allocate_text("leaf");
    // Enough entries for a summary if it were an ordinary container.
    let builder = map(&mut runtime, &vec![text; SUMMARY_STEPS * 2], true);
    for _ in 0..3 {
        assert!(runtime.resource_graph(&[builder], None).is_empty());
    }
    assert_eq!(runtime.heap.header_of(builder) & (heap::INERT | heap::SUMMARY), 0);
    assert!(!runtime.resources.structure.contains_key(&builder));
    // No packet may form over what a walk through a builder found: `mbuilder.put` still writes it (as a buffer).
    let holder = runtime.heap.allocate_array(Repr::Ref, &[builder]);
    let mut info = packets::WalkInfo::measuring(Vec::new());
    runtime.walk(&[holder], None, None, Some(&mut info));
    assert!(!info.plain, "a walk through a map builder was plain");
    let finished = map(&mut runtime, &[text], false);
    let holder = runtime.heap.allocate_array(Repr::Ref, &[finished]);
    let mut info = packets::WalkInfo::measuring(Vec::new());
    runtime.walk(&[holder], None, None, Some(&mut info));
    assert!(info.plain, "a walk through a finished map was not plain");
    // A put after those walks: the next walk finds it.
    let vault = vault(&mut runtime);
    runtime.heap.payload_mut::<MapValue>(builder).unwrap().entries.upsert(crate::ops::Key::Small(9), (crate::word::small(9).unwrap(), vault));
    assert_eq!(runtime.resource_graph(&[builder], None), vec![vault]);
}

/// A region (or packet, or lent holder) is an array written in place. With eager regions (the interpreter,
/// `SPARROW_CORE_PLAIN`) a walk meets one through a field of region type: it is walked every time, never indexed,
/// summarized or made inert, and a member added later is found by the next walk.
#[test]
fn a_region_met_by_a_walk_is_walked_every_time_and_never_inert() {
    let mut runtime = runtime();
    let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
    assert!(runtime.heap.region_shaped(region));
    assert!(!runtime.heap.inert_eligible(region), "a region is eligible");
    let holder = runtime.heap.allocate_array(Repr::Ref, &[region]);
    for _ in 0..3 {
        assert!(runtime.resource_graph(&[holder], Some(region)).is_empty());
    }
    assert_eq!(runtime.heap.header_of(region) & (heap::INERT | heap::SUMMARY), 0);
    assert!(!runtime.resources.structure.contains_key(&region), "a region was indexed");
    // A member after those walks: region_push asserts the region is not inert, and the next walk finds it.
    let vault = vault(&mut runtime);
    runtime.region_add(region, vault, true);
    assert_eq!(runtime.resource_graph(&[holder], Some(region)), vec![vault]);
    // Full: four slots and the overflow `RegionValue` in slot 0.
    for _ in 0..REGION_SLOTS {
        let more = runtime.heap.object_new(0, &[crate::word::small(2).unwrap()]);
        runtime.created(0, more);
        runtime.region_add(region, more, true);
    }
    assert_ne!(runtime.heap.field(region, 0), UNBOUND, "no overflow yet");
    assert!(runtime.heap.region_shaped(region) && !runtime.heap.inert_eligible(region));
    // The slots' members are found; the overflow is an in-place payload the walk does not enter (as before #1183).
    assert_eq!(runtime.resource_graph(&[holder], Some(region)).len(), REGION_SLOTS);
    // A value array of the same length is no region.
    let text = runtime.heap.allocate_text("leaf");
    let five = runtime.heap.allocate_array(Repr::Ref, &[text; 1 + REGION_SLOTS]);
    assert!(!runtime.heap.region_shaped(five) && runtime.heap.inert_eligible(five));
}

/// The two `Repr` bytes leave room for the flag: a map is no bigger.
#[test]
fn the_building_flag_fits_in_the_padding() {
    struct Before {
        _key: Repr,
        _value: Repr,
        _entries: crate::maps::Entries,
        _owned: std::cell::Cell<Option<usize>>,
    }
    assert_eq!(std::mem::size_of::<MapValue>(), std::mem::size_of::<Before>());
}

/// `SPARROW_CORE_INERT=0`: nothing becomes inert, and the empty index is a table entry again.
#[test]
fn the_switch_off_sets_no_bit() {
    let mut runtime = runtime();
    heap::INERT_OVERRIDE.with(|inert| inert.set(Some(false)));
    let text = runtime.heap.allocate_text("leaf");
    let array = runtime.heap.allocate_array(Repr::Ref, &[text]);
    runtime.resource_graph(&[array], None);
    assert!(!inert(&runtime, array));
    assert!(runtime.resources.structure[&array].is_empty());
    assert!(!runtime.heap.set_inert(array));
}
