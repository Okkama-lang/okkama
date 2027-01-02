//! Non-moving precise heap (decision R1). Every object starts with a header:
//!
//! ```text
//! bits 0..8   kind          bit 8  mark          bits 9..11 element Repr
//! bits 32..64 payload: object descriptor, string byte length, array length,
//!             closure/frame function
//! ```
//!
//! Small objects live in 64 KiB pages of one size class and are allocated from
//! per-class free lists (machine code can pop them inline); large objects are
//! separate allocations. Allocation never collects: the executor collects at
//! safepoints, with precise roots, when [`Heap::needs_collection`] says so.
//! Rust data owned by an object (BigInt, maps, native state) is dropped when the
//! sweep finds the object dead.
#![allow(unsafe_code)]

use crate::word::{self, Repr, Word};
use num_bigint::BigInt;
use num_traits::ToPrimitive;

pub const FREE: u8 = 0;
pub const OBJECT: u8 = okkama_sparrow::layout::OBJECT_KIND;
pub const STRING: u8 = 2;
pub const ARRAY: u8 = 3;
pub const BIGINT: u8 = 4;
pub const PAYLOAD: u8 = 5;
pub const CLOSURE: u8 = 6;
/// #1110: the byte offset of a closure's entry word (the code a call jumps to with the closure last, or 0) and of
/// its first capture.
pub const CLOSURE_ENTRY: i32 = 8;
pub const CLOSURE_CAPTURES: i32 = 16;
pub const FRAME: u8 = 7;
/// #1171: an array under construction, `[header|repr] [length] [capacity] [buffer]`. The buffer is an array cell
/// with room for `capacity` elements whose header says length 0 (a leaf the collector marks and does not trace);
/// the builder traces its first `length` slots. `finish` turns the buffer into the array in place when its cell
/// fits the length, so the elements are written once. Machine code pushes while the length is below the capacity.
pub const BUILDER: u8 = 8;
/// #1171: the byte offsets of a builder's length, capacity and buffer.
pub const BUILDER_LENGTH: i32 = 8;
pub const BUILDER_CAPACITY: i32 = 16;
pub const BUILDER_BUFFER: i32 = 24;
const BUILDER_WORDS: usize = 4;
/// #1171: the capacity of a builder's first buffer.
const BUILDER_FIRST: usize = 4;

const MARK: u64 = 1 << 8;
/// An array of bytes stored one per byte (`@byte`), not one per word. With [`SHARED`] it is a version in a byte
/// buffer or a slice of a flat byte array (#1690), with word 1 the address of its first byte.
pub const PACKED: u64 = 1 << 11;
/// Temporary mark of graph walks outside collection (`resource_graph`); always
/// cleared before the walk returns.
pub const VISITED: u64 = 1 << 12;
/// A string whose bytes are all ASCII: lengths and slices are byte offsets.
pub const ASCII: u64 = 1 << 13;
/// A container (array, closure, map, box) with an entry in the resource walk
/// summaries (#9): the walk looks the entry up only when this bit is set.
pub const SUMMARY: u64 = 1 << 14;
/// An array version whose elements live in a shared buffer (#246): word 1
/// is the address of the version's first element (so machine code reads an
/// element with one more load than from a flat array), word 2 the buffer,
/// which keeps it alive; the payload is the version's own length. Machine code reads elements
/// through it (see `jit::element`), Rust code through [`Heap::elements`].
pub const SHARED: u64 = 1 << 15;
/// A flat array made by appending to an array of at least [`CHAIN_MIN`]
/// elements: appending to it again is a chain, which gets a buffer.
pub const APPENDED: u64 = 1 << 16;
/// A buffer of shared arrays: a flat array whose payload counts the slots
/// written so far (the frontier), with room for `1 << capacity_bits`
/// elements. Slots below the frontier are never written again.
pub const BUFFER: u64 = 1 << 17;
const CAPACITY_SHIFT: u32 = 18;
/// Arrays shorter than this are copied on append, as before: a copy of a
/// few words costs less than a buffer and a view.
pub const CHAIN_MIN: usize = 32;
/// Strings shorter than this, in bytes, are copied by `+`, as before (#255);
/// a longer one made by `+` starts a chain ([`APPENDED`], [`PREPENDED`]),
/// whose next `+` gets a text buffer. A string version in a text buffer is
/// [`SHARED`]: word 1 the address of its first byte, word 2 the buffer.
pub const TEXT_CHAIN_MIN: usize = 256;
/// #1176: slices of strings and of byte arrays (#1690) shorter than this, in bytes, are copied: three words of view
/// cost more than the bytes.
pub const SLICE_MIN: usize = 64;
/// An array version kept as a 32-way trie (#250): word 1 is the root branch,
/// word 2 the tail (the last 1–32 elements), word 3 the root's shift; the
/// payload is the length. Its nodes are ordinary arrays — branches of node
/// references, leaves of 32 elements — so the collector traces them as such.
/// Machine code reads it through a helper ([`Heap::trie_get`]); Rust code
/// through [`Heap::elements`], which copies it out.
pub const TRIE: u64 = 1 << 24;
/// A flat array made by `replaced` from one of [`TRIE_MIN`] elements or
/// more: replacing in it again is a chain, which becomes a trie.
pub const REPLACED: u64 = 1 << 25;
/// A flat array made by prepending to an array of at least [`CHAIN_MIN`]
/// elements (`[x] + items`): prepending to it again is a chain (#247).
pub const PREPENDED: u64 = 1 << 26;
/// An object with a resource identity (`Runtime::created`, Tweed #909 step 2a): the resource walks and region
/// adds test this bit before they look the identity up. Objects only; an identity is dropped only with its object.
pub const IDENTITY: u64 = 1 << 27;
/// An in-object identity whose cache was rehomed (#528): `Identity::cache_rehomed` for identities kept in the
/// object rather than in the map.
pub const REHOMED: u64 = 1 << 28;
/// An identity that an accepted channel message pins (#915): its owner's close hands it to the pin's holder.
pub const PINNED: u64 = 1 << 29;
/// #1183: a container that reaches no resource identity and never will: its structure index is empty, for good
/// (Tweed #906: the container never changes, a child that is not an identity never becomes one, and an INERT child
/// stays INERT). Only on an immutable reference array that is not a buffer, a closure, or a finished map or box
/// payload, and only through [`Heap::set_inert`]. A fresh header clears it: the bit dies with its object.
pub const INERT: u64 = 1 << 30;
/// #1186: a flat array of Repr Int (not SHARED, TRIE, BUFFER or PACKED) whose every element is a tagged small int:
/// it holds no pointer, so the collector marks it without tracing it. No element of such an array is written after
/// a safepoint can see it (`0710-1186-cp0.md`), so the bit stays true for its life. Set only by [`set_smalls`]: by
/// the collector when a scan of the tags finds no pointer, or at birth from elements known small. A fresh header
/// clears it. This is the header's last free bit: bits 0–31 are all taken, 32–63 hold the payload.
pub const SMALLS: u64 = 1 << 31;

/// #1183: per kind, the header bits [`interesting`] tests and the value they must have.
const INTERESTING_MASK: [u64; 256] = interesting_table(true);
const INTERESTING_WANT: [u64; 256] = interesting_table(false);

const fn interesting_table(mask: bool) -> [u64; 256] {
    let mut table = [0; 256];
    // Every other kind (free, string, big integer): mask 0, want 1, never.
    let mut kind = 0;
    while kind < 256 {
        table[kind] = if mask { 0 } else { 1 };
        kind += 1;
    }
    // An object with a resource identity.
    table[OBJECT as usize] = IDENTITY;
    // A reference array (repr bit 10: 2 and 3 are Ref), not packed, not inert.
    table[ARRAY as usize] = if mask { PACKED | INERT | (2 << 9) } else { 2 << 9 };
    // Closures, payloads, builders and frames unless inert (builders and frames never are).
    let mut index = 0;
    let containers = [CLOSURE, PAYLOAD, BUILDER, FRAME];
    while index < containers.len() {
        table[containers[index] as usize] = if mask { INERT } else { 0 };
        index += 1;
    }
    table
}

/// #1183: may a value with this header hold or reach a resource identity, now or later? An object only when it
/// is one; a container unless it is inert or holds no references; nothing else. Table-driven, branch-free: the one
/// predicate of the resource walks (`may_reach_free` adds its owner test for objects).
#[inline]
pub fn interesting(header: u64) -> bool {
    let kind = (header & 0xff) as usize;
    header & INTERESTING_MASK[kind] == INTERESTING_WANT[kind]
}

/// #1183: `SPARROW_CORE_INERT=0` never sets [`INERT`] (the single-binary A/B and the bisection switch);
/// `SPARROW_CORE_CHECK_INERT=1` (and every debug build) checks each inert container against a fresh scan.
pub fn inert_enabled() -> bool {
    #[cfg(test)]
    if let Some(on) = INERT_OVERRIDE.with(std::cell::Cell::get) {
        return on;
    }
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::env_switch::enabled_or("SPARROW_CORE_INERT", true))
}

pub fn inert_checked() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    cfg!(debug_assertions) || *ON.get_or_init(|| crate::env_switch::enabled("SPARROW_CORE_CHECK_INERT"))
}

#[cfg(test)]
thread_local! {
    /// Tests: [`inert_enabled`] for this thread, whatever the environment says.
    pub(crate) static INERT_OVERRIDE: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}
/// The hidden identity words of an object with a destroy of its own (#528, owner's choice 2026-11-20: +16 bytes):
/// the serial, then the owner (0 free, 1 dead, otherwise the owning region's address).
pub const IDENTITY_WORDS: usize = 2;
/// Arrays shorter than this are copied by `replaced`, as before.
pub const TRIE_MIN: usize = 64;
const TRIE_BITS: u32 = 5;
const TRIE_WIDTH: usize = 1 << TRIE_BITS;
const TRIE_MASK: usize = TRIE_WIDTH - 1;
const PAGE_WORDS: usize = 64 * 1024 / 8;
/// Bytes of one page of small cells.
pub const PAGE_BYTES: usize = PAGE_WORDS * 8;
/// Cell sizes in words, header included. Async frames are seven words plus
/// one per register: classes up to 128 words keep frames of large functions
/// on free lists instead of separate allocations.
pub const CLASSES: [usize; 18] = [2, 3, 4, 5, 6, 8, 10, 12, 16, 20, 24, 32, 40, 48, 64, 80, 96, 128];
/// Direct word-count lookup, generated from the same classes used by pages
/// and inline JIT allocation. Construction fails at compile time if the
/// canonical classes cease to be strictly increasing or their indices no
/// longer fit in a byte.
const SMALL_CLASS_LIMIT: usize = CLASSES[CLASSES.len() - 1];
const CLASS_BY_WORDS: [u8; SMALL_CLASS_LIMIT + 1] = {
    assert!(CLASSES.len() <= u8::MAX as usize + 1);
    let mut table = [0; SMALL_CLASS_LIMIT + 1];
    let mut class = 0;
    let mut words = 0;
    while class < CLASSES.len() {
        assert!(CLASSES[class] >= 2);
        assert!(class == 0 || CLASSES[class - 1] < CLASSES[class]);
        while words <= CLASSES[class] {
            table[words] = class as u8;
            words += 1;
        }
        class += 1;
    }
    table
};

/// #1114: the page classes of cells that own Rust memory, after the general ones: big integers (header and box)
/// and payloads. A general page then never holds Rust state, so its dead cells need no visit to release any;
/// owner pages are swept eagerly, so each box drops in the collection that finds it dead. Only the heap makes
/// these cells (machine code allocates general classes only).
const OWNER_BIG: usize = CLASSES.len();
const OWNER_PAYLOAD: usize = CLASSES.len() + 1;
/// Cell words of every page class: the general classes, then the owner classes.
const CELL_WORDS: [usize; CLASSES.len() + 2] = {
    let mut words = [0; CLASSES.len() + 2];
    let mut class = 0;
    while class < CLASSES.len() {
        words[class] = CLASSES[class];
        class += 1;
    }
    words[OWNER_BIG] = 2;
    words[OWNER_PAYLOAD] = PAYLOAD_WORDS;
    words
};

/// The words of a reclaimed cell under collector stress.
const POISON: u64 = 0xdead_dead_dead_dead;
/// The ephemeron pass of a collection (#503): given which objects are marked,
/// it visits what marked keys keep alive.
pub type Ephemerons<'a> = dyn FnMut(&dyn Fn(Word) -> bool, &mut dyn FnMut(Word, Repr)) + 'a;
/// Collections start once this much has been allocated, at least (after a collection: max(live, floor)).
/// #920, owner's approval (no leak, bounded RSS): 4 MB instead of 1 MB. On bench/gc it cut steady time 11% on
/// ownership, 17% on payload, 28% on deep and 9% on burst, for +1–4 MB of peak RSS (+12.6 MB on burst);
/// allocating micro loops stayed within noise; RSS does not grow with the number of iterations.
const COLLECTION_FLOOR: usize = 4 << 20;
/// Spare builder payloads kept at most, each with a buffer of at most
/// [`SPARE_CAPACITY`] words.
const SPARE_PAYLOADS: usize = 64;
pub const SPARE_CAPACITY: usize = 512;
/// #1171: spare builder buffers kept at most between collections.
const SPARE_BUFFERS: usize = 16;
/// Empty pages kept beyond what the next cycle needs (#435).
const EMPTY_PAGES_SLACK: usize = 16;

#[inline]
pub fn header(kind: u8, repr: Repr, payload: u32) -> u64 {
    u64::from(kind) | (u64::from(repr as u8) << 9) | (u64::from(payload) << 32)
}
/// A length as the 32-bit payload of a header (#985). Strings, byte arrays and arrays hold at
/// most `u32::MAX` bytes or elements; a longer one used to be truncated silently (a wrong length,
/// and for an array of references a tail the collector would not trace). Operations that can grow
/// a value check first and fail the program (`join`, `+`, `builder.finish`, int text); this is the
/// last line of defence.
#[inline]
pub(crate) fn length(len: usize) -> u32 {
    u32::try_from(len).unwrap_or_else(|_| too_long(len))
}

/// #1171: the capacity of a builder buffer for at least `at_least` elements: a small cell's whole room (its class
/// less the header), or exactly that many in a large cell.
fn builder_room(at_least: usize) -> usize {
    // Saturating: a room of usize::MAX fails its layout instead of wrapping to a small cell (32-bit, #1233).
    match Heap::class_of(at_least.saturating_add(1)) {
        Some(class) => CLASSES[class] - 1,
        None => at_least,
    }
}

/// Would a string, byte array or array of `len` bytes or elements pass what its header holds? The
/// check an operation makes before it allocates, so that the program fails instead of [`length`]
/// panicking: a direct helper of machine code has no `catch_unwind` (#985, #1033).
#[inline]
pub(crate) fn passes_length_limit(len: usize) -> bool {
    len > max_length()
}

#[cfg(not(test))]
#[inline]
fn max_length() -> usize {
    u32::MAX as usize
}

/// Tests lower the limit on their own thread instead of building 4 GiB values (#1033).
#[cfg(test)]
fn max_length() -> usize {
    MAX_LENGTH.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    pub(crate) static MAX_LENGTH: std::cell::Cell<usize> = const { std::cell::Cell::new(u32::MAX as usize) };
}

#[cold]
#[inline(never)]
fn too_long(len: usize) -> ! {
    panic!("a heap object of {len} bytes or elements passes the 4 GiB limit of its length")
}

#[inline]
pub fn kind(header: u64) -> u8 {
    header as u8
}
#[inline]
pub fn payload(header: u64) -> u32 {
    (header >> 32) as u32
}
#[inline]
pub(crate) fn element_repr(header: u64) -> Repr {
    Repr::from_bits((header >> 9) & 3)
}

/// Rust data owned by a heap object, traced like fields and dropped with it.
pub trait Payload: std::any::Any + std::fmt::Debug {
    /// Report every word this payload keeps alive.
    fn trace(&self, _visit: &mut dyn FnMut(Word, Repr)) {}
    /// Rust memory this payload owns beyond its own struct (#331): tree
    /// nodes, vector capacity, owned key data. An estimate for the collection
    /// trigger, not a measurement; heap words it refers to are not counted.
    fn external_bytes(&self) -> usize {
        0
    }
    fn as_any(&self) -> &dyn std::any::Any;
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any;
    /// The payload's type, for the allocation counts of `--stats`.
    fn kind_name(&self) -> &'static str {
        std::any::type_name::<Self>()
    }
}

/// The owning fat pointer lives in the GC cell (#436). Only the header's
/// offset is fixed: Rust reads/writes the entire typed owner, including its
/// metadata and `Option` discriminant. No trait-object layout is assumed.
/// `None` is a retired payload; free cells are never read as `PayloadCell`.
#[repr(C)]
struct PayloadCell {
    header: u64,
    owner: Option<Box<dyn Payload>>,
}

const PAYLOAD_WORDS: usize = size_of::<PayloadCell>().div_ceil(size_of::<Word>());
// Pages and their cell strides are aligned for u64, including every owner.
const _: () = assert!(align_of::<PayloadCell>() <= align_of::<u64>());

/// Field representations of objects, closures and async frames, by index.
#[derive(Debug, Default, Clone)]
pub struct Layouts {
    pub objects: Vec<Vec<Repr>>,
    pub closures: Vec<Vec<Repr>>,
    pub frames: Vec<Vec<Repr>>,
}

/// A slot that can contain a pointer. Keep `Int`: its word can be a BigInt.
/// Indices are in words after the header, just like the full layouts.
pub(crate) use okkama_sparrow::layout::TraceSlot;

/// Built once from the final layouts, including runtime-specific overrides.
/// Boxed slices have no spare capacity and are never changed during collection.
#[derive(Debug)]
struct TraceLayouts {
    objects: Box<[Box<[TraceSlot]>]>,
    closures: Box<[Box<[TraceSlot]>]>,
    frames: Box<[Box<[TraceSlot]>]>,
}

impl TraceLayouts {
    fn new(layouts: &Layouts) -> Self {
        fn descriptors(layouts: &[Vec<Repr>]) -> Box<[Box<[TraceSlot]>]> {
            layouts.iter().map(|layout| {
                // Count first to allocate exactly once per nonempty descriptor.
                let mut slots = Vec::with_capacity(layout.iter().filter(|&&repr| repr != Repr::Raw).count());
                slots.extend(layout.iter().enumerate().filter_map(|(index, &repr)| {
                    (repr != Repr::Raw).then_some(TraceSlot { index, repr })
                }));
                slots.into_boxed_slice()
            }).collect()
        }
        Self {
            objects: descriptors(&layouts.objects),
            closures: descriptors(&layouts.closures),
            frames: descriptors(&layouts.frames),
        }
    }
}

/// The free cells of a page that a sweep left (#522, #1114): a chain from `head`, or, when the page held no
/// live cell by the liveness map, the whole page unthreaded from `head` (its base), threaded when the
/// allocator takes it.
#[derive(Debug, Clone, Copy)]
struct Reserved {
    head: Word,
    bytes: usize,
    page: u32,
    threaded: bool,
}

/// #1114: which 4 KiB granules of the pages' address span hold a marked cell, set by marking. A general page
/// whose granules are all clear held no live cell: the sweep takes it back whole without reading a cell. A
/// granule shared with a neighbouring page or a large object only makes a page look live (it is walked).
#[derive(Debug, Default)]
struct Liveness {
    lo: Word,
    map: Vec<u8>,
    /// Off when the span is larger than the cap: the sweep walks every page.
    on: bool,
}
const GRANULE_SHIFT: u32 = 12;
/// The largest map, in granules (4 GiB of span); past it the collection walks every page.
const LIVENESS_GRANULES: usize = 1 << 20;

impl Liveness {
    /// Clear for a collection over `pages`.
    fn reset(&mut self, pages: &[Page]) {
        self.map.clear();
        self.on = false;
        let Some(lo) = pages.iter().map(|page| page.memory.as_ptr() as Word).min() else { return };
        let hi = pages.iter().map(|page| page.memory.as_ptr() as Word + (page.memory.len() * 8) as Word).max().unwrap_or(lo);
        let lo = lo >> GRANULE_SHIFT << GRANULE_SHIFT;
        let granules = ((hi - lo) >> GRANULE_SHIFT) as usize + 1;
        if granules > LIVENESS_GRANULES {
            return;
        }
        self.lo = lo;
        self.map.resize(granules, 0);
        self.on = true;
        okkama_devtrace::count!("gc", "liveness map granules", granules);
        okkama_devtrace::count!("gc", "liveness map page granules", (pages.len() * PAGE_BYTES) >> GRANULE_SHIFT);
    }

    /// No marked cell in `bytes` from `base`? Only a page inside the map can say yes (#1200): with the map off,
    /// `lo` is a previous collection's, and a page outside it (below `lo`, or taken after `reset`) is walked.
    fn clear(&self, base: Word, bytes: usize) -> bool {
        if !self.on || base < self.lo || bytes == 0 {
            return false;
        }
        let first = ((base - self.lo) >> GRANULE_SHIFT) as usize;
        let last = ((base + bytes as Word - 1 - self.lo) >> GRANULE_SHIFT) as usize;
        self.map.get(first..=last).is_some_and(|granules| granules.iter().all(|&granule| granule == 0))
    }
}

/// What marking writes to: the worklist, the long element runs still to mark, and the liveness map.
struct Marker<'a> {
    worklist: &'a mut Vec<Word>,
    /// #1185: elements of long arrays and builder buffers not yet marked, as (address of the next slot, slots
    /// left, their representation). Marking takes [`MARK_SLICE`] of them at a time, so the worklist holds one
    /// slice's objects and what they reach, not every element of every live array at once.
    slices: &'a mut Vec<(Word, usize, Repr)>,
    lo: Word,
    map: &'a mut [u8],
    /// #1186: elements traced (whole arrays, builder buffers and runs), and elements scanned for [`SMALLS`].
    traced: u64,
    scanned: u64,
    smalls_set: u64,
    /// #1186: arrays may be marked SMALLS (`SPARROW_CORE_SMALLS`).
    smalls: bool,
    /// #1186: count the elements traced (statistics or devtrace on): a read of each popped header otherwise saved.
    counting: bool,
    /// #1186: re-scan every SMALLS array met (debug builds, collector stress): any even word is a violation.
    verify_smalls: bool,
}

/// #1185: the elements a long array or builder buffer queues at a time while marking. Queuing all of them made the
/// worklist as long as the live arrays (2 MB at 260 000 elements, 08-roles), kept for the life of the heap.
const MARK_SLICE: usize = 256;

#[derive(Debug)]
struct Page {
    class: usize,
    /// #1328: a raw block, not a `Box`: its cells are addressed by integer `Word`s.
    memory: Block,
    /// Stable identity (indices shift when empty pages are freed).
    id: u32,
    /// #538: the page held no live cell at the last sweep, which left these free cells. While no allocation
    /// takes them, the next sweep keeps them without looking at the page.
    idle: Option<Reserved>,
}

/// #1328: heap memory addressed by integer `Word`s (the collector, the allocator and machine code): a raw
/// allocation of `words` u64s with `Layout::array::<u64>(words)`, freed by its drop. A `Box<[u64]>` is retagged as
/// unique whenever it moves or is reborrowed, and that invalidates the integer addresses taken from it under Rust's
/// aliasing models (Miri's Stacked and Tree Borrows); a raw allocation has no owner but its exposed address. The
/// interpreter's register chunks are blocks too (#1329).
#[derive(Debug)]
pub(crate) struct Block {
    base: Word,
    words: usize,
    /// #1300: a large `@byte` array's pin while an extension holds it (`Heap::pin_bytes`). Kept on the block, not
    /// in a list of the heap's own: the heap sits in `Runtime`'s hot part, whose size is pinned.
    pin: Option<std::sync::Arc<BytePin>>,
}

impl Block {
    fn layout(words: usize) -> std::alloc::Layout {
        std::alloc::Layout::array::<u64>(words).expect("heap block size")
    }

    /// `words` (at least one) words, zeroed or uninitialised.
    pub(crate) fn new(words: usize, zeroed: bool) -> Self {
        assert!(words > 0, "an empty heap block");
        let layout = Self::layout(words);
        // SAFETY: a non-zero layout.
        let pointer = unsafe { if zeroed { std::alloc::alloc_zeroed(layout) } else { std::alloc::alloc(layout) } };
        if pointer.is_null() {
            std::alloc::handle_alloc_error(layout);
        }
        // The cast exposes the allocation's provenance: every access goes through this integer address.
        Self { base: pointer as Word, words, pin: None }
    }

    /// `words` uninitialised words, or `None` when the allocator has no memory (#1300: an extension's request).
    pub(crate) fn try_new(words: usize) -> Option<Self> {
        if words == 0 { return None; }
        let layout = std::alloc::Layout::array::<u64>(words).ok()?;
        // SAFETY: a non-zero layout.
        let pointer = unsafe { std::alloc::alloc(layout) };
        (!pointer.is_null()).then(|| Self { base: pointer as Word, words, pin: None })
    }

    /// Shrink to `words` (at most its length) words, in place or by one move; the first `words` are kept.
    pub(crate) fn shrink(&mut self, words: usize) {
        assert!(words > 0 && words <= self.words, "a block shrinks");
        if words == self.words { return; }
        let size = Self::layout(words).size();
        // SAFETY: allocated with `layout(self.words)`; a non-zero smaller size.
        let moved = unsafe { std::alloc::realloc(self.base as *mut u8, Self::layout(self.words), size) };
        if moved.is_null() {
            std::alloc::handle_alloc_error(Self::layout(words));
        }
        self.base = moved as Word;
        self.words = words;
    }

    /// Take over a raw allocation of `words` words.
    /// # Safety
    /// `base` came from the global allocator with `Layout::array::<u64>(words)`, and nothing else frees it.
    unsafe fn from_raw(base: Word, words: usize) -> Self {
        debug_assert!(words > 0 && base != 0 && base.is_multiple_of(8));
        Self { base, words, pin: None }
    }

    fn as_ptr(&self) -> *const u64 {
        self.base as *const u64
    }

    pub(crate) fn as_mut_ptr(&mut self) -> *mut u64 {
        self.base as *mut u64
    }

    /// Its length in words.
    pub(crate) fn len(&self) -> usize {
        self.words
    }

    /// The header of the cell it holds (a large object).
    fn header(&self) -> u64 {
        // SAFETY: a live block whose first word is written before the block is kept.
        unsafe { *self.as_ptr() }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: allocated with this layout (`new`, `from_raw`); dropped once.
        unsafe { std::alloc::dealloc(self.base as *mut u8, Self::layout(self.words)) };
    }
}

/// #1149: copy `source` to `to`; a short piece by two overlapping word or half-word moves instead of a call to
/// memcpy (most pieces of split, replace and `+` are a few bytes).
///
/// SAFETY: `to` has room for `source.len()` bytes and does not overlap `source`.
#[inline(always)]
pub(crate) unsafe fn copy_text(source: &[u8], to: *mut u8) {
    let (from, length) = (source.as_ptr(), source.len());
    unsafe {
        match length {
            0 => {}
            1..=3 => {
                *to = *from;
                *to.add(length / 2) = *from.add(length / 2);
                *to.add(length - 1) = *from.add(length - 1);
            }
            4..=7 => {
                let (head, tail) = (from.cast::<u32>().read_unaligned(), from.add(length - 4).cast::<u32>().read_unaligned());
                to.cast::<u32>().write_unaligned(head);
                to.add(length - 4).cast::<u32>().write_unaligned(tail);
            }
            8..=16 => {
                let (head, tail) = (from.cast::<u64>().read_unaligned(), from.add(length - 8).cast::<u64>().read_unaligned());
                to.cast::<u64>().write_unaligned(head);
                to.add(length - 8).cast::<u64>().write_unaligned(tail);
            }
            _ => std::ptr::copy_nonoverlapping(from, to, length),
        }
    }
}

/// An integer read from a word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Integer<'a> {
    Small(i64),
    Big(&'a BigInt),
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HeapStats {
    pub collections: usize,
    /// Bytes allocated since the start, and the live bytes after each
    /// collection added up (their mean is the typical live heap).
    pub allocated_bytes: usize,
    pub live_sum: usize,
    pub live_bytes: usize,
    pub pages: usize,
    pub large: usize,
    /// Rust memory owned by heap objects (payloads, big integer digits;
    /// estimated, #331) and the native memory extension states declare
    /// (#1324): charged since the start, and owned by the objects alive
    /// after the last collection.
    pub external_allocated_bytes: usize,
    pub external_live_bytes: usize,
    /// Collections triggered mostly by that memory rather than by heap cells.
    pub external_collections: usize,
    /// #1185: high-water marks of the heap's own memory.
    pub peaks: HeapPeaks,
    /// #1186: array elements traced by all collections, elements scanned for [`SMALLS`], and arrays marked small.
    pub elements_traced: u64,
    pub elements_scanned: u64,
    pub smalls_set: u64,
    /// #1186: large builder buffers moved by a resize, the bytes copied, and hinted room unused at a finish.
    pub large_moves: u64,
    pub large_bytes_moved: u64,
    pub hinted_unused: u64,
    /// #1300: bytes of the large `@byte` values extensions hold pinned now (retained views for jobs).
    pub pinned_bytes: usize,
}

/// #1185: the most memory each part of the heap held at once, for `--stats`: with the process's footprint they
/// say where a program's memory went.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct HeapPeaks {
    /// Pages of small cells, in use or kept empty.
    pub page_bytes: usize,
    /// Empty pages a sweep kept for the next cycle.
    pub empty_pages_kept: usize,
    /// Large objects and large builder buffers.
    pub large_bytes: usize,
    /// The mark work list and the element runs still to mark, by their capacity.
    pub mark_bytes: usize,
    /// The liveness map (#1114).
    pub liveness_bytes: usize,
}

/// #1185: the heap's cold bookkeeping.
#[derive(Debug, Default)]
pub(crate) struct HeapMemory {
    /// #1114: general pages the sweeps took back whole by the liveness map, without reading a cell.
    pub(crate) dead_pages_unread: u64,
    peaks: HeapPeaks,
    /// #1186: array elements the collections traced, and scanned for [`SMALLS`]; arrays marked small.
    elements_traced: u64,
    elements_scanned: u64,
    smalls_set: u64,
    /// #1186: large builder buffers that moved when resized, and the bytes they copied; hinted room a builder did
    /// not use at its finish (elements).
    large_moves: u64,
    large_bytes_moved: u64,
    pub(crate) hinted_unused: u64,
}

/// #1300: the extensions' retained views of one large packed `@byte` (`bytes_retain`), counted. While one is held
/// the heap keeps the array as a root; `release` (any thread, once per view) ends one, and after the last the heap
/// drops the pin at the next collection. When the heap is dropped with a view still held, the array's block moves
/// into the pin, which frees it at the last `release`: a job that outlives its runtime never reads freed memory.
#[derive(Debug, Default)]
pub struct BytePin { state: std::sync::Mutex<PinState> }
#[derive(Debug, Default)]
struct PinState { holders: usize, owned: Option<Block> }
impl BytePin {
    fn lock(&self) -> std::sync::MutexGuard<'_, PinState> { self.state.lock().unwrap_or_else(|e| e.into_inner()) }
    /// Ends one view: its bytes may not be read after it. After the last, frees the block if the heap is gone.
    pub fn release(&self) {
        let owned = {
            let mut state = self.lock();
            state.holders = state.holders.saturating_sub(1);
            if state.holders == 0 { state.owned.take() } else { None }
        };
        drop(owned);
    }
    pub fn is_released(&self) -> bool { self.lock().holders == 0 }
    /// The pin owns its array's block (its heap was dropped while it was held), for tests.
    pub fn owns_block(&self) -> bool { self.lock().owned.is_some() }
}

/// #1300: a block an extension writes on any thread and the heap later adopts as a large packed `@byte`
/// (`bytes_alloc`, `bytes_finish`): the layout of a large array cell (header word, then bytes), from the global
/// allocator, outside the heap until adopted. Dropping it frees it (`bytes_discard`).
#[derive(Debug)]
pub struct ByteBlock { memory: Block, capacity: usize }
impl ByteBlock {
    /// A writable block for `capacity` bytes, if that is a large array; `None` for a small one (copy it with
    /// `allocate_bytes`), past the length limit, or when the allocator has no memory.
    pub fn new(capacity: usize) -> Option<Self> {
        if capacity > u32::MAX as usize { return None; }
        let words = 1 + capacity.div_ceil(8);
        Heap::class_of(words).is_none().then_some(())?;
        let memory = Block::try_new(words)?;
        Some(Self { memory, capacity })
    }
    pub fn capacity(&self) -> usize { self.capacity }
    /// Whether `len` bytes make a large array (a block); a small one is copied into a cell.
    pub fn is_large(len: usize) -> bool { Heap::class_of(1 + len.div_ceil(8)).is_none() }
    /// Where the bytes go: `capacity` bytes, uninitialised until written.
    pub fn data(&mut self) -> *mut u8 { self.memory.as_mut_ptr().cast::<u8>().wrapping_add(8) }
}

#[derive(Debug)]
pub struct Heap {
    // Neither table may be replaced independently: stale indices could lose roots.
    layouts: Layouts,
    trace_layouts: TraceLayouts,
    /// Per object descriptor (#528): two hidden words (serial, owner) after the fields hold its resource identity.
    identity_words: Vec<bool>,
    /// #1168: the shared empty and fieldless values.
    canonical: Canonical,
    pages: Vec<Page>,
    /// Free list heads per class; a free cell's second word links the next.
    free: [Word; CELL_WORDS.len()],
    /// The free cells of the last sweep, per class: one chain per page and
    /// its bytes (#522). A sweep leaves the free lists empty; when one runs
    /// dry, the next chain becomes the list and its bytes count as
    /// allocated, as a new page does. Machine code pops cells inline,
    /// uncounted, so without this a program that recycles its garbage
    /// reused every swept cell before a collection could come, then grew
    /// by new pages every cycle.
    reserve: [Vec<Reserved>; CELL_WORDS.len()],
    /// #1114: set by marking, read by the sweep.
    liveness: Liveness,
    /// Pages whose reserved chain an allocation took since the last sweep (#538).
    touched: std::collections::HashSet<u32>,
    next_page: u32,
    /// Pages the sweeps kept idle without walking them (#538), for tests and statistics.
    pub(crate) idle_pages_kept: u64,
    /// #1185: cold bookkeeping, boxed in the slot `dead_pages_unread` had (the runtime's hot part, the heap first,
    /// is pinned: `runtime::layout_tests`).
    pub(crate) memory: Box<HeapMemory>,
    /// #1185: long arrays and builder buffers are marked a slice at a time (`SPARROW_CORE_MARK_SLICES=0`: whole).
    mark_slices: bool,
    /// #1186: flat int arrays without pointers become collector leaves (`SPARROW_CORE_SMALLS=0`: off).
    smalls: bool,
    large: Vec<Block>,
    /// Bytes of the large objects, live or not yet swept.
    large_bytes: usize,
    /// Allocation pressure since the last collection, in two parts (#331):
    /// heap cells (pages and large objects) and Rust memory owned by heap
    /// objects (payloads as they are made or grow, big integer digits). A
    /// collection is due when their sum reaches `threshold`.
    allocated: usize,
    external: usize,
    /// The live heap after the last collection: its cells (`live`) plus the
    /// Rust memory its objects own (`external_live`, recomputed by every
    /// sweep). It sets the next threshold, so a heap of large live maps does
    /// not collect over and over for nothing.
    threshold: usize,
    /// Payloads of finished array builders, for the next builder (#503):
    /// a `map` or `filter` then allocates no Rust memory, releases nothing
    /// in the sweep and brings no collection closer. The owning box moves
    /// between the pool and a PAYLOAD cell without another Rust allocation.
    spare: Vec<Box<dyn Payload>>,
    /// #1171: buffers builders left (outgrown, or copied from at `finish`), as (capacity, buffer), for the next
    /// builders until the next collection, which drops them (nothing refers to them, so the sweep frees them).
    spare_buffers: Vec<(usize, Word)>,
    /// #1171: large builder buffers, as (address, words): raw allocations that grow and shrink in place (realloc)
    /// instead of leaving a garbage buffer per doubling; `finish` hands a buffer to `large` as its array. Swept like
    /// large objects.
    builder_large: Vec<(Word, usize)>,
    live: usize,
    external_live: usize,
    collections: usize,
    external_collections: usize,
    allocated_before: usize,
    external_before: usize,
    /// Persistent map nodes allocated by this thread when the last
    /// collection ended (`maps::node_memory`): their growth since is
    /// pressure, their live bytes part of `external_live`.
    nodes_at_collection: usize,
    /// #1175: this thread's map node counters (`maps::node_memory`), read by every not-due check.
    node_counters: *const std::cell::Cell<(usize, usize)>,
    live_sum: usize,
    worklist: Vec<Word>,
    /// Objects whose death must be reported (resource identities).
    watched: crate::word::FastSet<Word>,
    /// Watched objects reclaimed by the last sweeps, until taken.
    released: Vec<Word>,
    /// Growth checks against a memory budget (`budget`).
    pub watch: Option<crate::budget::Watch>,
    /// Collector stress (`SPARROW_CORE_GC_STRESS`): collect at every safepoint
    /// and poison reclaimed cells, so a value kept alive by mistake fails at
    /// once instead of after a reuse.
    stress: bool,
    /// `SPARROW_CORE_GC_AGES=1` (#919): the cells live after the previous collection, for the age census.
    ages: Option<Ages>,
    /// Code point positions of recently indexed non-ASCII strings.
    positions: Positions,
    /// Allocations made by the runtime (not inline by machine code), by
    /// kind, and the time spent collecting — when statistics are on (#55).
    pub allocations: Option<Box<Allocations>>,
}

/// Code point positions of a few recently indexed non-ASCII strings (#52):
/// the number of code points, and the byte offset of the last code point
/// index reached. Indexing near it walks from there, so `size()` in a loop
/// and slicing one code point after another are linear, not quadratic.
/// Strings are immutable and freed only by a collection, which clears it.
/// The longest unused gives its place away, a short one before a long one, so
/// a text a program keeps coming back to stays while it measures other strings
/// in between (#1564).
#[derive(Debug)]
struct Positions {
    entries: [Position; 4],
    /// The entries' numbers, the last used first.
    recent: [u8; 4],
    /// Whether an entry is free or has a string of at most [`SHORT_BYTES`].
    short: [bool; 4],
}

impl Default for Positions {
    fn default() -> Self {
        Self { entries: Default::default(), recent: [0, 1, 2, 3], short: [true; 4] }
    }
}

/// A string of at most this many bytes is short: to walk it again is cheap.
const SHORT_BYTES: usize = 64;

#[derive(Debug, Default, Clone, Copy)]
struct Position {
    string: Word,
    count: Option<usize>,
    char: usize,
    byte: usize,
}

impl Positions {
    /// The count of `string` when it is the last one used.
    #[inline]
    fn last_count(&self, string: Word) -> Option<usize> {
        let last = &self.entries[usize::from(self.recent[0])];
        if last.string == string { last.count } else { None }
    }

    fn entry(&mut self, string: Word, short: bool) -> &mut Position {
        let rank = self.recent.iter().position(|&at| self.entries[usize::from(at)].string == string);
        let rank = rank.unwrap_or_else(|| {
            let spare = self.recent.iter().rposition(|&at| self.short[usize::from(at)]);
            let rank = spare.unwrap_or(self.recent.len() - 1);
            let at = usize::from(self.recent[rank]);
            self.entries[at] = Position { string, ..Position::default() };
            self.short[at] = short;
            rank
        });
        self.recent[..=rank].rotate_right(1);
        &mut self.entries[usize::from(self.recent[0])]
    }
}

/// Runtime allocations by kind: count and bytes; collection time.
#[derive(Debug, Default)]
pub struct Allocations {
    /// (kind, object descriptor or 0) → (count, bytes).
    pub kinds: std::collections::BTreeMap<(&'static str, u32), (u64, u64)>,
    /// Objects alive after the last collection, by kind and descriptor:
    /// (count, bytes). A census for leak hunting (`--stats`).
    pub live: std::collections::BTreeMap<(&'static str, u32), (u64, u64)>,
    /// The sweep's census (#918): (count, bytes) per cell kind (indices below 256) and per object descriptor
    /// (256 + descriptor), two additions per live cell; `live` is filled from it once per collection.
    live_dense: Vec<(u64, u64)>,
    pub collection_nanos: u64,
    /// The two phases of collections: marking from the roots, and the sweep.
    pub mark_nanos: u64,
    pub sweep_nanos: u64,
    /// Time of the runtime's own work around collections (`Runtime::safepoint`).
    pub around_nanos: u64,
}

/// The census name of a header's kind.
fn kind_name(kind: u8) -> &'static str {
    match kind {
        OBJECT => "object",
        STRING => "string",
        ARRAY => "array",
        BIGINT => "bigint",
        PAYLOAD => "payload",
        CLOSURE => "closure",
        FRAME => "frame",
        BUILDER => "builder",
        _ => "other",
    }
}

/// The age census of `SPARROW_CORE_GC_AGES` (#919): the cells live after the previous collection, and the last
/// collection's [old live, young live, old dead, young dead, mutable live] as (cells, bytes).
#[derive(Debug, Default)]
struct Ages {
    collections: u64,
    old: std::collections::HashSet<Word>,
    last: [(u64, u64); 5],
}

/// One live cell in the sweep's census (#918): an array slot, not a map entry per cell.
#[inline]
fn census(dense: &mut Vec<(u64, u64)>, header: u64, bytes: usize) {
    let index = if kind(header) == OBJECT { 256 + payload(header) as usize } else { kind(header) as usize };
    if index >= dense.len() {
        dense.resize(index + 1, (0, 0));
    }
    let slot = &mut dense[index];
    slot.0 += 1;
    slot.1 += bytes as u64;
}

/// The census as the statistics report it: (kind name, descriptor or 0) → (count, bytes).
fn census_map(dense: &[(u64, u64)], live: &mut std::collections::BTreeMap<(&'static str, u32), (u64, u64)>) {
    live.clear();
    for (index, &(count, bytes)) in dense.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let key = if index >= 256 { (kind_name(OBJECT), (index - 256) as u32) } else { (kind_name(index as u8), 0) };
        live.insert(key, (count, bytes));
    }
}

impl Heap {
    #[inline]
    pub(crate) fn counted(&mut self, kind: &'static str, descriptor: u32, words: usize) {
        if let Some(allocations) = &mut self.allocations {
            let entry = allocations.kinds.entry((kind, descriptor)).or_default();
            entry.0 += 1;
            entry.1 += words as u64 * 8;
        }
    }

    pub fn new(layouts: Layouts) -> Self {
        Self {
            trace_layouts: TraceLayouts::new(&layouts),
            identity_words: Vec::new(),
            canonical: Canonical::default(),
            layouts,
            pages: Vec::new(),
            free: [0; CELL_WORDS.len()],
            reserve: std::array::from_fn(|_| Vec::new()),
            liveness: Liveness::default(),
            touched: std::collections::HashSet::new(),
            next_page: 0,
            idle_pages_kept: 0,
            memory: Box::default(),
            mark_slices: true,
            smalls: true,
            large: Vec::new(),
            large_bytes: 0,
            allocated: 0,
            external: 0,
            threshold: COLLECTION_FLOOR,
            spare: Vec::new(),
            spare_buffers: Vec::new(),
            builder_large: Vec::new(),
            live: 0,
            external_live: 0,
            collections: 0,
            external_collections: 0,
            allocated_before: 0,
            external_before: 0,
            nodes_at_collection: 0,
            node_counters: crate::maps::node_memory_cell(),
            live_sum: 0,
            worklist: Vec::new(),
            watched: crate::word::FastSet::default(),
            released: Vec::new(),
            watch: None,
            positions: Positions::default(),
            allocations: None,
            stress: false,
            ages: crate::env_switch::enabled("SPARROW_CORE_GC_AGES").then(Default::default),
        }
    }



    /// Full layouts for allocation and resource walks. Read-only so the
    /// collector's precomputed descriptors cannot become stale.
    pub fn layouts(&self) -> &Layouts {
        &self.layouts
    }

    /// Allocation-triggered collection is proportional to the live heap.
    #[inline]
    pub fn needs_collection(&self) -> bool {
        self.allocated + self.external + self.node_growth() >= self.threshold
    }

    /// What this heap holds now, the measure of a runtime's own memory
    /// budget (#269): its pages and large objects, the Rust memory its
    /// objects owned after the last collection, and what has been charged
    /// since (garbage among it until the next collection).
    pub fn held_bytes(&self) -> usize {
        self.pages.len() * PAGE_BYTES + self.large_bytes + self.external_live + self.external + self.node_growth()
    }

    // #1324: native memory that live host resources declare (extension states' `bytes`). No heap object owns it,
    // so no sweep finds it; the host keeps the total of what is alive, out of the runtime's hot part (the heap
    // has no field for it), and the heap counts it as the Rust memory of its objects: pressure in `external`
    // until a collection, then in `external_live` (what it holds and the next threshold) until freed.

    /// #1324: `bytes` of native memory a host resource declares and holds until [`Heap::free_native`]: pressure
    /// now, as a payload's owned memory is when it is made. Returns the epoch to give back to `free_native`.
    pub fn hold_native(&mut self, bytes: usize) -> usize {
        self.external += bytes;
        self.collections
    }

    /// #1324: a host resource declared in `epoch` ([`Heap::hold_native`]) freed its `bytes`. Made since the last
    /// collection, they leave the pressure as freed memory does ([`Heap::discharge_external`]); otherwise what the
    /// last collection found alive ([`Heap::settle_native`]), and the threshold with it.
    pub fn free_native(&mut self, bytes: usize, epoch: usize) {
        if epoch == self.collections {
            self.external = self.external.saturating_sub(bytes);
        } else {
            self.external_live -= bytes;
            self.reset_threshold();
        }
    }

    /// #1324: after a collection, once the host has dropped what died in it, `bytes` of native memory are alive:
    /// held from now on, not pressure, and part of the next threshold. Exact as a sweep is: `external_live` was
    /// recomputed without them.
    pub fn settle_native(&mut self, bytes: usize) {
        self.external_live += bytes;
        self.reset_threshold();
    }

    /// The threshold a collection sets from what it found alive; zero under stress.
    fn reset_threshold(&mut self) {
        self.threshold = if self.stress { 0 } else { (self.live + self.external_live).max(COLLECTION_FLOOR) };
    }

    /// Bytes of persistent map nodes allocated since the last collection.
    #[inline]
    fn node_growth(&self) -> usize {
        // SAFETY: the counter cell of the thread that made this heap, which the heap never leaves (the pointer
        // makes it !Send), valid while that thread runs.
        let (allocated, _) = unsafe { (*self.node_counters).get() };
        allocated.saturating_sub(self.nodes_at_collection)
    }

    /// Charge Rust memory that a heap object owns and just took on (a
    /// payload that grew). Nothing collects here: the next safepoint does.
    pub fn charge_external(&mut self, bytes: usize) {
        self.external += bytes;
    }

    /// Rust memory charged since the last collection and already freed: a
    /// builder's buffer when it finishes. It no longer brings the next
    /// collection closer (#503).
    pub fn discharge_external(&mut self, bytes: usize) {
        self.external = self.external.saturating_sub(bytes);
    }

    /// Collector stress: a zero threshold makes every safepoint collect. Turning it off restores the threshold
    /// a collection would set, from the live heap of the last one (#720).
    /// #919 go/no-go: after marking, before the sweep, classify every allocated cell by whether it was live after
    /// the previous collection (old) and whether it is marked now (live), and the live mutable cells (frames,
    /// buffers, payloads) a sticky-mark minor collection would have to scan as roots. One line per collection
    /// on stderr; a measurement pass, off unless `SPARROW_CORE_GC_AGES=1`.
    fn age_census(&mut self) {
        let Some(Ages { collections, old, last }) = self.ages.as_mut() else { return };
        *collections += 1;
        let mut next = std::collections::HashSet::new();
        // [old live, young live, old dead, young dead, mutable live] as (cells, bytes)
        let mut counts = [(0u64, 0u64); 5];
        let mut add = |slot: usize, bytes: usize| {
            counts[slot].0 += 1;
            counts[slot].1 += bytes as u64;
        };
        let mut visit = |address: Word, header: u64, bytes: usize, next: &mut std::collections::HashSet<Word>| {
            if kind(header) == FREE {
                return;
            }
            let was_old = old.contains(&address);
            if header & MARK != 0 {
                next.insert(address);
                add(if was_old { 0 } else { 1 }, bytes);
                let mutable = match kind(header) {
                    FRAME | PAYLOAD | BUILDER => true,
                    ARRAY => header & BUFFER != 0,
                    _ => false,
                };
                if mutable {
                    add(4, bytes);
                }
            } else {
                add(if was_old { 2 } else { 3 }, bytes);
            }
        };
        for page in &self.pages {
            // #1114: an unthreaded page not taken since holds only stale headers of cells already counted dead.
            if page.idle.is_some_and(|reserved| !reserved.threaded) && !self.touched.contains(&page.id) {
                continue;
            }
            let step = CELL_WORDS[page.class] * 8;
            let base = page.memory.as_ptr() as Word;
            for cell in 0..page.memory.len() * 8 / step {
                let address = base + (cell * step) as Word;
                // SAFETY: every cell of a page starts with a header.
                let header = unsafe { *(address as *const u64) };
                visit(address, header, step, &mut next);
            }
        }
        for memory in &self.large {
            visit(memory.as_ptr() as Word, memory.header(), memory.len() * 8, &mut next);
        }
        let [ol, yl, od, yd, ml] = counts;
        eprintln!(
            "; gc ages\t{collections}\told live {} {}\tyoung live {} {}\told dead {} {}\tyoung dead {} {}\tmutable live {} {}",
            ol.0, ol.1, yl.0, yl.1, od.0, od.1, yd.0, yd.1, ml.0, ml.1
        );
        *old = next;
        *last = counts;
    }

    pub fn set_stress(&mut self, on: bool) {
        self.stress = on;
        self.reset_threshold();
    }

    /// Report the death of `object` through [`Heap::take_released`].
    pub fn watch(&mut self, object: Word) {
        self.watched.insert(object);
    }
    pub fn take_released(&mut self) -> Vec<Word> {
        std::mem::take(&mut self.released)
    }

    pub fn stats(&self) -> HeapStats {
        HeapStats {
            collections: self.collections,
            allocated_bytes: self.allocated_before + self.allocated,
            live_sum: self.live_sum,
            live_bytes: self.live,
            pages: self.pages.len(),
            large: self.large.len(),
            external_allocated_bytes: self.external_before + self.external,
            external_live_bytes: self.external_live,
            external_collections: self.external_collections,
            peaks: self.memory.peaks,
            elements_traced: self.memory.elements_traced,
            elements_scanned: self.memory.elements_scanned,
            smalls_set: self.memory.smalls_set,
            large_moves: self.memory.large_moves,
            large_bytes_moved: self.memory.large_bytes_moved,
            hinted_unused: self.memory.hinted_unused,
            pinned_bytes: self.pinned_bytes(),
        }
    }

    /// #1185: off, a long array is traced whole, every element queued at once (the A/B switch).
    pub fn set_mark_slices(&mut self, on: bool) {
        self.mark_slices = on;
    }

    /// #1186: off, no array is marked [`SMALLS`] and every int array is traced as before (the A/B switch).
    pub fn set_smalls(&mut self, on: bool) {
        self.smalls = on;
    }

    /// #1186: mark `array` [`SMALLS`] at birth, its elements known to be tagged small ints. An array that may not
    /// carry the bit (not flat, not Int, a buffer) is left as it is, in every build; debug builds check the
    /// elements.
    pub fn mark_smalls(&mut self, array: Word) {
        if !self.smalls {
            return;
        }
        // SAFETY: `array` is a live array cell; its header is read.
        let header = unsafe { *(array as *const u64) };
        if !smalls_eligible(header) {
            return;
        }
        debug_assert!(self.elements(array).iter().all(|&word| word & 1 == 1), "SMALLS on an array holding a pointer");
        // SAFETY: as above; the elements are all small ints, and none is written again.
        unsafe { set_smalls(array, &mut self.memory.smalls_set) };
    }

    /// #1186: is `array` marked [`SMALLS`]?
    pub fn is_smalls(&self, array: Word) -> bool {
        self.header_of(array) & SMALLS != 0
    }

    // ---- #1300: retained views and adopted blocks of large `@byte` values ----

    /// Pin a large packed byte array for an extension's job: it stays a root until the pin is released, and its
    /// bytes stay where they are (arrays never move, and a `@byte` is immutable). `None` for a small or unpacked
    /// array, which the caller copies.
    pub fn pin_bytes(&mut self, array: Word) -> Option<std::sync::Arc<BytePin>> {
        let header = self.header_of(array);
        if kind(header) != ARRAY || header & PACKED == 0 { return None; }
        let words = 1 + (payload(header) as usize).div_ceil(8);
        if Self::class_of(words).is_some() { return None; }
        // #1690: a version or a slice pins the block of its storage; bytes below a buffer's frontier never change.
        let storage = if header & SHARED != 0 { self.bytes_shared(array).0 } else { array };
        let block = self.large.iter_mut().find(|block| block.base == storage)?;
        // One pin per array, counting its views; a pin whose views all ended is replaced.
        let pin = match &block.pin {
            Some(pin) if !pin.is_released() => pin.clone(),
            _ => block.pin.insert(std::sync::Arc::default()).clone(),
        };
        pin.lock().holders += 1;
        okkama_devtrace::count!("runtime", "extension bytes pinned", payload(header));
        Some(pin)
    }

    /// The bytes of the arrays pinned and not released.
    pub fn pinned_bytes(&self) -> usize {
        self.large.iter().filter(|block| block.pin.as_ref().is_some_and(|pin| !pin.is_released()))
            .map(|block| payload(block.header() & !MARK) as usize).sum()
    }

    /// Pinned arrays now (released ones included until the next collection drops them), for tests.
    pub fn pins(&self) -> usize { self.large.iter().filter(|block| block.pin.is_some()).count() }

    /// Adopt `used` bytes of a written block as a `@byte`, without copying a large one: the block shrinks to the
    /// array's size (in place, or it moves once) and joins the large objects, as a finished builder buffer does.
    /// A small `used` is copied into a cell and the block freed. Panics if `used` exceeds the block's capacity.
    pub fn adopt_bytes(&mut self, block: ByteBlock, used: usize) -> Word {
        let ByteBlock { mut memory, capacity } = block;
        assert!(used <= capacity, "more bytes than the block holds");
        let words = 1 + used.div_ceil(8);
        if Self::class_of(words).is_some() {
            // SAFETY: the extension wrote the first `used` bytes.
            let bytes = unsafe { std::slice::from_raw_parts(memory.as_mut_ptr().cast::<u8>().add(8), used) };
            return self.allocate_bytes(bytes);
        }
        self.counted("bytes", 0, words);
        okkama_devtrace::count!("runtime", "heap words allocated", words);
        memory.shrink(words);
        let base = memory.as_mut_ptr();
        // SAFETY: `words` words: the header, the bytes the extension wrote, and the padding after them, zeroed as
        // `allocate_large_bytes` zeroes it (bytes used..8 * (words - 1) of the last word).
        unsafe {
            base.write(header(ARRAY, Repr::Raw, length(used)) | PACKED);
            let end = base.cast::<u8>().add(8 + used);
            std::ptr::write_bytes(end, 0, 8 * words - 8 - used);
        }
        self.adopt_large(memory)
    }

    /// Uninitialized storage of `words` words (header included); the caller
    /// writes the header and every word before the next collection.
    pub fn allocate(&mut self, words: usize) -> Word {
        okkama_devtrace::count!("runtime", "heap words allocated", words);
        let Some(class) = Self::class_of(words) else {
            return self.adopt_large(Block::new(words, true));
        };
        self.allocate_class(class)
    }

    /// Count and keep a large object. Its words are initialised (in Rust's sense; `allocate`'s caller still writes
    /// the header and its words): from here on the collector can see it.
    fn adopt_large(&mut self, mut memory: Block) -> Word {
        let bytes = memory.len() * 8;
        self.allocated += bytes;
        self.large_bytes += bytes;
        self.memory.peaks.large_bytes = self.memory.peaks.large_bytes.max(self.large_bytes);
        let held = self.held_bytes();
        if let Some(watch) = &mut self.watch {
            watch.grow(bytes, held);
        }
        let address = memory.as_mut_ptr() as Word;
        self.large.push(memory);
        address
    }

    /// Size class of an object of `words` words, if it is not large.
    pub fn class_of(words: usize) -> Option<usize> {
        // Bound the original count before indexing; no rounding, addition
        // or byte multiplication can overflow for even usize::MAX here.
        if words > SMALL_CLASS_LIMIT {
            return None;
        }
        Some(usize::from(CLASS_BY_WORDS[words]))
    }

    /// Address of the free-list head of a class, popped inline by machine code.
    pub(crate) fn free_head(&mut self, class: usize) -> *mut Word {
        &mut self.free[class]
    }

    /// Pop a cell of `class` from its free list, refilling it from the swept
    /// cells or, when there are none, with a new page.
    pub fn allocate_class(&mut self, class: usize) -> Word {
        okkama_devtrace::count!("runtime", "heap class allocations");
        if self.free[class] == 0 {
            match self.reserve[class].pop() {
                Some(Reserved { head, bytes, page, threaded }) => {
                    self.free[class] = if threaded { head } else { thread(head, bytes / 8, CELL_WORDS[class]) };
                    self.allocated += bytes;
                    self.touched.insert(page);
                }
                None => self.add_page(class),
            }
        }
        let cell = self.free[class];
        // SAFETY: free cells are at least two words inside a live page.
        self.free[class] = unsafe { *((cell + 8) as *const u64) };
        cell
    }

    /// Growth is counted in pages, swept chains and large objects, not
    /// cells: machine code pops free cells inline, and only an empty list
    /// reaches the heap.
    fn add_page(&mut self, class: usize) {
        self.allocated += PAGE_WORDS * 8;
        let held = self.held_bytes() + PAGE_BYTES;
        if let Some(watch) = &mut self.watch {
            watch.grow(PAGE_BYTES, held);
        }
        let size = CELL_WORDS[class];
        let mut memory = Block::new(PAGE_WORDS - PAGE_WORDS % size, true);
        let base = memory.as_mut_ptr() as Word;
        debug_assert_eq!(self.free[class], 0, "a page is added when the list is empty");
        self.free[class] = thread(base, memory.len(), size);
        self.next_page = self.next_page.wrapping_add(1);
        self.pages.push(Page { class, memory, id: self.next_page, idle: None });
        self.memory.peaks.page_bytes = self.memory.peaks.page_bytes.max(self.pages.len() * PAGE_BYTES);
    }

    // ---- objects ----

    /// #1122: other layouts for the same descriptors, before any frame of the old ones exists (a runtime choosing
    /// its engine: the interpreter's frames trace every register).
    pub(crate) fn relayout(&mut self, layouts: Layouts) {
        self.trace_layouts = TraceLayouts::new(&layouts);
        self.layouts = layouts;
    }

    /// #588: a session runtime's extension appends layouts; the existing ones are unchanged (checked by
    /// `Runtime::extend`), so the trace descriptors are rebuilt for the longer tables.
    pub(crate) fn extend_layouts(&mut self, layouts: Layouts) {
        debug_assert!(layouts.objects.starts_with(&self.layouts.objects));
        debug_assert!(layouts.closures.starts_with(&self.layouts.closures));
        debug_assert!(layouts.frames.starts_with(&self.layouts.frames));
        self.trace_layouts = TraceLayouts::new(&layouts);
        self.layouts = layouts;
    }

    /// #1168: which object types may share one instance of a fieldless value (`shareable_objects`).
    pub(crate) fn set_shareable(&mut self, shareable: Vec<bool>) {
        self.canonical.objects.resize(shareable.len(), None);
        self.canonical.shareable = shareable;
    }

    /// The one empty array of `repr` (an element `Repr`'s bits, or `runtime::ARRAY_BYTES` for a packed byte
    /// array), made on first use (#1168). No path writes a zero-length array in place.
    pub(crate) fn empty_array(&mut self, repr: u64) -> Word {
        if let Some(&(_, word)) = self.canonical.arrays.iter().find(|(r, _)| *r == repr) {
            return word;
        }
        let word = if repr == crate::runtime::ARRAY_BYTES { self.allocate_bytes(&[]) } else { self.allocate_array(Repr::from_bits(repr), &[]) };
        // #1183: an empty reference array holds nothing, for good.
        if repr != crate::runtime::ARRAY_BYTES && Repr::from_bits(repr) == Repr::Ref {
            self.set_inert(word);
        }
        // #1186: an empty int array holds no pointer, for good.
        if repr != crate::runtime::ARRAY_BYTES && Repr::from_bits(repr) == Repr::Int {
            self.mark_smalls(word);
        }
        self.canonical.arrays.push((repr, word));
        word
    }

    /// The one empty map of a key and value representation, made on first use (#1168): `map.new` without entries.
    /// A map builder is never this value (`mbuilder.put` changes its builder).
    pub(crate) fn empty_map(&mut self, key: Repr, value: Repr) -> Word {
        if let Some(&(_, word)) = self.canonical.maps.iter().find(|(kinds, _)| *kinds == (key, value)) {
            return word;
        }
        let map = crate::ops::MapValue { key, value, building: false, entries: Default::default(), owned: std::cell::Cell::new(Some(0)) };
        let word = self.allocate_payload(Box::new(map));
        // #1183: an empty map holds nothing, for good.
        self.set_inert(word);
        self.canonical.maps.push(((key, value), word));
        word
    }

    /// The one instance of a fieldless object of `descriptor`, when its type is shareable (#1168), made on first
    /// use; `None` for any other type, which is built as before.
    pub(crate) fn shared_object(&mut self, descriptor: u32) -> Option<Word> {
        let index = descriptor as usize;
        if !self.canonical.shareable.get(index).copied().unwrap_or(false) {
            return None;
        }
        if let Some(word) = self.canonical.objects[index] {
            return Some(word);
        }
        let words = self.object_words(descriptor, 0);
        let object = self.allocate(words);
        // SAFETY: a fresh cell of `words` words: the header, then words no layout traces, zeroed.
        unsafe {
            *(object as *mut u64) = header(OBJECT, Repr::Raw, descriptor);
            std::ptr::write_bytes((object + 8) as *mut u64, 0, words - 1);
        }
        self.canonical.objects[index] = Some(object);
        Some(object)
    }

    /// Declare which object descriptors carry their identity inline (#528).
    pub fn set_identity_words(&mut self, descriptors: Vec<bool>) {
        self.identity_words = descriptors;
    }

    /// The words an object of `descriptor` with `fields` fields occupies (#528: plus two identity words).
    #[inline]
    pub fn object_words(&self, descriptor: u32, fields: usize) -> usize {
        fields.max(1) + 1 + if self.identity_words.get(descriptor as usize).copied().unwrap_or(false) { IDENTITY_WORDS } else { 0 }
    }

    pub fn object_new(&mut self, descriptor: u32, fields: &[Word]) -> Word {
        let words = self.object_words(descriptor, fields.len());
        self.counted("object", descriptor, words);
        let object = self.allocate(words);
        // SAFETY: freshly allocated storage of fields.len() + 1 words.
        unsafe {
            *(object as *mut u64) = header(OBJECT, Repr::Raw, descriptor);
            std::ptr::copy_nonoverlapping(fields.as_ptr(), (object + 8) as *mut u64, fields.len());
        }
        object
    }


    /// SAFETY of the accessors below: `object` is a live object of the right
    /// kind and the index is within its layout, as the verifier guarantees.
    pub fn field(&self, object: Word, index: usize) -> Word {
        unsafe { *((object + 8 + index as Word * 8) as *const u64) }
    }
    /// Put `value` into a field for what it has. Only while nothing of the program runs: a debugger looks at what was (#1879).
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn exchange_field(&self, object: Word, index: usize, value: Word) -> Word {
        // SAFETY: a field of a live object, as for `set_field`.
        unsafe { std::ptr::replace((object + 8 + index as Word * 8) as *mut u64, value) }
    }
    pub fn set_field(&mut self, object: Word, index: usize, value: Word) {
        unsafe { *((object + 8 + index as Word * 8) as *mut u64) = value }
    }
    /// Set the walk mark of `object`; false when it was already set.
    pub fn visit(&mut self, object: Word) -> bool {
        // SAFETY: `object` is a live heap object.
        unsafe {
            let header = &mut *(object as *mut u64);
            let first = *header & VISITED == 0;
            *header |= VISITED;
            first
        }
    }
    pub fn unvisit(&mut self, object: Word) {
        // SAFETY: as in `visit`.
        unsafe { *(object as *mut u64) &= !VISITED }
    }
    /// Set header bits of `object`.
    pub fn set_header_bits(&mut self, object: Word, bits: u64) {
        // SAFETY: as in `visit`.
        unsafe {
            *(object as *mut u64) |= bits;
        }
    }

    pub fn clear_header_bits(&mut self, object: Word, bits: u64) {
        // SAFETY: as in `visit`.
        unsafe {
            *(object as *mut u64) &= !bits;
        }
    }
    /// #1183: make `container` [`INERT`], the bit's only writer; false when the switch is off or the container is
    /// not eligible: a reference array that is not a buffer, a closure, or a finished map or box payload. Checked in
    /// every build: a bit on any other cell (a buffer, a builder, a frame, a map builder, a payload written in place)
    /// would hide what it later holds.
    pub fn set_inert(&mut self, container: Word) -> bool {
        if !inert_enabled() {
            return false;
        }
        let eligible = self.inert_eligible(container);
        debug_assert!(eligible, "INERT refused on a cell of kind {} (header {:#x})", kind(self.header_of(container)), self.header_of(container));
        if eligible {
            // SAFETY: as in `visit`.
            unsafe { *(container as *mut u64) |= INERT };
        }
        eligible
    }

    /// #1183: may `container` carry [`INERT`]? A reference array that is not a buffer, a closure, or a finished map
    /// or box payload: the containers that never change after they are made.
    pub(crate) fn inert_eligible(&self, container: Word) -> bool {
        let header = self.header_of(container);
        match kind(header) {
            ARRAY => header & (PACKED | BUFFER) == 0 && header & (2 << 9) != 0 && !self.region_shaped(container),
            CLOSURE => true,
            PAYLOAD => {
                self.payload::<crate::ops::MapValue>(container).is_some_and(|map| !map.building)
                    || self.payload::<crate::ops::AnyBox>(container).is_some()
            }
            _ => false,
        }
    }

    /// #1183: is `array` (a reference array) a region, a packet or a lent holder: `[overflow, slot × REGION_SLOTS]`,
    /// written in place? Its overflow slot holds nothing or a `RegionValue`; no value array holds either (a value
    /// array has no unbound slot, and a `RegionValue` is never a value). A walk can meet one through a field of
    /// region type (eagerly made regions: the interpreter, `SPARROW_CORE_PLAIN`): it is walked every time, never
    /// indexed, summarized or inert.
    pub(crate) fn region_shaped(&self, array: Word) -> bool {
        let header = self.header_of(array);
        if kind(header) != ARRAY || payload(header) as usize != 1 + crate::failures::REGION_SLOTS || header & (SHARED | TRIE) != 0 {
            return false;
        }
        let overflow = self.field(array, 0);
        overflow == 0 || self.payload::<crate::failures::RegionValue>(overflow).is_some()
    }

    /// Mark `object` as having a resource identity ([`IDENTITY`]).
    pub fn mark_identity(&mut self, object: Word) {
        // SAFETY: as in `visit`.
        unsafe {
            *(object as *mut u64) |= IDENTITY;
        }
    }
    /// Set or clear the [`SUMMARY`] bit of `object`.
    pub fn summarized(&mut self, object: Word, on: bool) {
        // SAFETY: as in `visit`.
        unsafe {
            let header = &mut *(object as *mut u64);
            if on {
                *header |= SUMMARY;
            } else {
                *header &= !SUMMARY;
            }
        }
    }
    pub fn header_of(&self, object: Word) -> u64 {
        unsafe { *(object as *const u64) }
    }

    /// Did a collection reclaim the cell at `address`: free (or poison, under stress), or on a page the sweep
    /// took back whole by the liveness map and nothing has taken since (#1114: its cells keep stale headers until
    /// the allocator threads it)? For tests and diagnostics.
    pub fn is_reclaimed(&self, address: Word) -> bool {
        let header = self.header_of(address);
        if kind(header) == FREE || header == POISON {
            return true;
        }
        self.pages.iter().any(|page| {
            let base = page.memory.as_ptr() as Word;
            (base..base + (page.memory.len() * 8) as Word).contains(&address)
                && page.idle.is_some_and(|reserved| !reserved.threaded)
                && !self.touched.contains(&page.id)
        })
    }

    // ---- strings ----

    pub fn allocate_text(&mut self, text: &str) -> Word {
        self.allocate_text_of(&[text])
    }

    /// A flat string of `parts` in order, copied once.
    pub fn allocate_text_of(&mut self, parts: &[&str]) -> Word {
        self.allocate_text_with(parts, false)
    }

    /// [`Heap::allocate_text_of`] when the caller knows the parts are ASCII (`known_ascii`, from their flags):
    /// no byte is looked at twice (#1149).
    pub(crate) fn allocate_text_with(&mut self, parts: &[&str], known_ascii: bool) -> Word {
        let bytes: usize = parts.iter().map(|part| part.len()).sum();
        let words = 1 + bytes.div_ceil(8).max(1);
        self.counted("string", 0, words);
        let string = self.allocate(words);
        let ascii = known_ascii || parts.iter().all(|part| part.is_ascii());
        // SAFETY: room for the header and `bytes` bytes.
        unsafe {
            *(string as *mut u64) = header(STRING, Repr::Raw, length(bytes)) | if ascii { ASCII } else { 0 };
            let mut at = (string + 8) as *mut u8;
            for part in parts {
                copy_text(part.as_bytes(), at);
                at = at.add(part.len());
            }
        }
        string
    }

    /// #1149: a flat string of `bytes` bytes that `fill` writes (all of them), flagged ASCII when `ascii`.
    pub(crate) fn allocate_text_filled(&mut self, bytes: usize, ascii: bool, fill: impl FnOnce(&mut [u8])) -> Word {
        let words = 1 + bytes.div_ceil(8).max(1);
        self.counted("string", 0, words);
        let string = self.allocate(words);
        // SAFETY: room for the header and `bytes` bytes, written by `fill` before anything reads them.
        unsafe {
            *(string as *mut u64) = header(STRING, Repr::Raw, length(bytes)) | if ascii { ASCII } else { 0 };
            fill(std::slice::from_raw_parts_mut((string + 8) as *mut u8, bytes));
        }
        string
    }

    /// The texts of the strings in `array` with `separator` between them, as
    /// one flat string: the lengths are summed first and the bytes copied
    /// once into the new string, with no temporary (#447). None when the
    /// result would not fit the 4 GiB a string can hold.
    pub fn allocate_join(&mut self, array: Word, separator: Word) -> Option<Word> {
        // A trie's elements come as an owned copy, kept alive here; a flat or
        // shared array's are its own slots. Moving the copy does not move its
        // buffer, and an allocation neither moves nor frees heap objects.
        let (first, count, _copy) = match self.elements(array) {
            std::borrow::Cow::Borrowed(slots) => (slots.as_ptr(), slots.len(), None),
            std::borrow::Cow::Owned(copy) => (copy.as_ptr(), copy.len(), Some(copy)),
        };
        // SAFETY: see above; the slots stay valid until this returns.
        let items = unsafe { std::slice::from_raw_parts(first, count) };
        let (separator_at, separator_length) = self.text_bytes(separator);
        let mut bytes = separator_length.checked_mul(count.saturating_sub(1))?;
        let mut ascii = count < 2 || self.ascii_text(separator);
        for &item in items {
            bytes = bytes.checked_add(self.text_bytes(item).1)?;
            ascii = ascii && self.ascii_text(item);
        }
        if bytes > u32::MAX as usize {
            return None;
        }
        let words = 1 + bytes.div_ceil(8).max(1);
        self.counted("string", 0, words);
        let string = self.allocate(words);
        // SAFETY: room for the header and `bytes` bytes; the parts are other
        // strings, written once and never mutated.
        unsafe {
            *(string as *mut u64) = header(STRING, Repr::Raw, length(bytes)) | if ascii { ASCII } else { 0 };
            let mut at = (string + 8) as *mut u8;
            for (index, &item) in items.iter().enumerate() {
                if index != 0 {
                    std::ptr::copy_nonoverlapping(separator_at, at, separator_length);
                    at = at.add(separator_length);
                }
                let (from, length) = self.text_bytes(item);
                std::ptr::copy_nonoverlapping(from, at, length);
                at = at.add(length);
            }
        }
        Some(string)
    }

    /// Whether a string is all ASCII: its flag, or its bytes when the flag
    /// is not set (a view may leave it unset).
    fn ascii_text(&self, string: Word) -> bool {
        self.header_of(string) & ASCII != 0 || self.text(string).is_ascii()
    }

    /// The address of the first byte of a string and its length in bytes:
    /// inline in a flat string, in a text buffer for a [`SHARED`] one.
    fn text_bytes(&self, string: Word) -> (*const u8, usize) {
        let header = self.header_of(string);
        let first = if header & SHARED != 0 {
            // SAFETY: a shared string has three words.
            unsafe { *((string + 8) as *const u64) }
        } else {
            string + 8
        };
        (first as *const u8, payload(header) as usize)
    }

    // ---- text buffers (#255) ----

    /// A text buffer with room for `capacity` bytes (rounded up to a power of
    /// two) holding `parts` in order from byte `front` on. Word 1 is the
    /// lowest byte written, the payload one past the highest; bytes between
    /// them are never written again, so versions can share them.
    pub fn allocate_text_buffer(&mut self, parts: &[&str], capacity: usize, front: usize) -> Word {
        let capacity = capacity.next_power_of_two();
        let used: usize = parts.iter().map(|part| part.len()).sum();
        assert!(front + used <= capacity, "text buffer too small");
        let words = 2 + capacity / 8;
        self.counted("text buffer", 0, words);
        let buffer = self.allocate(words);
        // SAFETY: room for two words and `capacity` bytes.
        unsafe {
            *(buffer as *mut u64) = header(STRING, Repr::Raw, length(front + used))
                | BUFFER
                | (u64::from(capacity.trailing_zeros()) << CAPACITY_SHIFT);
            *((buffer + 8) as *mut u64) = front as u64;
            let mut at = (buffer + 16 + front as Word) as *mut u8;
            for part in parts {
                std::ptr::copy_nonoverlapping(part.as_ptr(), at, part.len());
                at = at.add(part.len());
            }
        }
        buffer
    }

    /// The lowest byte written, one past the highest, and the capacity of a
    /// text buffer.
    pub fn text_buffer_room(&self, buffer: Word) -> (usize, usize, usize) {
        let header = self.header_of(buffer);
        // SAFETY: a text buffer has its low mark in word 1.
        let low = unsafe { *((buffer + 8) as *const u64) } as usize;
        (low, payload(header) as usize, 1 << ((header >> CAPACITY_SHIFT) & 63))
    }

    /// The text buffer of a [`SHARED`] string and the offset of its first byte.
    pub fn text_shared(&self, string: Word) -> (Word, usize) {
        // SAFETY: a shared string has three words.
        unsafe {
            let (first, buffer) = (*((string + 8) as *const u64), *((string + 16) as *const u64));
            (buffer, (first - buffer - 16) as usize)
        }
    }

    /// Is `string` a version in a text buffer?
    pub fn is_text_view(&self, string: Word) -> bool {
        self.header_of(string) & SHARED != 0
    }

    /// #1176: is `string` a version in a growable text buffer (`+` may write next to it)? A slice shares a flat
    /// string's bytes too ([`Heap::allocate_text_slice`]): SHARED alone does not make a chain.
    pub fn text_chain(&self, string: Word) -> bool {
        // SAFETY: a shared string has three words; word 2 is its storage.
        self.header_of(string) & SHARED != 0 && self.header_of(unsafe { *((string + 16) as *const u64) }) & BUFFER != 0
    }

    /// #1176: a string of `length` bytes of `source` from byte `start`, sharing its storage (the flat string, or the
    /// text buffer of a version): word 1 the first byte, word 2 the storage, which keeps it alive. Never a view of a
    /// view.
    pub fn allocate_text_slice(&mut self, source: Word, start: usize, length: usize, ascii: bool) -> Word {
        let source_header = self.header_of(source);
        // SAFETY: a shared string has three words.
        let storage = if source_header & SHARED != 0 { unsafe { *((source + 16) as *const u64) } } else { source };
        let first = self.text_bytes(source).0 as u64 + start as u64;
        self.counted("string slice", 0, 3);
        let view = self.allocate(3);
        // SAFETY: three words.
        unsafe {
            *(view as *mut u64) = header(STRING, Repr::Raw, self::length(length)) | SHARED | if ascii { ASCII } else { 0 };
            *((view + 8) as *mut u64) = first;
            *((view + 16) as *mut u64) = storage;
        }
        view
    }

    /// #1176: the bytes a slice of `source` would keep alive: its flat string's length, or its text buffer's room.
    fn text_storage_bytes(&self, source: Word) -> usize {
        let header = self.header_of(source);
        if header & SHARED == 0 {
            return payload(header) as usize;
        }
        // SAFETY: a shared string has three words.
        let storage = unsafe { *((source + 16) as *const u64) };
        let storage_header = self.header_of(storage);
        if storage_header & BUFFER != 0 {
            1 << ((storage_header >> CAPACITY_SHIFT) & 63)
        } else {
            payload(storage_header) as usize
        }
    }

    /// Write `text` at the high end of `buffer`, or right before its low end
    /// (the caller checked the room). `text` may be part of a version of the
    /// same buffer: it lies between the marks, the write outside them.
    pub fn text_buffer_write(&mut self, buffer: Word, text: &str, at_front: bool) {
        // #1176: only a text buffer grows; a slice's storage may be a flat string, never written again.
        assert!(self.header_of(buffer) & BUFFER != 0, "a write into a string that is no text buffer");
        let (low, high, capacity) = self.text_buffer_room(buffer);
        let at = if at_front { low.checked_sub(text.len()).expect("text buffer underflow") } else { high };
        assert!(at + text.len() <= capacity, "text buffer overflow");
        // SAFETY: the bytes written are inside the buffer and outside every
        // version, which lie between the marks.
        unsafe {
            std::ptr::copy_nonoverlapping(text.as_ptr(), (buffer + 16 + at as Word) as *mut u8, text.len());
            if at_front {
                *((buffer + 8) as *mut u64) = at as u64;
            } else {
                let header = &mut *(buffer as *mut u64);
                *header = (*header & 0xffff_ffff) | (u64::from(length(high + text.len())) << 32);
            }
        }
    }

    /// A string of `length` bytes of `buffer` from byte `start`.
    pub fn allocate_text_view(&mut self, buffer: Word, start: usize, length: usize, ascii: bool) -> Word {
        self.counted("string view", 0, 3);
        let view = self.allocate(3);
        // SAFETY: three words.
        unsafe {
            *(view as *mut u64) = header(STRING, Repr::Raw, self::length(length)) | SHARED | if ascii { ASCII } else { 0 };
            *((view + 8) as *mut u64) = buffer + 16 + start as u64;
            *((view + 16) as *mut u64) = buffer;
        }
        view
    }

    pub fn is_ascii_text(&self, string: Word) -> bool {
        self.header_of(string) & ASCII != 0
    }

    /// A new string of bytes `start..end` of `string` (char boundaries).
    pub fn substring(&mut self, string: Word, start: usize, end: usize) -> Word {
        let part = &self.text(string)[start..end];
        let (pointer, length) = (part.as_ptr(), part.len());
        // SAFETY: the source string stays where it is while the copy is
        // allocated (allocation neither moves nor collects).
        let part = unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(pointer, length)) };
        // #1149: a piece of an ASCII string is ASCII.
        let ascii = self.is_ascii_text(string);
        // #1176: a piece of SLICE_MIN bytes or more shares its source's storage when it keeps at most twice what it
        // holds (the rule of array slices, #249): `rest = rest.slice(k, n)` shares until half is left, copies that
        // half once, and so on.
        if length >= SLICE_MIN && 2 * length >= self.text_storage_bytes(string) {
            return self.allocate_text_slice(string, start, length, ascii);
        }
        self.allocate_text_with(&[part], ascii)
    }

    /// The number of code points of `string`.
    pub fn char_count(&mut self, string: Word) -> usize {
        if self.is_ascii_text(string) {
            return self.text(string).len();
        }
        if let Some(count) = self.positions.last_count(string) {
            return count;
        }
        let short = self.text(string).len() <= SHORT_BYTES;
        if let Some(count) = self.positions.entry(string, short).count {
            return count;
        }
        let count = self.text(string).chars().count();
        self.positions.entry(string, short).count = Some(count);
        count
    }

    /// The byte offset of code point `index` (at most the count) of
    /// `string`, walking from the nearest of the start, the end and the last
    /// position reached.
    pub fn char_offset(&mut self, string: Word, index: usize) -> usize {
        if index == 0 || self.is_ascii_text(string) {
            return index;
        }
        let count = self.char_count(string);
        // The ends are known: asking for them leaves the remembered position where it is (#1564).
        if index >= count {
            return self.text(string).len();
        }
        let text: &str = {
            let (first, length) = self.text_bytes(string);
            // SAFETY: as in `text`; the string outlives this call.
            unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(first, length)) }
        };
        let entry = self.positions.entry(string, text.len() <= SHORT_BYTES);
        let (mut char, mut byte) = [(0, 0), (count, text.len()), (entry.char, entry.byte)]
            .into_iter()
            .min_by_key(|(char, _)| char.abs_diff(index))
            .expect("three starts");
        let bytes = text.as_bytes();
        while char < index {
            byte += utf8_width(bytes[byte]);
            char += 1;
        }
        while char > index {
            byte -= 1;
            while bytes[byte] & 0xC0 == 0x80 {
                byte -= 1;
            }
            char -= 1;
        }
        (entry.char, entry.byte) = (char, byte);
        byte
    }

    pub fn text(&self, string: Word) -> &str {
        let (first, length) = self.text_bytes(string);
        // SAFETY: strings are written once from valid UTF-8 and never mutated;
        // the bytes of a text buffer a version covers are never written again.
        unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(first, length)) }
    }

    // ---- arrays ----

    /// #1234: an array of `count` elements that `fill` writes (all of them, allocating nothing), with no staging vector.
    pub(crate) fn allocate_array_filled(&mut self, repr: Repr, count: usize, fill: impl FnOnce(&mut [Word])) -> Word {
        self.counted("array", 0, count + 1);
        let array = self.allocate(count + 1);
        // SAFETY: room for the header and `count` elements, written by `fill` before anything reads them.
        unsafe {
            *(array as *mut u64) = header(ARRAY, repr, length(count));
            fill(std::slice::from_raw_parts_mut((array + 8) as *mut u64, count));
        }
        array
    }

    pub fn allocate_array(&mut self, repr: Repr, elements: &[Word]) -> Word {
        self.counted("array", 0, elements.len() + 1);
        let array = self.allocate(elements.len() + 1);
        // SAFETY: room for the header and the elements.
        unsafe {
            *(array as *mut u64) = header(ARRAY, repr, length(elements.len()));
            std::ptr::copy_nonoverlapping(
                elements.as_ptr(),
                (array + 8) as *mut u64,
                elements.len(),
            );
        }
        array
    }
    /// The elements as words; a byte array is widened (prefer [`Heap::bytes`]).
    pub fn elements(&self, array: Word) -> std::borrow::Cow<'_, [Word]> {
        let header = self.header_of(array);
        let length = payload(header) as usize;
        if header & PACKED != 0 {
            return std::borrow::Cow::Owned(self.bytes(array).iter().map(|&b| Word::from(b)).collect());
        }
        if header & TRIE != 0 {
            return std::borrow::Cow::Owned(self.trie_elements(array));
        }
        if header & SHARED != 0 {
            let (buffer, start) = self.shared(array);
            // SAFETY: a version's slots are below its buffer's frontier, which
            // nothing writes again.
            return std::borrow::Cow::Borrowed(unsafe {
                std::slice::from_raw_parts((buffer + 8 + start as Word * 8) as *const u64, length)
            });
        }
        // SAFETY: arrays are immutable after construction.
        std::borrow::Cow::Borrowed(unsafe { std::slice::from_raw_parts((array + 8) as *const u64, length) })
    }

    // ---- shared buffers (#246) ----

    /// The buffer of a [`SHARED`] array and the position of its first element.
    pub fn shared(&self, array: Word) -> (Word, usize) {
        // SAFETY: a shared array has three words.
        unsafe {
            let (first, buffer) = (*((array + 8) as *const u64), *((array + 16) as *const u64));
            (buffer, ((first - buffer - 8) / 8) as usize)
        }
    }

    /// A buffer with room for `capacity` elements (rounded up to a power of
    /// two) holding `parts` in order from slot `front` on; the slots before
    /// them hold [`free_slot`], so that a prepend can claim them (#247) and
    /// the collector, which traces the buffer from slot 0, finds no pointer.
    pub fn allocate_buffer(&mut self, repr: Repr, parts: &[&[Word]], capacity: usize, front: usize) -> Word {
        let capacity = capacity.next_power_of_two();
        let used: usize = front + parts.iter().map(|part| part.len()).sum::<usize>();
        assert!(used <= capacity, "buffer too small");
        self.counted("array buffer", 0, capacity + 1);
        let buffer = self.allocate(capacity + 1);
        // SAFETY: room for the header and `capacity` elements.
        unsafe {
            *(buffer as *mut u64) = header(ARRAY, repr, length(used))
                | BUFFER
                | (u64::from(capacity.trailing_zeros()) << CAPACITY_SHIFT);
            std::slice::from_raw_parts_mut((buffer + 8) as *mut u64, front).fill(free_slot(repr));
            let mut at = buffer + 8 + front as Word * 8;
            for part in parts {
                std::ptr::copy_nonoverlapping(part.as_ptr(), at as *mut u64, part.len());
                at += part.len() as Word * 8;
            }
        }
        buffer
    }

    /// Can `count` elements go right before slot `start` of `buffer`? Only
    /// when `start` is the buffer's lowest written slot (the slot before it
    /// is still free) and there is room.
    pub fn buffer_front_free(&self, buffer: Word, start: usize, count: usize, repr: Repr) -> bool {
        // SAFETY: slot `start - 1` is inside the buffer when `start > 0`.
        start >= count && count > 0 && unsafe { *((buffer + 8 + (start as Word - 1) * 8) as *const u64) } == free_slot(repr)
    }

    /// Write `items` right before slot `start` (the caller checked the room).
    pub fn buffer_prepend(&mut self, buffer: Word, start: usize, items: &[Word]) {
        assert!(start >= items.len(), "buffer underflow");
        // SAFETY: the slots before `start` are inside the buffer and free.
        unsafe {
            std::ptr::copy_nonoverlapping(items.as_ptr(), (buffer + 8 + (start - items.len()) as Word * 8) as *mut u64, items.len());
        }
    }

    // ---- builders (#1171) ----

    /// An empty builder of `repr` elements with room for `capacity` of them (0: the first push makes the buffer).
    pub fn allocate_builder(&mut self, repr: Repr, capacity: usize) -> Word {
        self.allocate_builder_at(repr, capacity, 0)
    }

    /// #1186: a builder of the `builder.new` site `site` (0: none), which its header's payload carries to `finish`.
    pub fn allocate_builder_at(&mut self, repr: Repr, capacity: usize, site: u32) -> Word {
        let capacity = if capacity == 0 { 0 } else { builder_room(capacity) };
        let buffer = if capacity == 0 { 0 } else { self.allocate_builder_buffer(capacity) };
        self.counted("builder", 0, BUILDER_WORDS);
        let builder = self.allocate(BUILDER_WORDS);
        // SAFETY: four words.
        unsafe {
            *(builder as *mut u64) = header(BUILDER, repr, site);
            *((builder + BUILDER_LENGTH as Word) as *mut u64) = 0;
            *((builder + BUILDER_CAPACITY as Word) as *mut u64) = capacity as u64;
            *((builder + BUILDER_BUFFER as Word) as *mut u64) = buffer;
        }
        builder
    }

    /// #1519: a builder with the elements, the room and the site of `builder`, which stays as it is.
    pub fn copy_builder(&mut self, builder: Word) -> Word {
        let (length, capacity, buffer) = Self::builder_parts(builder);
        let copy = self.allocate_builder_at(element_repr(self.header_of(builder)), capacity, self.builder_site(builder));
        if length > 0 {
            let (_, room, copied) = Self::builder_parts(copy);
            assert!(length <= room, "a builder's copy has its room");
            // SAFETY: both buffers hold `length` elements; distinct cells.
            unsafe {
                std::ptr::copy_nonoverlapping((buffer + 8) as *const u64, (copied + 8) as *mut u64, length);
                *((copy + BUILDER_LENGTH as Word) as *mut u64) = length as u64;
            }
        }
        copy
    }

    /// A buffer cell with room for `capacity` elements: length 0, so the collector marks it without tracing it.
    fn allocate_builder_buffer(&mut self, capacity: usize) -> Word {
        self.counted("builder buffer", 0, capacity + 1);
        let buffer = if Self::class_of(capacity + 1).is_some() { self.allocate(capacity + 1) } else { self.allocate_large_buffer(capacity + 1) };
        // SAFETY: room for the header.
        unsafe { *(buffer as *mut u64) = header(ARRAY, Repr::Raw, 0) };
        buffer
    }

    /// The length, capacity and buffer of a builder.
    #[inline]
    fn builder_parts(builder: Word) -> (usize, usize, Word) {
        // SAFETY: a builder word is a live builder of four words (its type says so; machine code passes no other).
        unsafe {
            (
                *((builder + BUILDER_LENGTH as Word) as *const u64) as usize,
                *((builder + BUILDER_CAPACITY as Word) as *const u64) as usize,
                *((builder + BUILDER_BUFFER as Word) as *const u64),
            )
        }
    }

    /// #1186: the room of a builder (0 before its first push).
    pub fn builder_capacity(&self, builder: Word) -> usize {
        Self::builder_parts(builder).1
    }

    /// #1186: the `builder.new` site of a builder (0: none), from its header's payload.
    pub fn builder_site(&self, builder: Word) -> u32 {
        debug_assert_eq!(kind(self.header_of(builder)), BUILDER);
        payload(self.header_of(builder))
    }

    /// The elements pushed so far.
    pub fn builder_items(&self, builder: Word) -> &[Word] {
        let (length, _, buffer) = Self::builder_parts(builder);
        if length == 0 {
            return &[];
        }
        // SAFETY: the first `length` slots of the buffer are written.
        unsafe { std::slice::from_raw_parts((buffer + 8) as *const u64, length) }
    }

    /// Room for `extra` more elements: a new buffer of at least twice the capacity, the elements copied over.
    /// The old buffer is garbage (nothing else refers to it).
    pub fn builder_reserve(&mut self, builder: Word, extra: usize) {
        let (length, capacity, buffer) = Self::builder_parts(builder);
        let old_capacity = capacity;
        let needed = length.checked_add(extra).expect("builder length");
        if needed <= capacity {
            return;
        }
        let wanted = needed.max(capacity.saturating_mul(2)).max(BUILDER_FIRST);
        let room = builder_room(wanted);
        if buffer != 0 && Self::class_of(capacity + 1).is_none() {
            // A large buffer grows in place (or moves once): no garbage, and only the growth counts.
            let grown = self.resize_large_buffer(buffer, capacity + 1, room + 1);
            // SAFETY: four words.
            unsafe {
                *((builder + BUILDER_CAPACITY as Word) as *mut u64) = room as u64;
                *((builder + BUILDER_BUFFER as Word) as *mut u64) = grown;
            }
            return;
        }
        let (capacity, grown) = match self.take_spare_buffer(wanted) {
            Some(spare) => spare,
            None => (room, self.allocate_builder_buffer(room)),
        };
        // SAFETY: both buffers have room for `length` elements; distinct cells.
        unsafe {
            if length > 0 {
                std::ptr::copy_nonoverlapping((buffer + 8) as *const u64, (grown + 8) as *mut u64, length);
            }
            *((builder + BUILDER_CAPACITY as Word) as *mut u64) = capacity as u64;
            *((builder + BUILDER_BUFFER as Word) as *mut u64) = grown;
        }
        if buffer != 0 {
            self.keep_spare_buffer(old_capacity, buffer);
        }
    }

    /// #1233: the bytes [`Heap::builder_reserve`] would newly allocate for `extra` more elements, by its rule: none
    /// with room left or with a spare buffer that fits, a large buffer's growth, else a whole new buffer. `u64::MAX`
    /// when the length would not fit a `usize`.
    pub fn builder_growth(&self, builder: Word, extra: usize) -> u64 {
        let (length, capacity, buffer) = Self::builder_parts(builder);
        let Some(needed) = length.checked_add(extra) else {
            return u64::MAX;
        };
        if needed <= capacity {
            return 0;
        }
        let wanted = needed.max(capacity.saturating_mul(2)).max(BUILDER_FIRST);
        if wanted == usize::MAX {
            return u64::MAX;
        }
        let room = builder_room(wanted);
        if buffer != 0 && Self::class_of(capacity + 1).is_none() {
            return ((room - capacity) as u64).saturating_mul(8);
        }
        if self.spare_buffers.iter().any(|&(spare, _)| spare >= wanted) {
            return 0;
        }
        (room as u64 + 1).saturating_mul(8)
    }

    /// The most recent spare buffer with room for `wanted` elements.
    fn take_spare_buffer(&mut self, wanted: usize) -> Option<(usize, Word)> {
        let position = self.spare_buffers.iter().rposition(|&(capacity, _)| capacity >= wanted)?;
        Some(self.spare_buffers.swap_remove(position))
    }

    /// A large builder buffer of `words` words: header `ARRAY` raw, length 0 (a leaf), the rest uninitialized.
    fn allocate_large_buffer(&mut self, words: usize) -> Word {
        let layout = std::alloc::Layout::array::<u64>(words).expect("buffer size");
        // SAFETY: a non-zero layout (a large buffer has more than SMALL_CLASS_LIMIT words).
        let buffer = unsafe { std::alloc::alloc(layout) } as Word;
        if buffer == 0 {
            std::alloc::handle_alloc_error(layout);
        }
        // SAFETY: room for the header.
        unsafe { *(buffer as *mut u64) = header(ARRAY, Repr::Raw, 0) };
        self.builder_large.push((buffer, words));
        self.grow_large_bytes(words * 8);
        buffer
    }

    /// Resize a large builder buffer from `old` to `new` words; its contents up to the smaller size are kept.
    fn resize_large_buffer(&mut self, buffer: Word, old: usize, new: usize) -> Word {
        let position = self.builder_large.iter().position(|&(address, _)| address == buffer).expect("a large builder buffer");
        debug_assert_eq!(self.builder_large[position].1, old);
        let layout = std::alloc::Layout::array::<u64>(old).expect("buffer size");
        let size = std::alloc::Layout::array::<u64>(new).expect("buffer size").size();
        // SAFETY: allocated with `layout` by `allocate_large_buffer` or an earlier resize; `size` is non-zero.
        let moved = unsafe { std::alloc::realloc(buffer as *mut u8, layout, size) } as Word;
        if moved == 0 {
            std::alloc::handle_alloc_error(std::alloc::Layout::array::<u64>(new).expect("buffer size"));
        }
        self.builder_large[position] = (moved, new);
        // #1186: a large buffer that had to move copied its elements.
        if moved != buffer {
            self.memory.large_moves += 1;
            self.memory.large_bytes_moved += (old.min(new) * 8) as u64;
        }
        if new > old {
            self.grow_large_bytes((new - old) * 8);
        } else {
            // Room given back at once never becomes garbage: it no longer counts toward the next collection.
            self.large_bytes -= (old - new) * 8;
            self.allocated = self.allocated.saturating_sub((old - new) * 8);
        }
        moved
    }

    /// A finished large buffer, shrunk to `words` words, handed to the large objects as its array.
    fn take_large_buffer(&mut self, buffer: Word, old: usize, words: usize) -> Word {
        let array = self.resize_large_buffer(buffer, old, words);
        let position = self.builder_large.iter().position(|&(address, _)| address == array).expect("a large builder buffer");
        self.builder_large.swap_remove(position);
        // SAFETY: a global allocation of exactly `words` u64s with `Layout::array::<u64>(words)`, no longer a builder
        // buffer; the header and the array's elements are written.
        self.large.push(unsafe { Block::from_raw(array, words) });
        array
    }

    /// Free a large builder buffer at once (its elements were copied out).
    fn free_large_buffer(&mut self, buffer: Word, words: usize) {
        let position = self.builder_large.iter().position(|&(address, _)| address == buffer).expect("a large builder buffer");
        self.builder_large.swap_remove(position);
        // SAFETY: allocated with this layout; nothing refers to it any more (the builder is reset by its caller).
        unsafe { std::alloc::dealloc(buffer as *mut u8, std::alloc::Layout::array::<u64>(words).expect("buffer size")) };
        self.large_bytes -= words * 8;
        self.allocated = self.allocated.saturating_sub(words * 8);
    }

    /// Count `bytes` of new large memory, as `allocate` counts a large object.
    fn grow_large_bytes(&mut self, bytes: usize) {
        self.allocated += bytes;
        self.large_bytes += bytes;
        self.memory.peaks.large_bytes = self.memory.peaks.large_bytes.max(self.large_bytes);
        let held = self.held_bytes();
        if let Some(watch) = &mut self.watch {
            watch.grow(bytes, held);
        }
    }

    /// Keep a buffer no builder uses any more for the next ones, when it is small and there is room.
    fn keep_spare_buffer(&mut self, capacity: usize, buffer: Word) {
        if capacity <= SPARE_CAPACITY && self.spare_buffers.len() < SPARE_BUFFERS {
            self.spare_buffers.push((capacity, buffer));
        }
    }

    /// Append `items` to a builder.
    pub fn builder_extend(&mut self, builder: Word, items: &[Word]) {
        if items.is_empty() {
            return;
        }
        self.builder_reserve(builder, items.len());
        let (length, _, buffer) = Self::builder_parts(builder);
        // SAFETY: room reserved; `items` is not in this buffer (a builder's elements never alias its own buffer:
        // a builder is no array value).
        unsafe {
            std::ptr::copy_nonoverlapping(items.as_ptr(), (buffer + 8 + length as Word * 8) as *mut u64, items.len());
            *((builder + BUILDER_LENGTH as Word) as *mut u64) = (length + items.len()) as u64;
        }
    }

    /// Append `count` elements, the `n`th being `item(n)`, written straight into the buffer.
    pub fn builder_fill(&mut self, builder: Word, count: usize, mut item: impl FnMut(usize) -> Word) {
        self.builder_reserve(builder, count);
        let (length, _, buffer) = Self::builder_parts(builder);
        for n in 0..count {
            // SAFETY: room reserved.
            unsafe { *((buffer + 8 + (length + n) as Word * 8) as *mut u64) = item(n) };
        }
        // SAFETY: four words.
        unsafe { *((builder + BUILDER_LENGTH as Word) as *mut u64) = (length + count) as u64 };
    }

    /// Append one element.
    #[inline]
    pub fn builder_push(&mut self, builder: Word, item: Word) {
        self.builder_reserve(builder, 1);
        let (length, _, buffer) = Self::builder_parts(builder);
        // SAFETY: room reserved.
        unsafe {
            *((buffer + 8 + length as Word * 8) as *mut u64) = item;
            *((builder + BUILDER_LENGTH as Word) as *mut u64) = (length + 1) as u64;
        }
    }

    /// The array of a builder's elements (at least one; the caller checked the length limit), using the
    /// builder's element representation, or bytes when `packed`. An unpacked buffer becomes the array in place
    /// within the same size class; a large buffer is shrunk or reallocated when the result is also large.
    /// Otherwise the elements are copied into an array of their own. The builder is left empty, without a buffer.
    /// Out of line: its frame is not for callers that never reach it (an empty builder's finish).
    #[inline(never)]
    pub fn builder_finish(&mut self, builder: Word, packed: bool) -> Word {
        let (count, capacity, buffer) = Self::builder_parts(builder);
        debug_assert!(count > 0, "an empty builder finishes as the shared empty array");
        let repr = element_repr(self.header_of(builder));
        let large = Self::class_of(capacity + 1).is_none();
        let in_place = !packed
            && match (Self::class_of(count + 1), Self::class_of(capacity + 1)) {
                (Some(used), Some(room)) => used == room,
                _ => false,
            };
        let array = if large && !packed && Self::class_of(count + 1).is_none() {
            // A large buffer shrinks to its length in place (or moves once) and becomes a large array.
            self.counted("builder finished in place", 0, 0);
            // SAFETY: the buffer's first `count` slots are written; its header becomes an array's.
            unsafe { *(buffer as *mut u64) = header(ARRAY, repr, length(count)) };
            self.take_large_buffer(buffer, capacity + 1, count + 1)
        } else if in_place {
            self.counted("builder finished in place", 0, 0);
            // SAFETY: the buffer's first `count` slots are written; its header becomes an array's.
            unsafe { *(buffer as *mut u64) = header(ARRAY, repr, length(count)) };
            buffer
        } else {
            // SAFETY: the first `count` slots are written; allocation neither moves nor frees the buffer.
            let items = unsafe { std::slice::from_raw_parts((buffer + 8) as *const u64, count) };
            let array = if packed {
                // #1234: the bytes go straight into the array (a host vector staged them all first).
                let array = self.allocate_zeroed_bytes(count);
                // SAFETY: room for `count` bytes after the header; `items` is the old buffer, which no allocation
                // moved or freed.
                unsafe {
                    let to = (array + 8) as *mut u8;
                    for (at, &word) in items.iter().enumerate() {
                        *to.add(at) = word as u8;
                    }
                }
                array
            } else {
                self.allocate_array(repr, items)
            };
            if large {
                self.free_large_buffer(buffer, capacity + 1);
            } else {
                self.keep_spare_buffer(capacity, buffer);
            }
            array
        };
        // SAFETY: four words.
        unsafe {
            *((builder + BUILDER_LENGTH as Word) as *mut u64) = 0;
            *((builder + BUILDER_CAPACITY as Word) as *mut u64) = 0;
            *((builder + BUILDER_BUFFER as Word) as *mut u64) = 0;
        }
        array
    }

    /// The elements of a builder (`length`), for checks before `finish`.
    pub fn builder_length(&self, builder: Word) -> usize {
        Self::builder_parts(builder).0
    }

    /// Is `array` a buffer of shared arrays ([`BUFFER`])?
    pub fn is_buffer(&self, array: Word) -> bool {
        self.header_of(array) & BUFFER != 0
    }

    /// The frontier (slots written) and the capacity of a buffer.
    pub fn buffer_room(&self, buffer: Word) -> (usize, usize) {
        let header = self.header_of(buffer);
        (payload(header) as usize, 1 << ((header >> CAPACITY_SHIFT) & 63))
    }

    /// Write `items` at the frontier of `buffer` (the caller checked the room).
    pub fn buffer_extend(&mut self, buffer: Word, items: &[Word]) {
        let (used, capacity) = self.buffer_room(buffer);
        assert!(used + items.len() <= capacity, "buffer overflow");
        // SAFETY: the slots past the frontier are inside the buffer and no
        // version covers them yet.
        unsafe {
            std::ptr::copy_nonoverlapping(items.as_ptr(), (buffer + 8 + used as Word * 8) as *mut u64, items.len());
            let header = &mut *(buffer as *mut u64);
            *header = (*header & 0xffff_ffff) | (u64::from(length(used + items.len())) << 32);
        }
    }

    /// An array version of `length` elements of `buffer` from `start`.
    pub fn allocate_view(&mut self, repr: Repr, buffer: Word, start: usize, length: usize) -> Word {
        self.counted("array view", 0, 3);
        let view = self.allocate(3);
        // SAFETY: three words.
        unsafe {
            *(view as *mut u64) = header(ARRAY, repr, self::length(length)) | SHARED;
            *((view + 8) as *mut u64) = buffer + 8 + start as u64 * 8;
            *((view + 16) as *mut u64) = buffer;
        }
        view
    }

    /// Mark a flat array as made by an append (see [`APPENDED`]).
    pub fn mark_appended(&mut self, array: Word) {
        self.mark(array, APPENDED);
    }

    /// Set a header flag of an array the caller just allocated.
    pub fn mark(&mut self, array: Word, flag: u64) {
        // SAFETY: `array` is a live array just allocated by the caller.
        unsafe { *(array as *mut u64) |= flag }
    }

    /// Clear representation flags of a live object: hints of how it was
    /// made, which no reader of its value looks at (#255).
    pub fn unmark(&mut self, object: Word, flags: u64) {
        // SAFETY: `object` is a live object; one thread owns the heap.
        unsafe { *(object as *mut u64) &= !flags }
    }

    // ---- tries (#250) ----

    fn trie_parts(&self, array: Word) -> (Word, Word, u32) {
        // SAFETY: a trie array has four words; the low byte of the fourth is
        // the shift, the rest counts the reads of machine code.
        unsafe {
            (*((array + 8) as *const u64), *((array + 16) as *const u64), (*((array + 24) as *const u64) & 0xff) as u32)
        }
    }

    fn trie_tail_offset(length: usize) -> usize {
        if length < TRIE_WIDTH { 0 } else { ((length - 1) >> TRIE_BITS) << TRIE_BITS }
    }

    fn word_at(node: Word, index: usize) -> Word {
        // SAFETY: `node` is a live flat array with more than `index` elements.
        unsafe { *((node + 8 + index as Word * 8) as *const u64) }
    }

    /// A trie of `items` (all of them, built bottom-up).
    pub fn trie_from(&mut self, repr: Repr, items: &[Word]) -> Word {
        let length = items.len();
        let offset = Self::trie_tail_offset(length);
        let mut level: Vec<Word> = items[..offset].chunks(TRIE_WIDTH).map(|leaf| self.allocate_array(repr, leaf)).collect();
        let mut shift = TRIE_BITS;
        while level.len() > TRIE_WIDTH {
            level = level.chunks(TRIE_WIDTH).map(|group| self.allocate_array(Repr::Ref, group)).collect();
            shift += TRIE_BITS;
        }
        let root = self.allocate_array(Repr::Ref, &level);
        let tail = self.allocate_array(repr, &items[offset..]);
        self.trie_object(repr, length, root, tail, shift)
    }

    fn trie_object(&mut self, repr: Repr, length: usize, root: Word, tail: Word, shift: u32) -> Word {
        self.counted("array trie", 0, 4);
        let object = self.allocate(4);
        // SAFETY: four words.
        unsafe {
            *(object as *mut u64) = header(ARRAY, repr, self::length(length)) | TRIE;
            *((object + 8) as *mut u64) = root;
            *((object + 16) as *mut u64) = tail;
            *((object + 24) as *mut u64) = u64::from(shift);
        }
        object
    }

    /// Element `index` (in bounds) of a trie: the tail, or a walk of
    /// ⌈log₃₂ n⌉ branches down to a leaf.
    pub fn trie_get(&self, array: Word, index: usize) -> Word {
        let length = payload(self.header_of(array)) as usize;
        let (mut node, tail, mut shift) = self.trie_parts(array);
        let offset = Self::trie_tail_offset(length);
        if index >= offset {
            return Self::word_at(tail, index - offset);
        }
        while shift > 0 {
            node = Self::word_at(node, (index >> shift) & TRIE_MASK);
            shift -= TRIE_BITS;
        }
        Self::word_at(node, index & TRIE_MASK)
    }

    /// Element `index` (in bounds) read by machine code. A trie that is read
    /// rather than changed flattens itself: after as many reads as two passes
    /// over it, the object becomes a shared view ([`SHARED`]) of a flat copy,
    /// which machine code reads inline. It stays [`REPLACED`], so the next
    /// replacement makes it a trie again. Every holder of the word sees the
    /// same elements before and after.
    pub fn trie_read(&mut self, array: Word, index: usize) -> Word {
        let item = self.trie_get(array, index);
        let header = self.header_of(array);
        let length = payload(header) as u64;
        // SAFETY: a trie array has four words.
        let counter = unsafe { &mut *((array + 24) as *mut u64) };
        if (*counter >> 8) + 1 < 2 * length {
            *counter += 1 << 8;
            return item;
        }
        let items = self.trie_elements(array);
        let flat = self.allocate_array(element_repr(header), &items);
        // SAFETY: the four words of the trie become the three of a view.
        unsafe {
            *(array as *mut u64) = (header & !TRIE) | SHARED | REPLACED;
            *((array + 8) as *mut u64) = flat + 8;
            *((array + 16) as *mut u64) = flat;
            *((array + 24) as *mut u64) = 0;
        }
        item
    }

    /// A new trie with element `index` (in bounds) replaced: the nodes on its
    /// path are copied, every other node is shared with `array`.
    pub fn trie_set(&mut self, array: Word, index: usize, item: Word) -> Word {
        let header = self.header_of(array);
        let (repr, length) = (element_repr(header), payload(header) as usize);
        let (root, tail, shift) = self.trie_parts(array);
        let offset = Self::trie_tail_offset(length);
        if index >= offset {
            let mut items = self.elements(tail).into_owned();
            items[index - offset] = item;
            let tail = self.allocate_array(repr, &items);
            return self.trie_object(repr, length, root, tail, shift);
        }
        let root = self.trie_path(root, shift, index, item, repr);
        self.trie_object(repr, length, root, tail, shift)
    }

    fn trie_path(&mut self, node: Word, shift: u32, index: usize, item: Word, repr: Repr) -> Word {
        let mut words = self.elements(node).into_owned();
        if shift == 0 {
            words[index & TRIE_MASK] = item;
            return self.allocate_array(repr, &words);
        }
        let at = (index >> shift) & TRIE_MASK;
        words[at] = self.trie_path(words[at], shift - TRIE_BITS, index, item, repr);
        self.allocate_array(Repr::Ref, &words)
    }

    /// Every element of a trie, in order.
    fn trie_elements(&self, array: Word) -> Vec<Word> {
        fn walk(heap: &Heap, node: Word, shift: u32, out: &mut Vec<Word>) {
            let words = heap.elements(node);
            if shift == 0 {
                out.extend_from_slice(&words);
            } else {
                for &child in words.iter() {
                    walk(heap, child, shift - TRIE_BITS, out);
                }
            }
        }
        let (root, tail, shift) = self.trie_parts(array);
        let mut out = Vec::with_capacity(payload(self.header_of(array)) as usize);
        walk(self, root, shift, &mut out);
        out.extend_from_slice(&self.elements(tail));
        out
    }

    /// Every element of `array` in order, with nothing materialised (#446):
    /// a byte array's bytes widened one at a time, a trie walked in place.
    pub fn each_element(&self, array: Word, visit: &mut impl FnMut(Word)) {
        fn walk(heap: &Heap, node: Word, shift: u32, visit: &mut impl FnMut(Word)) {
            for &word in heap.elements(node).iter() {
                if shift == 0 {
                    visit(word);
                } else {
                    walk(heap, word, shift - TRIE_BITS, visit);
                }
            }
        }
        let header = self.header_of(array);
        if header & PACKED != 0 {
            self.bytes(array).iter().for_each(|&byte| visit(Word::from(byte)));
        } else if header & TRIE != 0 {
            let (root, tail, shift) = self.trie_parts(array);
            walk(self, root, shift, visit);
            self.elements(tail).iter().for_each(|&word| visit(word));
        } else {
            self.elements(array).iter().for_each(|&word| visit(word));
        }
    }

    /// The number of elements of an array, whatever its representation.
    pub fn array_length(&self, array: Word) -> usize {
        payload(self.header_of(array)) as usize
    }

    /// A byte array (`@byte`): one byte per element after the header.
    pub fn allocate_bytes(&mut self, bytes: &[u8]) -> Word {
        let words = 1 + bytes.len().div_ceil(8);
        self.counted("bytes", 0, words);
        let Some(class) = Self::class_of(words) else {
            return self.allocate_large_bytes(bytes, words);
        };
        // As `allocate`, with the size class already known: the small path does the work it did before #1326.
        okkama_devtrace::count!("runtime", "heap words allocated", words);
        let array = self.allocate_class(class);
        // SAFETY: room for the header and the bytes.
        unsafe {
            *(array as *mut u64) = header(ARRAY, Repr::Raw, length(bytes.len())) | PACKED;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), (array + 8) as *mut u8, bytes.len());
        }
        array
    }

    /// `allocate_bytes` for a large array, out of line: the small path stays as short as before #1328.
    #[inline(never)]
    fn allocate_large_bytes(&mut self, bytes: &[u8], words: usize) -> Word {
        // #1326: the copy writes every byte but the last word's padding, so a large array is not zero-filled
        // first (calloc wrote each byte once more). It is complete before `adopt_large` shows it to the collector.
        okkama_devtrace::count!("runtime", "heap words allocated", words);
        let mut memory = Block::new(words, false);
        let base = memory.as_mut_ptr();
        // SAFETY: a fresh block of `words` words (more than one: a large array), which `bytes` cannot alias.
        // Every word is written before the block is kept: word 0 is the header; the last word, the padding after
        // the last byte, is zeroed first; the copy then writes bytes 8..8 + len, which cover words 1..words - 1
        // (8 * (words - 1) <= 8 + len) and the start of the last word.
        unsafe {
            base.write(header(ARRAY, Repr::Raw, length(bytes.len())) | PACKED);
            base.add(words - 1).write(0);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), base.cast::<u8>().add(8), bytes.len());
        }
        self.adopt_large(memory)
    }

    /// A byte array of `len` zero bytes, made in place (#1326: `bytes_reserve` no longer copies in a temporary
    /// zeroed vector).
    pub fn allocate_zeroed_bytes(&mut self, len: usize) -> Word {
        let words = 1 + len.div_ceil(8);
        self.counted("bytes", 0, words);
        let header = header(ARRAY, Repr::Raw, length(len)) | PACKED;
        if Self::class_of(words).is_none() {
            okkama_devtrace::count!("runtime", "heap words allocated", words);
            // Zeroed by the allocator, in one pass (fresh pages cost nothing until written).
            let mut memory = Block::new(words, true);
            // SAFETY: the block's first word.
            unsafe { memory.as_mut_ptr().write(header) };
            return self.adopt_large(memory);
        }
        let array = self.allocate(words);
        // SAFETY: a cell of `words` words; a reused small cell holds stale bytes, so they are zeroed.
        unsafe {
            *(array as *mut u64) = header;
            std::ptr::write_bytes((array + 8) as *mut u64, 0, words - 1);
        }
        array
    }

    pub fn is_bytes(&self, array: Word) -> bool {
        self.header_of(array) & PACKED != 0
    }

    /// The bytes of any `@byte` value: borrowed when packed, else narrowed
    /// from its words (an empty array literal, for instance).
    pub fn byte_view(&self, array: Word) -> std::borrow::Cow<'_, [u8]> {
        if self.is_bytes(array) {
            return std::borrow::Cow::Borrowed(self.bytes(array));
        }
        std::borrow::Cow::Owned(self.elements(array).iter().map(|&w| w as u8).collect())
    }

    /// A string of bytes `start..end` of any `@byte` value, if they are UTF-8: one copy.
    pub fn text_from_byte_range(&mut self, array: Word, start: usize, end: usize) -> Option<Word> {
        if !self.is_bytes(array) {
            let bytes = self.byte_view(array)[start..end].to_vec();
            return std::str::from_utf8(&bytes).ok().map(|text| self.allocate_text(text));
        }
        let bytes = &self.bytes(array)[start..end];
        std::str::from_utf8(bytes).ok()?;
        let (pointer, length) = (bytes.as_ptr(), bytes.len());
        // SAFETY: as in `text_from_bytes`.
        let text = unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(pointer, length)) };
        Some(self.allocate_text(text))
    }

    /// A string with the bytes of byte array `array`, if they are UTF-8: one copy.
    pub fn text_from_bytes(&mut self, array: Word) -> Option<Word> {
        let bytes = self.bytes(array);
        std::str::from_utf8(bytes).ok()?;
        let (pointer, length) = (bytes.as_ptr(), bytes.len());
        // SAFETY: the array stays where it is while the string is allocated
        // (allocation neither moves nor collects), and it is valid UTF-8.
        let text = unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(pointer, length)) };
        Some(self.allocate_text(text))
    }

    /// The bytes of a byte array.
    pub fn bytes(&self, array: Word) -> &[u8] {
        let header = self.header_of(array);
        debug_assert!(header & PACKED != 0, "not a byte array");
        // SAFETY: a flat packed array holds `length` bytes after its header; a version (#1690) has the address of its
        // first byte in word 1, and nothing writes the bytes it covers again.
        unsafe {
            let first = if header & SHARED != 0 { *((array + 8) as *const u64) } else { array + 8 };
            std::slice::from_raw_parts(first as *const u8, payload(header) as usize)
        }
    }

    // ---- byte buffers (#1690) ----

    /// A byte buffer with room for `capacity` bytes (rounded up to a power of two) holding `parts` in order: a packed
    /// array whose payload is its frontier, as [`BUFFER`] says. Bytes below the frontier are never written again.
    pub fn allocate_byte_buffer(&mut self, parts: &[&[u8]], capacity: usize) -> Word {
        let capacity = capacity.next_power_of_two().max(8);
        let used: usize = parts.iter().map(|part| part.len()).sum();
        assert!(used <= capacity, "byte buffer too small");
        let words = 1 + capacity / 8;
        self.counted("byte buffer", 0, words);
        let buffer = self.allocate(words);
        // SAFETY: room for the header and `capacity` bytes; the parts lie in other objects.
        unsafe {
            *(buffer as *mut u64) = header(ARRAY, Repr::Raw, length(used))
                | PACKED
                | BUFFER
                | (u64::from(capacity.trailing_zeros()) << CAPACITY_SHIFT);
            let mut at = (buffer + 8) as *mut u8;
            for part in parts {
                std::ptr::copy_nonoverlapping(part.as_ptr(), at, part.len());
                at = at.add(part.len());
            }
        }
        buffer
    }

    /// The storage of a [`SHARED`] byte array and the position of its first byte there.
    pub fn bytes_shared(&self, array: Word) -> (Word, usize) {
        // SAFETY: a shared array has three words.
        unsafe {
            let (first, storage) = (*((array + 8) as *const u64), *((array + 16) as *const u64));
            (storage, (first - storage - 8) as usize)
        }
    }

    /// Write the bytes of `part`, any packed array, at the frontier of `buffer` (the caller checked the room). `part`
    /// may be a version of the same buffer: it lies below the frontier, the write above it.
    pub fn byte_buffer_extend(&mut self, buffer: Word, part: Word) {
        let (used, capacity) = self.buffer_room(buffer);
        let (from, count) = {
            let bytes = self.bytes(part);
            (bytes.as_ptr(), bytes.len())
        };
        assert!(self.is_buffer(buffer) && used + count <= capacity, "byte buffer overflow");
        // SAFETY: the bytes past the frontier are inside the buffer and no version covers them yet.
        unsafe {
            std::ptr::copy_nonoverlapping(from, (buffer + 8 + used as Word) as *mut u8, count);
            let header = &mut *(buffer as *mut u64);
            *header = (*header & 0xffff_ffff) | (u64::from(length(used + count)) << 32);
        }
    }

    /// A byte array of `length` bytes of `storage` (a flat byte array or a byte buffer) from byte `start`: never a
    /// view of a view.
    pub fn allocate_byte_view(&mut self, storage: Word, start: usize, length: usize) -> Word {
        self.counted("bytes view", 0, 3);
        let view = self.allocate(3);
        // SAFETY: three words.
        unsafe {
            *(view as *mut u64) = header(ARRAY, Repr::Raw, self::length(length)) | PACKED | SHARED;
            *((view + 8) as *mut u64) = storage + 8 + start as u64;
            *((view + 16) as *mut u64) = storage;
        }
        view
    }

    // ---- integers ----

    pub fn int(&mut self, n: i64) -> Word {
        word::small(n).unwrap_or_else(|| self.big(BigInt::from(n)))
    }
    /// Canonical integer word: inline when it fits in 63 bits.
    pub fn big(&mut self, n: BigInt) -> Word {
        if let Some(word) = n.to_i64().and_then(word::small) {
            return word;
        }
        // The digits live outside the heap pages; charge them so that garbage
        // big integers trigger collections by their real size.
        self.external += big_bytes(&n);
        self.counted("bigint", 0, 2);
        okkama_devtrace::count!("runtime", "heap words allocated", 2);
        let object = self.allocate_class(OWNER_BIG);
        // SAFETY: two fresh words; the box is dropped by the sweep.
        unsafe {
            *(object as *mut u64) = header(BIGINT, Repr::Raw, 0);
            *((object + 8) as *mut u64) = Box::into_raw(Box::new(n)) as u64;
        }
        object
    }
    pub fn integer(&self, value: Word) -> Integer<'_> {
        match word::small_value(value) {
            Some(n) => Integer::Small(n),
            // SAFETY: a non-inline int word points to a live BigInt object.
            None => Integer::Big(unsafe { &*(self.field(value, 0) as *const BigInt) }),
        }
    }

    // ---- Rust payloads ----

    pub fn allocate_payload(&mut self, payload: Box<dyn Payload>) -> Word {
        // The Rust memory the payload owns; the payload itself and its box
        // are charged by `allocate_payload_moved`, each once (#332).
        self.external += payload.external_bytes();
        self.allocate_payload_moved(payload)
    }
    /// [`Heap::allocate_payload`] for Rust memory already charged: a builder's
    /// entries moved into the finished value. What is new is charged: the
    /// payload struct and its box, not the contents it took over.
    pub fn allocate_payload_moved(&mut self, payload: Box<dyn Payload>) -> Word {
        self.external += BOX_BYTES + std::mem::size_of_val(&*payload);
        if self.allocations.is_some() {
            self.counted(payload.kind_name(), 0, 0);
        }
        self.store_payload(payload)
    }

    /// Initialize a fresh cell by moving in its owner. Allocation never
    /// collects, so no safepoint can see the uninitialized cell.
    fn store_payload(&mut self, payload: Box<dyn Payload>) -> Word {
        self.counted("payload", 0, PAYLOAD_WORDS);
        okkama_devtrace::count!("runtime", "heap words allocated", PAYLOAD_WORDS);
        let object = self.allocate_class(OWNER_PAYLOAD);
        // SAFETY: fresh storage sized and aligned for PayloadCell. Write the
        // whole typed value without dropping the free-list/poison bytes.
        unsafe {
            (object as *mut PayloadCell).write(PayloadCell {
                header: header(PAYLOAD, Repr::Raw, 0),
                owner: Some(payload),
            });
        }
        object
    }
    pub fn payload<T: Payload>(&self, object: Word) -> Option<&T> {
        // SAFETY: a PAYLOAD cell has an initialized typed owner (possibly
        // retired), borrowed for no longer than the heap.
        (kind(self.header_of(object)) == PAYLOAD)
            .then(|| unsafe { &(*(object as *const PayloadCell)).owner })
            .and_then(|owner| owner.as_deref())
            .and_then(|p| p.as_any().downcast_ref())
    }
    pub fn payload_mut<T: Payload>(&mut self, object: Word) -> Option<&mut T> {
        // SAFETY: as above, uniquely borrowed through &mut self.
        (kind(self.header_of(object)) == PAYLOAD)
            .then(|| unsafe { &mut (*(object as *mut PayloadCell)).owner })
            .and_then(|owner| owner.as_deref_mut())
            .and_then(|p| p.as_any_mut().downcast_mut())
    }

    /// A PAYLOAD object around a spare payload that `reuse` takes (and
    /// resets), or none when there is no spare.
    pub fn allocate_spare(&mut self, reuse: impl FnOnce(&mut dyn Payload) -> bool) -> Option<Word> {
        let mut boxed = self.spare.pop()?;
        if !reuse(&mut *boxed) {
            return None;
        }
        Some(self.store_payload(boxed))
    }

    /// Take the payload out of a finished object for a later one: the object
    /// then owns nothing, and its payload is kept while there is room.
    /// The caller must first clear its traced words: spares are not roots.
    pub fn retire_payload(&mut self, object: Word) {
        if kind(self.header_of(object)) != PAYLOAD {
            return;
        }
        // SAFETY: an initialized PAYLOAD cell, uniquely borrowed. Taking its
        // owner leaves a valid None, so retirement and sweep cannot drop twice.
        let Some(boxed) = (unsafe { (*(object as *mut PayloadCell)).owner.take() }) else {
            return;
        };
        if self.spare.len() < SPARE_PAYLOADS {
            self.spare.push(boxed);
        }
    }

    // ---- closures and async frames ----

    /// A closure has its entry word (#1110), then one word per parameter of its function (its layout); captures
    /// fill a prefix of those and the remaining words are unbound.
    /// The parameter words of a closure of `function` (#1167: the JIT allocates closures inline).
    #[cfg_attr(not(feature = "jit"), allow(dead_code))]
    pub(crate) fn closure_words(&self, function: u32) -> usize {
        self.layouts.closures[function as usize].len() - 1
    }

    /// Capture `index` of a closure (#1110: after its entry word).
    pub fn capture(&self, closure: Word, index: usize) -> Word {
        self.field(closure, index + 1)
    }

    /// #1517: record the machine code `closure` is called through (#1110), for one made before that code was.
    #[cfg(feature = "jit")]
    pub(crate) fn set_closure_entry(&mut self, closure: Word, code: u64) {
        debug_assert_eq!(kind(self.header_of(closure)), CLOSURE);
        self.set_field(closure, 0, code);
    }

    pub fn closure_new(&mut self, function: u32, captures: &[Word]) -> Word {
        let words = self.layouts.closures[function as usize].len();
        debug_assert!(captures.len() < words);
        self.counted("closure", 0, words + 1);
        let closure = self.allocate(words + 1);
        // SAFETY: room for the header and `words` words: the entry word (0: no entry yet), then the parameters.
        unsafe {
            *(closure as *mut u64) = header(CLOSURE, Repr::Raw, function);
            std::ptr::write_bytes((closure + 8) as *mut u64, 0, words);
            std::ptr::copy_nonoverlapping(
                captures.as_ptr(),
                (closure + CLOSURE_CAPTURES as Word) as *mut u64,
                captures.len(),
            );
        }
        closure
    }

    // ---- collection ----

    /// Mark everything reachable from `roots`, then sweep. Roots report each
    /// word with its representation; the heap traces the rest by layout.
    pub fn collect(&mut self, roots: impl FnOnce(&mut dyn FnMut(Word, Repr))) {
        self.collect_with(roots, |_, _| {});
    }

    /// `collect` with ephemerons (#503): after everything reachable from
    /// `roots` is marked, `ephemerons` is asked, with a test of whether an
    /// object is marked, to report the values of entries whose keys are.
    /// It is asked again until it reports nothing unmarked, so a value is kept
    /// only while its key is reachable some other way, and a cycle through
    /// the entry (a group's task referring to the group) is collected.
    pub fn collect_with(
        &mut self,
        roots: impl FnOnce(&mut dyn FnMut(Word, Repr)),
        mut ephemerons: impl FnMut(&dyn Fn(Word) -> bool, &mut dyn FnMut(Word, Repr)),
    ) {
        let _span = okkama_devtrace::span!("gc", "collect");
        // A freed string's address may be reused for another one.
        self.positions = Positions::default();
        // #1171: spare builder buffers are no roots; the sweep frees them.
        self.spare_buffers.clear();
        let started = self.allocations.is_some().then(crate::clock::Instant::now);
        self.collect_inner(roots, &mut ephemerons);
        if let (Some(allocations), Some(started)) = (&mut self.allocations, started) {
            allocations.collection_nanos += started.elapsed().as_nanos() as u64;
        }
    }

    fn collect_inner(
        &mut self,
        roots: impl FnOnce(&mut dyn FnMut(Word, Repr)),
        ephemerons: &mut Ephemerons<'_>,
    ) {
        crate::maps::begin_pass();
        let marking = self.allocations.is_some().then(crate::clock::Instant::now);
        let mut worklist = std::mem::take(&mut self.worklist);
        let mut slices = Vec::new();
        let mut liveness = std::mem::take(&mut self.liveness);
        liveness.reset(&self.pages);
        let verify_smalls = cfg!(debug_assertions) || self.stress;
        let mut marker = Marker {
            worklist: &mut worklist,
            slices: &mut slices,
            lo: liveness.lo,
            map: &mut liveness.map,
            traced: 0,
            scanned: 0,
            smalls_set: 0,
            smalls: self.smalls,
            counting: self.allocations.is_some() || okkama_devtrace::active(),
            verify_smalls,
        };
        // An object is marked when it is queued, not when it is traced
        // (#438): one shared by many edges enters the worklist once.
        let roots_span = okkama_devtrace::span!("gc", "mark roots");
        // #1300: a collection is a safepoint: released pins stop being roots here; held ones are roots.
        for block in &mut self.large {
            let Some(pin) = &block.pin else { continue };
            if pin.is_released() { block.pin = None; continue; }
            // SAFETY: a pinned array is a live large object (it was a root since it was pinned).
            unsafe { mark_and_queue(block.base, &mut marker) };
        }
        roots(&mut |word, repr| {
            if let Some(pointer) = repr.pointer(word) {
                // SAFETY: a root is a live object pointer.
                unsafe { mark_and_queue(pointer, &mut marker) };
            }
        });
        // #1168: the shared instances are roots of every collection of a running heap.
        for word in self.canonical.words() {
            // SAFETY: each is a live object the heap made and never frees while it runs.
            unsafe { mark_and_queue(word, &mut marker) };
        }
        drop(roots_span);
        loop {
            let trace_span = okkama_devtrace::span!("gc", "mark trace");
            self.mark_reachable(&mut marker);
            drop(trace_span);
            // SAFETY: keys are live object pointers; their headers are read.
            let marked = |object: Word| unsafe { *(object as *const u64) } & MARK != 0;
            let mut found = false;
            ephemerons(&marked, &mut |word, repr| {
                if let Some(pointer) = repr.pointer(word)
                    && unsafe { *(pointer as *const u64) } & MARK == 0
                {
                    // SAFETY: an ephemeron value is a live object pointer.
                    unsafe { mark_and_queue(pointer, &mut marker) };
                    found = true;
                }
            });
            if !found {
                break;
            }
        }
        if let (Some(allocations), Some(marking)) = (&mut self.allocations, marking) {
            allocations.mark_nanos += marking.elapsed().as_nanos() as u64;
        }
        let (traced, scanned) = (marker.traced, marker.scanned);
        self.memory.smalls_set += marker.smalls_set;
        self.memory.elements_traced += traced;
        self.memory.elements_scanned += scanned;
        okkama_devtrace::count!("gc", "array elements traced", traced);
        okkama_devtrace::count!("gc", "array elements scanned for smalls", scanned);
        self.memory.peaks.mark_bytes = self.memory.peaks.mark_bytes
            .max(worklist.capacity() * size_of::<Word>() + slices.capacity() * size_of::<(Word, usize, Repr)>());
        self.memory.peaks.liveness_bytes = self.memory.peaks.liveness_bytes.max(liveness.map.capacity());
        self.liveness = liveness;
        self.worklist = worklist;
        // Watched objects that died, found by their marks before the sweep:
        // a pass over the watched few, instead of a set lookup for every dead
        // cell in the sweep (#503).
        if !self.watched.is_empty() {
            // SAFETY: watched addresses are objects allocated and not yet
            // reported dead, so their headers are live until this sweep.
            let dead: Vec<Word> = self
                .watched
                .iter()
                .copied()
                .filter(|&object| unsafe { *(object as *const u64) } & MARK == 0)
                .collect();
            for object in dead {
                self.watched.remove(&object);
                self.released.push(object);
            }
        }
        let swept = self.allocations.is_some().then(crate::clock::Instant::now);
        if self.ages.is_some() {
            self.age_census();
        }
        self.sweep();
        if let (Some(allocations), Some(swept)) = (&mut self.allocations, swept) {
            allocations.sweep_nanos += swept.elapsed().as_nanos() as u64;
        }
    }

    /// Mark everything reachable from the worklist. A long array or builder buffer becomes a run of elements
    /// (#1185), marked a slice at a time once the worklist is empty: the worklist then holds one slice's objects and
    /// what they reach. What is marked is the same as tracing each object whole; only the order differs.
    fn mark_reachable(&self, marker: &mut Marker<'_>) {
        loop {
            if let Some(object) = marker.worklist.pop() {
                if self.mark_slices && let Some(run) = long_elements(object) {
                    if let Some(buffer) = run.1 {
                        // SAFETY: a builder's buffer is a live object pointer.
                        unsafe { mark_and_queue(buffer, marker) };
                    }
                    marker.slices.push(run.0);
                    continue;
                }
                if marker.counting {
                    marker.traced += traced_elements(object);
                }
                let mut push = |word: Word, repr: Repr| {
                    if let Some(pointer) = repr.pointer(word) {
                        // SAFETY: a traced field holds a live object pointer.
                        unsafe { mark_and_queue(pointer, marker) };
                    }
                };
                self.trace_object(object, &mut push);
            } else if let Some((slot, left, repr)) = marker.slices.pop() {
                let taken = left.min(MARK_SLICE);
                marker.traced += taken as u64;
                if left > taken {
                    marker.slices.push((slot + (taken * 8) as Word, left - taken, repr));
                }
                for index in 0..taken {
                    // SAFETY: the run lies within its array's elements or its builder's slots below the length.
                    let word = unsafe { *((slot + (index * 8) as Word) as *const u64) };
                    if let Some(pointer) = repr.pointer(word) {
                        // SAFETY: an element holds a live object pointer.
                        unsafe { mark_and_queue(pointer, marker) };
                    }
                }
            } else {
                return;
            }
        }
    }

    /// #881: every object reachable from the values `starts` by the collector's layouts, without marking anything:
    /// a borrow is a reference, so the walk follows what the collector traces. A frame is reached but not entered:
    /// a Future the walk reaches is kept whole by its cache.
    pub fn reachable(&self, starts: &[(Word, Repr)]) -> std::collections::BTreeSet<Word> {
        let mut seen = std::collections::BTreeSet::new();
        let mut worklist: Vec<Word> = starts.iter().filter_map(|&(word, repr)| repr.pointer(word)).collect();
        while let Some(object) = worklist.pop() {
            if !seen.insert(object) {
                continue;
            }
            // SAFETY: a queued word is a live object pointer.
            if kind(unsafe { *(object as *const u64) } & !MARK) == FRAME {
                continue;
            }
            let mut push = |word: Word, repr: Repr| {
                if let Some(pointer) = repr.pointer(word) {
                    worklist.push(pointer);
                }
            };
            self.trace_object(object, &mut push);
        }
        seen
    }

    /// Devtrace (#1291): the bytes of the packed byte arrays (`@byte`) that `starts` reach, through every object,
    /// frames included (what a root keeps alive). Diagnostic, linear in what is reached.
    pub fn reached_bytes(&self, starts: &[Word]) -> u64 {
        let mut seen = std::collections::HashSet::new();
        let mut worklist: Vec<Word> = starts.to_vec();
        let mut bytes = 0u64;
        while let Some(object) = worklist.pop() {
            if object == 0 || object & 7 != 0 || !seen.insert(object) {
                continue;
            }
            // SAFETY: a queued word is a live object pointer; the mark bit is masked out.
            let header = unsafe { *(object as *const u64) } & !MARK;
            if kind(header) == ARRAY && header & PACKED != 0 && header & SHARED == 0 {
                bytes += u64::from(payload(header));
            }
            self.trace_object(object, &mut |word: Word, repr: Repr| {
                if let Some(pointer) = repr.pointer(word) {
                    worklist.push(pointer);
                }
            });
        }
        bytes
    }

    /// #881: the traced fields of a live frame below the byte offset `limit` (its language slots, below the tail),
    /// with their representations.
    pub fn frame_fields_below(&self, frame: Word, limit: u64) -> Vec<(Word, Repr)> {
        // SAFETY: `frame` is a live frame pointer; the mark bit is masked out.
        let header = unsafe { *(frame as *const u64) } & !MARK;
        if kind(header) != FRAME {
            return Vec::new();
        }
        self.trace_layouts.frames[payload(header) as usize].iter()
            .filter(|slot| 8 + slot.index as u64 * 8 < limit)
            // SAFETY: the index comes from this frame's layout.
            .map(|slot| (unsafe { *((frame + 8 + slot.index as Word * 8) as *const u64) }, slot.repr))
            .collect()
    }

    /// #588: does `value` reach an async frame (a Future) or a closure? Such a value is not kept between REPL
    /// cells. Payloads (maps, builders) are walked through their own trace.
    pub fn reaches_frame_or_closure(&self, value: Word, repr: Repr) -> bool {
        let mut pending = vec![(value, repr)];
        let mut seen = std::collections::HashSet::new();
        while let Some((word, repr)) = pending.pop() {
            let Some(object) = repr.pointer(word) else { continue };
            if !seen.insert(object) {
                continue;
            }
            // SAFETY: a pointer reached from a live value is a live object.
            let header = unsafe { *(object as *const u64) } & !MARK;
            if matches!(kind(header), FRAME | CLOSURE) {
                return true;
            }
            self.trace_object(object, &mut |child, repr| pending.push((child, repr)));
        }
        false
    }

    /// The traced fields of one live object, as the collector reads them.
    /// #1174: generic over the visitor, so marking's visitor is inlined into the field loops; only a payload's own
    /// `trace` takes it as `dyn`.
    #[inline]
    fn trace_object<P: FnMut(Word, Repr) + ?Sized>(&self, object: Word, push: &mut P) {
        {
            // SAFETY: `object` is a live object pointer; the mark bit is masked out.
            let header = unsafe { *(object as *const u64) } & !MARK;
            let fields = |layout: &[TraceSlot], push: &mut P| {
                for &TraceSlot { index, repr } in layout {
                    push(
                        // SAFETY: the index comes from this object's full layout.
                        unsafe { *((object + 8 + index as Word * 8) as *const u64) },
                        repr,
                    );
                }
            };
            match kind(header) {
                OBJECT => fields(&self.trace_layouts.objects[payload(header) as usize], push),
                CLOSURE => fields(&self.trace_layouts.closures[payload(header) as usize], push),
                FRAME => fields(&self.trace_layouts.frames[payload(header) as usize], push),
                // A shared version keeps its buffer alive; the buffer traces
                // the slots below its frontier like any array.
                ARRAY if header & SHARED != 0 => push(unsafe { *((object + 16) as *const u64) }, Repr::Ref),
                // A string version keeps its text buffer alive (#255).
                STRING if header & SHARED != 0 => push(unsafe { *((object + 16) as *const u64) }, Repr::Ref),
                // A trie keeps its root and its tail; they trace the rest.
                ARRAY if header & TRIE != 0 => {
                    push(unsafe { *((object + 8) as *const u64) }, Repr::Ref);
                    push(unsafe { *((object + 16) as *const u64) }, Repr::Ref);
                }
                ARRAY => {
                    let repr = element_repr(header);
                    if repr != Repr::Raw {
                        for index in 0..payload(header) as usize {
                            push(
                                unsafe { *((object + 8 + index as Word * 8) as *const u64) },
                                repr,
                            );
                        }
                    }
                }
                // #1171: the buffer is marked as a leaf; the builder traces the slots below its length.
                BUILDER => {
                    // SAFETY: a builder has four words; its buffer, when it has one, `capacity` slots.
                    let (length, buffer) = unsafe {
                        (*((object + BUILDER_LENGTH as Word) as *const u64), *((object + BUILDER_BUFFER as Word) as *const u64))
                    };
                    if buffer != 0 {
                        push(buffer, Repr::Ref);
                        let repr = element_repr(header);
                        if repr != Repr::Raw {
                            for index in 0..length as Word {
                                push(unsafe { *((buffer + 8 + index * 8) as *const u64) }, repr);
                            }
                        }
                    }
                }
                PAYLOAD => {
                    // SAFETY: every marked PAYLOAD has an initialized owner.
                    if let Some(payload) = unsafe { &(*(object as *const PayloadCell)).owner } {
                        payload.trace(&mut |word, repr| push(word, repr));
                    }
                }
                _ => {}
            }
        }
    }

    /// Keep as many empty pages as the next cycle can fill before its
    /// collection, plus a few, and free the rest (#435): after a burst the
    /// heap shrinks back instead of keeping, and sweeping, its high-water
    /// pages for the life of the program. Kept pages offer their cells like
    /// any other; the allocator returns freed ones to the system.
    fn release_empty_pages(&mut self, empty: Vec<(usize, Reserved)>) {
        let keep = self.threshold / PAGE_BYTES + EMPTY_PAGES_SLACK;
        self.memory.peaks.empty_pages_kept = self.memory.peaks.empty_pages_kept.max(keep.min(empty.len()));
        let mut freed = Vec::new();
        for (count, (index, reserved)) in empty.into_iter().enumerate() {
            if count < keep || self.stress {
                self.reserve[self.pages[index].class].push(reserved);
            } else {
                freed.push(index);
            }
        }
        if freed.is_empty() {
            return;
        }
        let mut index = 0;
        let mut next = freed.iter().peekable();
        self.pages.retain(|_| {
            let drop = next.peek() == Some(&&index);
            if drop {
                next.next();
            }
            index += 1;
            !drop
        });
    }

    /// Overwrite every free cell past its link (collector stress).
    /// `idle`: pages the sweep kept idle without a look; nothing on them changed since an earlier sweep poisoned
    /// them, so they are not poisoned again (#1114: every stress collection repoisoned every empty page).
    fn poison(&mut self, idle: &std::collections::HashSet<u32>) {
        for (class, &size) in CELL_WORDS.iter().enumerate() {
            let fresh = |reserved: &&Reserved| !idle.contains(&reserved.page);
            // #1114: an unthreaded page is poisoned whole, headers included (POISON is no kind).
            for reserved in self.reserve[class].iter().filter(fresh).filter(|reserved| !reserved.threaded) {
                for word in 0..reserved.bytes / 8 {
                    // SAFETY: the words of a live page none of whose cells is live.
                    unsafe { *((reserved.head + word as Word * 8) as *mut u64) = POISON };
                }
            }
            let chains = self.reserve[class].iter().filter(fresh).filter(|reserved| reserved.threaded).map(|reserved| reserved.head);
            for mut cell in std::iter::once(self.free[class]).chain(chains) {
                while cell != 0 {
                    for word in 2..size {
                        // SAFETY: a free cell of `size` words inside a live page.
                        unsafe { *((cell + word as Word * 8) as *mut u64) = POISON };
                    }
                    cell = unsafe { *((cell + 8) as *const u64) };
                }
            }
        }
    }

    fn sweep(&mut self) {
        let _span = okkama_devtrace::span!("gc", "sweep");
        // Development counters (#538), per page, reported once per sweep. Nothing is counted per cell: the
        // cell loop stays the shape it had in 0.5.8, which #922 measured ~5% faster on allocation-heavy runs.
        let (mut full_cells, mut empty_cells, mut visited, mut idle_pages, mut dead_pages) = (0, 0, 0, 0u64, 0u64);
        self.free = [0; CELL_WORDS.len()];
        for chains in &mut self.reserve {
            chains.clear();
        }
        if let Some(allocations) = &mut self.allocations {
            allocations.live_dense.iter_mut().for_each(|slot| *slot = (0, 0));
        }
        let mut live = 0;
        let mut external_live = 0;
        // Pages with no live cell (#435): their chains wait until the end of
        // the sweep decides how many empty pages the next cycle needs.
        let mut empty: Vec<(usize, Reserved)> = Vec::new();
        let mut idle_ids = std::collections::HashSet::new();
        let touched = std::mem::take(&mut self.touched);
        for (index, page) in self.pages.iter_mut().enumerate() {
            let size = CELL_WORDS[page.class];
            let cells = page.memory.len() / size;
            // #538: empty at the last sweep and no allocation took its chain since: nothing on it can be marked,
            // and its free chain is intact, so it is empty again without a walk.
            if let Some(reserved) = page.idle
                && !touched.contains(&page.id)
            {
                if self.stress {
                    idle_ids.insert(page.id);
                }
                visited += cells;
                empty_cells += cells;
                idle_pages += 1;
                empty.push((index, reserved));
                continue;
            }
            let base = page.memory.as_mut_ptr() as Word;
            // #1114: a general page with no marked cell by the liveness map goes back whole, unread; it is
            // threaded when the allocator takes it. (An owner page is always walked: its dead cells drop now.)
            if page.class < CLASSES.len() && self.liveness.clear(base, cells * size * 8) {
                empty_cells += cells;
                dead_pages += 1;
                let reserved = Reserved { head: base, bytes: cells * size * 8, page: page.id, threaded: false };
                page.idle = Some(reserved);
                empty.push((index, reserved));
                continue;
            }
            let mut kept = 0;
            let mut chain = 0;
            let step = size * 8;
            for cell in (0..cells).rev() {
                let address = base + (cell * step) as Word;
                // SAFETY: every cell of a page starts with a header.
                let header = unsafe { *(address as *const u64) };
                if header & MARK != 0 {
                    unsafe { *(address as *mut u64) = header & !MARK };
                    kept += 1;
                    external_live += unsafe { owned_bytes(address, header) };
                    if let Some(allocations) = &mut self.allocations {
                        census(&mut allocations.live_dense, header, step);
                    }
                    continue;
                }
                if kind(header) != FREE {
                    unsafe { release(address, header) };
                    unsafe { *(address as *mut u64) = 0 };
                }
                unsafe { *((address + 8) as *mut u64) = chain };
                chain = address;
            }
            live += kept * step;
            visited += cells;
            if kept == cells {
                full_cells += cells;
            }
            if kept == 0 {
                empty_cells += cells;
            }
            if kept == 0 {
                let reserved = Reserved { head: chain, bytes: cells * size * 8, page: page.id, threaded: true };
                page.idle = Some(reserved);
                empty.push((index, reserved));
            } else {
                page.idle = None;
                if chain != 0 {
                    let bytes = (cells - kept) * size * 8;
                    self.reserve[page.class].push(Reserved { head: chain, bytes, page: page.id, threaded: true });
                }
            }
        }
        let mut large_bytes = 0;
        // #1171: large builder buffers: a marked one lives on, a dead one (its builder unreachable) is freed.
        self.builder_large.retain(|&(address, words)| {
            // SAFETY: a live raw allocation of `words` words starting with a header.
            let header = unsafe { *(address as *const u64) };
            if header & MARK != 0 {
                unsafe { *(address as *mut u64) = header & !MARK };
                live += words * 8;
                large_bytes += words * 8;
                true
            } else {
                // SAFETY: allocated with this layout; unreachable, so nothing refers to it.
                unsafe { std::alloc::dealloc(address as *mut u8, std::alloc::Layout::array::<u64>(words).expect("buffer size")) };
                false
            }
        });
        self.large.retain_mut(|memory| {
            let address = memory.as_mut_ptr() as Word;
            let header = memory.header();
            if header & MARK != 0 {
                // SAFETY: the block's header word.
                unsafe { memory.as_mut_ptr().write(header & !MARK) };
                live += memory.len() * 8;
                if let Some(allocations) = &mut self.allocations {
                    census(&mut allocations.live_dense, header, memory.len() * 8);
                }
                large_bytes += memory.len() * 8;
                external_live += unsafe { owned_bytes(address, header) };
                true
            } else {
                unsafe { release(address, header) };
                false
            }
        });
        self.large_bytes = large_bytes;
        if let Some(allocations) = &mut self.allocations {
            let Allocations { live_dense, live, .. } = &mut **allocations;
            census_map(live_dense, live);
        }
        self.live = live;
        self.live_sum += live;
        // Map nodes freed by this sweep are already gone from the live count.
        let (nodes_allocated, nodes_live) = crate::maps::node_memory();
        let external = self.external + nodes_allocated.saturating_sub(self.nodes_at_collection);
        if external > self.allocated {
            self.external_collections += 1;
        }
        self.allocated_before += self.allocated;
        self.allocated = 0;
        self.external_before += external;
        self.external = 0;
        self.nodes_at_collection = nodes_allocated;
        let external_live = external_live + nodes_live;
        self.external_live = external_live;
        // #1324: live native memory joins `external_live` when the host settles it (`Heap::settle_native`).
        self.threshold = if self.stress { 0 } else { (live + external_live).max(COLLECTION_FLOOR) };
        self.release_empty_pages(empty);
        // After the empty pages join the reserve (#1114: before, their cells escaped the poison).
        if self.stress {
            self.poison(&idle_ids);
        }
        self.collections += 1;
        okkama_devtrace::count!("gc", "sweep cells visited", visited);
        okkama_devtrace::count!("gc", "sweep cells in full pages", full_cells);
        okkama_devtrace::count!("gc", "sweep cells in empty pages", empty_cells);
        okkama_devtrace::count!("gc", "sweep pages kept idle without a walk", idle_pages);
        okkama_devtrace::count!("gc", "sweep pages dead by the liveness map", dead_pages);
        self.memory.dead_pages_unread += dead_pages;
        self.idle_pages_kept += idle_pages;
    }
}

/// The word of a buffer slot nothing has written (#247): no element is ever
/// this word — an `int` or a reference is never 0, a raw word never the
/// unbound marker — and neither is a pointer to the collector.
pub fn free_slot(repr: Repr) -> Word {
    if repr == Repr::Raw { crate::word::UNBOUND_RAW } else { crate::word::UNBOUND }
}

/// Conservative allocator-overhead allowance for the concrete payload box
/// (#331/#436). The owning fat pointer is now charged as part of the GC cell,
/// so the removed outer box and its rounding are no longer external memory.
const BOX_BYTES: usize = 16;

/// Rust memory of a payload: its box, its struct and what it owns.
fn payload_bytes(payload: &dyn Payload) -> usize {
    BOX_BYTES + std::mem::size_of_val(payload) + payload.external_bytes()
}

/// Rust memory of the digits of a big integer and its box.
fn big_bytes(n: &BigInt) -> usize {
    (n.bits() / 8) as usize + 32
}

/// Rust memory owned by a live object: a payload or a big integer.
///
/// SAFETY: `address` is a live object with `header`.
unsafe fn owned_bytes(address: Word, header: u64) -> usize {
    match kind(header) {
        BIGINT => big_bytes(unsafe { &*(*((address + 8) as *const u64) as *const BigInt) }),
        PAYLOAD => unsafe { &(*(address as *const PayloadCell)).owner }
            .as_deref().map_or(0, payload_bytes),
        _ => 0,
    }
}

/// #1185: the elements of `object` when it is an array or builder whose traced elements are more than
/// [`MARK_SLICE`], as a run (first slot, count, representation), with a builder's buffer to mark. `trace_object`
/// traces the same words.
///
/// SAFETY of the reads: `object` is a live object pointer (queued by marking).
#[inline(always)]
fn long_elements(object: Word) -> Option<((Word, usize, Repr), Option<Word>)> {
    // SAFETY: a queued word is a live object pointer; its header is marked.
    let header = unsafe { *(object as *const u64) } & !MARK;
    let repr = element_repr(header);
    if repr == Repr::Raw {
        return None;
    }
    match kind(header) {
        ARRAY if header & (SHARED | TRIE) == 0 && payload(header) as usize > MARK_SLICE => {
            Some(((object + 8, payload(header) as usize, repr), None))
        }
        BUILDER => {
            // SAFETY: a builder has four words; its buffer, when it has one, `capacity` slots.
            let (length, buffer) = unsafe {
                (*((object + BUILDER_LENGTH as Word) as *const u64), *((object + BUILDER_BUFFER as Word) as *const u64))
            };
            (buffer != 0 && length as usize > MARK_SLICE).then_some(((buffer + 8, length as usize, repr), Some(buffer)))
        }
        _ => None,
    }
}

/// #1186: may `header`'s array carry [`SMALLS`]? A flat array of Repr Int: not SHARED, TRIE, BUFFER or PACKED.
#[inline(always)]
fn smalls_eligible(header: u64) -> bool {
    header & SMALLS_TEST == SMALLS_WANT || header & SMALLS_TEST == SMALLS_WANT | SMALLS
}

/// #1186: the bits that decide whether an array may carry [`SMALLS`] and whether it does: the kind, the
/// representation and the flags. One masked compare per popped object.
const SMALLS_TEST: u64 = 0xff | (3 << 9) | SHARED | TRIE | BUFFER | PACKED | SMALLS;
const SMALLS_WANT: u64 = ARRAY as u64 | ((Repr::Int as u64) << 9);

/// #1186: the only writer of [`SMALLS`] (through [`Heap::mark_smalls`] at birth, [`scan_smalls`] when marking).
/// Refuses, in every build, an array that may not carry it.
///
/// SAFETY: `array` is a live array cell whose elements are all tagged small ints and are never written again.
#[inline(always)]
unsafe fn set_smalls(array: Word, count: &mut u64) {
    // SAFETY: the cell's header word.
    let header = unsafe { &mut *(array as *mut u64) };
    if smalls_eligible(*header) && *header & SMALLS == 0 {
        *header |= SMALLS;
        *count += 1;
    }
}

/// #1186: when `object` (an array just marked, `header` its header before the mark) is a flat int array not yet
/// [`SMALLS`], AND its elements' tags, stopping at the first even word (a pointer, or a zero, which is not small
/// either). True when they were all small: the array is then marked SMALLS and needs no tracing. False for anything
/// else, which is traced as before.
///
/// SAFETY: `object` is a live array the collector is marking.
#[inline]
unsafe fn scan_smalls(object: Word, header: u64, marker: &mut Marker<'_>) -> bool {
    if header & SMALLS_TEST != SMALLS_WANT {
        return false;
    }
    let length = payload(header) as usize;
    // SAFETY: a flat array's `length` elements follow its header.
    let elements = unsafe { std::slice::from_raw_parts((object + 8) as *const u64, length) };
    let mut scanned = 0;
    let mut small = true;
    // Chunks of eight: their tags ANDed without a branch per word, one test per chunk.
    for chunk in elements.chunks(8) {
        scanned += chunk.len();
        if chunk.iter().fold(1, |all, &word| all & word) & 1 == 0 {
            small = false;
            break;
        }
    }
    marker.scanned += scanned as u64;
    if small {
        // SAFETY: every element is a tagged small int; a flat int array is never written again.
        unsafe { set_smalls(object, &mut 0) };
        marker.smalls_set += 1;
    }
    small
}

/// #1186: the debug and stress re-scan of a [`SMALLS`] array: any even word is a violation.
#[cold]
fn verify_smalls(array: Word, header: u64) {
    let length = payload(header) as usize;
    // SAFETY: a SMALLS array is flat: `length` elements follow its header.
    let elements = unsafe { std::slice::from_raw_parts((array + 8) as *const u64, length) };
    if elements.iter().any(|&word| word & 1 == 0) {
        smalls_violated(array);
    }
}

/// #1186: the elements tracing `object` reads (an array's, a builder's below its length), for the counter.
#[inline(always)]
fn traced_elements(object: Word) -> u64 {
    // SAFETY: a queued object's header; a builder has four words.
    let header = unsafe { *(object as *const u64) };
    match kind(header) {
        ARRAY if header & (SHARED | TRIE | PACKED) == 0 && element_repr(header) != Repr::Raw => u64::from(payload(header)),
        BUILDER => unsafe { *((object + BUILDER_LENGTH as Word) as *const u64) },
        _ => 0,
    }
}

/// #1186: a [`SMALLS`] array that holds an even word (a pointer or a zero): the bit lied. Debug builds and collector
/// stress look at every SMALLS array they mark.
#[cold]
#[inline(never)]
fn smalls_violated(array: Word) -> ! {
    panic!("SMALLS array {array:#x} holds a word that is not a small int");
}

/// Mark `object` and queue it for tracing, unless it is marked already
/// (#438): each reachable object enters the worklist once.
///
/// SAFETY: `object` is a live object pointer.
#[inline(always)]
unsafe fn mark_and_queue(object: Word, marker: &mut Marker<'_>) {
    let header = unsafe { *(object as *const u64) };
    if header & MARK == 0 {
        unsafe { *(object as *mut u64) = header | MARK };
        // #1174: an object with nothing to trace is marked and not queued.
        let leaf = match kind(header) {
            STRING => header & SHARED == 0,
            BIGINT => true,
            ARRAY if header & (SHARED | TRIE) != 0 => false,
            ARRAY if element_repr(header) == Repr::Raw => true,
            // #1186: known small; under verification, re-scanned with the bit's one contract (any even word, zero
            // included, is a violation).
            ARRAY if header & SMALLS != 0 => {
                if marker.verify_smalls {
                    verify_smalls(object, header);
                }
                true
            }
            // #1186: a flat int array not yet known small, met for the first time in this collection: its tags,
            // stopping at the first pointer. All small, it is marked SMALLS and is a leaf from now on; otherwise it
            // is queued as before (a run past MARK_SLICE elements, else traced whole). Only the arms for arrays
            // pay for it: objects, the bulk of most heaps, take none of these tests.
            ARRAY => marker.smalls && unsafe { scan_smalls(object, header, marker) },
            _ => false,
        };
        // #1114: its granule holds a live cell (an address outside the span, a large object, sets nothing).
        if let Some(granule) = marker.map.get_mut((object.wrapping_sub(marker.lo) >> GRANULE_SHIFT) as usize) {
            *granule = 1;
        }
        if !leaf {
            marker.worklist.push(object);
        }
    }
}

/// Thread `words` words of cells of `size` words from `base` into a free list (each cell FREE, its second word
/// the next); the head is the first cell.
fn thread(base: Word, words: usize, size: usize) -> Word {
    let mut head = 0;
    for cell in (0..words / size).rev() {
        let address = base + (cell * size * 8) as Word;
        // SAFETY: cells of a live page.
        unsafe {
            *(address as *mut u64) = header(FREE, Repr::Raw, 0);
            *((address + 8) as *mut u64) = head;
        }
        head = address;
    }
    head
}

/// Drop Rust data owned by a dead object.
///
/// SAFETY: `address` is a dead object with `header`, released exactly once.
unsafe fn release(address: Word, header: u64) {
    match kind(header) {
        BIGINT => drop(unsafe { Box::from_raw(*((address + 8) as *const u64) as *mut BigInt) }),
        PAYLOAD => {
            // Take before dropping: even an unwinding destructor leaves an
            // initialized empty owner, never a second owning copy.
            drop(unsafe { (*(address as *mut PayloadCell)).owner.take() });
        }
        _ => {}
    }
}

/// #1168: the one shared instance of each empty array representation, each empty map's key and value
/// representation and each shareable fieldless object type, made on first use and kept as roots by the heap.
/// Sharing is invisible: these values have no fields to differ in, no identity, no destroy and no in-place writer.
#[derive(Debug, Default)]
pub(crate) struct Canonical {
    arrays: Vec<(u64, Word)>,
    maps: Vec<((Repr, Repr), Word)>,
    objects: Vec<Option<Word>>,
    shareable: Vec<bool>,
}

impl Canonical {
    fn words(&self) -> impl Iterator<Item = Word> + '_ {
        self.arrays.iter().map(|(_, word)| *word)
            .chain(self.maps.iter().map(|(_, word)| *word))
            .chain(self.objects.iter().flatten().copied())
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        // #1300: a job may still read a pinned array (its execute is detached at teardown): the array's block
        // moves into its pin, which frees it at release, instead of being freed with the heap.
        let mut index = 0;
        while index < self.large.len() {
            let held = self.large[index].pin.take().filter(|pin| !pin.is_released());
            let Some(pin) = held else { index += 1; continue };
            let mut state = pin.lock();
            if state.holders == 0 { index += 1; continue; }
            let block = self.large.swap_remove(index);
            self.large_bytes -= block.len() * 8;
            okkama_devtrace::count!("runtime", "extension pinned blocks handed over", 1);
            state.owned = Some(block);
        }
        // Terminal teardown (including STOP/host drop) does not promise language cleanup.
        // Only collection of a running heap checks lost ownership roots.
        // Release Rust data of every remaining object, the shared instances' too (#1168).
        self.canonical = Canonical::default();
        self.collect(|_| {});
    }
}

impl std::fmt::Display for Integer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Small(n) => write!(f, "{n}"),
            Self::Big(n) => write!(f, "{n}"),
        }
    }
}

/// Bytes of the UTF-8 sequence that starts with `lead`.
fn utf8_width(lead: u8) -> usize {
    match lead {
        0x00..=0x7F => 1,
        0xC0..=0xDF => 2,
        0xE0..=0xEF => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod length_tests {
    use super::length;

    /// #985: a header length is checked, not truncated.
    #[test]
    fn header_lengths_up_to_u32_max_pass_and_longer_ones_stop() {
        assert_eq!(length(0), 0);
        assert_eq!(length(u32::MAX as usize), u32::MAX);
        // A 32-bit target (#1131) has no longer length to give.
        #[cfg(target_pointer_width = "64")]
        {
            let longer = std::panic::catch_unwind(|| length(u32::MAX as usize + 1));
            let message = longer.expect_err("must stop");
            let text = message.downcast_ref::<String>().cloned().unwrap_or_default();
            assert!(text.contains("passes the 4 GiB limit"), "{text}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #1200: a page outside the liveness map — the map off with a previous collection's `lo`, below `lo`, past
    /// its end — is walked, never indexed: a debug build overflowed on `base - lo`.
    #[test]
    fn liveness_answers_only_inside_its_map() {
        let off = Liveness { lo: 1 << 40, map: Vec::new(), on: false };
        assert!(!off.clear(4096, 8));
        let on = Liveness { lo: 1 << 20, map: vec![0, 1, 0], on: true };
        assert!(!on.clear((1 << 20) - 4096, 8), "below lo");
        assert!(on.clear(1 << 20, 4096), "the first granule is clear");
        assert!(!on.clear((1 << 20) + 4096, 8), "the second holds a marked cell");
        assert!(!on.clear((1 << 20) + 3 * 4096, 8), "past the map");
        assert!(!on.clear(1 << 20, 0), "no bytes");
    }
    use crate::word::UNBOUND;
    use std::rc::Rc;

    /// #720: a heap made with stress on (`SPARROW_CORE_GC_STRESS=1`) and then set off collects like a heap that
    /// never had it: not at every safepoint, only when the floor is reached.
    #[test]
    fn stress_off_restores_the_collection_threshold() {
        let mut heap = Heap::new(layouts());
        heap.set_stress(true);
        heap.allocate(4);
        assert!(heap.needs_collection());
        heap.set_stress(false);
        assert!(!heap.needs_collection());
        let fresh = Heap::new(layouts());
        assert_eq!(heap.threshold, fresh.threshold);
        while !heap.needs_collection() {
            heap.allocate(64);
        }
        assert!(heap.allocated >= COLLECTION_FLOOR);
    }

    /// #1300: a large length that Miri can afford.
    fn pin_length() -> usize { if cfg!(miri) { SMALL_CLASS_LIMIT * 8 + 1029 } else { (1 << 20) + 3 } }

    /// #1300: a pinned array is a root of every collection while its pin is held, also when nothing else reaches
    /// it; a released pin stops being one at the next collection, which then frees the array.
    #[test]
    fn heap_pin_1300_roots_the_array_until_released() {
        let mut heap = Heap::new(layouts());
        let data = pattern(pin_length());
        let array = heap.allocate_bytes(&data);
        let pin = heap.pin_bytes(array).expect("a large flat @byte pins");
        assert_eq!(heap.stats().pinned_bytes, data.len());
        for _ in 0..3 {
            heap.collect(|_| {});
            assert_eq!(heap.stats().large, 1, "the pinned array survives a collection without other roots");
            assert_eq!(heap.bytes(array), &data[..]);
        }
        // A second view of the same array: one pin, two holders; the array stays pinned until both end.
        let second = heap.pin_bytes(array).unwrap();
        assert!(std::sync::Arc::ptr_eq(&pin, &second) && heap.pins() == 1);
        pin.release();
        assert_eq!(heap.stats().pinned_bytes, data.len(), "one view still held");
        heap.collect(|_| {});
        assert_eq!(heap.stats().large, 1);
        second.release();
        assert_eq!((heap.pins(), heap.stats().pinned_bytes), (1, 0), "dropped from the roots at the next collection");
        heap.collect(|_| {});
        assert_eq!((heap.pins(), heap.stats().large), (0, 0));
        // Small and unpacked arrays are not pinned: their callers copy.
        let small = heap.allocate_bytes(&pattern(16));
        assert!(heap.pin_bytes(small).is_none());
        let unpacked = heap.allocate_array(Repr::Raw, &vec![1; SMALL_CLASS_LIMIT + 8]);
        assert!(heap.pin_bytes(unpacked).is_none());
    }

    /// #1300: the heap dropped while a pin is held (a detached execute still reads it) hands the array's block to
    /// the pin; the bytes stay readable, and the release frees them. A pin released first is freed with the heap.
    #[test]
    fn heap_pin_1300_outlives_the_heap() {
        let mut heap = Heap::new(layouts());
        let data = pattern(pin_length());
        let array = heap.allocate_bytes(&data);
        let held = heap.pin_bytes(array).unwrap();
        let other = heap.allocate_bytes(&data);
        let released = heap.pin_bytes(other).unwrap();
        released.release();
        drop(heap);
        assert!(held.owns_block() && !released.owns_block());
        // SAFETY: the pin owns the block: its bytes are where they were.
        assert_eq!(unsafe { std::slice::from_raw_parts((array + 8) as *const u8, data.len()) }, &data[..]);
        held.release();
        assert!(!held.owns_block());
    }

    /// #1300: an adopted block is the array `allocate_bytes` makes of the same bytes, for every padding and for a
    /// `used` below the capacity (the block shrinks); a small `used` is copied into a cell. A dropped block is
    /// freed (discard).
    #[test]
    fn heap_adopt_1300_matches_allocate_bytes() {
        let mut heap = Heap::new(layouts());
        assert!(ByteBlock::new(64).is_none() && !ByteBlock::is_large(64), "a small block is refused");
        // Past the length limit: a length a 32-bit target cannot even express (wasm32, i686) is not tested there.
        #[cfg(target_pointer_width = "64")]
        assert!(ByteBlock::new(u32::MAX as usize + 1).is_none(), "past the length limit");
        for capacity in large_lengths() {
            for used in [capacity, capacity - 3, SMALL_CLASS_LIMIT * 8 + 1, 100, 0].into_iter().filter(|&u| u <= capacity) {
                let data = pattern(used);
                dirty(capacity);
                let mut block = ByteBlock::new(capacity).expect("a large block");
                assert_eq!(block.capacity(), capacity);
                // SAFETY: `used` <= capacity bytes of the block.
                unsafe { std::ptr::copy_nonoverlapping(data.as_ptr(), block.data(), used) };
                let adopted = heap.adopt_bytes(block, used);
                let copied = heap.allocate_bytes(&data);
                assert_eq!(heap.header_of(adopted), heap.header_of(copied), "{capacity} {used}");
                assert_eq!(heap.bytes(adopted), heap.bytes(copied));
                assert!(padding_is_zero(&heap, adopted), "{capacity} {used}");
            }
            drop(ByteBlock::new(capacity).unwrap());
        }
        heap.collect(|_| {});
        assert_eq!(heap.stats().large, 0);
    }

    /// #1326: test bytes never 0 or 0xFF, so a byte the copy missed shows up whether it reads as fresh (zero) or
    /// as the dirty buffer freed just before (0xFF).
    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 250 + 1) as u8).collect()
    }
    /// Large arrays at every padding (0–7 bytes past a word) and a few MiB, after freeing a 0xFF buffer of the
    /// same size so the allocator is likely to hand dirty memory back.
    fn large_lengths() -> Vec<usize> {
        let mut lengths: Vec<usize> = (0..8).map(|tail| SMALL_CLASS_LIMIT * 8 + tail).collect();
        // Miri interprets about a thousand times slower: there, a large array just past the limit is enough. The
        // large objects break its aliasing models (#1328), so run it without them: `MIRIFLAGS="-Zmiri-permissive-
        // provenance -Zmiri-disable-stacked-borrows" cargo +nightly miri test -p sparrow-core --lib heap_bytes_1326`.
        lengths.push(if cfg!(miri) { SMALL_CLASS_LIMIT * 8 + 1029 } else { (3 << 20) + 5 });
        lengths
    }
    /// Probabilistic for large lengths: whether the allocator hands this block back is its choice. A missed byte is
    /// caught either way (the pattern has no 0 and no 0xFF); a padding left uninitialised is caught for sure only
    /// under Miri. Small cells are reused deterministically (see `heap_bytes_1326_zeroed_bytes_are_zero`).
    fn dirty(len: usize) {
        drop(std::hint::black_box(vec![0xFFu8; (1 + len.div_ceil(8)) * 8]));
    }
    fn padding_is_zero(heap: &Heap, array: Word) -> bool {
        let len = heap.array_length(array);
        let words = 1 + len.div_ceil(8);
        // SAFETY: the array's last word.
        let last = unsafe { *((array as *const u64).add(words - 1)) };
        len.is_multiple_of(8) || last >> (len % 8 * 8) == 0
    }

    /// #1326: a large `@byte` made without zero-filling holds exactly the copied bytes and zero padding.
    #[test]
    fn heap_bytes_1326_large_copy_covers_every_byte() {
        let mut heap = Heap::new(layouts());
        for len in large_lengths() {
            assert!(Heap::class_of(1 + len.div_ceil(8)).is_none(), "{len} is a large object");
            let source = pattern(len);
            dirty(len);
            let before = heap.stats().large;
            let array = heap.allocate_bytes(&source);
            assert_eq!(heap.stats().large, before + 1);
            assert!(heap.is_bytes(array));
            assert_eq!(heap.array_length(array), len);
            assert!(heap.bytes(array) == &source[..], "the bytes of a {len}-byte array");
            assert!(padding_is_zero(&heap, array), "the padding of a {len}-byte array");
        }
    }

    /// #1326: `allocate_zeroed_bytes` (bytes_reserve) gives zeroes, small cells reused from a dirty array included.
    #[test]
    fn heap_bytes_1326_zeroed_bytes_are_zero() {
        for len in [0, 1, 7, 8, 9, 100, 1000] {
            let mut heap = Heap::new(layouts());
            let dirty: Vec<Word> = (0..64).map(|_| heap.allocate_bytes(&vec![0xFF; len])).collect();
            heap.collect(|_| {});
            let array = heap.allocate_zeroed_bytes(len);
            assert!(dirty.contains(&array), "the {len}-byte array reuses a dirty cell");
            assert_eq!(heap.array_length(array), len);
            assert!(heap.is_bytes(array));
            assert!(heap.bytes(array).iter().all(|&b| b == 0), "{len} zero bytes");
            assert!(padding_is_zero(&heap, array));
        }
        let mut heap = Heap::new(layouts());
        for len in large_lengths() {
            dirty(len);
            let array = heap.allocate_zeroed_bytes(len);
            assert_eq!(heap.array_length(array), len);
            assert!(heap.bytes(array).iter().all(|&b| b == 0), "{len} zero bytes");
            assert!(padding_is_zero(&heap, array));
        }
    }

    /// #1328: every kind of heap block (pages of several classes; large objects from `allocate`, from
    /// `allocate_bytes` uninitialised, from `allocate_zeroed_bytes` and from a finished builder's buffer, taken as is
    /// or shrunk) is written, marked, unmarked, swept and freed through integer addresses only, pages also while the
    /// heap lives on. Small enough for Miri, which this test is for:
    /// `MIRIFLAGS="-Zmiri-permissive-provenance" cargo +nightly miri test -p sparrow-core --lib heap_blocks_1328` (Stacked
    /// Borrows; add `-Zmiri-tree-borrows` for Tree Borrows). Natively it checks the same contents and counts.
    #[test]
    fn heap_blocks_1328_are_addressed_only_by_words() {
        for stress in [false, true] {
            let mut heap = Heap::new(layouts());
            heap.set_stress(stress);
            // Pages: objects, texts and small arrays of several size classes.
            let seven = heap.int(7);
            let mut kept = Vec::new();
            for n in 0..40 {
                let node = heap.object_new(0, &[UNBOUND, seven]);
                let text = heap.allocate_text(&format!("t{n}"));
                let small = heap.allocate_array(Repr::Int, &vec![word::small(n).unwrap(); 1 + n as usize % 9]);
                if n % 4 == 0 {
                    kept.extend([node, text, small]);
                }
            }
            // Large objects, one of each origin.
            let count = SMALL_CLASS_LIMIT + 3;
            let ints: Vec<Word> = (0..count as i64).map(|n| word::small(n).unwrap()).collect();
            let array = heap.allocate_array(Repr::Int, &ints);
            let bytes: Vec<u8> = (0..count * 8 + 5).map(|i| (i % 250 + 1) as u8).collect();
            let copied = heap.allocate_bytes(&bytes);
            let zeroed = heap.allocate_zeroed_bytes(count * 8 + 3);
            // A builder's buffer taken as it is, and one shrunk to its length first (`Block::from_raw` must get the
            // layout the realloc left, or the block's drop frees with the wrong one).
            let builder = heap.allocate_builder(Repr::Int, count);
            heap.builder_fill(builder, count, |n| word::small(n as i64).unwrap());
            let finished = heap.builder_finish(builder, false);
            let roomy = heap.allocate_builder(Repr::Int, count + 40);
            heap.builder_fill(roomy, count, |n| word::small(n as i64).unwrap());
            let shrunk = heap.builder_finish(roomy, false);
            heap.allocate_bytes(&bytes); // dead at once
            assert_eq!(heap.stats().large, 6);
            kept.extend([array, copied, zeroed, finished, shrunk]);
            for _ in 0..2 {
                heap.collect(|visit| kept.iter().for_each(|&word| visit(word, Repr::Ref)));
                assert_eq!(heap.stats().large, 5);
                assert!(heap.elements(array) == ints && heap.elements(finished) == ints && heap.elements(shrunk) == ints);
                assert!(heap.bytes(copied) == &bytes[..]);
                assert!(heap.bytes(zeroed).iter().all(|&byte| byte == 0));
                assert_eq!(heap.text(kept[1]), "t0");
                assert_eq!(heap.integer(heap.field(kept[0], 1)), Integer::Small(7));
                assert!(kept.iter().all(|&word| heap.header_of(word) & MARK == 0), "marks cleared");
            }
            if !stress {
                // Pages freed while the heap lives on (#435): more empty pages than a sweep keeps.
                let keep = COLLECTION_FLOOR / PAGE_BYTES + EMPTY_PAGES_SLACK;
                let cell = vec![word::small(1).unwrap(); SMALL_CLASS_LIMIT - 1];
                let burst: Vec<Word> =
                    (0..(keep + 8) * (PAGE_WORDS / SMALL_CLASS_LIMIT)).map(|_| heap.allocate_array(Repr::Int, &cell)).collect();
                heap.collect(|visit| burst.iter().chain(&kept).for_each(|&word| visit(word, Repr::Ref)));
                let peak = heap.stats().pages;
                assert!(peak > keep + 8, "{peak} pages at the peak");
                heap.collect(|visit| kept.iter().for_each(|&word| visit(word, Repr::Ref)));
                assert!(heap.stats().pages <= peak - 8, "{} pages after {peak}", heap.stats().pages);
                let again = heap.allocate_array(Repr::Int, &cell);
                heap.collect(|visit| visit(again, Repr::Ref));
                assert!(heap.elements(again) == cell);
            }
            heap.collect(|_| {});
            assert_eq!(heap.stats().large, 0);
            assert_eq!(heap.stats().live_bytes, 0);
        }
    }

    /// #1326: the collector only ever sees whole arrays: kept ones intact, dead ones freed, with stress on or off.
    #[test]
    fn heap_bytes_1326_collector_sees_whole_arrays() {
        for stress in [false, true] {
            let mut heap = Heap::new(layouts());
            heap.set_stress(stress);
            let len = if cfg!(miri) { SMALL_CLASS_LIMIT * 8 + 1029 } else { (3 << 20) + 5 };
            let source = pattern(len);
            let kept = heap.allocate_bytes(&source);
            heap.allocate_bytes(&pattern(len - 1));
            let zeroed = heap.allocate_zeroed_bytes(len);
            heap.allocate_zeroed_bytes(len + 1);
            assert!(heap.needs_collection() || !stress);
            heap.collect(|visit| { visit(kept, Repr::Ref); visit(zeroed, Repr::Ref); });
            assert_eq!(heap.stats().large, 2);
            assert!(heap.bytes(kept) == &source[..]);
            assert!(heap.bytes(zeroed).iter().all(|&b| b == 0));
            assert!(padding_is_zero(&heap, kept) && padding_is_zero(&heap, zeroed));
            heap.collect(|_| {});
            assert_eq!(heap.stats().large, 0);
            assert_eq!(heap.stats().live_bytes, 0);
        }
    }

    /// #1326 measurement, not a check: VM-thread time of a large `@byte` result (`bytes_new`) and of `bytes_reserve`,
    /// the paths before the fix (zero-filled cell, then the copy; a temporary zeroed vector copied in) against the
    /// fix, alternating, five times per size. `cargo test --release -p sparrow-core --lib heap_bytes_1326_measure
    /// -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn heap_bytes_1326_measure() {
        use std::time::Instant;
        fn before_new(heap: &mut Heap, bytes: &[u8]) -> Word {
            let array = heap.allocate(1 + bytes.len().div_ceil(8));
            // SAFETY: as allocate_bytes before #1326.
            unsafe {
                *(array as *mut u64) = header(ARRAY, Repr::Raw, length(bytes.len())) | PACKED;
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), (array + 8) as *mut u8, bytes.len());
            }
            array
        }
        for mib in [1usize, 16, 64] {
            let len = mib << 20;
            let source = pattern(len);
            let mut heap = Heap::new(layouts());
            let mut times: [Vec<f64>; 4] = Default::default();
            for _ in 0..5 {
                let mut time = |slot: usize, heap: &mut Heap, f: &dyn Fn(&mut Heap) -> Word| {
                    let start = Instant::now();
                    std::hint::black_box(f(heap));
                    times[slot].push(start.elapsed().as_secs_f64() * 1e3);
                    heap.collect(|_| {});
                };
                time(0, &mut heap, &|h| before_new(h, &source));
                time(1, &mut heap, &|h| h.allocate_bytes(&source));
                time(2, &mut heap, &|h| before_new(h, &vec![0; len]));
                time(3, &mut heap, &|h| h.allocate_zeroed_bytes(len));
            }
            for (name, mut t) in ["bytes_new before", "bytes_new after", "reserve before", "reserve after"].into_iter().zip(times) {
                let first = t[0];
                t.sort_by(f64::total_cmp);
                println!("{mib:>3} MiB {name:<17} median {:>7.3} ms  min {:>7.3}  max {:>7.3}  first {:>7.3}", t[2], t[0], t[4], first);
            }
        }
    }

    fn layouts() -> Layouts {
        Layouts {
            // 0: Node { next: ref, value: int }   1: Pair { left, right: ref }
            objects: vec![vec![Repr::Ref, Repr::Int], vec![Repr::Ref, Repr::Ref]],
            // A closure: its entry word (#1110), then a ref and an int parameter.
            closures: vec![vec![Repr::Raw, Repr::Ref, Repr::Int]],
            frames: vec![],
        }
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn gc_layout_descriptors_preserve_every_non_raw_index_and_repr() {
        // Exhaust every short layout, including empty, all-Raw and dense ones.
        for length in 0..=6 {
            for mut pattern in 0..3usize.pow(length) {
                let layout: Vec<_> = (0..length).map(|_| {
                    let repr = [Repr::Raw, Repr::Int, Repr::Ref][pattern % 3];
                    pattern /= 3;
                    repr
                }).collect();
                let full = Layouts {
                    objects: vec![layout.clone()],
                    closures: vec![layout.clone()],
                    frames: vec![layout.clone()],
                };
                let traced = TraceLayouts::new(&full);
                for slots in [&traced.objects[0], &traced.closures[0], &traced.frames[0]] {
                    let mut next = slots.iter();
                    for (index, &repr) in layout.iter().enumerate() {
                        match repr {
                            Repr::Raw => {},
                            Repr::Int | Repr::Ref => assert_eq!(next.next(), Some(&TraceSlot { index, repr })),
                        }
                    }
                    assert_eq!(next.next(), None);
                    // Differential oracle: the original full-layout loop.
                    for word in [word::UNBOUND, word::UNBOUND_RAW, 1, 3, 0x1000, u64::MAX] {
                        let before: Vec<_> = layout.iter().enumerate()
                            .filter_map(|(index, repr)| repr.pointer(word).map(|pointer| (index, pointer))).collect();
                        let after: Vec<_> = slots.iter()
                            .filter_map(|slot| slot.repr.pointer(word).map(|pointer| (slot.index, pointer))).collect();
                        assert_eq!(before, after);
                    }
                }
            }
        }
        // Word indices use usize, with no compact-index truncation.
        let mut layout = vec![Repr::Raw; 65_537];
        layout[65_536] = Repr::Int;
        let traced = TraceLayouts::new(&Layouts { objects: vec![layout], ..Layouts::default() });
        assert_eq!(&*traced.objects[0], &[TraceSlot { index: 65_536, repr: Repr::Int }]);
    }

    #[test]
    fn gc_layout_descriptor_storage_and_slot_counts() {
        for width in [0, 8, 256] {
            for repr in [Repr::Raw, Repr::Ref] {
                let mut layout = vec![repr; width];
                if width != 0 {
                    layout[0] = Repr::Ref;
                }
                let traced = TraceLayouts::new(&Layouts { objects: vec![layout], ..Layouts::default() });
                let slots = traced.objects[0].len();
                assert_eq!(slots, if width == 0 { 0 } else if repr == Repr::Raw { 1 } else { width });
                let bytes = std::mem::size_of_val(&*traced.objects)
                    + std::mem::size_of_val(&*traced.objects[0]);
                eprintln!("gc-layout width={width} repr={repr:?} slots={slots} descriptor_bytes={bytes} inline_bytes={}",
                    std::mem::size_of::<TraceLayouts>());
            }
        }
    }

    #[test]
    fn gh09_class_mapping_matches_scan_exhaustively() {
        let largest = *CLASSES.last().unwrap();
        let old = |words| CLASSES.iter().position(|&size| size >= words);
        for words in 0..=largest + 1 {
            assert_eq!(Heap::class_of(words), old(words), "words={words}");
        }
        for size in CLASSES {
            for words in [size - 1, size, size + 1] {
                assert_eq!(Heap::class_of(words), old(words), "boundary words={words}");
            }
        }
        // Query only: never try to allocate these requests. No rounding or
        // byte multiplication may wrap a large request into a small class.
        for words in [largest + 2, usize::MAX / 8, usize::MAX / 8 + 1, usize::MAX - 1, usize::MAX] {
            assert_eq!(Heap::class_of(words), None, "large words={words}");
        }
    }

    #[test]
    fn gh09_all_classes_collect_and_reuse_bounded_cells() {
        let mut heap = Heap::new(Layouts::default());
        // Flat Raw arrays let us exercise every rounded size without object
        // descriptors. Include zero length and the first large allocation.
        let sizes: Vec<usize> = (1..=CLASSES[CLASSES.len() - 1] + 1).collect();
        let mut roots = Vec::new();
        for &words in &sizes {
            let values = vec![0x1234; words - 1];
            roots.push(heap.allocate_array(Repr::Raw, &values));
        }
        heap.collect(|visit| roots.iter().for_each(|&root| visit(root, Repr::Ref)));
        for (&root, &words) in roots.iter().zip(&sizes) {
            assert_eq!(&*heap.elements(root), &vec![0x1234; words - 1]);
        }
        assert_eq!(heap.stats().large, 1);
        let pages = heap.stats().pages;
        assert!(pages <= CLASSES.len());
        heap.collect(|_| {});
        assert_eq!(heap.stats().live_bytes, 0);
        assert_eq!(heap.stats().large, 0);
        roots.clear();
        for &words in &sizes {
            roots.push(heap.allocate_array(Repr::Raw, &vec![0x5678; words - 1]));
        }
        heap.collect(|visit| roots.iter().for_each(|&root| visit(root, Repr::Ref)));
        assert_eq!(heap.stats().pages, pages, "reuse must not grow the heap");
        for (&root, &words) in roots.iter().zip(&sizes) {
            assert_eq!(&*heap.elements(root), &vec![0x5678; words - 1]);
        }
    }

    /// Diagnostic only: Claude runs this explicitly in a bounded Docker
    /// release/gate build. It is never part of ordinary test timing evidence.
    #[test]
    #[ignore = "isolated lookup benchmark; Docker only"]
    fn gh09_class_lookup_benchmark() {
        use std::hint::black_box;
        use std::time::Instant;
        fn scan(words: usize) -> Option<usize> {
            CLASSES.iter().position(|&size| size >= words)
        }
        type Lookup = fn(usize) -> Option<usize>;
        fn batch(lookup: Lookup, inputs: &[usize], n: usize) -> (u128, usize) {
            let mut checksum = 0usize;
            let start = Instant::now();
            for i in 0..n {
                let words = black_box(inputs[i % inputs.len()]);
                checksum = checksum.wrapping_add(black_box(lookup(words)).map_or(0, |c| c + 1));
            }
            (start.elapsed().as_nanos(), black_box(checksum))
        }
        let n = std::env::var("GH09_LOOKUP_N").map_or(2_000_000, |s| s.parse::<usize>().expect("GH09_LOOKUP_N"));
        assert!((1..=20_000_000).contains(&n), "bounded benchmark N");
        let largest = CLASSES[CLASSES.len() - 1];
        let uniform: Vec<_> = (0..=largest + 1).chain([usize::MAX]).collect();
        let tiny = [0, 1, 2, 3, 4, 5, 6, 8];
        let boundaries: Vec<_> = CLASSES.iter().flat_map(|&c| [c - 1, c, c + 1]).collect();
        for (name, inputs) in [("uniform", &uniform[..]), ("tiny", &tiny[..]), ("boundaries", &boundaries[..])] {
            // Independent expected checksum uses interval partitioning, not
            // either measured implementation. No allocations in timed loops.
            let expected: usize = (0..n).map(|i| {
                let words = inputs[i % inputs.len()];
                if words > largest { 0 } else { 1 + CLASSES.iter().filter(|&&c| c < words).count() }
            }).sum();
            let _ = batch(scan, inputs, n / 10 + 1);
            let _ = batch(Heap::class_of, inputs, n / 10 + 1);
            for sample in 0usize..7 {
                let order: [(&str, Lookup); 2] = if sample.is_multiple_of(2) {
                    [("scan", scan), ("table", Heap::class_of)]
                } else {
                    [("table", Heap::class_of), ("scan", scan)]
                };
                for (implementation, lookup) in order {
                    let (ns, checksum) = batch(lookup, inputs, n);
                    assert_eq!(checksum, expected);
                    println!("gh09-lookup {name} {implementation} sample={sample} n={n} warmup={} elapsed_ns={ns} checksum={checksum}", n / 10 + 1);
                }
            }
        }
    }

    #[derive(Debug)]
    struct Counted {
        _alive: Rc<()>,
        words: Vec<Word>,
    }
    impl Payload for Counted {
        fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
            for &word in &self.words {
                visit(word, Repr::Ref);
            }
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    #[test]
    fn every_representation_walks_its_elements_in_order() {
        let mut heap = Heap::new(layouts());
        let words: Vec<Word> = (0..300).map(|i| heap.int(i)).collect();
        let flat = heap.allocate_array(Repr::Ref, &words[..5]);
        let packed = heap.allocate_bytes(&[1, 2, 255]);
        let trie = heap.trie_from(Repr::Ref, &words);
        let buffer = heap.allocate_buffer(Repr::Ref, &[&words[..10]], 16, 3);
        let shared = heap.allocate_view(Repr::Ref, buffer, 3, 10);
        let empty = heap.allocate_array(Repr::Ref, &[]);
        for array in [flat, packed, trie, shared, empty] {
            let mut walked = Vec::new();
            heap.each_element(array, &mut |word| walked.push(word));
            assert_eq!(walked, heap.elements(array).into_owned());
            assert_eq!(heap.array_length(array), walked.len());
        }
    }

    #[test]
    fn a_join_copies_each_part_once_with_the_right_flag() {
        let mut heap = Heap::new(layouts());
        let parts = ["alpha", "beta", "gamma"].map(|text| heap.allocate_text(text));
        let array = heap.allocate_array(Repr::Ref, &parts);
        let comma = heap.allocate_text(", ");
        let bullet = heap.allocate_text(" · ");
        let joined = heap.allocate_join(array, comma).unwrap();
        assert_eq!(heap.text(joined), "alpha, beta, gamma");
        assert!(heap.is_ascii_text(joined));
        // A multibyte separator clears the flag only when it is used.
        let joined = heap.allocate_join(array, bullet).unwrap();
        assert_eq!(heap.text(joined), "alpha · beta · gamma");
        assert!(!heap.is_ascii_text(joined));
        let one = heap.allocate_array(Repr::Ref, &parts[..1]);
        let single = heap.allocate_join(one, bullet).unwrap();
        assert_eq!(heap.text(single), "alpha");
        assert!(heap.is_ascii_text(single));
        let empty = heap.allocate_array(Repr::Ref, &[]);
        let nothing = heap.allocate_join(empty, comma).unwrap();
        assert_eq!(heap.text(nothing), "");
        // A multibyte part, and a trie's elements in order.
        let greek = [heap.allocate_text("α"), heap.allocate_text("b")];
        let mixed = heap.allocate_array(Repr::Ref, &greek);
        let joined = heap.allocate_join(mixed, comma).unwrap();
        assert_eq!(heap.text(joined), "α, b");
        assert!(!heap.is_ascii_text(joined));
        let many: Vec<Word> = (0..100).map(|i| heap.allocate_text(&i.to_string())).collect();
        let trie = heap.trie_from(Repr::Ref, &many);
        let joined = heap.allocate_join(trie, comma).unwrap();
        let expected: Vec<String> = (0..100).map(|i| i.to_string()).collect();
        assert_eq!(heap.text(joined), expected.join(", "));
    }

    #[test]
    fn reachable_graphs_survive_and_cycles_are_reclaimed() {
        let mut heap = Heap::new(layouts());
        let a = heap.object_new(1, &[UNBOUND, UNBOUND]);
        let b = heap.object_new(1, &[a, UNBOUND]);
        heap.set_field(a, 0, b); // cycle a <-> b, kept by `kept`
        let seven = heap.int(7);
        let kept = heap.object_new(0, &[a, seven]);
        let garbage = heap.object_new(1, &[UNBOUND, UNBOUND]);
        heap.set_field(garbage, 0, garbage);
        heap.collect(|visit| visit(kept, Repr::Ref));
        assert_eq!(heap.field(heap.field(kept, 0), 0), b);
        assert_eq!(heap.integer(heap.field(kept, 1)), Integer::Small(7));
        // The unreachable self-cycle went to the free list: header cleared.
        assert_eq!(kind(heap.header_of(garbage)), FREE);
        heap.collect(|_| {});
        assert_eq!(heap.stats().live_bytes, 0);
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn marking_a_million_node_chain_does_not_recurse() {
        let mut heap = Heap::new(layouts());
        let mut head = UNBOUND;
        for n in 0..1_000_000 {
            let value = heap.int(n);
            head = heap.object_new(0, &[head, value]);
        }
        heap.collect(|visit| visit(head, Repr::Ref));
        assert_eq!(heap.stats().live_bytes, 1_000_000 * 3 * 8);
        let mut count = 0;
        let mut node = head;
        while node != UNBOUND {
            count += 1;
            node = heap.field(node, 0);
        }
        assert_eq!(count, 1_000_000);
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn repeated_garbage_reuses_free_cells_and_memory_stays_bounded() {
        let mut heap = Heap::new(layouts());
        let kept = heap.allocate_text("kept across every collection 🙂");
        for round in 0..50 {
            for n in 0..20_000 {
                let text = heap.allocate_text(&format!("temporary {round} {n}"));
                let _array = heap.allocate_array(Repr::Ref, &[text, kept]);
            }
            if heap.needs_collection() {
                heap.collect(|visit| visit(kept, Repr::Ref));
            }
        }
        heap.collect(|visit| visit(kept, Repr::Ref));
        assert_eq!(heap.text(kept), "kept across every collection 🙂");
        assert!(heap.stats().collections >= 10);
        // Bounded by the collection threshold, not by the 2M allocations.
        assert!(heap.stats().pages < 200, "{:?}", heap.stats());
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn reused_cells_bring_a_collection_and_the_heap_stops_growing() {
        // #522: garbage of heap cells alone, nothing charged as Rust memory.
        // Before, only new pages counted, so every cycle first reused all
        // the swept cells and then grew by a whole threshold of pages.
        let mut heap = Heap::new(layouts());
        let mut warmed = 0;
        for round in 0..60 {
            for _ in 0..20_000 {
                let value = heap.int(7);
                let _garbage = heap.object_new(0, &[value, value]);
                if heap.needs_collection() {
                    heap.collect(|_| {});
                }
            }
            if round == 9 {
                warmed = heap.stats().pages;
            }
        }
        // A collection at least every two floors of garbage (#920 made the floor 4 MB).
        let stats = heap.stats();
        assert!(stats.collections >= stats.allocated_bytes / (2 * COLLECTION_FLOOR), "{stats:?}");
        assert!(stats.collections >= 3, "{stats:?}");
        assert!(heap.stats().pages <= warmed + 1, "{warmed} pages after warm-up: {:?}", heap.stats());
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn empty_pages_after_a_burst_are_released() {
        // #435: a burst keeps many objects alive, then they all die. The heap
        // keeps only the pages the next cycle can fill, not its high water.
        let mut heap = Heap::new(layouts());
        let mut head = UNBOUND;
        for n in 0..400_000 {
            let value = heap.int(n);
            head = heap.object_new(0, &[head, value]);
        }
        heap.collect(|visit| visit(head, Repr::Ref));
        let peak = heap.stats().pages;
        assert!(peak > 100, "{peak} pages at the peak");
        heap.collect(|_| {});
        let after = heap.stats().pages;
        let keep = COLLECTION_FLOOR / PAGE_BYTES + EMPTY_PAGES_SLACK;
        assert!(after <= keep, "{after} pages kept, at most {keep}; {peak} at the peak");
        // The kept pages still serve allocations, and the heap works on.
        let kept = heap.allocate_text("after the burst");
        heap.collect(|visit| visit(kept, Repr::Ref));
        assert_eq!(heap.text(kept), "after the burst");
    }

    #[test]
    fn integers_promote_to_bigints_and_bigints_are_dropped_with_their_object() {
        let mut heap = Heap::new(layouts());
        let small = heap.int(word::SMALL_MAX);
        let big = heap.int(i64::MAX);
        assert_eq!(heap.integer(small), Integer::Small(word::SMALL_MAX));
        assert_eq!(heap.integer(big), Integer::Big(&BigInt::from(i64::MAX)));
        let canonical = heap.big(BigInt::from(5));
        assert_eq!(word::small_value(canonical), Some(5));
        let huge: BigInt = "123456789012345678901234567890".parse().unwrap();
        let huge = heap.big(huge);
        let node = heap.object_new(0, &[UNBOUND, huge]);
        heap.collect(|visit| visit(node, Repr::Ref));
        assert_eq!(
            heap.integer(heap.field(node, 1)).to_string(),
            "123456789012345678901234567890"
        );
        heap.collect(|_| {});
        assert_eq!(heap.stats().live_bytes, 0);
    }

    #[test]
    fn payloads_trace_their_words_and_drop_with_their_object() {
        let mut heap = Heap::new(layouts());
        let alive = Rc::new(());
        let text = heap.allocate_text("held by Rust data");
        let payload = heap.allocate_payload(Box::new(Counted {
            _alive: alive.clone(),
            words: vec![text],
        }));
        heap.collect(|visit| visit(payload, Repr::Ref));
        assert_eq!(heap.text(text), "held by Rust data");
        assert_eq!(heap.payload::<Counted>(payload).unwrap().words, vec![text]);
        assert_eq!(Rc::strong_count(&alive), 2);
        heap.collect(|_| {});
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    /// #436: downcasts, mutation, cycles and repeated sweeps share one owner.
    #[test]
    fn payload_436_downcasts_mutation_and_cycles() {
        let mut heap = Heap::new(layouts());
        heap.set_stress(true);
        let alive = Rc::new(());
        let first = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
        let text = heap.allocate_text("through a payload cycle");
        let second = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![first, text] }));
        heap.payload_mut::<Counted>(first).unwrap().words.push(second);
        assert!(heap.payload::<Owning>(first).is_none());
        assert!(heap.payload_mut::<Owning>(first).is_none());
        assert!(heap.payload::<Counted>(text).is_none());
        assert!(heap.payload_mut::<Counted>(text).is_none());
        for _ in 0..3 {
            heap.collect(|visit| visit(first, Repr::Ref));
            assert_eq!(heap.text(text), "through a payload cycle");
            assert_eq!(heap.payload::<Counted>(first).unwrap().words, [second]);
            assert_eq!(Rc::strong_count(&alive), 3);
        }
        heap.collect(|_| {});
        heap.collect(|_| {});
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    /// #503/#436: retired builders are empty, and transfer ownership once.
    #[test]
    fn payload_436_retirement_reuse_and_rejection() {
        let alive = Rc::new(());
        let mut heap = Heap::new(layouts());
        heap.set_stress(true);
        let old = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
        heap.retire_payload(old);
        heap.retire_payload(old);
        assert!(heap.payload::<Counted>(old).is_none());
        assert!(heap.payload_mut::<Counted>(old).is_none());
        heap.collect(|visit| visit(old, Repr::Ref));
        assert_eq!(heap.stats().external_live_bytes, 0);
        assert_eq!(Rc::strong_count(&alive), 2);
        let before = heap.stats().external_allocated_bytes;
        let text = heap.allocate_text("new builder contents");
        let new = heap.allocate_spare(|payload| {
            payload.as_any_mut().downcast_mut::<Counted>().unwrap().words.push(text);
            true
        }).unwrap();
        assert_eq!(heap.stats().external_allocated_bytes, before);
        heap.collect(|visit| {
            visit(old, Repr::Ref);
            visit(new, Repr::Ref);
        });
        assert_eq!(heap.text(text), "new builder contents");
        assert!(heap.payload::<Counted>(old).is_none());
        heap.payload_mut::<Counted>(new).unwrap().words.clear();
        heap.retire_payload(new);
        assert!(heap.allocate_spare(|_| false).is_none());
        assert_eq!(Rc::strong_count(&alive), 1);
        assert!(heap.allocate_spare(|_| panic!("no spare")).is_none());
        heap.collect(|_| {});
        drop(heap);
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    #[test]
    fn payload_436_spare_unwind_and_heap_drop_release_owners() {
        let alive = Rc::new(());
        let mut heap = Heap::new(layouts());
        let old = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
        heap.retire_payload(old);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            heap.allocate_spare(|_| panic!("reuse failed"));
        }));
        assert!(result.is_err());
        assert_eq!(Rc::strong_count(&alive), 1);
        // One live cell and one spare must both be dropped with the heap.
        let spare = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
        heap.retire_payload(spare);
        heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
        assert_eq!(Rc::strong_count(&alive), 3);
        drop(heap);
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    #[test]
    fn payload_436_spare_limit_drops_overflow() {
        let alive = Rc::new(());
        let mut heap = Heap::new(layouts());
        for _ in 0..SPARE_PAYLOADS + 1 {
            let object = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
            heap.retire_payload(object);
        }
        assert_eq!(Rc::strong_count(&alive), SPARE_PAYLOADS + 1);
        heap.collect(|_| {});
        assert_eq!(Rc::strong_count(&alive), SPARE_PAYLOADS + 1);
        drop(heap);
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    #[derive(Debug)]
    struct EmptyPayload;
    #[derive(Debug)]
    #[repr(align(128))]
    struct AlignedPayload(Counted);
    impl Payload for EmptyPayload {
        fn as_any(&self) -> &dyn std::any::Any { self }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    }
    impl Payload for AlignedPayload {
        fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) { self.0.trace(visit); }
        fn as_any(&self) -> &dyn std::any::Any { self }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    }

    #[test]
    fn payload_436_zero_size_and_overaligned_values() {
        let mut heap = Heap::new(layouts());
        let alive = Rc::new(());
        let empty = heap.allocate_payload(Box::new(EmptyPayload));
        let text = heap.allocate_text("aligned payload");
        let aligned = heap.allocate_payload(Box::new(AlignedPayload(Counted {
            _alive: alive.clone(), words: vec![text],
        })));
        heap.collect(|visit| {
            visit(empty, Repr::Ref);
            visit(aligned, Repr::Ref);
        });
        assert!(heap.payload::<EmptyPayload>(empty).is_some());
        let value = heap.payload::<AlignedPayload>(aligned).unwrap();
        assert_eq!(value as *const AlignedPayload as usize % 128, 0);
        assert_eq!(heap.text(value.0.words[0]), "aligned payload");
        assert_eq!(heap.stats().external_live_bytes, 2 * BOX_BYTES + size_of::<AlignedPayload>());
        heap.collect(|_| {});
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    /// #332/#436: transferred contents and the owner are each charged once,
    /// and the same estimate drives the sweep and the runtime memory budget.
    #[test]
    fn payload_436_accounting_survives_collection_and_move() {
        let mut heap = Heap::new(layouts());
        let owned = 12_345;
        let owner = BOX_BYTES + size_of::<Owning>();
        let first = heap.allocate_payload(Box::new(Owning(owned)));
        assert_eq!(heap.stats().external_allocated_bytes, owner + owned);
        heap.collect(|visit| visit(first, Repr::Ref));
        assert_eq!(heap.stats().external_live_bytes, owner + owned);
        heap.payload_mut::<Owning>(first).unwrap().0 = 0;
        let second = heap.allocate_payload_moved(Box::new(Owning(owned)));
        assert_eq!(heap.stats().external_allocated_bytes, 2 * owner + owned);
        heap.collect(|visit| {
            visit(first, Repr::Ref);
            visit(second, Repr::Ref);
        });
        assert_eq!(heap.stats().external_live_bytes, 2 * owner + owned);
        assert_eq!(heap.held_bytes(), heap.stats().pages * PAGE_BYTES + 2 * owner + owned);
        heap.collect(|_| {});
        assert_eq!(heap.stats().external_live_bytes, 0);
    }

    /// #538: a page found empty by a sweep is kept without a walk by the next one, as long as no allocation
    /// took its chain; a page whose chain was taken is walked again, and its survivors stay intact.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn an_idle_empty_page_is_not_walked_until_an_allocation_takes_its_chain() {
        let mut heap = Heap::new(layouts());
        for i in 0..20_000 {
            heap.object_new(0, &[UNBOUND, word::small(i).unwrap()]);
        }
        heap.collect(|_| {});
        assert_eq!(heap.idle_pages_kept, 0, "the first sweep walks every page");
        let pages = heap.pages.len() as u64;
        assert!(pages > 2);
        heap.collect(|_| {});
        let kept = heap.idle_pages_kept;
        assert!(kept > 0 && kept <= pages, "{kept} of {pages}");
        // Allocation takes chains back: those pages are walked, the rest stay idle.
        let node = heap.object_new(0, &[UNBOUND, word::small(41).unwrap()]);
        let pair = heap.object_new(1, &[node, node]);
        heap.collect(|visit| visit(pair, Repr::Ref));
        assert!(heap.idle_pages_kept - kept < kept, "the touched page is walked");
        assert_eq!(heap.field(heap.field(pair, 0), 1), word::small(41).unwrap());
        // Cells from idle chains are handed out intact, cycle after cycle.
        for round in 0..5 {
            let fresh: Vec<Word> = (0..3_000).map(|i| heap.object_new(0, &[UNBOUND, word::small(i + round).unwrap()])).collect();
            heap.collect(|visit| { visit(pair, Repr::Ref); for &f in &fresh { visit(f, Repr::Ref); } });
            for (i, &f) in fresh.iter().enumerate() {
                assert_eq!(heap.field(f, 1), word::small(i as i64 + round).unwrap());
            }
        }
    }

    /// #918: the sweep's census counts live cells per kind and per object descriptor in an array and reports
    /// the same map as before; each collection starts from zero.
    #[test]
    fn the_census_counts_live_cells_by_kind_and_descriptor() {
        let mut heap = Heap::new(layouts());
        heap.allocations = Some(Box::default());
        let text = heap.allocate_text("held");
        let node = heap.object_new(0, &[UNBOUND, word::small(1).unwrap()]);
        let other = heap.object_new(0, &[node, word::small(2).unwrap()]);
        let pair = heap.object_new(1, &[other, text]);
        let _garbage = heap.object_new(1, &[UNBOUND, UNBOUND]);
        heap.collect(|visit| visit(pair, Repr::Ref));
        let live = &heap.allocations.as_ref().unwrap().live;
        let object = kind_name(OBJECT);
        assert_eq!(live[&(object, 0)].0, 2, "two Nodes");
        assert_eq!(live[&(object, 1)].0, 1, "one Pair; the garbage one is gone");
        assert_eq!(live[&(kind_name(kind(heap.header_of(text))), 0)].0, 1, "the text");
        assert_eq!(live.values().map(|&(count, _)| count).sum::<u64>(), 4);
        assert_eq!(live.values().map(|&(_, bytes)| bytes).sum::<u64>(), heap.stats().live_bytes as u64);
        // A second collection counts afresh: only what is still reachable.
        heap.collect(|visit| visit(node, Repr::Ref));
        let live = &heap.allocations.as_ref().unwrap().live;
        assert_eq!(live.len(), 1);
        assert_eq!(live[&(object, 0)].0, 1);
    }

    /// #919: the age census tells cells that survived the previous collection from new ones, live from dead.
    #[test]
    fn the_age_census_tells_old_from_young_and_live_from_dead() {
        let mut heap = Heap::new(layouts());
        heap.ages = Some(Ages::default());
        let kept = heap.object_new(0, &[UNBOUND, word::small(1).unwrap()]);
        let _dropped = heap.object_new(0, &[UNBOUND, word::small(2).unwrap()]);
        heap.collect(|visit| visit(kept, Repr::Ref));
        let [old_live, young_live, old_dead, young_dead, _] = heap.ages.as_ref().unwrap().last;
        assert_eq!((old_live.0, young_live.0, old_dead.0, young_dead.0), (0, 1, 0, 1), "first collection: all young");
        let fresh = heap.object_new(0, &[kept, word::small(3).unwrap()]);
        heap.collect(|visit| visit(fresh, Repr::Ref));
        let [old_live, young_live, old_dead, young_dead, _] = heap.ages.as_ref().unwrap().last;
        assert_eq!((old_live.0, young_live.0, old_dead.0, young_dead.0), (1, 1, 0, 0), "kept is old now");
        heap.collect(|_| {});
        let [old_live, _, old_dead, _, _] = heap.ages.as_ref().unwrap().last;
        assert_eq!((old_live.0, old_dead.0), (0, 2), "both die old");
    }

    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn payload_436_cell_layout_census_and_reinitialization() {
        assert_eq!(std::mem::offset_of!(PayloadCell, header), 0);
        assert!(align_of::<PayloadCell>() <= align_of::<u64>());
        // Verify the observed layout, without using it to split or reconstruct
        // the typed owner: the header word and the payload's fat box, 24 bytes
        // on 64-bit targets and 16 on 32-bit ones (wasm32, #1124).
        let bytes = size_of::<u64>() + 2 * size_of::<usize>();
        assert_eq!(size_of::<PayloadCell>(), bytes);
        assert_eq!(CLASSES[Heap::class_of(PAYLOAD_WORDS).unwrap()], bytes / 8);
        let mut heap = Heap::new(layouts());
        heap.set_stress(true);
        heap.allocations = Some(Box::default());
        let alive = Rc::new(());
        for n in 1..=32 {
            // Reuse poisoned free cells; every typed owner must be written
            // afresh, rather than assigned over the previous cell bytes.
            let object = heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] }));
            heap.collect(|visit| visit(object, Repr::Ref));
            assert_eq!(heap.stats().live_bytes, bytes);
            let allocations = heap.allocations.as_ref().unwrap();
            assert_eq!(allocations.kinds[&("payload", 0)], (n, n * bytes as u64));
            assert_eq!(allocations.live[&("payload", 0)], (1, bytes as u64));
            assert_eq!(Rc::strong_count(&alive), 2);
            heap.collect(|_| {});
            assert_eq!(Rc::strong_count(&alive), 1);
        }
    }

    /// #1114: a page whose one live cell is its first, a middle or its last keeps it, unmarked and intact, cycle
    /// after cycle, while the allocator hands out every other cell of the page exactly once.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn a_survivor_anywhere_in_a_page_keeps_it_1114() {
        let cells = PAGE_WORDS / 2;
        for keep in [0, cells / 2, cells - 1] {
            let mut heap = Heap::new(layouts());
            let objects: Vec<Word> = (0..cells).map(|n| heap.allocate_array(Repr::Raw, &[n as u64])).collect();
            assert_eq!(heap.pages.len(), 1);
            let survivor = objects[keep];
            for _ in 0..3 {
                heap.collect(|visit| visit(survivor, Repr::Ref));
                assert_eq!(heap.memory.dead_pages_unread, 0, "a page with a live cell is walked");
                assert_eq!(&*heap.elements(survivor), &[keep as u64]);
                // SAFETY: a live object's header.
                assert_eq!(unsafe { *(survivor as *const u64) } & MARK, 0);
                let mut again: Vec<Word> = (0..cells - 1).map(|_| heap.allocate_array(Repr::Raw, &[7])).collect();
                assert_eq!(heap.pages.len(), 1, "the page's free cells are reused");
                assert!(!again.contains(&survivor));
                again.sort_unstable();
                again.dedup();
                assert_eq!(again.len(), cells - 1, "each cell handed out once");
            }
        }
    }

    /// #1114: a general page with no live cell comes back whole without a read, and the allocator, taking it,
    /// hands out each of its cells once; under collector stress its dead cells are poison until then.
    #[test]
    fn a_dead_page_comes_back_whole_1114() {
        let cells = PAGE_WORDS / 2;
        for stress in [false, true] {
            let mut heap = Heap::new(layouts());
            heap.set_stress(stress);
            let objects: Vec<Word> = (0..cells).map(|n| heap.allocate_array(Repr::Raw, &[n as u64])).collect();
            heap.collect(|_| {});
            assert_eq!(heap.memory.dead_pages_unread, 1);
            assert_eq!(heap.stats().live_bytes, 0);
            if stress {
                for &object in &objects {
                    // SAFETY: the words of a dead cell of a live page.
                    assert_eq!(unsafe { *((object + 8) as *const u64) }, POISON);
                }
            }
            // An idle dead page stays as it is.
            heap.collect(|_| {});
            assert_eq!(heap.memory.dead_pages_unread, 1);
            let mut again: Vec<Word> = (0..cells).map(|n| heap.allocate_array(Repr::Raw, &[n as u64 + 1])).collect();
            assert_eq!(heap.pages.len(), 1);
            for (n, &object) in again.iter().enumerate() {
                assert_eq!(&*heap.elements(object), &[n as u64 + 1]);
            }
            again.sort_unstable();
            let mut before = objects.clone();
            before.sort_unstable();
            assert_eq!(again, before, "the same cells, each once");
        }
    }

    /// #1174: objects with nothing to trace (a plain string, a big integer, an array of raw words) are marked
    /// without being queued and survive; an array of references is still traced, so what it holds survives too.
    #[test]
    fn leaves_are_marked_without_tracing_and_containers_still_trace_1174() {
        let mut heap = Heap::new(layouts());
        let text = heap.allocate_text("a leaf");
        let big = heap.big(BigInt::from(1) << 200);
        let raw = heap.allocate_array(Repr::Raw, &[1, 2, 3]);
        let held = heap.allocate_text("held by a reference array");
        let refs = heap.allocate_array(Repr::Ref, &[held, text]);
        let root = heap.allocate_array(Repr::Ref, &[refs, big, raw]);
        heap.collect(|visit| visit(root, Repr::Ref));
        for object in [text, big, raw, held, refs, root] {
            assert!(!heap.is_reclaimed(object), "{object:#x} was reclaimed");
            // SAFETY: a live object's header.
            assert_eq!(unsafe { *(object as *const u64) } & MARK, 0);
        }
        assert_eq!(heap.text(held), "held by a reference array");
        heap.collect(|_| {});
        for object in [text, big, raw, held, refs, root] {
            assert!(heap.is_reclaimed(object));
        }
    }

    /// #1175: the not-due check counts the map nodes this heap's thread made since the last collection (read
    /// through the cached counter cell): nodes alone bring a collection due, a collection resets the count, and
    /// nodes another thread makes do not count.
    #[test]
    fn map_nodes_of_this_thread_bring_a_collection_due_1175() {
        use crate::maps::Entries;
        use crate::ops::Key;
        const DUE: usize = 64 << 10;
        let mut heap = Heap::new(layouts());
        heap.threshold = DUE;
        assert!(!heap.needs_collection());
        let grow = |entries: &mut Entries, from: i64| {
            let before = crate::maps::node_memory().0;
            let mut n = from;
            while crate::maps::node_memory().0 - before < DUE + 4096 {
                entries.insert(Key::Small(n), (0, 0));
                // Past a few entries the map turns persistent: its nodes are counted from then on.
                entries.make_persistent();
                n += 1;
                assert!(n - from < 1 << 20, "map nodes are not counted");
            }
            n
        };
        // Another thread's nodes are its own.
        std::thread::spawn(move || grow(&mut Entries::default(), 0)).join().unwrap();
        assert!(!heap.needs_collection(), "another thread's nodes counted");
        let mut entries = Entries::default();
        let next = grow(&mut entries, 0);
        assert!(heap.needs_collection(), "this thread's nodes not counted");
        heap.collect(|_| {});
        heap.threshold = DUE;
        assert!(!heap.needs_collection(), "a collection resets the count");
        grow(&mut entries, next);
        assert!(heap.needs_collection());
    }

    /// #1148: the vendored num-bigint's addition (branch-free carries, four digits a step) gives the sums a
    /// digit-by-digit reference gives: every length up to 41 digits (whole steps of four and remainders), carries
    /// that run through all-ones digits, and both signs.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn bigint_addition_matches_a_reference_1148() {
        use num_bigint::{BigInt, BigUint, Sign};
        fn reference(a: &[u64], b: &[u64]) -> Vec<u64> {
            let (long, short) = if a.len() >= b.len() { (a, b) } else { (b, a) };
            let mut out = Vec::with_capacity(long.len() + 1);
            let mut carry = 0u128;
            for (i, &x) in long.iter().enumerate() {
                let sum = x as u128 + *short.get(i).unwrap_or(&0) as u128 + carry;
                out.push(sum as u64);
                carry = sum >> 64;
            }
            out.push(carry as u64);
            out
        }
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for la in 0..=41usize {
            for lb in 0..=la {
                for pattern in 0..3 {
                    let digit = |i: usize, next: &mut dyn FnMut() -> u64| match pattern {
                        0 => u64::MAX,
                        1 => if i % 5 == 4 { 0 } else { u64::MAX },
                        _ => next(),
                    };
                    let a: Vec<u64> = (0..la).map(|i| digit(i, &mut next)).collect();
                    let b: Vec<u64> = (0..lb).map(|i| if pattern == 0 { 1 } else { digit(i, &mut next) }).collect();
                    let to_big = |digits: &[u64]| {
                        BigUint::from_slice(&digits.iter().flat_map(|&d| [d as u32, (d >> 32) as u32]).collect::<Vec<_>>())
                    };
                    let expected = to_big(&reference(&a, &b));
                    let (x, y) = (to_big(&a), to_big(&b));
                    assert_eq!(&x + &y, expected, "{la} + {lb} digits, pattern {pattern}");
                    assert_eq!(&y + &x, expected);
                    let mut z = x.clone();
                    z += &y;
                    assert_eq!(z, expected);
                    // Signed: -x + -y == -(x + y), and (x + y) - y == x.
                    let (sx, sy) = (BigInt::from_biguint(Sign::Minus, x.clone()), BigInt::from_biguint(Sign::Minus, y.clone()));
                    assert_eq!(sx + sy, BigInt::from_biguint(Sign::Minus, expected.clone()));
                    assert_eq!(&expected - &y, x);
                }
            }
        }
    }

    /// #1114: big integers and payloads live only on owner pages, other cells only on general pages, so a dead
    /// general cell never owns Rust memory; every owner still drops in the collection that finds it dead.
    #[test]
    fn owners_live_only_on_owner_pages_1114() {
        let mut heap = Heap::new(layouts());
        let alive = Rc::new(());
        let mut roots = Vec::new();
        for n in 0..600 {
            roots.push(heap.allocate_array(Repr::Raw, &[n]));
            roots.push(heap.big(BigInt::from(n) << 80));
            roots.push(heap.allocate_payload(Box::new(Counted { _alive: alive.clone(), words: vec![] })));
        }
        let owner = |kind: u8| kind == BIGINT || kind == PAYLOAD;
        let check = |heap: &Heap| {
            for page in &heap.pages {
                let step = CELL_WORDS[page.class] * 8;
                let base = page.memory.as_ptr() as Word;
                for cell in 0..page.memory.len() * 8 / step {
                    // SAFETY: every cell of a page starts with a header.
                    let kind = kind(unsafe { *((base + (cell * step) as Word) as *const u64) });
                    if kind == FREE {
                        continue;
                    }
                    match page.class {
                        OWNER_BIG => assert_eq!(kind, BIGINT),
                        OWNER_PAYLOAD => assert_eq!(kind, PAYLOAD),
                        _ => assert!(!owner(kind), "an owner on a general page"),
                    }
                }
            }
        };
        check(&heap);
        assert!(heap.pages.iter().any(|page| page.class == OWNER_BIG));
        assert!(heap.pages.iter().any(|page| page.class == OWNER_PAYLOAD));
        // Keep every third payload: the others drop in this very collection.
        let kept: Vec<Word> = roots.iter().copied().skip(2).step_by(9).collect();
        heap.collect(|visit| kept.iter().for_each(|&root| visit(root, Repr::Ref)));
        assert_eq!(Rc::strong_count(&alive), 1 + kept.len());
        check(&heap);
        heap.collect(|_| {});
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    #[derive(Debug)]
    struct PanickingPayload(Counted);
    impl Payload for PanickingPayload {
        fn as_any(&self) -> &dyn std::any::Any { self }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any { self }
    }
    impl Drop for PanickingPayload {
        fn drop(&mut self) {
            assert_eq!(self.0.words.len(), 0);
            panic!("payload destructor failed");
        }
    }

    #[test]
    fn payload_436_destructor_unwind_does_not_leave_an_owner() {
        let alive = Rc::new(());
        let mut heap = Heap::new(layouts());
        let object = heap.allocate_payload(Box::new(PanickingPayload(Counted {
            _alive: alive.clone(), words: vec![],
        })));
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| heap.collect(|_| {})));
        assert!(result.is_err());
        assert_eq!(Rc::strong_count(&alive), 1);
        assert!(heap.payload::<PanickingPayload>(object).is_none());
        // The next sweep and Heap::drop must not re-run that destructor.
        heap.collect(|_| {});
        drop(heap);
        assert_eq!(Rc::strong_count(&alive), 1);
    }

    #[test]
    fn large_arrays_and_closures_trace_their_elements() {
        let mut heap = Heap::new(layouts());
        let texts: Vec<Word> = (0..1000)
            .map(|n| heap.allocate_text(&n.to_string()))
            .collect();
        let array = heap.allocate_array(Repr::Ref, &texts);
        let numbers: Vec<Word> = (0..1000).map(|n| heap.int(n)).collect();
        let raw = heap.allocate_array(Repr::Int, &numbers);
        let three = heap.int(3);
        let closure = heap.closure_new(0, &[array, three]);
        heap.collect(|visit| {
            visit(closure, Repr::Ref);
            visit(raw, Repr::Ref);
        });
        let array = heap.capture(closure, 0);
        assert_eq!(heap.text(heap.elements(array)[999]), "999");
        assert_eq!(heap.integer(heap.elements(raw)[500]), Integer::Small(500));
        assert_eq!(heap.stats().large, 2);
        heap.collect(|_| {});
        assert_eq!(heap.stats().large, 0);
    }

    /// A payload that owns the given number of bytes of Rust memory.
    #[derive(Debug)]
    struct Owning(usize);
    impl Payload for Owning {
        fn external_bytes(&self) -> usize {
            self.0
        }
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
            self
        }
    }

    /// #331: Rust memory owned by heap objects drives collection like heap
    /// cells do. Dead owners trigger a collection by what they own; live ones
    /// raise the next threshold instead of making every safepoint collect;
    /// pressure starts over at each collection, the live estimate is
    /// recomputed by the sweep, and big integer digits count too.
    #[test]
    fn owned_rust_memory_drives_collection() {
        let mut heap = Heap::new(layouts());
        // Two small cells and a megabyte owned: due before any page fills.
        let _dead = heap.allocate_payload(Box::new(Owning(COLLECTION_FLOOR)));
        assert!(heap.needs_collection(), "{:?}", heap.stats());
        heap.collect(|_| {});
        let stats = heap.stats();
        assert_eq!((stats.external_live_bytes, stats.external_collections), (0, 1));
        assert!(!heap.needs_collection());

        let kept = heap.allocate_payload(Box::new(Owning(8 * COLLECTION_FLOOR)));
        let huge = heap.big(BigInt::from(1) << 100_000);
        let pair = heap.object_new(1, &[kept, huge]);
        heap.collect(|visit| visit(pair, Repr::Ref));
        let live = heap.stats().external_live_bytes;
        assert!(live >= 8 * COLLECTION_FLOOR + 100_000 / 8, "{live}");
        assert!(!heap.needs_collection(), "a large live owner must not make every safepoint collect");
        // The next collection waits for as much again as is alive.
        heap.charge_external(live / 2);
        assert!(!heap.needs_collection());
        heap.charge_external(live);
        assert!(heap.needs_collection());
        heap.collect(|visit| visit(pair, Repr::Ref));
        assert_eq!(heap.stats().external_live_bytes, live, "the estimate of the same live objects is stable");
        heap.collect(|_| {});
        assert_eq!(heap.stats().external_live_bytes, 0);
        let total = heap.stats().external_allocated_bytes;
        assert!(total >= 9 * COLLECTION_FLOOR + live / 2 + live, "{total}");
    }

    /// #1324: declared native memory is pressure while fresh, then, settled by the host after a collection, held
    /// and part of the threshold until freed; freeing it takes it out exactly, never lifting a stress threshold.
    /// The test plays the host: it settles the live total after each collection, as `Runtime::collect` does.
    #[test]
    fn declared_native_memory_is_held_until_freed() {
        const MIB: usize = 1 << 20;
        let mut heap = Heap::new(layouts());
        let empty = heap.held_bytes();
        let fresh = heap.hold_native(2 * MIB);
        heap.free_native(2 * MIB, fresh);
        assert_eq!((heap.held_bytes(), heap.external), (empty, 0), "freed while fresh");
        let epoch = heap.hold_native(64 * MIB);
        assert_eq!(heap.held_bytes(), empty + 64 * MIB, "fresh: held once, as pressure");
        assert!(heap.needs_collection(), "fresh: pressure");
        heap.collect(|_| {});
        heap.settle_native(64 * MIB);
        assert_eq!(heap.held_bytes(), heap.stats().pages * PAGE_BYTES + 64 * MIB, "held, once");
        assert_eq!(heap.threshold, 64 * MIB);
        // Made and freed between two collections: out of the pressure, the threshold untouched.
        let between = heap.hold_native(8 * MIB);
        heap.free_native(8 * MIB, between);
        assert_eq!((heap.external, heap.threshold, heap.external_live), (0, 64 * MIB, 64 * MIB));
        heap.collect(|_| {});
        heap.settle_native(64 * MIB);
        assert_eq!(heap.threshold, 64 * MIB, "stable across collections");
        heap.free_native(64 * MIB, epoch);
        assert_eq!((heap.held_bytes(), heap.threshold), (heap.stats().pages * PAGE_BYTES, COLLECTION_FLOOR));

        heap.set_stress(true);
        let stressed = heap.hold_native(MIB);
        heap.collect(|_| {});
        heap.settle_native(MIB);
        heap.free_native(MIB, stressed);
        assert_eq!(heap.threshold, 0, "stress keeps collecting at every safepoint");
        // Stress off sets the threshold a collection would: live native memory in, fresh out.
        let settled = heap.hold_native(16 * MIB);
        heap.collect(|_| {});
        heap.settle_native(16 * MIB);
        let fresh = heap.hold_native(16 * MIB);
        heap.set_stress(false);
        assert_eq!(heap.threshold, 16 * MIB);
        heap.free_native(16 * MIB, fresh);
        heap.free_native(16 * MIB, settled);
        assert_eq!((heap.external, heap.external_live, heap.threshold), (0, 0, COLLECTION_FLOOR));
    }

    /// #1324: settled native bytes join the Rust memory live objects own without replacing it, leave exactly
    /// their own share, and the threshold is the whole live heap: cells, owned memory and native bytes.
    #[test]
    fn declared_native_memory_sits_beside_owned_memory() {
        const MIB: usize = 1 << 20;
        let mut heap = Heap::new(layouts());
        let kept = heap.allocate_payload(Box::new(Owning(8 * COLLECTION_FLOOR)));
        let epoch = heap.hold_native(64 * MIB);
        heap.collect(|visit| visit(kept, Repr::Ref));
        let owned = heap.stats().external_live_bytes;
        assert!((8 * COLLECTION_FLOOR..9 * COLLECTION_FLOOR).contains(&owned), "{owned}");
        let pages = heap.stats().pages * PAGE_BYTES;
        heap.settle_native(64 * MIB);
        assert!(heap.live > 0);
        assert_eq!(heap.stats().external_live_bytes, owned + 64 * MIB);
        assert_eq!(heap.held_bytes(), pages + owned + 64 * MIB);
        assert_eq!(heap.threshold, heap.live + owned + 64 * MIB);
        // Another state made and freed fresh; the next collection settles the same total again.
        let fresh = heap.hold_native(16 * MIB);
        heap.free_native(16 * MIB, fresh);
        heap.collect(|visit| visit(kept, Repr::Ref));
        heap.settle_native(64 * MIB);
        assert_eq!(heap.stats().external_live_bytes, owned + 64 * MIB);
        heap.free_native(64 * MIB, epoch);
        assert_eq!(heap.stats().external_live_bytes, owned);
        assert_eq!(heap.threshold, heap.live + owned);
        assert_eq!(heap.held_bytes(), heap.stats().pages * PAGE_BYTES + owned);
        // Under stress: the same shares, the threshold stays 0.
        heap.set_stress(true);
        let stressed = heap.hold_native(MIB);
        heap.collect(|visit| visit(kept, Repr::Ref));
        heap.settle_native(MIB);
        assert_eq!((heap.stats().external_live_bytes, heap.threshold), (owned + MIB, 0));
        heap.free_native(MIB, stressed);
        assert_eq!((heap.stats().external_live_bytes, heap.threshold), (owned, 0));
        heap.set_stress(false);
        assert_eq!(heap.threshold, heap.live + owned);
    }

    /// #332: a payload is charged once — its contents, its struct and its
    /// box — as `payload_bytes` estimates it alive; one that takes over a
    /// builder's contents is charged only for the struct and box.
    #[test]
    fn a_payload_is_charged_once() {
        let mut heap = Heap::new(layouts());
        let before = heap.stats().external_allocated_bytes;
        let owning = Owning(12_345);
        let expected = payload_bytes(&owning);
        heap.allocate_payload(Box::new(owning));
        assert_eq!(heap.stats().external_allocated_bytes - before, expected);
        let before = heap.stats().external_allocated_bytes;
        heap.allocate_payload_moved(Box::new(Owning(12_345)));
        assert_eq!(
            heap.stats().external_allocated_bytes - before,
            BOX_BYTES + std::mem::size_of::<Owning>(),
            "the moved contents are not charged again"
        );
    }

    /// Shared arrays (#246): a version reads its own slots of the buffer, the
    /// buffer lives as long as any version and traces the slots below its
    /// frontier, and writing past the frontier changes no version.
    #[test]
    fn shared_versions_keep_their_buffer_and_elements() {
        let mut heap = Heap::new(layouts());
        let texts: Vec<Word> = (0..40).map(|n| heap.allocate_text(&n.to_string())).collect();
        let buffer = heap.allocate_buffer(Repr::Ref, &[&texts[..30]], 200, 0);
        assert_eq!(heap.buffer_room(buffer), (30, 256));
        let short = heap.allocate_view(Repr::Ref, buffer, 0, 30);
        heap.buffer_extend(buffer, &texts[30..40]);
        let long = heap.allocate_view(Repr::Ref, buffer, 0, 40);
        let tail = heap.allocate_view(Repr::Ref, buffer, 35, 5);
        assert_eq!(heap.elements(short).len(), 30);
        assert_eq!(heap.text(heap.elements(long)[39]), "39");
        assert_eq!(heap.text(heap.elements(tail)[0]), "35");
        // Only the tail view is a root: the buffer and every written slot survive.
        heap.collect(|visit| visit(tail, Repr::Ref));
        assert_eq!(heap.text(heap.elements(tail)[4]), "39");
        assert_eq!(heap.buffer_room(buffer), (40, 256));
        heap.collect(|_| {});
        assert_eq!(heap.stats().large, 0, "the buffer dies with its last version");
    }

    /// Tries (#250): reads agree with the flat array across level boundaries,
    /// a replacement copies one path and leaves every older version as it
    /// was, and a version survives a collection through its nodes alone.
    #[test]
    #[cfg_attr(miri, ignore = "minutes under Miri; the heap Miri job (#1328) runs the rest of heap::")]
    fn tries_replace_one_path_and_keep_old_versions() {
        let mut heap = Heap::new(layouts());
        for n in [64usize, 65, 1056, 1057, 33_000] {
            let items: Vec<Word> = (0..n as i64).map(|i| heap.int(i * 3)).collect();
            let trie = heap.trie_from(Repr::Int, &items);
            assert_eq!(payload(heap.header_of(trie)) as usize, n);
            for index in [0, 1, 31, 32, 33, n / 2, n - 33, n - 32, n - 1] {
                assert_eq!(heap.trie_get(trie, index), items[index], "n = {n}, index {index}");
            }
            assert_eq!(&*heap.elements(trie), &items[..]);
            let mut versions = vec![(trie, items.clone())];
            for (step, index) in [0, n - 1, n / 2, 31, 32, n - 33].into_iter().enumerate() {
                let (last, model) = versions.last().unwrap().clone();
                let value = heap.int(-(step as i64) - 1);
                let next = heap.trie_set(last, index, value);
                let mut changed = model.clone();
                changed[index] = value;
                versions.push((next, changed));
            }
            for (version, model) in &versions {
                assert_eq!(&*heap.elements(*version), &model[..], "n = {n}");
            }
            // Only the newest version is a root: its nodes keep it whole.
            let (newest, model) = versions.last().unwrap().clone();
            heap.collect(|visit| visit(newest, Repr::Ref));
            assert_eq!(&*heap.elements(newest), &model[..]);
            assert_eq!(heap.trie_get(newest, n / 2), model[n / 2]);
            // Read as often as two passes, it becomes a flat shared view with
            // the same elements, still marked as made by a replacement.
            for pass in 0..2 {
                for (index, &item) in model.iter().enumerate() {
                    assert_eq!(heap.trie_read(newest, index), item, "pass {pass}");
                }
            }
            let header = heap.header_of(newest);
            assert!(header & SHARED != 0 && header & TRIE == 0 && header & REPLACED != 0);
            assert_eq!(&*heap.elements(newest), &model[..]);
            heap.collect(|visit| visit(newest, Repr::Ref));
            assert_eq!(&*heap.elements(newest), &model[..]);
        }
    }

    /// Buffers grow at both ends (#247): a prepend claims the free slots right
    /// before the lowest written one, a second prepend to the same version
    /// finds them taken, and the free slots in front are no pointers to the
    /// collector, whatever the representation.
    #[test]
    fn buffers_grow_at_both_ends() {
        let mut heap = Heap::new(layouts());
        for repr in [Repr::Ref, Repr::Int, Repr::Raw] {
            let items: Vec<Word> = (0..10i64)
                .map(|n| match repr {
                    Repr::Ref => heap.allocate_text(&n.to_string()),
                    Repr::Int => heap.int(n),
                    _ => n as u64 * 3,
                })
                .collect();
            let buffer = heap.allocate_buffer(repr, &[&items[5..]], 32, 20);
            let base = heap.allocate_view(repr, buffer, 20, 5);
            assert!(heap.buffer_front_free(buffer, 20, 2, repr));
            heap.buffer_prepend(buffer, 20, &items[3..5]);
            let longer = heap.allocate_view(repr, buffer, 18, 7);
            assert!(!heap.buffer_front_free(buffer, 20, 1, repr), "the same version prepended to twice copies");
            assert!(heap.buffer_front_free(buffer, 18, 3, repr));
            assert!(!heap.buffer_front_free(buffer, 18, 19, repr), "no room for 19 before slot 18");
            assert_eq!(&*heap.elements(longer), &items[3..10]);
            assert_eq!(&*heap.elements(base), &items[5..10]);
            heap.collect(|visit| {
                visit(longer, Repr::Ref);
                visit(base, Repr::Ref);
            });
            assert_eq!(&*heap.elements(longer), &items[3..10]);
            assert_eq!(&*heap.elements(base), &items[5..10]);
        }
    }

    /// Code point positions agree with a plain count from the start, in any
    /// order of access, for several strings at once and across collections
    /// (#52).
    #[test]
    fn text_views_share_a_buffer_and_keep_their_bytes() {
        let mut heap = Heap::new(layouts());
        // Room for 64 bytes, "ab" written from byte 16.
        let buffer = heap.allocate_text_buffer(&["a", "b"], 40, 16);
        assert_eq!(heap.text_buffer_room(buffer), (16, 18, 64));
        let first = heap.allocate_text_view(buffer, 16, 2, true);
        heap.text_buffer_write(buffer, "cжd", false);
        heap.text_buffer_write(buffer, "😀", true);
        let back = heap.allocate_text_view(buffer, 16, 6, false);
        let both = heap.allocate_text_view(buffer, 12, 10, false);
        assert_eq!((heap.text(first), heap.text(back), heap.text(both)), ("ab", "abcжd", "😀abcжd"));
        assert_eq!(heap.text_shared(both), (buffer, 12));
        assert_eq!(heap.char_count(both), 6);
        assert_eq!(heap.char_offset(both, 2), 5);
        // The views keep the buffer alive; their bytes stay.
        heap.collect(|visit| {
            visit(first, Repr::Ref);
            visit(both, Repr::Ref);
        });
        heap.allocate_text(&"x".repeat(200));
        assert_eq!((heap.text(first), heap.text(both)), ("ab", "😀abcжd"));
        heap.collect(|_| {});
        assert_eq!(heap.stats().live_bytes, 0, "the views and the buffer are released");
    }

    #[test]
    fn code_point_positions_match_a_plain_count() {
        let mut heap = Heap::new(layouts());
        // Six strings for four places, the last two of them long.
        let (long, longer) = ("жёлтый 😀 ok ".repeat(9), "中文 e\u{301} ".repeat(40));
        let texts = ["ascii only text", "жёлтый 😀 e\u{301} 中文 ok", "😀😀😀", "", &long, &longer];
        let words: Vec<Word> = texts.iter().map(|text| heap.allocate_text(text)).collect();
        let mut state: u64 = 7;
        for round in 0..2000 {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let which = (state >> 33) as usize % texts.len();
            let (text, word) = (texts[which], words[which]);
            let count = text.chars().count();
            assert_eq!(heap.char_count(word), count);
            let index = (state >> 13) as usize % (count + 1);
            let plain = text.char_indices().map(|(at, _)| at).chain([text.len()]).nth(index).unwrap();
            assert_eq!(heap.char_offset(word, index), plain, "{text:?} {index}");
            if round % 500 == 0 {
                heap.collect(|visit| words.iter().for_each(|&word| visit(word, Repr::Ref)));
            }
        }
    }

    /// #1564: the place reached in a long text is kept while a program asks for its ends, works on two other long
    /// texts and on any number of short strings, so a walk over it is linear.
    #[test]
    fn the_place_in_a_text_outlives_its_ends_and_other_strings() {
        let mut heap = Heap::new(layouts());
        let text = heap.allocate_text(&"ключ=знч ".repeat(100));
        let count = heap.char_count(text);
        assert_eq!(heap.char_offset(text, 450), 800);
        assert_eq!(heap.char_offset(text, 0), 0);
        assert_eq!(heap.char_offset(text, count), 1600);
        for length in 100..102 {
            let other = heap.allocate_text(&"ж".repeat(length));
            assert_eq!(heap.char_offset(other, 50), 100);
        }
        for length in 1..=SHORT_BYTES / 2 {
            let short = heap.allocate_text(&"ж".repeat(length));
            assert_eq!((heap.char_count(short), heap.char_offset(short, length - 1)), (length, 2 * (length - 1)));
        }
        let place = heap.positions.entries.iter().find(|entry| entry.string == text).expect("the text is remembered");
        assert_eq!((place.count, place.char, place.byte), (Some(count), 450, 800));
    }
}

#[cfg(test)]
#[path = "builders_1171_tests.rs"]
mod builders_1171_tests;

#[cfg(test)]
#[path = "memory_1185_tests.rs"]
mod memory_1185_tests;
