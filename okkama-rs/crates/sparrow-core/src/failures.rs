//! Failures, resource regions and the text of a failure that reaches the top.
//!
//! Regions own destroy-bearing objects created while they were open. Closing
//! a region runs each owned object's `destroy` (newest first) as an ordinary
//! machine call; a failing destroy becomes the primary failure or a secondary
//! of it, and the remaining destroys still run. Ownership states and the
//! traversal of an adopted value follow the previous engine.
#![allow(unsafe_code)]

use crate::heap::{self, Payload};
use crate::runtime::{Ctx, FAILED, Failure, FailureKind, OK, Runtime};
use crate::word::{Repr, UNBOUND, Word};
use okkama_sparrow::{CatchKind, Instruction as I, Program, Type};
use crate::word::{FastMap as HashMap, FastSet as HashSet};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Owner {
    Free,
    Region(Word),
    Dead,
    /// #909 2b: a static resource, destroyed by its scope's `resource.leave`/`resource.unwind`; no walk takes it.
    Static,
    /// #1250: a member of the kept packet whose token this is (`packets.rs`). Only the raw owner word says so:
    /// `owner_of` answers with the packet's owner.
    Packet(Word),
}

/// The owner word of an inline identity (#528): free, dead, static (#909), a region's address (aligned to 8,
/// so never 0, 1 or 2), or a packet token's address with bit 2 set (#1250; machine code reads such a word as
/// owned, neither free nor static).
const OWNER_FREE: u64 = 0;
const OWNER_DEAD: u64 = 1;
const OWNER_STATIC: u64 = 2;
const OWNER_PACKET: u64 = 4;

fn encode_owner(owner: Owner) -> u64 {
    match owner {
        Owner::Free => OWNER_FREE,
        Owner::Dead => OWNER_DEAD,
        Owner::Static => OWNER_STATIC,
        Owner::Region(region) => region,
        Owner::Packet(token) => token | OWNER_PACKET,
    }
}

/// What a region close does after one destroy.
enum DestroyStep {
    /// Go on with this failure so far.
    Next(Option<Word>),
    /// An async destroy to await (only when the close awaits).
    Async(Option<Word>),
    /// The run stopped (fatal or cancelled); close nothing more.
    Stop(Option<Word>),
}

fn decode_owner(word: u64) -> Owner {
    match word {
        OWNER_FREE => Owner::Free,
        OWNER_DEAD => Owner::Dead,
        OWNER_STATIC => Owner::Static,
        packet if packet & 7 == OWNER_PACKET => Owner::Packet(packet & !7),
        region => Owner::Region(region),
    }
}

#[derive(Debug)]
struct Identity {
    serial: u64,
    owner: Owner,
    /// Escaping a shared cache preserves a scope owner, never fresh call
    /// admission. The next track installs that owner before a callee can adopt.
    cache_rehomed: bool,
    /// Additional group packets retaining this Future. Its lexical owner may
    /// expire first; the last live owner drains the cache and retained inputs.
    groups: Vec<Word>,
}

/// Explicit ownership of destroy-bearing objects; disabled without `destroy`.
#[derive(Debug, Default)]
pub struct Resources {
    pub enabled: bool,
    /// Per descriptor: can it reach a destroy-bearing identity?
    pub flags: Vec<bool>,
    /// Per descriptor (#528): the byte offset of the identity words (serial, owner) kept in the object, for an
    /// object with a destroy of its own; `None` keeps the identity in the map.
    pub(crate) inline: Vec<Option<u32>>,
    /// Per descriptor (#905): may a program-built instance (`obj.new`, `obj.next`, `variant.new`) be a leaf when
    /// its fields reach no identity? Not with a destroy of its own, a builtin (a runtime cell that changes in
    /// place) or a `once let` slot (filled after construction).
    pub(crate) leaf_capable: Vec<bool>,
    /// Per descriptor (#1250): may an instance be a packet member (P1: not builtin, no `once` slot)?
    pub(crate) packable: Vec<bool>,
    /// Per descriptor (#1308): the index of the hidden `bool` field `$pending`, which the compiler adds to an object
    /// whose constructor hands out `self` and binds only when construction completes (#271). A compiler–runtime
    /// convention by name (`lowering::ctx::PENDING_FIELD`): unbound, the object never existed and has no destroy.
    pub(crate) pending: Vec<Option<u32>>,
    serial: u64,
    identities: HashMap<Word, Identity>,
    /// Work list, visited set and open containers of `resource_graph`, reused.
    scratch: (Vec<(Word, Repr)>, Vec<Word>, Vec<Walked>),
    /// Groups and Futures queued by a closing region, reused (#932).
    close_lists: (Vec<Word>, Vec<Word>),
    /// #817: the root region. A Future still running when its owner closes detaches here, not cancelled; the
    /// root closer (`close_root`, after shutdown) closes its outcome. A GC root (`Runtime::safepoint`).
    pub(crate) root: Option<Word>,
    /// The root closer is running: what still runs then has nowhere further to go.
    root_closing: bool,
    /// #915 message pins (Book 20.2): identity → the regions holding a pin on it (a channel's packet, a receiving
    /// Future's cache region, the scope that took the value), with repeats; and the reverse index.
    pins: HashMap<Word, Vec<Word>>,
    pinned_by: HashMap<Word, Vec<Word>>,
    /// #1252: per Future that survived a close, the region holding its pins on what it borrows (released when the
    /// Future completes or closes); per such region, the Future's keeper (its group's packet, or the root): a pinned
    /// identity whose owner closes goes to the keeper.
    pub(crate) lent_holders: HashMap<Word, Word>,
    lent_keepers: HashMap<Word, lent::Lent>,
    /// Pins a taking await or a returning scope left for the next region that takes this exact value.
    pending_pins: Option<(Word, Vec<Word>)>,
    /// #329: a static resource's async destroy still running, per awaiting frame (a frame suspends at one
    /// `resource.settle` at a time), with the failure so far. GC roots.
    static_settling: HashMap<Word, (Word, Option<Word>)>,
    /// Containers whose walk found no free identity (#9), with `serial` at
    /// that moment: every identity they reach is at most that old. Freeing
    /// an identity no newer than `summarized` drops them all.
    summaries: HashMap<Word, u64>,
    summarized: u64,
    /// Tweed #906: per immutable container (array version, closure, map, box), the children that may hold an
    /// identity, found once. Structure, not ownership: it never goes stale, since the container never changes
    /// and an object that is not an identity never becomes one (#905). Dropped when the container is reclaimed.
    structure: HashMap<Word, StructureIndex>,
    /// #1152: for an array's index, the position of each child (ascending): a copied slice takes the part of its
    /// parent's index inside its range instead of scanning its elements (`inherit_slice_structure`).
    positions: HashMap<Word, Box<[u32]>>,
    /// Development measurement (OKKAMA_DEV=runtime, #909): per identity, the region that first owned it and
    /// whether it ever moved to another owner. Empty unless the category is on.
    origins: HashMap<Word, (Word, bool)>,
    /// Development measurement (OKKAMA_DEV=runtime, #1309, #1311): per side-table identity, its type or function,
    /// for `identity reclaimed while owned` and `identity left owned at shutdown`. Empty unless the category is on.
    dev_names: HashMap<Word, String>,
    /// `SPARROW_TRACE_DESTROY=FILE`: one line per destroyed identity, type and
    /// creation serial, the oracle for static ownership (#555); a refused async destroy is `destroy refused: ` and
    /// the same (#1319).
    trace: Option<std::fs::File>,
    /// #1250 kept packets, by token (`packets.rs`); the collector reads them as ephemerons.
    pub(crate) packets: HashMap<Word, packets::Packet>,
    /// Closes form packets (`SPARROW_CORE_PACKETS`, on unless set to off).
    packets_on: bool,
    /// Kept identities from which a close forms a packet (`SPARROW_CORE_PACKET_MIN`, default 8; 1 makes nearly every
    /// close that keeps one value form one: the stress setting of the packet differential).
    packet_min: usize,
    /// Regions in their destroy loop, and the members a dissolve pushed into one of them meanwhile: the loop takes
    /// those after its own entries.
    closing: Vec<Word>,
    late: Vec<(Word, Word)>,
    /// Members of packets dissolved while a region was closing, with their packet's token: a close that keeps the
    /// token keeps them (#1250 M1). Emptied when no region is closing.
    dissolved: HashMap<Word, Word>,
    /// `PACKET_SCANS_STAT` so far (counted under a shared borrow), moved into the stats after each walk.
    scans: std::cell::Cell<u64>,
    /// `PACKET_RESEALS_STAT` so far, moved into the stats after each walk.
    reseals: std::cell::Cell<u64>,
    /// The keep walk's stops (`WalkInfo::stops`), reused.
    stops: Vec<(Word, Repr)>,
    /// A close's kept entries to set free after its destroys (#1253), reused.
    released: Vec<Word>,
    /// #1254: packets sealed in an earlier epoch verify their frontier again; `freed` of a serial no newer than
    /// `fmax_max` (the largest `fmax` of a packet sealed in this epoch) starts a new epoch.
    seal_epoch: u64,
    fmax_max: u64,
    /// #1291: members of discarding groups that settled with no waiter, for the scheduler's drain (a GC root).
    pub(crate) discarded: Vec<Word>,
    /// #1291: per member of a discarding group, the discarding groups that list it (dropped when it is let go, or
    /// when the group is reclaimed).
    discard_members: HashMap<Word, Vec<Word>>,
    /// #1291: the packets of discarding groups (a survivor taken to one is counted, devtrace).
    discarding_packets: HashSet<Word>,
}

/// A container whose elements `resource_graph` is walking: its subtree is
/// done when the work list is back to `base`.
#[derive(Debug, Clone, Copy)]
struct Walked {
    container: Word,
    base: usize,
    steps: usize,
    events: usize,
}

/// Walk steps under one container worth a summary: smaller ones are cheaper
/// to walk again than to remember.
const SUMMARY_STEPS: usize = 64;

/// The `SPARROW_CORE_STATS` line that counts the resource walks' steps (#1249): a test reads it to see a walk that
/// grows with what a value already reaches.
pub const WALK_STEPS_STAT: &str = "resource walk steps";

/// Entries of a region beyond its inline slots.
#[derive(Debug, Default)]
pub struct RegionValue {
    entries: Vec<Word>,
    /// The entries as a set: membership checks stay constant-time.
    members: HashSet<Word>,
    /// The oldest serial among `entries` (`None`: no entries).
    oldest: Option<u64>,
    /// A `region.settle` that waits (#154): the async destroy it awaits and
    /// the failure gathered so far.
    settling: Option<Word>,
    settled: Option<Word>,
}

/// Where a region close stopped (#154).
pub(crate) enum Closed {
    /// Every identity is destroyed; the primary failure, if any.
    Done(Option<Word>),
    /// `object`, already dead, has an async destroy to await.
    Async(Word, Option<Word>),
}

/// One close action selected without calling out or mutating the heap.
/// Returning ends the entry borrow before summary invalidation or destruction.
enum CloseAction {
    /// A kept entry the closing region owns (an identity or a packet's token): set free after the destroys (#1253).
    Kept(Word),
    Destroy(Word, u64),
}

/// A region is an array `[overflow, slot × REGION_SLOTS]`: identities fill the
/// slots in order, then the overflow `RegionValue`; an empty first slot means
/// an empty region (machine code checks just that word).
pub const REGION_SLOTS: usize = 4;
impl Payload for RegionValue {
    fn trace(&self, visit: &mut dyn FnMut(Word, Repr)) {
        for &entry in self.entries.iter().chain(&self.settling).chain(&self.settled) {
            visit(entry, Repr::Ref);
        }
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

impl Resources {
    /// Test runtimes start fresh; mark even tests with no destroyed objects.
    pub(crate) fn trace_test(name: &str) {
        use std::io::Write;
        if let Some(mut file) = std::env::var_os("SPARROW_TRACE_DESTROY")
            .and_then(|path| std::fs::OpenOptions::new().create(true).append(true).open(path).ok())
        {
            let _ = writeln!(file, "# test {name}");
        }
    }

    pub fn new(program: &Program) -> Self {
        Self {
            enabled: program.objects.iter().any(|o| o.destroy.is_some()),
            flags: descriptor_flags(program),
            inline: program.objects.iter().map(|object| (object.destroy.is_some() && !object.builtin)
                .then(|| 8 * (1 + object.fields.len().max(1)) as u32)).collect(),
            leaf_capable: program.objects.iter().map(|object| object.destroy.is_none() && !object.builtin
                && !object.fields.iter().any(|(name, _)| name.starts_with("$once"))).collect(),
            packable: program.objects.iter().map(|object| !object.builtin
                && !object.fields.iter().any(|(name, _)| name.starts_with("$once"))).collect(),
            pending: pending_fields(program),
            packets_on: crate::env_switch::enabled_or("SPARROW_CORE_PACKETS", true),
            packet_min: crate::env_switch::count("SPARROW_CORE_PACKET_MIN", PACKET_MIN_MAX).ok().flatten().unwrap_or(packets::PACKET_MIN).max(1),
            trace: std::env::var_os("SPARROW_TRACE_DESTROY")
                .and_then(|path| std::fs::OpenOptions::new().create(true).append(true).open(path).ok()),
            ..Self::default()
        }
    }
    /// #588: the ownership metadata compiled code and allocated objects depend on is unchanged in `extended`
    /// for every published descriptor (and resources stay on or off).
    pub(crate) fn metadata_prefix_of(&self, extended: &Self) -> bool {
        self.enabled == extended.enabled
            && extended.flags.starts_with(&self.flags)
            && extended.inline.starts_with(&self.inline)
            && extended.leaf_capable.starts_with(&self.leaf_capable)
            && extended.packable.starts_with(&self.packable)
            && extended.pending.starts_with(&self.pending)
    }

    /// #588: take an extended program's ownership metadata (checked by `metadata_prefix_of`); runtime state stays.
    pub(crate) fn extend_metadata(&mut self, extended: Self) {
        self.flags = extended.flags;
        self.inline = extended.inline;
        self.leaf_capable = extended.leaf_capable;
        self.packable = extended.packable;
        self.pending = extended.pending;
    }

    /// #909: machine code may count serials, write inline identities and destroy static resources itself when
    /// nothing observes those steps one by one (no destroy trace).
    #[cfg(feature = "jit")]
    pub(crate) fn inline_ownership(&self) -> bool {
        self.enabled && self.trace.is_none()
    }

    /// The address of the serial counter, for machine code that numbers new identities (#909). Stable: the
    /// runtime lives in a box for as long as its machine code.
    #[cfg(feature = "jit")]
    pub(crate) fn serial_address(&self) -> u64 {
        &self.serial as *const u64 as u64
    }

    /// Drop identities and summaries of objects the collector reclaimed.
    pub fn forget(&mut self, released: &[Word]) {
        for object in released {
            // #1309, #1311: an identity a region still owns when the collector reclaims it was never destroyed.
            if let Some(identity) = self.identities.get(object)
                && matches!(identity.owner, Owner::Region(_))
            {
                okkama_devtrace::count!("runtime", format!(
                    "identity reclaimed while owned: {}",
                    self.dev_names.get(object).map_or("unnamed", String::as_str)
                ));
            }
            self.dev_names.remove(object);
            self.identities.remove(object);
            self.summaries.remove(object);
            self.origins.remove(object);
            self.structure.remove(object);
            self.positions.remove(object);
            // A token dies only with all its members (`packet_ephemerons`).
            self.packets.remove(object);
            self.lent_holders.remove(object);
        }
    }
}

/// Tweed #906: the children of a container that may hold an identity, in order.
type StructureIndex = Box<[(Word, Repr)]>;

/// #1308: per descriptor, the index of its `$pending` field (a `bool` named so by the compiler, #271), if any.
fn pending_fields(program: &Program) -> Vec<Option<u32>> {
    program.objects.iter().map(|object| object.fields.iter()
        .position(|(name, ty)| name == "$pending" && matches!(program.ty(*ty), Some(Type::Bool)))
        .map(|index| index as u32)).collect()
}

/// Closed-world reachability of destroy-bearing objects through declared
/// types; a role reaches what the objects doing it reach.
pub(crate) fn descriptor_flags(program: &Program) -> Vec<bool> {
    let offset = program.types.len();
    let mut parents = vec![Vec::new(); offset + program.objects.len()];
    let mut reachable = vec![false; parents.len()];
    let mut pending = Vec::new();
    let mut roles: HashMap<u32, Vec<usize>> = HashMap::default();
    for function in &program.functions {
        if let Some(intrinsic) = &function.intrinsic
            && matches!(intrinsic.name.as_str(), "okkama.scope.FutureGroup.new" | "okkama.scope.DiscardingFutureGroup.new" | "okkama.scope.FutureScope.outcome")
        {
            pending.push(offset + intrinsic.objects[0].0 as usize);
        }
    }
    // #587: a channel's capabilities own its unread messages (OIR-2 §7.3), so Channel<T>, Sending<T> and
    // Receiving<T> carry T as if it were a field; the same rule as the compiler's (`ir::channel_carriers`).
    let object_of = |ty: okkama_sparrow::TypeRef| match program.types.get(ty.0 as usize) {
        Some(Type::Object(id)) => Some(offset + id.0 as usize),
        _ => None,
    };
    let mut carried = Vec::new();
    for function in &program.functions {
        let Some(intrinsic) = &function.intrinsic else { continue };
        let param = |index: usize| function.params.get(index).map(|register| function.registers[register.0 as usize]);
        match intrinsic.name.as_str() {
            "okkama.channel.Sending.send" => {
                if let (Some(holder), Some(message)) = (param(0).and_then(object_of), param(1)) {
                    carried.push((message.0 as usize, holder));
                }
            }
            "okkama.channel.Receiving.item" => {
                if let (Some(holder), Some(message)) = (param(0).and_then(object_of), function.result) {
                    carried.push((message.0 as usize, holder));
                }
            }
            "okkama.channel.SelectedReceiving.item" => {
                if let (Some(selector), Some(item)) = (param(0), function.result)
                    && let Some(Type::Object(selector)) = program.ty(selector)
                    && let Some(Type::Object(item)) = program.ty(item)
                    && let Some((_, array)) = program.objects[selector.0 as usize].fields.first()
                    && let Some(Type::Array(receiver)) = program.ty(*array)
                    && let Some(holder) = object_of(*receiver)
                    && let Some((_, message)) = program.objects[item.0 as usize].fields.get(1)
                {
                    carried.push((message.0 as usize, holder));
                }
            }
            "okkama.channel.Channel.sending" | "okkama.channel.Channel.receiving" => {
                if let (Some(channel), Some(endpoint)) = (param(0).and_then(object_of), function.result.and_then(object_of)) {
                    carried.push((channel, endpoint));
                    carried.push((endpoint, channel));
                }
            }
            _ => {}
        }
    }
    for (child, parent) in carried {
        parents[child].push(parent);
    }
    for (index, ty) in program.types.iter().enumerate() {
        let child = match ty {
            Type::Object(id) | Type::Successor(id) => Some(offset + id.0 as usize),
            Type::Array(t) => Some(t.0 as usize),
            Type::Map(_, v) => Some(v.0 as usize),
            Type::Int
            | Type::Bool
            | Type::Byte
            | Type::Char
            | Type::Float
            | Type::Rat
            | Type::Str
            | Type::Enum(_)
            | Type::Range
            | Type::Region
            | Type::Builder(_)
            | Type::MapBuilder(..)
            // The walk never enters a native state.
            | Type::Handle(_) => None,
            // A role value is one of the objects doing it (linked below);
            // runtime-made values of a builtin role (`Error`) are not.
            Type::Role(role) if !program.roles[role.0 as usize].builtin => {
                roles.entry(role.0).or_default().push(index);
                None
            }
            // A variant value is an object of one of its cases (#290).
            Type::Variant(variant) => {
                for (_, case) in &program.variants[variant.0 as usize].cases {
                    parents[offset + case.0 as usize].push(index);
                }
                None
            }
            _ => {
                pending.push(index);
                None
            }
        };
        if let Some(child) = child {
            parents[child].push(index);
        }
    }
    for (index, object) in program.objects.iter().enumerate() {
        let node = offset + index;
        if object.destroy.is_some() {
            pending.push(node);
        }
        for witness in &object.does {
            if let Some(types) = roles.get(&witness.role.0) {
                parents[node].extend(types.iter().copied());
            }
        }
        for (_, ty) in &object.fields {
            parents[ty.0 as usize].push(node);
        }
    }
    while let Some(node) = pending.pop() {
        if std::mem::replace(&mut reachable[node], true) {
            continue;
        }
        pending.extend(parents[node].iter().copied());
    }
    reachable[offset..].to_vec()
}

impl Runtime {
    /// A new object of `descriptor` gets a resource identity if it can matter.
    pub fn created(&mut self, descriptor: usize, object: Word) {
        // #1183: `obj.next` copies its source's header word; an object is never inert, so the copy carries no INERT.
        debug_assert!(self.heap.header_of(object) & heap::INERT == 0, "#1183: an inert object");
        let resources = &mut self.resources;
        if resources.enabled && resources.flags[descriptor] {
            resources.serial += 1;
            // #528: an object with a destroy keeps its identity in its own words; nothing to forget on release.
            if let Some(offset) = resources.inline[descriptor] {
                let serial = resources.serial;
                // SAFETY: the allocation of a descriptor with inline identity has its two words (`object_words`).
                unsafe {
                    *((object + offset as Word) as *mut u64) = serial;
                    *((object + offset as Word + 8) as *mut u64) = OWNER_FREE;
                }
                // `obj.next` copies the source's header: a rehomed cache is the source's, not this object's.
                unsafe { *(object as *mut u64) &= !heap::REHOMED };
                self.heap.mark_identity(object);
                return;
            }
            resources.identities.insert(object, Identity { serial: resources.serial, owner: Owner::Free, cache_rehomed: false, groups: Vec::new() });
            self.heap.mark_identity(object);
            self.heap.watch(object);
            self.dev_name_identity(object);
        }
    }

    /// Whether a field of a new object of `descriptor` may reach a resource identity (#905): an object that is an
    /// identity, a container that may hold one, or a reference field not yet initialized.
    fn fields_may_reach_identity(&self, descriptor: usize, object: Word) -> bool {
        let layout = &self.heap.layouts().objects[descriptor];
        layout.iter().enumerate().any(|(index, &repr)| {
            let word = self.heap.field(object, index);
            let Some(pointer) = repr.pointer(word) else {
                return repr == Repr::Ref && word == UNBOUND;
            };
            let header = self.heap.header_of(pointer);
            // #1444: an inert container forces no identity (machine code: `pointer_may_reach_identity`).
            let reaches = heap::interesting(header);
            if !reaches && heap::inert_checked() && heap::interesting(header & !heap::INERT) {
                self.check_inert(pointer, "created");
            }
            reaches
        })
    }

    /// The address of `object`'s inline identity words (#528), if it keeps them.
    #[inline]
    fn inline_slot(&self, object: Word) -> Option<Word> {
        let header = self.heap.header_of(object);
        if heap::kind(header) == heap::FRAME {
            // A Future's identity lives at the end of its frame (#931); serial 0 means it has none.
            let at = self.loaded.functions[heap::payload(header) as usize].identity_at?;
            let slot = object + at;
            // SAFETY: a frame of a function with `identity_at` has those two words.
            return (unsafe { *(slot as *const u64) } != 0).then_some(slot);
        }
        if heap::kind(header) != heap::OBJECT || header & heap::IDENTITY == 0 {
            return None;
        }
        self.resources.inline[heap::payload(header) as usize].map(|offset| object + offset as Word)
    }

    /// The owner word of `object`'s identity, if it has one: `Owner::Packet` for a member of a packet (#1250).
    fn raw_owner(&self, object: Word) -> Option<Owner> {
        if let Some(slot) = self.inline_slot(object) {
            // SAFETY: the identity words of a live object.
            return Some(decode_owner(unsafe { *((slot + 8) as *const u64) }));
        }
        self.resources.identities.get(&object).map(|identity| identity.owner)
    }

    /// Whether `object` was destroyed: its fields are still there as long as something names it.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) fn is_destroyed(&self, object: Word) -> bool {
        self.raw_owner(object) == Some(Owner::Dead)
    }

    /// The owner of `object`'s identity, if it has one; a packet member's is its packet's (#1250).
    fn owner_of(&self, object: Word) -> Option<Owner> {
        okkama_devtrace::count!("cleanup-count", "owner_of");
        match self.raw_owner(object) {
            Some(Owner::Packet(token)) => Some(self.packet_owner(token)),
            owner => owner,
        }
    }

    /// Give `object` its own owner; a packet member's packet dissolves first (#1250, P4).
    fn set_owner(&mut self, object: Word, owner: Owner) {
        okkama_devtrace::count!("cleanup-count", "set_owner");
        if !self.resources.packets.is_empty() {
            self.leave_packet(object);
            // #1254: a frontier may name this identity with another owner.
            if self.resources.fmax_max != 0 && matches!(owner, Owner::Region(_)) && self.serial_of(object) <= self.resources.fmax_max {
                self.unseal_frontiers();
            }
        }
        self.write_owner(object, owner);
        #[cfg(not(target_family = "wasm"))]
        if owner == Owner::Dead {
            self.tell_destroyed(object);
        }
    }

    /// Write `object`'s owner word as it is.
    fn write_owner(&mut self, object: Word, owner: Owner) {
        if let Some(slot) = self.inline_slot(object) {
            // SAFETY: as in `owner_of`.
            unsafe { *((slot + 8) as *mut u64) = encode_owner(owner) };
            return;
        }
        self.resources.identities.get_mut(&object).expect("identity").owner = owner;
    }

    fn rehomed(&self, object: Word) -> bool {
        if self.inline_slot(object).is_some() {
            return self.heap.header_of(object) & heap::REHOMED != 0;
        }
        self.resources.identities.get(&object).is_some_and(|identity| identity.cache_rehomed)
    }

    fn set_rehomed(&mut self, object: Word) {
        // P1 (#1250): a rehomed identity is no packet member.
        if !self.resources.packets.is_empty() {
            self.leave_packet(object);
        }
        if self.inline_slot(object).is_some() {
            self.heap.set_header_bits(object, heap::REHOMED);
            return;
        }
        self.resources.identities.get_mut(&object).expect("identity").cache_rehomed = true;
    }

    /// An object the program built (`obj.new`, `obj.next`, `variant.new`: machine code's `rt_created`). Tweed #905:
    /// whether it matters is decided per instance, not per type. An object without a destroy of its own is an
    /// identity only so that walks descend into it; one whose fields, as built, reach no identity is a leaf for
    /// its whole life, since its fields never change. A field not yet initialized (escaped construction,
    /// `obj.init`) or a container keeps the old answer; so do builtins and `once` slots (`leaf_capable`), and
    /// objects the runtime makes (groups, driver results), which go through [`Runtime::created`].
    pub fn created_built(&mut self, descriptor: usize, object: Word) {
        if self.resources.enabled && self.resources.flags[descriptor] && self.resources.leaf_capable[descriptor]
            && !self.fields_may_reach_identity(descriptor, object)
        {
            okkama_devtrace::count!("runtime", "identity skipped: fields reach none");
            return;
        }
        self.created(descriptor, object);
    }


    /// A Future must be tracked even before its result exists.
    pub(crate) fn future_created(&mut self, frame: Word) {
        if self.resources.enabled {
            self.resources.serial += 1;
            let function = heap::payload(self.heap.header_of(frame)) as usize;
            if let Some(at) = self.loaded.functions[function].identity_at {
                // Inline, at the end of the frame (#931): no hash-table entry, nothing for the collector to report.
                crate::tasks::set(frame, at, self.resources.serial);
                crate::tasks::set(frame, at + 8, encode_owner(Owner::Free));
            } else {
                // A runtime whose resources were switched on by hand (tests): the side table, as before.
                self.resources.identities.insert(frame, Identity { serial: self.resources.serial, owner: Owner::Free, cache_rehomed: false, groups: Vec::new() });
                self.heap.watch(frame);
                self.dev_name_identity(frame);
            }
        }
    }

    /// #587 (OIR-2 §10.1): the fresh call inputs of a new Future belong to it, in its INPUTS region; inputs that
    /// already have an owner stay borrowed. Made only when an argument reaches a free identity.
    pub(crate) fn own_inputs(&mut self, frame: Word, arguments: &[Word]) {
        if !self.resources.enabled || arguments.is_empty() {
            return;
        }
        let function = self.function_of(frame);
        let mut inputs = UNBOUND;
        for (index, &value) in arguments.iter().enumerate() {
            let Some(param) = self.loaded.program.functions[function].params.get(index) else { break };
            let repr = self.loaded.functions[function].kinds[param.0 as usize].repr();
            let Some(value) = repr.pointer(value) else { continue };
            if !self.may_reach_free(value) {
                continue;
            }
            if inputs == UNBOUND {
                inputs = self.frame_inputs(frame);
            }
            self.region_add(inputs, value, true);
        }
        if inputs != UNBOUND && self.region_len(inputs) == 0 {
            self.set_held(frame, crate::tasks::Held::Inputs, UNBOUND);
        }
    }

    /// Publication owns the outcome until cache cleanup or a proven unique take. What it reaches of the frame's
    /// own inputs moves with it (#587): those inputs are part of the outcome now. An async body also keeps the
    /// input Futures whose caches its outcome borrows, since its other inputs are released at completion.
    pub(crate) fn own_outcome(&mut self, frame: Word, success: bool, value: Word) {
        if !self.resources.enabled {
            return;
        }
        let roots: Vec<Word> = if success {
            let repr = self.heap.layouts().frames[self.function_of(frame)][1];
            repr.pointer(value).into_iter().collect()
        } else {
            self.failure_payloads(value)
        };
        if roots.is_empty() {
            return;
        }
        let inputs = self.held(frame, crate::tasks::Held::Inputs);
        if inputs != UNBOUND && self.region_len(inputs) > 0 {
            let owned = self.frame_region(frame);
            for &root in &roots {
                self.region_transfer(inputs, owned, root);
            }
            if !self.is_driver_frame(frame) {
                let entries: Vec<Word> = (0..self.region_len(inputs)).map(|i| self.region_get(inputs, i)).collect();
                for input in entries {
                    if heap::kind(self.heap.header_of(input)) == heap::FRAME
                        && self.owner_of(input) == Some(Owner::Region(inputs))
                        && self.outcome_reaches_frame(&roots, input)
                    {
                        self.region_transfer(inputs, owned, input);
                    }
                }
            }
        }
        // A returned value carries its pins into the cache (#915).
        if let [root] = roots[..] && self.pins_wait_for(root) {
            let owned = self.frame_region(frame);
            self.claim_pins(owned, root);
        }
        // A plain value (no identity anywhere) needs no region.
        if !roots.iter().any(|&root| self.may_reach_free(root)) {
            return;
        }
        let owned = self.frame_region(frame);
        for root in roots {
            self.region_add(owned, root, true);
        }
    }

    fn is_driver_frame(&self, frame: Word) -> bool {
        self.loaded.functions[self.function_of(frame)].driver
    }

    /// Does an outcome reached from `roots` borrow what Future `frame` owns (its cache, its inputs, or those of
    /// the Futures it owns in turn)? Those ownership edges are hidden from value walks.
    fn outcome_reaches_frame(&mut self, roots: &[Word], frame: Word) -> bool {
        let mut pending = vec![frame];
        let mut seen = HashSet::default();
        while let Some(frame) = pending.pop() {
            if !seen.insert(frame) {
                continue;
            }
            for held in [crate::tasks::Held::Owned, crate::tasks::Held::Inputs] {
                let region = self.held(frame, held);
                if region == UNBOUND || self.region_len(region) == 0 {
                    continue;
                }
                okkama_devtrace::count!("runtime", "walk from: outcome reaches input");
                if !self.resource_graph(roots, Some(region)).is_empty() {
                    return true;
                }
                for index in 0..self.region_len(region) {
                    let child = self.region_get(region, index);
                    if heap::kind(self.heap.header_of(child)) == heap::FRAME
                        && self.owner_of(child) == Some(Owner::Region(region))
                    {
                        pending.push(child);
                    }
                }
            }
        }
        false
    }

    /// A frame's private region, made on first use.
    fn frame_region(&mut self, frame: Word) -> Word {
        let owned = self.held(frame, crate::tasks::Held::Owned);
        if owned != UNBOUND {
            return owned;
        }
        let owned = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        self.set_held(frame, crate::tasks::Held::Owned, owned);
        owned
    }

    /// A frame's input region (#587), made on first use.
    fn frame_inputs(&mut self, frame: Word) -> Word {
        let inputs = self.held(frame, crate::tasks::Held::Inputs);
        if inputs != UNBOUND {
            return inputs;
        }
        let inputs = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        self.set_held(frame, crate::tasks::Held::Inputs, inputs);
        inputs
    }

    /// #845: a driver takes `input`, a fresh Future it made itself (a collector's sequence `item`): its INPUTS own
    /// it until the driver closes (a driver keeps its inputs past settlement, #587), so its outcome is released
    /// with the driver's owner.
    pub(crate) fn driver_input(&mut self, frame: Word, input: Word) {
        if !self.resources.enabled || heap::kind(self.heap.header_of(input)) != heap::FRAME
            || self.owner_of(input) != Some(Owner::Free)
        {
            return;
        }
        let inputs = self.frame_inputs(frame);
        self.set_owner(input, Owner::Region(inputs));
        self.region_push(inputs, input);
    }

    /// #587: a new capability of `channel` (the channel or an endpoint, `descriptor`): with an identity it holds
    /// the channel's message packet open.
    pub(crate) fn channel_holder(&mut self, channel: &Rc<RefCell<crate::primitives::Channel>>, descriptor: usize, object: Word) {
        self.created(descriptor, object);
        if self.resources.enabled && self.heap.header_of(object) & heap::IDENTITY != 0 {
            channel.borrow_mut().holders += 1;
        }
    }

    /// #587 (OIR-2 §7.3): move what region `from` owns of `value` into the region `to` makes (on first need).
    /// Values owned elsewhere stay borrowed.
    fn hand_over(&mut self, from: Word, value: Word, to: impl FnOnce(&mut Self) -> Word) {
        if from == UNBOUND || self.region_len(from) == 0 {
            return;
        }
        okkama_devtrace::count!("runtime", "walk from: channel hand-over");
        let moved: Vec<Word> = self
            .resource_graph(&[value], Some(from))
            .into_iter()
            .filter(|&object| self.owner_of(object) == Some(Owner::Region(from)))
            .collect();
        if moved.is_empty() {
            return;
        }
        let to = to(self);
        for object in moved {
            self.set_owner(object, Owner::Region(to));
            self.region_push(to, object);
            self.dev_owned(object, to);
            self.capability_moved(object, Owner::Region(from), Owner::Region(to));
        }
    }

    /// #1312 (rule C): a channel's `holders` counts its capabilities outside its own packet. `object` changed owner
    /// from `was` to `now`: a capability of a channel entering that channel's packet (an unread message holding it)
    /// no longer holds the packet open, and one leaving it (delivered) does again. A capability inside the packet
    /// dies only with the packet, when `holders` is already 0 (`channel_released` saturates).
    /// #1347: one entering or leaving another channel's packet still holds its own packet open, and is counted in
    /// `in_packets` as well.
    fn capability_moved(&mut self, object: Word, was: Owner, now: Owner) {
        let kind = heap::kind(self.heap.header_of(object));
        if kind == heap::FRAME {
            // #1363: a Future entering or leaving a channel's live packet takes the capabilities hidden in it along.
            let in_packet = |runtime: &Self, owner: Owner| matches!(owner, Owner::Region(region) if runtime.channel_packet(region));
            let (left, entered) = (in_packet(self, was), in_packet(self, now));
            if left != entered {
                self.hidden_moved(object, entered);
            }
            return;
        }
        if kind != heap::OBJECT {
            return;
        }
        let Some(crate::primitives::State::Channel(channel)) = self.states.get(&object) else { return };
        let channel = channel.clone();
        let packet = channel.borrow().packet;
        let other = |runtime: &Self, owner: Owner| match owner {
            Owner::Region(region) => region != packet && runtime.channel_packet(region),
            _ => false,
        };
        let (left, entered) = (other(self, was), other(self, now));
        let mut channel = channel.borrow_mut();
        match (left, entered) {
            (false, true) => {
                okkama_devtrace::count!("runtime", "channel: capability entered another channel's packet (#1347)");
                channel.in_packets += 1;
            }
            (true, false) => {
                okkama_devtrace::count!("runtime", "channel: capability left another channel's packet (#1347)");
                channel.in_packets = channel.in_packets.saturating_sub(1);
            }
            _ => {}
        }
        if packet == UNBOUND {
            return;
        }
        match (was == Owner::Region(packet), now == Owner::Region(packet)) {
            (false, true) => {
                okkama_devtrace::count!("runtime", "channel: capability entered its own packet (#1312)");
                channel.holders = channel.holders.saturating_sub(1);
            }
            (true, false) => {
                okkama_devtrace::count!("runtime", "channel: capability left its own packet (#1312)");
                channel.holders += 1;
            }
            _ => {}
        }
    }

    /// #1347: whether `region` is a channel's live packet.
    fn channel_packet(&self, region: Word) -> bool {
        self.channel_packets.get(&region).and_then(std::rc::Weak::upgrade).is_some_and(|channel| channel.borrow().packet == region)
    }

    /// #1363: the channel capabilities hidden in `future`: what its own regions (its inputs, its cache) own and, through
    /// the Futures they own, theirs. Only through a Future that cannot read them now: not running (a cold one, or one
    /// that has settled, whose result only the reader of the message reaches) and pinned by nobody (nobody outside can
    /// await it). What a walk through anything else would find stays unseen: a missed close, never a wrong one.
    fn hidden_capabilities(&self, future: Word, found: &mut Vec<Word>) {
        let mut pending = vec![future];
        while let Some(frame) = pending.pop() {
            if crate::tasks::get(frame, crate::tasks::STATE) == crate::tasks::RUNNING
                || self.heap.header_of(frame) & heap::PINNED != 0
            {
                continue;
            }
            for held in [crate::tasks::Held::Owned, crate::tasks::Held::Inputs] {
                let region = self.held(frame, held);
                if region == UNBOUND {
                    continue;
                }
                for index in 0..self.region_len(region) {
                    let entry = self.region_get(region, index);
                    if self.owner_of(entry) != Some(Owner::Region(region)) {
                        continue;
                    }
                    match heap::kind(self.heap.header_of(entry)) {
                        heap::FRAME => pending.push(entry),
                        heap::OBJECT if matches!(self.states.get(&entry), Some(crate::primitives::State::Channel(_))) => {
                            found.push(entry);
                        }
                        _ => {}
                    }
                }
            }
        }
    }

    /// #1363: `future` entered a channel's live packet (`entered`) or left one: the capabilities hidden in it count in
    /// their channels' `hidden` hint, or no longer.
    fn hidden_moved(&mut self, future: Word, entered: bool) {
        let mut found = Vec::new();
        self.hidden_capabilities(future, &mut found);
        for capability in found {
            if let Some(crate::primitives::State::Channel(channel)) = self.states.get(&capability) {
                let mut channel = channel.borrow_mut();
                channel.hidden = if entered { channel.hidden + 1 } else { channel.hidden.saturating_sub(1) };
            }
        }
    }

    /// #1312: `object`, a capability a pin just handed to `holder`, went into its own channel's packet, and no
    /// capability outside the packet is left: only its own messages hold it, so it closes now (the packet, taken
    /// from the channel, to drain into the closing region). #1347: the capability went into a packet and every
    /// capability of its channel left outside sits in another channel's packet: the packets of the set of channels
    /// whose unread messages hold only each other (`closed_channels`) go into `others`, to close here as well.
    fn packet_held_only_by_itself(&mut self, object: Word, holder: Word, others: &mut Vec<Word>) -> Option<Word> {
        let Some(crate::primitives::State::Channel(channel)) = self.states.get(&object) else { return None };
        let channel = channel.clone();
        let (packet, holders, inside) = {
            let channel = channel.borrow();
            (channel.packet, channel.holders, channel.may_be_inside())
        };
        if packet == UNBOUND {
            return None;
        }
        if packet == holder && holders == 0 {
            // #1347 (F1): unless another holder still pins a capability of it in the packet.
            if self.resources.pins.is_empty() || !self.packet_capability_pinned(packet, &channel) {
                okkama_devtrace::count!("runtime", "channel: packet closed, held only by its own messages (#1312)");
                return Some(self.take_packet(&channel));
            }
            others.extend(self.closed_channels(channel));
        } else if holders > 0 && inside {
            others.extend(self.closed_channels(channel));
        }
        None
    }

    /// #587: `channel`'s packet, taken to close (its messages drain into the closing region). #1347: it is no live
    /// packet any more, and the capabilities of other channels it owns leave it with its messages: their channels no
    /// longer count them in `in_packets`.
    fn take_packet(&mut self, channel: &Rc<RefCell<crate::primitives::Channel>>) -> Word {
        let packet = std::mem::replace(&mut channel.borrow_mut().packet, UNBOUND);
        if self.channel_packets.remove(&packet).is_none() {
            return packet;
        }
        let mut seen = crate::word::FastSet::default();
        for index in 0..self.region_len(packet) {
            let entry = self.region_get(packet, index);
            // #1363: a Future of its messages no longer hides its capabilities in a live packet.
            if heap::kind(self.heap.header_of(entry)) == heap::FRAME && self.owner_of(entry) == Some(Owner::Region(packet)) {
                self.hidden_moved(entry, false);
                continue;
            }
            if let Some(other) = self.capability_in(packet, entry)
                && !Rc::ptr_eq(&other, channel)
                && seen.insert(entry)
            {
                let mut other = other.borrow_mut();
                other.in_packets = other.in_packets.saturating_sub(1);
            }
        }
        packet
    }

    /// #1347: the channel of `entry` when it is a channel's capability that `packet` owns.
    fn capability_in(&self, packet: Word, entry: Word) -> Option<Rc<RefCell<crate::primitives::Channel>>> {
        if heap::kind(self.heap.header_of(entry)) != heap::OBJECT || self.owner_of(entry) != Some(Owner::Region(packet)) {
            return None;
        }
        match self.states.get(&entry) {
            Some(crate::primitives::State::Channel(channel)) => Some(channel.clone()),
            _ => None,
        }
    }

    /// #1347 (F1): whether `packet`, `channel`'s own, owns a capability of `channel` that a holder other than the
    /// packet still pins (an unread message of another channel, a running child, a kept result): whoever holds that
    /// pin can still read the channel.
    fn packet_capability_pinned(&self, packet: Word, channel: &Rc<RefCell<crate::primitives::Channel>>) -> bool {
        (0..self.region_len(packet)).any(|index| {
            let entry = self.region_get(packet, index);
            self.heap.header_of(entry) & heap::PINNED != 0
                && self.capability_in(packet, entry).is_some_and(|of| Rc::ptr_eq(&of, channel))
                && self.resources.pins.get(&entry).is_some_and(|holders| holders.iter().any(|&holder| holder != packet))
        })
    }

    /// #1347: `start`, whose packet is live, has no capability left outside packets (`holders == in_packets`, or 0
    /// with a capability in its own packet that another holder pins). Finds the set of channels whose unread messages
    /// hold only each other's capabilities, if `start` leads to one, and takes their packets to close.
    ///
    /// Members: channels with a live packet whose every capability outside it sits in another channel's packet,
    /// found from `start` through the capabilities their packets own; at most `CLOSED_CHANNELS_MEMBERS` (F3: a longer
    /// walk gives up and closes nothing). Each capability a member's packet owns is a record: it holds its channel
    /// inside the set while the member that owns it, and every member whose packet pins it, are in the set. A pin by
    /// anyone else (F1: an unread message of a channel outside, a running child, a kept result) keeps the channel
    /// readable from outside. A member leaves the set when a record of its fails, or when the records left do not
    /// account for all its `holders`; what depends on it is then checked again (a work list, so each record is seen
    /// once). What is left is reachable only through its own packets: no capability of it is outside them or pinned
    /// by a holder outside them.
    ///
    /// #1363: a capability hidden in a Future a member's packet owns (`hidden_capabilities`: not running, not pinned)
    /// is a record of that member as well, and counts in `inside` even for its own channel (it is in `holders`). A
    /// candidate is admitted by `Channel::may_be_inside`, which counts the `hidden` hint.
    fn closed_channels(&mut self, start: Rc<RefCell<crate::primitives::Channel>>) -> Vec<Word> {
        okkama_devtrace::count!("runtime", "channel: walk for packets holding only each other (#1347)");
        let mut members = vec![start.clone()];
        let mut index: HashMap<*const RefCell<crate::primitives::Channel>, usize> = HashMap::default();
        index.insert(Rc::as_ptr(&start), 0);
        // One per capability a member's packet owns and that counts: (its channel, the member owning it, the other
        // holders pinning it).
        let mut records: Vec<(usize, usize, Vec<Word>)> = Vec::new();
        let mut inside = vec![0usize];
        let mut steps = 0u64;
        // #1363: the capabilities of one entry: itself, or those hidden in a Future (`hidden_capabilities`).
        let mut found: Vec<Word> = Vec::new();
        let mut at = 0;
        while at < members.len() {
            let packet = members[at].borrow().packet;
            for slot in 0..self.region_len(packet) {
                steps += 1;
                let entry = self.region_get(packet, slot);
                found.clear();
                let hidden = heap::kind(self.heap.header_of(entry)) == heap::FRAME
                    && self.owner_of(entry) == Some(Owner::Region(packet));
                if hidden {
                    self.hidden_capabilities(entry, &mut found);
                    if !found.is_empty() {
                        okkama_devtrace::count!("runtime", "channel: walk found capabilities hidden in a Future (#1363)");
                    }
                } else if self.capability_in(packet, entry).is_some() {
                    found.push(entry);
                }
                for &capability in &found {
                    steps += 1;
                    let Some(crate::primitives::State::Channel(channel)) = self.states.get(&capability) else { continue };
                    let channel = channel.clone();
                    let pins: Vec<Word> = if self.heap.header_of(capability) & heap::PINNED == 0 { Vec::new() } else {
                        self.resources.pins.get(&capability)
                            .map(|holders| holders.iter().copied().filter(|&holder| holder != packet).collect())
                            .unwrap_or_default()
                    };
                    let own = Rc::ptr_eq(&channel, &members[at]);
                    if own && !hidden && pins.is_empty() {
                        // Not in `holders`, and only its own packet holds it.
                        continue;
                    }
                    let member = match index.get(&Rc::as_ptr(&channel)) {
                        Some(&member) => member,
                        None => {
                            let candidate = channel.borrow();
                            if candidate.packet == UNBOUND || !candidate.may_be_inside() {
                                // Nothing to close, or held from outside: what it holds is no concern of this set.
                                continue;
                            }
                            drop(candidate);
                            if members.len() == CLOSED_CHANNELS_MEMBERS {
                                okkama_devtrace::count!("runtime", "channel: walk gave up, too many channels (#1347)");
                                self.dev_channel_walk(steps, members.len());
                                return Vec::new();
                            }
                            index.insert(Rc::as_ptr(&channel), members.len());
                            members.push(channel);
                            inside.push(0);
                            members.len() - 1
                        }
                    };
                    // A hidden capability, even of this very channel, counts in `holders`: its owner is the Future's.
                    if !own || hidden {
                        inside[member] += 1;
                    }
                    records.push((member, at, pins));
                }
            }
            at += 1;
        }
        let packets: HashMap<Word, usize> =
            members.iter().enumerate().map(|(member, channel)| (channel.borrow().packet, member)).collect();
        let mut live = vec![true; members.len()];
        let mut dead = vec![false; records.len()];
        let mut work = Vec::new();
        let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); members.len()];
        fn leave(member: usize, live: &mut [bool], work: &mut Vec<usize>) {
            if live[member] {
                live[member] = false;
                work.push(member);
            }
        }
        for (record, (member, owner, pins)) in records.iter().enumerate() {
            steps += 1;
            if *member != *owner {
                dependents[*owner].push(record);
            }
            for holder in pins {
                match packets.get(holder) {
                    Some(&pinning) => dependents[pinning].push(record),
                    None => {
                        dead[record] = true;
                        leave(*member, &mut live, &mut work);
                    }
                }
            }
        }
        for (member, channel) in members.iter().enumerate() {
            if inside[member] != channel.borrow().holders {
                leave(member, &mut live, &mut work);
            }
        }
        while let Some(gone) = work.pop() {
            for &record in &dependents[gone] {
                steps += 1;
                if !dead[record] {
                    dead[record] = true;
                    leave(records[record].0, &mut live, &mut work);
                }
            }
        }
        self.dev_channel_walk(steps, members.len());
        let mut packets = Vec::new();
        for (member, channel) in members.iter().enumerate() {
            if live[member] {
                okkama_devtrace::count!("runtime", "channel: packet closed, held only by other closed packets (#1347)");
                packets.push(self.take_packet(channel));
            }
        }
        packets
    }

    /// #1347 (F3): a channel walk's steps (packet entries, records, dependents) and members, for `SPARROW_CORE_STATS`.
    fn dev_channel_walk(&mut self, steps: u64, members: usize) {
        if let Some(stats) = &mut self.stats {
            *stats.entry(CHANNEL_WALK_STEPS_STAT.to_string()).or_default() += steps;
            let peak = stats.entry(CHANNEL_WALK_MEMBERS_STAT.to_string()).or_default();
            *peak = (*peak).max(members as u64);
        }
    }

    /// A send is accepted into the buffer: the channel's packet takes the fresh message from the sender's INPUTS.
    pub(crate) fn message_accept(&mut self, sender: Word, channel: &Rc<RefCell<crate::primitives::Channel>>, value: Word, repr: Repr) {
        let Some(value) = repr.pointer(value).filter(|_| self.resources.enabled) else { return };
        let packet = |runtime: &mut Self| {
            let packet = channel.borrow().packet;
            if packet != UNBOUND {
                return packet;
            }
            let packet = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
            channel.borrow_mut().packet = packet;
            runtime.channel_packets.insert(packet, Rc::downgrade(channel));
            packet
        };
        let inputs = self.held(sender, crate::tasks::Held::Inputs);
        self.hand_over(inputs, value, packet);
        // #915: what has another owner is pinned by the packet; what has none, the packet owns.
        let identities = self.message_identities(value);
        if identities.is_empty() {
            return;
        }
        let packet = packet(self);
        self.hold_message(&identities, packet);
    }

    /// #915: `holder` takes the free identities of a message and pins those another owner keeps.
    fn hold_message(&mut self, identities: &[Word], holder: Word) {
        for &identity in identities {
            match self.owner_of(identity) {
                Some(Owner::Free) => {
                    self.set_owner(identity, Owner::Region(holder));
                    self.region_push(holder, identity);
                    self.dev_owned(identity, holder);
                    self.capability_moved(identity, Owner::Free, Owner::Region(holder));
                }
                Some(Owner::Region(owner)) if owner == holder => {}
                Some(Owner::Dead) | None => {}
                Some(_) => self.pin(identity, holder),
            }
        }
    }

    /// A message reaches `receiver`: from the channel's packet (buffered) or straight from a sender's INPUTS
    /// (rendezvous), into the receiver's INPUTS; its outcome takes it from there when it settles.
    pub(crate) fn message_deliver(&mut self, from: Word, receiver: Word, value: Word, repr: Repr) {
        let Some(value) = repr.pointer(value).filter(|_| self.resources.enabled) else { return };
        self.hand_over(from, value, |runtime| runtime.frame_inputs(receiver));
        // #915: the receiving Future's cache holds the pins now (from the packet, or new ones in a rendezvous).
        let identities = self.message_identities(value);
        if identities.is_empty() {
            return;
        }
        let cache = self.frame_region(receiver);
        for &identity in &identities {
            if from != UNBOUND && self.resources.pins.get(&identity).is_some_and(|holders| holders.contains(&from)) {
                self.unpin(identity, from);
            }
        }
        let held: Vec<Word> = identities
            .into_iter()
            .filter(|&identity| !matches!(self.owner_of(identity), Some(Owner::Region(owner)) if owner == self.held(receiver, crate::tasks::Held::Inputs)))
            .collect();
        self.hold_message(&held, cache);
    }

    /// #915: every identity `value` reaches, whatever its owner (a dead one excluded).
    fn message_identities(&mut self, value: Word) -> Vec<Word> {
        let found = self.message_identities_by(value, heap::interesting);
        // #1444: the filter before it, `interesting` without INERT and descending into every object whose type can
        // reach a destroy, must find the same identities.
        if heap::inert_checked() {
            let before = self.message_identities_by(value, |header| {
                heap::kind(header) == heap::OBJECT || heap::interesting(header & !heap::INERT)
            });
            assert_eq!(found, before, "#1444: a message's identities differ from the filter before it");
        }
        found
    }

    /// `message_identities` with `descend`: whether a value of this header is looked into (objects whose type
    /// cannot reach a destroy never are).
    fn message_identities_by(&mut self, value: Word, descend: impl Fn(u64) -> bool) -> Vec<Word> {
        let mut found = Vec::new();
        let mut seen: Vec<Word> = Vec::new();
        let mut pending = vec![(value, Repr::Ref)];
        while let Some((word, repr)) = pending.pop() {
            let Some(object) = repr.pointer(word) else { continue };
            let header = self.heap.header_of(object);
            // #1444: an object that is no identity reaches none (#905), an inert container reaches none (#1183).
            if heap::kind(header) == heap::OBJECT && !self.resources.flags[heap::payload(header) as usize] || !descend(header) {
                continue;
            }
            if !self.heap.visit(object) {
                continue;
            }
            seen.push(object);
            if self.owner_of(object).is_some_and(|owner| owner != Owner::Dead) {
                found.push(object);
            }
            match heap::kind(header) {
                heap::OBJECT => {
                    let layout = &self.heap.layouts().objects[heap::payload(header) as usize];
                    for (index, &field) in layout.iter().enumerate() {
                        pending.push((self.heap.field(object, index), field));
                    }
                }
                heap::ARRAY => {
                    let repr = Repr::from_bits((header >> 9) & 3);
                    pending.extend(self.heap.elements(object).iter().map(|&e| (e, repr)));
                }
                heap::CLOSURE => {
                    let layout = &self.heap.layouts().closures[heap::payload(header) as usize];
                    for (index, &field) in layout.iter().enumerate() {
                        pending.push((self.heap.field(object, index), field));
                    }
                }
                heap::PAYLOAD => {
                    if let Some(map) = self.heap.payload::<crate::ops::MapValue>(object) {
                        pending.extend(map.entries.values().map(|(_, v)| (*v, map.value)));
                    } else if let Some(boxed) = self.heap.payload::<crate::ops::AnyBox>(object) {
                        pending.push((boxed.value, boxed.repr));
                    }
                }
                _ => {}
            }
        }
        for object in seen {
            self.heap.unvisit(object);
        }
        found
    }

    /// #915: `holder` pins `identity`.
    fn pin(&mut self, identity: Word, holder: Word) {
        // P1 (#1250): a pinned identity is no packet member.
        if !self.resources.packets.is_empty() {
            self.leave_packet(identity);
        }
        // The holder lists it, as a tracked entry: a region with entries is never skipped at its exit (machine code
        // leaves an empty region without calling the runtime), so its pins are always released.
        self.region_push(holder, identity);
        self.resources.pins.entry(identity).or_default().push(holder);
        self.resources.pinned_by.entry(holder).or_default().push(identity);
        self.heap.set_header_bits(identity, heap::PINNED);
    }

    /// Drop one pin of `holder` on `identity`.
    fn unpin(&mut self, identity: Word, holder: Word) {
        if let Some(holders) = self.resources.pins.get_mut(&identity)
            && let Some(at) = holders.iter().position(|&h| h == holder)
        {
            holders.swap_remove(at);
            if holders.is_empty() {
                self.resources.pins.remove(&identity);
                self.heap.clear_header_bits(identity, heap::PINNED);
            }
        }
        if let Some(identities) = self.resources.pinned_by.get_mut(&holder)
            && let Some(at) = identities.iter().position(|&i| i == identity)
        {
            identities.swap_remove(at);
            if identities.is_empty() {
                self.resources.pinned_by.remove(&holder);
            }
        }
    }

    /// `holder` ends: its pins go, and the identities they pinned (repeats kept).
    fn release_pins(&mut self, holder: Word) -> Vec<Word> {
        if self.resources.pinned_by.is_empty() {
            return Vec::new();
        }
        if !self.resources.lent_keepers.is_empty() {
            self.resources.lent_keepers.remove(&holder);
        }
        let Some(identities) = self.resources.pinned_by.get(&holder).cloned() else { return Vec::new() };
        for &identity in &identities {
            self.unpin(identity, holder);
        }
        identities
    }

    /// A closing `region` that keeps `kept`: its pins on what `kept` reaches wait for the next region that takes
    /// `kept` (a returned value carries its pins); the rest go, and are returned (#1364).
    fn release_pins_keeping(&mut self, region: Word, kept: &[Word]) -> Vec<Word> {
        let mut released = self.release_pins(region);
        if released.is_empty() {
            return released;
        }
        if let [value] = kept {
            let reached = self.message_identities(*value);
            let (carried, gone): (Vec<Word>, Vec<Word>) =
                released.into_iter().partition(|identity| reached.contains(identity));
            released = gone;
            if !carried.is_empty() {
                self.resources.pending_pins = Some((*value, carried));
            }
        }
        released
    }

    /// #1364: pins on `unpinned` went. A channel's capability among them that sits in a channel's live packet may have
    /// been held readable only by such a pin (#1347 F1: an unread message of another channel, a kept value): with no
    /// pin left, its channel is checked again as when a capability dies (`channel_released`). The packets that close
    /// now go into `packets`, to drain into the closing region with the rest.
    fn unpinned_capabilities(&mut self, unpinned: &[Word], packets: &mut Vec<Word>) {
        for &identity in unpinned {
            let Some(crate::primitives::State::Channel(channel)) = self.states.get(&identity) else { continue };
            if self.heap.header_of(identity) & heap::PINNED != 0 {
                continue;
            }
            let Some(Owner::Region(owner)) = self.owner_of(identity) else { continue };
            if !self.channel_packet(owner) {
                continue;
            }
            let channel = channel.clone();
            let (packet, holders, inside) = {
                let channel = channel.borrow();
                (channel.packet, channel.holders, channel.may_be_inside())
            };
            if packet == UNBOUND {
                continue;
            }
            if holders == 0 && (self.resources.pins.is_empty() || !self.packet_capability_pinned(packet, &channel)) {
                okkama_devtrace::count!("runtime", "channel: packet closed, its capability's last pin gone (#1364)");
                packets.push(self.take_packet(&channel));
            } else if holders == 0 || inside {
                okkama_devtrace::count!("runtime", "channel: checked again, its capability's last pin gone (#1364)");
                packets.extend(self.closed_channels(channel));
            }
        }
    }

    /// #1364: the packets that `unpinned`'s last pins going closes drain into `region`: a region that is closing (its
    /// own pins went), whose destroys take them with the rest, or the keeper of a child that ended (its pins went),
    /// which closes them when it closes. What their own pins held is checked in turn.
    fn close_unpinned_into(&mut self, region: Word, unpinned: &[Word]) {
        let mut packets = Vec::new();
        self.unpinned_capabilities(unpinned, &mut packets);
        let mut at = 0;
        while at < packets.len() {
            let packet = packets[at];
            at += 1;
            let unpinned = self.release_pins(packet);
            self.unpinned_capabilities(&unpinned, &mut packets);
            self.expand_packets(packet);
            for index in 0..self.region_len(packet) {
                let child = self.region_get(packet, index);
                if self.owner_of(child) == Some(Owner::Region(packet)) {
                    self.set_owner(child, Owner::Region(region));
                    self.set_rehomed(child);
                    self.region_push(region, child);
                    self.dev_owned(child, region);
                }
            }
            self.region_clear(packet);
        }
    }

    /// The pins waiting for `value` (a taken outcome, a returned value) move to `region`, which takes it.
    pub(crate) fn claim_pins(&mut self, region: Word, value: Word) {
        let Some((waiting, _)) = &self.resources.pending_pins else { return };
        if *waiting != value {
            return;
        }
        let (_, identities) = self.resources.pending_pins.take().expect("checked");
        for identity in identities {
            match self.owner_of(identity) {
                Some(Owner::Dead) | None => {}
                Some(Owner::Region(owner)) if owner == region => {}
                _ => self.pin(identity, region),
            }
        }
    }

    /// Whether pins wait for `value` (a lazily made region must then exist).
    pub(crate) fn pins_wait_for(&self, value: Word) -> bool {
        self.resources.pending_pins.as_ref().is_some_and(|(waiting, _)| *waiting == value)
    }

    /// The owner of pinned `identity` closes: ownership passes to a holder of a pin, which then no longer pins it.
    /// None when nothing pins it. #1252: a lent pin (held by a surviving Future's cache) passes the identity to that
    /// Future's keeper instead, with what it reaches of the closing region `from`, and pins the next stops. A lent pin
    /// of the very task that runs this region close (the innermost frame on the machine stack: its body's
    /// `region.leave` or `region.settle`, a sync callee's, its inputs' release) is dropped, not honoured: a task
    /// closing a scope of its own keeps nothing alive for itself there (peer `waiting`, closed with its own group).
    ///
    /// #1311 (G3): a lent pin whose keeper `identity` owns itself (a group its own child borrows, or a value holding
    /// it) is dropped as well: handing it over would make it its own owner, and nothing would close it. It closes
    /// with its owner (a group's running children go to the root, Bible §20.9). `closing` is what the close keeps:
    /// a lent handover leaves it with the close when it holds the keeper's owner (G1, `lend`).
    fn hand_to_pin_holder(&mut self, identity: Word, from: Option<Word>, closing: Option<lent::Closing>) -> Option<Word> {
        if self.heap.header_of(identity) & heap::PINNED == 0 {
            return None;
        }
        let mut holder = *self.resources.pins.get(&identity)?.first()?;
        self.unpin(identity, holder);
        while from.is_some()
            && let Some(&lent) = self.resources.lent_keepers.get(&holder)
        {
            if self.running.last() == Some(&lent.future) {
                okkama_devtrace::count!("runtime", "lent pin dropped: the task closes its own scope");
            } else if from == Some(lent.keeper) {
                // The child's group closed in this very close, which holds the child now (#1311).
                okkama_devtrace::count!("runtime", "lent pin dropped: the keeper is the closing region");
            } else if self.owns_region(identity, lent.keeper) {
                okkama_devtrace::count!("runtime", "lent pin dropped: the identity owns the keeper (#1311)");
            } else {
                break;
            }
            holder = *self.resources.pins.get(&identity)?.first()?;
            self.unpin(identity, holder);
        }
        if let Some(&lent::Lent { keeper, future, .. }) = self.resources.lent_keepers.get(&holder) {
            okkama_devtrace::count!("runtime", "lent identity handed to its child's keeper");
            match from {
                // #1345: a free identity the closing region tracks (a result the caller dropped) takes what it
                // reaches with it, as an owned one does: its parts must not die under the child that reads them.
                Some(region) if matches!(self.owner_of(identity), Some(Owner::Free))
                    || self.owner_of(identity) == Some(Owner::Region(region)) =>
                {
                    self.lend(&[identity], region, keeper, holder, future, false, closing);
                }
                // A static resource (no closing region): it alone; its fields are plain.
                _ => {
                    self.set_owner(identity, Owner::Region(keeper));
                    self.region_push(keeper, identity);
                    if self.discarding_packet(keeper) {
                        self.dev_kept_by_discarding(identity);
                    }
                }
            }
            return Some(keeper);
        }
        okkama_devtrace::count!("runtime", "pinned identity handed to its holder");
        let was = self.owner_of(identity);
        self.set_owner(identity, Owner::Region(holder));
        self.region_push(holder, identity);
        self.dev_owned(identity, holder);
        if let Some(was) = was {
            self.capability_moved(identity, was, Owner::Region(holder));
        }
        Some(holder)
    }

    /// GC roots of the pin tables.
    pub(crate) fn pin_roots(&self) -> Vec<Word> {
        let mut roots: Vec<Word> = self.resources.pins.keys().copied().collect();
        roots.extend(self.resources.pinned_by.keys().copied());
        roots.extend(self.resources.lent_keepers.iter().flat_map(|(&holder, lent)| [holder, lent.keeper, lent.future]));
        roots.extend(self.resources.lent_holders.iter().flat_map(|(&future, &holder)| [future, holder]));
        if let Some((value, identities)) = &self.resources.pending_pins {
            roots.push(*value);
            roots.extend(identities);
        }
        for (&frame, &(future, primary)) in &self.resources.static_settling {
            roots.push(frame);
            roots.push(future);
            roots.extend(primary);
        }
        roots
    }

    /// #329: the async destroy `frame` awaits in a `resource.settle`, and the failure so far.
    pub(crate) fn static_settling_take(&mut self, frame: Word) -> Option<(Word, Option<Word>)> {
        // Nearly always empty: an async destroy usually completes inline; skip the hash then.
        if self.resources.static_settling.is_empty() {
            return None;
        }
        self.resources.static_settling.remove(&frame)
    }

    /// #329: `frame` suspends on `future`, a static resource's async destroy.
    pub(crate) fn static_settling_put(&mut self, frame: Word, future: Word, primary: Option<Word>) {
        self.resources.static_settling.insert(frame, (future, primary));
    }

    /// A capability of a channel dies: the packet, when it was the last one, to close with it. #1347: when every
    /// capability left sits in another channel's packet, the packets of the set of channels whose unread messages hold
    /// only each other (`closed_channels`) go into `others`, to close with it.
    fn channel_released(&mut self, object: Word, others: &mut Vec<Word>) -> Option<Word> {
        let Some(crate::primitives::State::Channel(channel)) = self.states.get(&object) else { return None };
        let (packet, holders, inside) = {
            let mut channel = channel.borrow_mut();
            channel.holders = channel.holders.saturating_sub(1);
            (channel.packet, channel.holders, channel.may_be_inside())
        };
        if packet == UNBOUND || (holders > 0 && !inside) {
            return None;
        }
        let channel = channel.clone();
        // #1347 (F1): a capability of it in its packet that another holder still pins keeps it readable.
        if holders == 0 && (self.resources.pins.is_empty() || !self.packet_capability_pinned(packet, &channel)) {
            return Some(self.take_packet(&channel));
        }
        others.extend(self.closed_channels(channel));
        None
    }

    /// Group registration admits fresh Futures without taking external owners.
    pub(crate) fn group_own(&mut self, group: Word, future: Word) {
        if !self.resources.enabled { return; }
        let owned = match self.group_mut(group).expect("group").resources {
            Some(owned) => owned,
            None => {
                let owned = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
                self.group_mut(group).expect("group").resources = Some(owned);
                owned
            }
        };
        // A Future's identity is inline (#931); the side entry keeps only the groups that list it.
        if !self.resources.identities.contains_key(&future) {
            let serial = self.serial_of(future);
            self.resources.identities.insert(future, Identity { serial, owner: Owner::Free, cache_rehomed: false, groups: Vec::new() });
            self.heap.watch(future);
            self.dev_name_identity(future);
        }
        let identity = self.resources.identities.get_mut(&future).expect("group entry");
        if !identity.groups.contains(&owned) { identity.groups.push(owned); }
        // Registration adds a lifetime rather than stealing one: the group lists the Future, and the scope that
        // made it, bound or a temporary its region tracks, keeps it. When that scope closes, it hands the Future
        // to the group with what the Future borrows from the scope (`region_close_until`), so a child keeps the
        // values it borrows (#914; adopting a temporary here left them behind, closed under a running child).
        self.region_push(owned, future);
    }

    /// Queues what a close must handle before its destroys: a Future, a group, or a channel's capability (#1362: in
    /// a queue of their own, after the Futures, so that a child outliving the close takes a capability it borrows
    /// before the capability closes).
    fn queue_private(&self, object: Word, groups: &mut Vec<Word>, futures: &mut Vec<Word>, capabilities: &mut Vec<Word>) {
        if heap::kind(self.heap.header_of(object)) == heap::FRAME {
            futures.push(object);
        } else {
            match self.states.get(&object) {
                Some(crate::primitives::State::Group(_)) => groups.push(object),
                Some(crate::primitives::State::Channel(_)) => capabilities.push(object),
                _ => {}
            }
        }
    }

    /// A Future's private regions (its cached outcome, its inputs) or a group's packet of registered Futures.
    /// Inline in the region-close loop (#1421).
    #[inline(always)]
    fn private_regions(&self, object: Word) -> [Option<Word>; 2] {
        if heap::kind(self.heap.header_of(object)) == heap::FRAME {
            let slot = |held| Some(self.held(object, held)).filter(|&region| region != UNBOUND);
            [slot(crate::tasks::Held::Owned), slot(crate::tasks::Held::Inputs)]
        } else if let Some(crate::primitives::State::Group(group)) = self.states.get(&object) {
            [group.resources, None]
        } else { [None, None] }
    }

    /// Release only this cache's actual package. External borrows retain their
    /// owners. No allocation, safepoint or user code occurs before region.track
    /// admits the successfully delivered result in the caller.
    pub(crate) fn take_outcome(&mut self, frame: Word) {
        let owned = self.held(frame, crate::tasks::Held::Owned);
        if owned == UNBOUND {
            return;
        }
        // #915: the cache's pins go with the taken value to the region that takes it.
        let pinned = self.release_pins(owned);
        if !pinned.is_empty() {
            self.resources.pending_pins = Some((crate::tasks::get(frame, crate::tasks::RESULT), pinned));
        }
        // #1250: a packet the cache owns is set free whole first, so its members listed one by one are free already.
        if !self.resources.packets.is_empty() {
            for index in 0..self.region_len(owned) {
                let entry = self.region_get(owned, index);
                if let Some(packet) = self.resources.packets.get_mut(&entry).filter(|packet| packet.owner == Owner::Region(owned)) {
                    packet.owner = Owner::Free;
                    let serial = packet.lo;
                    self.freed(serial);
                }
            }
        }
        for index in 0..self.region_len(owned) {
            let object = self.region_get(owned, index);
            if self.owner_of(object) == Some(Owner::Region(owned)) {
                self.set_owner(object, Owner::Free);
                let serial = self.serial_of(object);
                self.freed(serial);
            }
        }
        self.region_clear(owned);
        self.set_held(frame, crate::tasks::Held::Owned, UNBOUND);
    }

    /// Free or `via`-owned identities reachable from `roots`, oldest first.
    fn resource_graph(&mut self, roots: &[Word], via: Option<Word>) -> Vec<Word> {
        self.resource_graph_into(roots, via, None)
    }

    /// `resource_graph`, not descending into identities already in `known`
    /// (a region): objects are immutable, so their graph is already there.
    ///
    /// Containers are immutable too, so what a container reaches is at most
    /// as old as the container. One whose walk meets no free identity (only
    /// identities owned elsewhere, dead or plain) is summarized (#9): later
    /// walks skip it until an identity at least as old becomes free again,
    /// and a `via` walk skips it while every entry of `via` is newer. A big
    /// structure held by an open region then costs one walk, not one per
    /// value that points into it.
    fn resource_graph_into(&mut self, roots: &[Word], via: Option<Word>, known: Option<Word>) -> Vec<Word> {
        self.walk(roots, via, known, None)
    }

    /// `resource_graph_into`; with `whole` (#1250), a packet met at its root is taken whole into `whole.packets`
    /// and the walk goes on from its frontier, and the walk measures what forming a packet needs. Any other packet
    /// member the walk would take dissolves first (P4).
    fn walk(&mut self, roots: &[Word], via: Option<Word>, known: Option<Word>, mut whole: Option<&mut packets::WalkInfo>) -> Vec<Word> {
        if !self.resources.enabled {
            return Vec::new();
        }
        // Scratch storage reused across calls (regions close on every scope
        // exit); visited objects carry a header mark until the walk ends.
        let (mut pending, mut seen, mut open) = std::mem::take(&mut self.resources.scratch);
        pending.clear();
        seen.clear();
        open.clear();
        pending.extend(roots.iter().map(|&w| (w, Repr::Ref)));
        let mut found = Vec::new();
        // #1250: what the packet paths ask of each step, decided once.
        let measure = whole.as_ref().is_some_and(|info| info.measure);
        // `events` counts what keeps a container from a summary: a free or
        // `via` identity, and anything met twice (its first meeting may have
        // been one).
        let (mut steps, mut events) = (0, 0);
        let mut oldest = None;
        loop {
            while let Some(&walked) = open.last()
                && pending.len() <= walked.base
            {
                open.pop();
                if walked.events == events && steps - walked.steps >= SUMMARY_STEPS {
                    self.summarize(walked.container);
                }
            }
            let Some((word, repr)) = pending.pop() else {
                break;
            };
            steps += 1;
            let Some(object) = repr.pointer(word) else {
                continue;
            };
            let header = self.heap.header_of(object);
            // Leaves cannot reach an identity: skip them before the visited set. #1183: so is an inert container
            // (`heap::interesting`), neither marked nor pushed.
            match heap::kind(header) {
                heap::OBJECT if !self.resources.flags[heap::payload(header) as usize] => continue,
                kind if kind != heap::OBJECT && !heap::interesting(header) => {
                    if header & heap::INERT != 0 {
                        okkama_devtrace::count!("runtime", "inert containers skipped");
                        self.check_inert(object, "walk");
                    }
                    continue;
                }
                heap::OBJECT => {
                    if header & heap::IDENTITY == 0 {
                        continue;
                    }
                    let Some(raw) = self.raw_owner(object) else {
                        continue;
                    };
                    let owner = match raw {
                        Owner::Packet(token) => self.packet_owner(token),
                        owner => owner,
                    };
                    if owner != Owner::Free && Some(owner) != via.map(Owner::Region) {
                        // A packet formed from this walk starts its next walks here (its frontier).
                        if measure && owner != Owner::Dead && let Some(info) = whole.as_deref_mut() {
                            info.stops.push((word, repr));
                        }
                        continue;
                    }
                    events += 1;
                    if let Owner::Packet(token) = raw {
                        // A tracking walk stops at what its region holds: when it holds members one by one, only the
                        // walk itself knows which members it would find.
                        if let Some(info) = whole.as_deref_mut()
                            && self.resources.packets[&token].root == object
                            && known.is_none_or(|region| !self.holds_members_of(region, token))
                        {
                            // The packet whole: its members are what a walk would find inside, and the walk goes on
                            // from where its members reach outside it.
                            if self.heap.visit(object) {
                                seen.push(object);
                                info.packets.push(token);
                                // #1254: a frontier nothing in which can be found here is not walked.
                                if self.frontier_quiet(token, via) {
                                    if measure {
                                        info.skipped.push(token);
                                    }
                                } else {
                                    pending.extend(self.resources.packets[&token].frontier.iter().rev().copied());
                                }
                            }
                            continue;
                        }
                        self.dissolve(token);
                    }
                    if known.is_some_and(|region| self.region_contains(region, object)) || !self.heap.visit(object) {
                        continue;
                    }
                    seen.push(object);
                    let layout = &self.heap.layouts().objects[heap::payload(header) as usize];
                    for (index, &field) in layout.iter().enumerate().rev() {
                        let word = self.heap.field(object, index);
                        // A reference set after construction is a late edge: no packet over it (P1).
                        if measure && word == UNBOUND && field == Repr::Ref && let Some(info) = whole.as_deref_mut() {
                            info.plain = false;
                        }
                        pending.push((word, field));
                    }
                    found.push(object);
                    continue;
                }
                _ => {}
            }
            if header & heap::SUMMARY != 0 && self.summary_holds(object, via, &mut oldest) {
                // What a summarized container reaches is no newer than its summary.
                if measure && let Some(info) = whole.as_deref_mut() {
                    info.stops.push((word, repr));
                }
                continue;
            }
            if !self.heap.visit(object) {
                events += 1;
                continue;
            }
            seen.push(object);
            let base = pending.len();
            match heap::kind(header) {
                heap::FRAME => {
                    // The outcome has a private owner. Only retained inputs
                    // follow the Future through lexical ownership transfers.
                    events += 1;
                    if measure && let Some(info) = whole.as_deref_mut() {
                        info.plain = false;
                        // #1252: what this Future owns itself (its inputs, its cache) is not lent to another.
                        info.frames.push(object);
                    }
                    let Some(owner) = self.owner_of(object) else { continue };
                    if owner == Owner::Free || Some(owner) == via.map(Owner::Region) {
                        found.push(object);
                    }
                    // #1313: a child lent a finished Future reads its result, which may reach what only its
                    // released inputs reached (`Caster(lamp).wrapped()`): a lent walk goes on into it. #1314 (owner's
                    // rule, 2026-12-06): and only into it and its own regions, never its retained arguments, which it
                    // reads no more: what only they reach is not kept for the child. #1357: a walk for what a close
                    // keeps beside its finished Futures stops at one.
                    let (lent, beside) = whole.as_ref().map_or((false, false), |info| (info.lent, info.beside_finished));
                    if (lent || beside) && let Some(result) = self.finished_result(object) {
                        if lent {
                            self.finished_holdings(object, &mut pending);
                            pending.push(result);
                        }
                        continue;
                    }
                    // Retained inputs keep the #578 transfer rules even when
                    // the Future itself is already owned through another edge.
                    let function = heap::payload(header) as usize;
                    let layout = &self.heap.layouts().frames[function];
                    for index in self.retained_arguments(function).rev() {
                        pending.push((self.heap.field(object, index), layout[index]));
                    }
                    continue;
                }
                _ if self.resources.structure.contains_key(&object) => {
                    okkama_devtrace::count!("runtime", "structure index used");
                    pending.extend(self.resources.structure[&object].iter().rev().copied());
                }
                heap::ARRAY => {
                    let repr = Repr::from_bits((header >> 9) & 3);
                    let elements = self.heap.elements(object);
                    // #1183: a region's slots are written in place (a region reached through a field of region type):
                    // walked every time, never indexed, summarized (no `Walked` record) or inert, and no packet over
                    // what the walk found.
                    if self.heap.region_shaped(object) {
                        if measure && let Some(info) = whole.as_deref_mut() {
                            info.plain = false;
                        }
                        pending.extend(elements.iter().rev().map(|&e| (e, repr)));
                        continue;
                    }
                    // A buffer's slots past its frontier are still written: no index for it.
                    if header & heap::BUFFER != 0 {
                        if measure && let Some(info) = whole.as_deref_mut() {
                            info.plain = false;
                        }
                        pending.extend(elements.iter().rev().map(|&e| (e, repr)));
                    } else {
                        let (index, positions) = self.array_structure(&elements, repr);
                        drop(elements);
                        if !self.inert_or_remember(object, index, &mut pending) {
                            self.resources.positions.insert(object, positions);
                        }
                    }
                }
                heap::CLOSURE => {
                    let layout = &self.heap.layouts().closures[heap::payload(header) as usize];
                    let children = layout.iter().enumerate().map(|(index, &field)| (self.heap.field(object, index), field));
                    let index = self.structure_of(children.collect::<Vec<_>>().into_iter());
                    self.inert_or_remember(object, index, &mut pending);
                }
                _ if self.heap.payload::<crate::ops::MapValue>(object).is_some_and(|map| map.building) => {
                    // #1183: a map builder's entries change in place: its values are pushed every time, and it is never
                    // indexed, summarized (no `Walked` record) or made inert. As over a buffer, no packet may form over
                    // what this walk found: `mbuilder.put` still writes it.
                    if measure && let Some(info) = whole.as_deref_mut() {
                        info.plain = false;
                    }
                    let map = self.heap.payload::<crate::ops::MapValue>(object).expect("map");
                    let children: Vec<(Word, Repr)> = map.entries.values().map(|(_, v)| (*v, map.value)).collect();
                    pending.extend(children.into_iter().rev());
                    continue;
                }
                _ => {
                    let children: Vec<(Word, Repr)> = if let Some(map) = self.heap.payload::<crate::ops::MapValue>(object) {
                        map.entries.values().map(|(_, v)| (*v, map.value)).collect()
                    } else if let Some(boxed) = self.heap.payload::<crate::ops::AnyBox>(object) {
                        vec![(boxed.value, boxed.repr)]
                    } else {
                        // Other payloads (region entries, waiters) change in
                        // place: never summarized.
                        if measure && let Some(info) = whole.as_deref_mut() {
                            info.plain = false;
                        }
                        continue;
                    };
                    let index = self.structure_of(children.into_iter());
                    self.inert_or_remember(object, index, &mut pending);
                }
            }
            open.push(Walked { container: object, base, steps, events });
        }
        for &object in &seen {
            self.heap.unvisit(object);
        }
        self.resources.scratch = (pending, seen, open);
        okkama_devtrace::count!("runtime", "resource graph walks");
        okkama_devtrace::count!("runtime", "resource graph steps", steps);
        // #1249: release builds too (`WALK_STEPS_STAT`).
        if let Some(stats) = &mut self.stats {
            *stats.entry(WALK_STEPS_STAT.to_string()).or_default() += steps as u64;
            let scans = self.resources.scans.take();
            if scans > 0 {
                *stats.entry(PACKET_SCANS_STAT.to_string()).or_default() += scans;
            }
            let reseals = self.resources.reseals.take();
            if reseals > 0 {
                *stats.entry(PACKET_RESEALS_STAT.to_string()).or_default() += reseals;
            }
        }
        found.sort_unstable_by_key(|&o| self.serial_of(o));
        found
    }

    /// Remember that `container` reaches no free identity now.
    fn summarize(&mut self, container: Word) {
        let serial = self.resources.serial;
        self.resources.summaries.insert(container, serial);
        self.resources.summarized = self.resources.summarized.max(serial);
        self.heap.summarized(container, true);
        self.heap.watch(container);
    }

    /// Late edges (#907, docs/map/ownership.md): an Atomic only names what it holds, frames are never summarized,
    /// in-place payloads are never indexed, an object with an unbound reference field gets an identity, and a
    /// `once` slot cannot keep a resource; so a summary, once true, stays true until `freed` drops them all.
    ///
    /// #529: a container made from parts (`arr.slice`, `arr.concat`, `map.new`, `map.merge`) reaches what they
    /// reach and nothing else. When a part is a summarized container and no part may reach a free identity, the
    /// result is summarized at birth: no walk ever needs to look inside it. A summary is undone for all at once
    /// (`freed`), so it stays as true as its parts'.
    pub(crate) fn inherit_summary(&mut self, result: Word, parts: &[(Word, Repr)]) {
        if !self.resources.enabled {
            return;
        }
        let mut summarized = false;
        for &(word, repr) in parts {
            let Some(pointer) = repr.pointer(word) else { continue };
            let header = self.heap.header_of(pointer);
            match heap::kind(header) {
                heap::OBJECT => {
                    if header & heap::IDENTITY != 0 && self.owner_of(pointer) == Some(Owner::Free) {
                        return;
                    }
                }
                // #1183: a leaf, an inert container or a container that holds no references.
                _ if !heap::interesting(header) => {}
                _ => {
                    if header & heap::SUMMARY == 0 {
                        return;
                    }
                    summarized = true;
                }
            }
        }
        let header = self.heap.header_of(result);
        if summarized && header & heap::SUMMARY == 0 && matches!(heap::kind(header), heap::ARRAY | heap::PAYLOAD | heap::BUILDER) {
            okkama_devtrace::count!("runtime", "summary inherited");
            self.summarize(result);
        }
    }

    /// May a walk (through `via`, if any) skip `container`? `oldest` caches
    /// the oldest entry of `via` for the rest of the walk.
    fn summary_holds(&self, container: Word, via: Option<Word>, oldest: &mut Option<u64>) -> bool {
        let Some(&serial) = self.resources.summaries.get(&container) else {
            return false;
        };
        let Some(region) = via else {
            return true;
        };
        let oldest = *oldest.get_or_insert_with(|| self.region_oldest(region));
        serial < oldest
    }

    /// An identity no newer than a summary becomes free: the summaries may
    /// reach it now.
    fn freed(&mut self, serial: u64) {
        // #1254: a packet frontier may name this identity: every packet must verify its frontier again.
        if serial <= self.resources.fmax_max {
            self.unseal_frontiers();
        }
        if serial > self.resources.summarized {
            return;
        }
        okkama_devtrace::count!("runtime", "summaries dropped (freed)", self.resources.summaries.len());
        for (container, _) in self.resources.summaries.drain() {
            self.heap.summarized(container, false);
        }
        self.resources.summarized = 0;
    }

    /// #909 measurement: `object` is now owned by `region`. The first owner is its birth region; any later
    /// owner is a move.
    fn dev_owned(&mut self, object: Word, region: Word) {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        if !GATE.on() {
            return;
        }
        self.resources.origins.entry(object).and_modify(|origin| origin.1 |= origin.0 != region)
            .or_insert((region, false));
    }

    /// #909 measurement: `object` is destroyed by `region`'s close; was it local all its life?
    fn dev_destroyed(&mut self, object: Word, region: Word) {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        if !GATE.on() {
            return;
        }
        let local = self.resources.origins.get(&object).is_some_and(|&(born, moved)| born == region && !moved);
        okkama_devtrace::count("runtime", if local { "destroyed: never left its first owner" }
            else { "destroyed: moved (returned, stored, captured, handed on)" }, 1);
    }

    /// #909 measurement: a static resource (#909 2b) is destroyed by its own scope's exit, never moved
    /// (#976: it has no birth region, so `dev_destroyed` counted it as moved).
    fn dev_destroyed_static() {
        okkama_devtrace::count!("runtime", "destroyed: static resource at its scope's exit");
    }

    /// Keep a container's index until the collector reclaims the container (`forget`): a watched address
    /// reports its release, so a reused address never inherits an old index.
    fn remember_structure(&mut self, container: Word, index: StructureIndex) {
        okkama_devtrace::count!("runtime", "structure index remembered");
        self.resources.structure.insert(container, index);
        self.heap.watch(container);
    }

    /// #1183: an empty index makes `container` inert (no table entry, no watch: the bit dies with the
    /// container); any other is remembered and its children pushed. True when the container became inert.
    fn inert_or_remember(&mut self, container: Word, index: StructureIndex, pending: &mut Vec<(Word, Repr)>) -> bool {
        if index.is_empty() && self.heap.set_inert(container) {
            okkama_devtrace::count!("runtime", "inert containers made (walk)");
            return true;
        }
        pending.extend(index.iter().rev().copied());
        self.remember_structure(container, index);
        false
    }

    /// #1183: a container made inert or skipped as inert must have an empty index by a fresh scan
    /// (`SPARROW_CORE_CHECK_INERT=1`, every debug build); otherwise the run stops with its kind and the site.
    pub(crate) fn check_inert(&self, container: Word, site: &str) {
        if !heap::inert_checked() {
            return;
        }
        let children = self.children_of(container);
        let reaching: Vec<&(Word, Repr)> = children.iter().filter(|&&(word, repr)| self.may_hold_identity(word, repr)).collect();
        assert!(
            reaching.is_empty(),
            "#1183: an inert container (kind {}, {site}) holds {} child(ren) that may reach an identity",
            heap::kind(self.heap.header_of(container)),
            reaching.len()
        );
    }

    /// The children of an immutable container, as the walk reads them.
    fn children_of(&self, container: Word) -> Vec<(Word, Repr)> {
        let header = self.heap.header_of(container);
        match heap::kind(header) {
            heap::ARRAY => {
                let repr = Repr::from_bits((header >> 9) & 3);
                self.heap.elements(container).iter().map(|&word| (word, repr)).collect()
            }
            heap::CLOSURE => {
                let layout = &self.heap.layouts().closures[heap::payload(header) as usize];
                layout.iter().enumerate().map(|(index, &field)| (self.heap.field(container, index), field)).collect()
            }
            _ => {
                if let Some(map) = self.heap.payload::<crate::ops::MapValue>(container) {
                    map.entries.values().map(|(_, v)| (*v, map.value)).collect()
                } else if let Some(boxed) = self.heap.payload::<crate::ops::AnyBox>(container) {
                    vec![(boxed.value, boxed.repr)]
                } else {
                    Vec::new()
                }
            }
        }
    }

    /// #1183: a container made from parts (`arr.slice`, `arr.concat`, `map.new`, `map.merge`) is inert at birth
    /// when no part may reach an identity: it holds the parts' children (or the parts) and nothing else.
    pub(crate) fn inherit_inert(&mut self, result: Word, parts: &[(Word, Repr)]) {
        if !self.resources.enabled || !heap::inert_enabled() {
            return;
        }
        for &(word, repr) in parts {
            if let Some(pointer) = repr.pointer(word) {
                debug_assert!(
                    !self.heap.payload::<crate::ops::MapValue>(pointer).is_some_and(|map| map.building),
                    "#1183: a map builder is no part of a value"
                );
                if heap::interesting(self.heap.header_of(pointer)) {
                    return;
                }
            }
        }
        let header = self.heap.header_of(result);
        if header & heap::INERT == 0 && heap::kind(header) != heap::OBJECT && heap::interesting(header) && self.heap.set_inert(result) {
            okkama_devtrace::count!("runtime", "inert containers made (birth)");
            self.check_inert(result, "birth");
        }
    }

    /// Tweed #906: the children of an immutable container that may hold an identity, in order. A leaf (a scalar, a
    /// string, an object that is not an identity, a container whose index is empty) is left out for good.
    fn structure_of(&self, children: impl Iterator<Item = (Word, Repr)>) -> StructureIndex {
        okkama_devtrace::count!("runtime", "structure index built");
        children.filter(|&(word, repr)| self.may_hold_identity(word, repr)).collect()
    }

    /// Whether a child belongs in a structure index: it may hold an identity now or later (`heap::interesting`).
    /// With `SPARROW_CORE_INERT=0` an array whose index is empty is a table entry, as before #1183.
    fn may_hold_identity(&self, word: Word, repr: Repr) -> bool {
        let Some(pointer) = repr.pointer(word) else { return false };
        let header = self.heap.header_of(pointer);
        heap::interesting(header)
            && (heap::kind(header) != heap::ARRAY
                || heap::inert_enabled()
                || self.resources.structure.get(&pointer).is_none_or(|index| !index.is_empty()))
    }

    /// #1152: `structure_of` an array's elements, with the position of each child kept. #1183: one header load per
    /// element and no data-dependent branch: the position is written, and the end advances when the element may
    /// reach an identity.
    fn array_structure(&self, elements: &[Word], repr: Repr) -> (StructureIndex, Box<[u32]>) {
        okkama_devtrace::count!("runtime", "structure index built");
        if repr != Repr::Ref || !heap::inert_enabled() {
            let mut positions = Vec::new();
            let index = elements
                .iter()
                .enumerate()
                .filter(|&(_, &word)| self.may_hold_identity(word, repr))
                .map(|(position, &word)| {
                    positions.push(position as u32);
                    (word, repr)
                })
                .collect();
            return (index, positions.into_boxed_slice());
        }
        // An unbound slot (0) reads a header that is never interesting instead of address 0.
        static NONE: u64 = 0;
        let none = &raw const NONE as Word;
        let mut positions = vec![0u32; elements.len()];
        let mut end = 0;
        for (position, &word) in elements.iter().enumerate() {
            positions[end] = position as u32;
            let at = if word == 0 { none } else { word };
            end += usize::from(heap::interesting(self.heap.header_of(at)));
        }
        positions.truncate(end);
        let index = positions.iter().map(|&position| (elements[position as usize], repr)).collect();
        (index, positions.into_boxed_slice())
    }

    /// #1152: a copied slice `range` of `parent` gets the part of the parent's index inside the range (positions
    /// rebased), when the parent has one: the index is complete for the parent's elements, so its restriction is
    /// complete for the slice. Without a parent index the slice is indexed by its first walk, as before. #1183: an
    /// empty restriction makes the slice inert (the parent's inert bit is inherited by `inherit_inert`).
    pub(crate) fn inherit_slice_structure(&mut self, parent: Word, range: std::ops::Range<usize>, slice: Word) {
        if !self.resources.enabled {
            return;
        }
        let (Some(index), Some(positions)) = (self.resources.structure.get(&parent), self.resources.positions.get(&parent)) else {
            return;
        };
        let low = positions.partition_point(|&position| (position as usize) < range.start);
        let high = positions.partition_point(|&position| (position as usize) < range.end);
        let children: StructureIndex = index[low..high].into();
        let rebased: Box<[u32]> = positions[low..high].iter().map(|&position| position - range.start as u32).collect();
        okkama_devtrace::count!("runtime", "structure index inherited");
        if children.is_empty() && self.heap.set_inert(slice) {
            okkama_devtrace::count!("runtime", "inert containers made (birth)");
            self.check_inert(slice, "slice");
            return;
        }
        self.remember_structure(slice, children);
        self.resources.positions.insert(slice, rebased);
    }

    /// Can `value` reach a free identity? False is certain (the common case:
    /// a leaf, an object without identity, or one owned elsewhere).
    fn may_reach_free(&self, value: Word) -> bool {
        if !self.resources.enabled || value == UNBOUND || value & 1 == 1 {
            return false;
        }
        let header = self.heap.header_of(value);
        match heap::kind(header) {
            heap::OBJECT => header & heap::IDENTITY != 0 && self.owner_of(value) == Some(Owner::Free),
            _ => heap::interesting(header),
        }
    }

    /// `value` if it is a free identity none of whose fields may reach a free
    /// identity (`may_reach_free(value)` holds): the walk would find just it.
    fn lone_free(&self, value: Word) -> Option<Word> {
        let header = self.heap.header_of(value);
        if heap::kind(header) != heap::OBJECT {
            return None;
        }
        let layout = &self.heap.layouts().objects[heap::payload(header) as usize];
        for (index, &field) in layout.iter().enumerate() {
            if field.pointer(self.heap.field(value, index)).is_some_and(|pointer| self.may_reach_free(pointer)) {
                return None;
            }
        }
        Some(value)
    }

    /// What a walk from the Future `value` would find, when its retained inputs reach no free identity: the
    /// Future itself while it is free, else nothing. `None` when the walk is needed (an input may reach one, or
    /// the frame carries a summary). A walk from a frame visits only it and its retained inputs (#932).
    fn lone_frame(&self, value: Word) -> Option<Option<Word>> {
        let header = self.heap.header_of(value);
        if heap::kind(header) != heap::FRAME || header & heap::SUMMARY != 0 {
            return None;
        }
        let function = heap::payload(header) as usize;
        let layout = &self.heap.layouts().frames[function];
        for index in self.retained_arguments(function) {
            if layout[index].pointer(self.heap.field(value, index)).is_some_and(|pointer| self.may_reach_free(pointer)) {
                return None;
            }
        }
        Some((self.owner_of(value) == Some(Owner::Free)).then_some(value))
    }

    /// The frame slots of a Future of `function` that hold its retained arguments: they end before the inline
    /// identity's two words (#931). Read by every walk through a Future (`walk`, `lone_frame`, lent's `pin_stops`).
    pub(super) fn retained_arguments(&self, function: usize) -> std::ops::Range<usize> {
        let layout = &self.heap.layouts().frames[function];
        let end = layout.len() - if self.loaded.functions[function].identity_at.is_some() { 2 } else { 0 };
        end - self.loaded.program.functions[function].params.len()..end
    }

    /// #1313: the result of Future `frame` once it has finished with one (DONE), with its representation; a lent
    /// walk reads it. A failure's payloads are plain values (error payloads hold no object), so they reach nothing.
    pub(super) fn finished_result(&self, frame: Word) -> Option<(Word, Repr)> {
        (crate::tasks::get(frame, crate::tasks::STATE) == crate::tasks::DONE).then(|| {
            let repr = self.heap.layouts().frames[self.function_of(frame)][1];
            (crate::tasks::get(frame, crate::tasks::RESULT), repr)
        })
    }

    /// #1314: what finished Future `frame` holds besides its result, for a lent walk: the entries of its own regions
    /// (its cache, and the INPUTS a driver keeps until it closes). Its retained arguments are not among them.
    pub(super) fn finished_holdings(&self, frame: Word, pending: &mut Vec<(Word, Repr)>) {
        self.finished_holdings_each(frame, |entry, _| pending.push((entry, Repr::Ref)));
    }

    /// `finished_holdings`, each entry with the region of `frame` that lists it (lent's `holdings_walk`).
    pub(super) fn finished_holdings_each(&self, frame: Word, mut each: impl FnMut(Word, Word)) {
        for held in [crate::tasks::Held::Inputs, crate::tasks::Held::Owned] {
            let region = self.held(frame, held);
            if region != UNBOUND {
                for index in 0..self.region_len(region) {
                    each(self.region_get(region, index), region);
                }
            }
        }
    }

    /// Destroy order is reverse creation: sort the region's entries by serial. A region that fits its inline
    /// slots (the common close) sorts on the stack and rewrites the slots in place (#909 step 2a, #932).
    fn region_sort(&mut self, region: Word) {
        // #1183: a region is an array written in place: never inert.
        debug_assert!(self.heap.header_of(region) & heap::INERT == 0, "#1183: an inert region");
        let length = self.region_len(region);
        if length < 2 {
            return;
        }
        if length <= REGION_SLOTS {
            let mut entries = [UNBOUND; REGION_SLOTS];
            for (index, entry) in entries.iter_mut().enumerate().take(length) {
                *entry = self.region_get(region, index);
            }
            entries[..length].sort_unstable_by_key(|object| self.serial_of(*object));
            // The same entries in new places: the slots are rewritten, no membership check (#932).
            for (index, &object) in entries[..length].iter().enumerate() {
                self.heap.set_field(region, index + 1, object);
            }
        } else {
            let mut entries: Vec<Word> = (0..length).map(|i| self.region_get(region, i)).collect();
            entries.sort_unstable_by_key(|object| self.serial_of(*object));
            self.region_clear(region);
            for object in entries {
                self.region_push(region, object);
            }
        }
    }

    fn region_len(&self, region: Word) -> usize {
        let inline = (1..=REGION_SLOTS).take_while(|&i| self.heap.field(region, i) != UNBOUND).count();
        if inline < REGION_SLOTS {
            return inline;
        }
        match self.heap.field(region, 0) {
            UNBOUND => inline,
            overflow => inline + self.heap.payload::<RegionValue>(overflow).expect("region").entries.len(),
        }
    }

    fn region_get(&self, region: Word, index: usize) -> Word {
        if index < REGION_SLOTS {
            return self.heap.field(region, index + 1);
        }
        let overflow = self.heap.field(region, 0);
        self.heap.payload::<RegionValue>(overflow).expect("region").entries[index - REGION_SLOTS]
    }

    /// Scan the region's entries from `index` down until work needs the whole runtime again. Every entry is
    /// read afresh: nested cleanup can mutate regions and collection can reclaim their payloads.
    fn region_next_action(&mut self, region: Word, index: &mut usize, keep: &[Word], kept: &HashSet<Word>) -> Option<CloseAction> {
        while *index > 0 {
            *index -= 1;
            let object = self.region_get(region, *index);
            if let Some(action) = self.region_action(region, object, keep, kept) {
                return Some(action);
            }
        }
        None
    }

    /// Select one entry using the same ownership, keep and pin rules for every close path. A kept entry `region`
    /// owns stays its own until the destroys have run (#1253: a destroy that passes a kept value to a call would
    /// let the callee adopt and destroy it while it is being returned); `release_kept` sets it free. A kept packet
    /// (#1250) is released whole at its token; its members listed one by one are kept with it.
    fn region_action(&mut self, region: Word, object: Word, keep: &[Word], kept: &HashSet<Word>) -> Option<CloseAction> {
        let Some(raw) = self.raw_owner(object) else {
            if kept.contains(&object) && self.packet(object).is_some_and(|packet| packet.owner == Owner::Region(region)) {
                return Some(CloseAction::Kept(object));
            }
            return None;
        };
        let (owner, is_kept) = match raw {
            Owner::Packet(token) if kept.contains(&token) => return None,
            Owner::Packet(token) => (self.packet_owner(token), kept.contains(&object)),
            owner => (owner, kept.contains(&object) || self.kept_by_dissolved(object, kept)),
        };
        if is_kept {
            return (owner == Owner::Region(region)).then_some(CloseAction::Kept(object));
        }
        if owner != Owner::Free && owner != Owner::Region(region) {
            return None;
        }
        if self.hand_to_pin_holder(object, Some(region), Some(lent::Closing { keep, kept })).is_some() {
            return None;
        }
        self.set_owner(object, Owner::Dead);
        Some(CloseAction::Destroy(object, self.serial_of(object)))
    }

    fn region_contains(&self, region: Word, object: Word) -> bool {
        okkama_devtrace::count!("cleanup-count", "region_contains");
        for slot in 1..=REGION_SLOTS {
            match self.heap.field(region, slot) {
                UNBOUND => return false,
                entry if entry == object => return true,
                _ => {}
            }
        }
        match self.heap.field(region, 0) {
            UNBOUND => false,
            overflow => self.heap.payload::<RegionValue>(overflow).expect("region").members.contains(&object),
        }
    }

    fn region_push(&mut self, region: Word, object: Word) {
        okkama_devtrace::count!("cleanup-count", "region_push");
        // #1183: a region is an array written in place: never inert.
        debug_assert!(self.heap.header_of(region) & heap::INERT == 0, "#1183: an inert region");
        // Check membership and find the free inline slot in one scan (#329).
        for slot in 1..=REGION_SLOTS {
            let entry = self.heap.field(region, slot);
            if entry == object {
                return;
            }
            if entry == UNBOUND {
                self.heap.set_field(region, slot, object);
                return;
            }
        }
        if self.heap.field(region, 0) == UNBOUND {
            let overflow = self.heap.allocate_payload(Box::new(RegionValue::default()));
            self.heap.set_field(region, 0, overflow);
        }
        let serial = self.serial_of(object);
        let overflow = self.heap.field(region, 0);
        let overflow = self.heap.payload_mut::<RegionValue>(overflow).expect("region");
        if !overflow.members.insert(object) {
            return;
        }
        overflow.entries.push(object);
        overflow.oldest = Some(overflow.oldest.map_or(serial, |oldest| oldest.min(serial)));
    }

    /// #1250: `region` now holds something as old as `serial` (a listed packet that grew older members).
    fn region_note_oldest(&mut self, region: Word, serial: u64) {
        let overflow = self.heap.field(region, 0);
        if overflow != UNBOUND {
            let overflow = self.heap.payload_mut::<RegionValue>(overflow).expect("region");
            if !overflow.entries.is_empty() {
                overflow.oldest = Some(overflow.oldest.map_or(serial, |oldest| oldest.min(serial)));
            }
        }
    }

    fn region_clear(&mut self, region: Word) {
        for slot in 1..=REGION_SLOTS {
            self.heap.set_field(region, slot, UNBOUND);
        }
        let overflow = self.heap.field(region, 0);
        if overflow != UNBOUND {
            let overflow = self.heap.payload_mut::<RegionValue>(overflow).expect("region");
            overflow.entries.clear();
            overflow.members.clear();
            overflow.oldest = None;
        }
    }

    /// The serial of the newest identity made so far (#1367: what the program's end made comes after it).
    pub(crate) fn serial_now(&self) -> u64 {
        self.resources.serial
    }

    /// Serial of an identity; 0 (older than anything) for none.
    pub(crate) fn serial_of(&self, object: Word) -> u64 {
        if let Some(slot) = self.inline_slot(object) {
            // SAFETY: as in `owner_of`.
            return unsafe { *(slot as *const u64) };
        }
        match self.resources.identities.get(&object) {
            Some(identity) => identity.serial,
            // A packet's token stands for its oldest member in a region (#1250).
            None if !self.resources.packets.is_empty() => self.token_serial(object),
            None => 0,
        }
    }

    /// The oldest serial among the region's entries (`u64::MAX`: none).
    fn region_oldest(&self, region: Word) -> u64 {
        let inline = (1..=REGION_SLOTS)
            .map(|slot| self.heap.field(region, slot))
            .take_while(|&entry| entry != UNBOUND)
            .map(|entry| self.serial_of(entry))
            .min()
            .unwrap_or(u64::MAX);
        match self.heap.field(region, 0) {
            UNBOUND => inline,
            overflow => {
                let overflow = self.heap.payload::<RegionValue>(overflow).expect("region");
                overflow.oldest.map_or(inline, |oldest| oldest.min(inline))
            }
        }
    }

    /// #932: a consumed Future with no ownership region left (a driver's outcome taken, nothing kept): a region
    /// closing it would release nothing.
    fn spent_future(&self, value: Word) -> bool {
        value != UNBOUND
            && value & 1 == 0
            && heap::kind(self.heap.header_of(value)) == heap::FRAME
            && crate::tasks::get(value, crate::tasks::STATE) == crate::tasks::CONSUMED
            && self.held(value, crate::tasks::Held::Owned) == UNBOUND
            && self.held(value, crate::tasks::Held::Inputs) == UNBOUND
    }

    pub(crate) fn region_add(&mut self, region: Word, value: Word, own: bool) {
        okkama_devtrace::count!("cleanup-count", "region_add");
        let _cost = okkama_devtrace::span!("cleanup-time", "region_add");
        if self.resources.pending_pins.is_some() {
            self.claim_pins(region, value);
        }
        if !self.may_reach_free(value) {
            return;
        }
        if self.spent_future(value) {
            okkama_devtrace::count!("runtime", "region add skips a spent Future");
            return;
        }
        // The common add, a cursor or a constructor's result, is one free
        // identity whose fields reach no other: no walk.
        if let Some(object) = self.lone_free(value) {
            if own || self.rehomed(object) || self.pinned_by_another(object, region) {
                self.set_owner(object, Owner::Region(region));
                self.dev_owned(object, region);
            }
            self.region_push(region, object);
            return;
        }
        // A Future whose retained inputs reach no free identity: the walk would find at most the Future.
        if let Some(found) = self.lone_frame(value) {
            if let Some(frame) = found {
                // #1353: a Future another holder pins (a child awaits it) is no fresh temporary either.
                if own || self.rehomed(frame) || self.pinned_by_another(frame, region) {
                    self.set_owner(frame, Owner::Region(region));
                    self.dev_owned(frame, region);
                }
                self.region_push(region, frame);
            }
            return;
        }
        // Tracking (not owning) skips what the region already holds; adopting
        // must still take ownership of tracked objects.
        let known = if own { None } else { Some(region) };
        okkama_devtrace::count!("runtime", "walk from: region add");
        let mut info = packets::WalkInfo::default();
        let found = self.walk(&[value], None, known, Some(&mut info));
        // #1353 (fix A of the joint review): a free value another holder still reads through a pin is no fresh
        // temporary: the region that receives it owns it, with what it reaches, so no callee adopts it as a fresh
        // argument and destroys it under its reader. The pin then hands it over when the region closes.
        let adopted = own;
        let own = own
            || (!self.resources.pins.is_empty() && found.iter().any(|&object| self.pinned_by_another(object, region)));
        for object in found {
            if own || self.rehomed(object) {
                self.set_owner(object, Owner::Region(region));
                self.dev_owned(object, region);
            }
            self.region_push(region, object);
        }
        // #1250: a free packet met at its root is tracked or adopted whole (the walk takes only free ones here).
        for token in info.packets {
            if own {
                self.packet_owned(token, region);
            }
            self.list_packet(token, region);
        }
        // #529: an adopting walk (from no region) took every free identity the value reaches, so a reference
        // array reaches none now. A big one is summarized at once (the walk's own size rule), so the slices and
        // merges later made from it inherit the summary instead of being walked.
        // Only after an adopting walk: one #1353 made owning walked from this region and skipped what it held.
        let header = self.heap.header_of(value);
        if adopted
            && heap::kind(header) == heap::ARRAY
            && header & (heap::SUMMARY | heap::PACKED) == 0
            && Repr::from_bits((header >> 9) & 3) == Repr::Ref
            && self.heap.array_length(value) >= SUMMARY_STEPS
            // As the walk itself never summarizes over a Future (its state moves on), neither does this.
            && !self.heap.elements(value).iter().any(|&element| {
                element != UNBOUND && element & 1 == 0 && heap::kind(self.heap.header_of(element)) == heap::FRAME
            })
        {
            self.summarize(value);
        }
    }

    /// #1353: is `object` pinned by a holder other than `region` (a running child's lent pin, a channel's message
    /// pin)? A region's own pins (`claim_pins`) go when it closes and do not count.
    /// The header's test is inline in `region_add` (#1421: nearly every value it adds is not pinned at all).
    #[inline]
    fn pinned_by_another(&self, object: Word, region: Word) -> bool {
        self.heap.header_of(object) & heap::PINNED != 0 && self.pinned_by_another_holder(object, region)
    }

    /// `pinned_by_another` for a pinned `object`: its holders.
    #[inline(never)]
    fn pinned_by_another_holder(&self, object: Word, region: Word) -> bool {
        let another = self.resources.pins.get(&object).is_some_and(|holders| holders.iter().any(|&holder| holder != region));
        if another {
            okkama_devtrace::count!("runtime", "region add owns a free value another holder pins (#1353)");
        }
        another
    }

    pub(crate) fn region_transfer(&mut self, from: Word, to: Word, value: Word) {
        if self.region_len(from) == 0 {
            return;
        }
        okkama_devtrace::count!("runtime", "walk from: region transfer");
        let mut info = packets::WalkInfo::default();
        for object in self.walk(&[value], Some(from), None, Some(&mut info)) {
            if self.owner_of(object) == Some(Owner::Region(from)) {
                self.set_owner(object, Owner::Region(to));
                self.region_push(to, object);
                self.dev_owned(object, to);
            }
        }
        // #1250: a packet `from` owns moves whole.
        for token in info.packets {
            if self.resources.packets[&token].owner == Owner::Region(from) {
                self.packet_owned(token, to);
                self.list_packet(token, to);
            }
        }
    }

    /// Thrown payloads of a failure, its causes and secondaries.
    pub(crate) fn failure_payloads(&self, failure: Word) -> Vec<Word> {
        // A lone record (no cause, no secondary: a cancellation, most thrown values) needs no walk (#932).
        match self.failure(failure) {
            None => return Vec::new(),
            Some(record) if record.cause.is_none() && record.secondary.is_empty() => {
                return match record.kind {
                    FailureKind::Thrown(payload) => vec![payload],
                    _ => Vec::new(),
                };
            }
            Some(_) => {}
        }
        let mut roots = Vec::new();
        let mut pending = vec![failure];
        let mut seen = HashSet::default();
        while let Some(value) = pending.pop() {
            if !seen.insert(value) {
                continue;
            }
            let Some(record) = self.failure(value) else { continue };
            if let FailureKind::Thrown(payload) = record.kind {
                roots.push(payload);
            }
            pending.extend(record.cause);
            pending.extend(record.secondary.iter().copied());
        }
        roots
    }

    /// Link `other` to `fresh`: as a secondary, or at the end of its cause chain.
    pub fn failure_link(&mut self, fresh: Word, other: Word, secondary: bool) -> Word {
        if secondary {
            self.heap.payload_mut::<Failure>(fresh).expect("failure").secondary.push(other);
            return fresh;
        }
        // `throw caught` makes a temporary carrier around the caught payload.
        // Reuse the original carrier, including its origin and existing causes.
        let same_payload = match (self.failure(fresh), self.failure(other)) {
            (Some(new), Some(handled)) => match (&new.kind, &handled.kind) {
                (FailureKind::Thrown(a), FailureKind::Thrown(b))
                | (FailureKind::Native(a), FailureKind::Native(b)) => a == b,
                _ => false,
            },
            _ => false,
        };
        if same_payload {
            return other;
        }
        if !matches!(self.failure(fresh).map(|f| &f.kind), Some(FailureKind::Thrown(_))) || fresh == other {
            return fresh;
        }
        let mut cursor = fresh;
        let mut seen = HashSet::default();
        loop {
            if !seen.insert(cursor) {
                return fresh;
            }
            match self.failure(cursor).and_then(|f| f.cause) {
                Some(next) if next == other => return fresh,
                Some(next) => cursor = next,
                None => break,
            }
        }
        self.heap.payload_mut::<Failure>(cursor).expect("failure").cause = Some(other);
        fresh
    }

    /// Run the destroy of `object` (identity `serial`, already marked dead), with `primary` the failure so far:
    /// a destroy's failure becomes primary or is linked to it as secondary. One rule for region closes and static
    /// resources (#909 2b).
    fn destroy_one(&mut self, ctx: *mut Ctx, object: Word, serial: u64, mut primary: Option<Word>, awaits: bool) -> DestroyStep {
        okkama_devtrace::count!("cleanup-count", "destroy_one");
        let descriptor = heap::payload(self.heap.header_of(object)) as usize;
        let Some(destroy) = self.loaded.program.objects[descriptor].destroy else { return DestroyStep::Next(primary) };
        // #1308: an object whose construction never completed (`$pending` unbound) never existed: no destroy to run,
        // refuse or await (Bible 12). The lowered destroy returns at once too (#1307); this also covers an async destroy
        // released by a constructor's synchronous unwind, which is refused below before its body could run.
        if let Some(field) = self.resources.pending[descriptor]
            && self.heap.field(object, field as usize) == crate::word::unbound(Repr::Raw)
        {
            okkama_devtrace::count!("runtime", "destroy skipped: construction never completed");
            return DestroyStep::Next(primary);
        }
        if let Some(trace) = &mut self.resources.trace {
            use std::io::Write;
            // #1319: an async destroy a synchronous scope refuses (below) never runs: marked apart from a destroy.
            let refused = !awaits && self.loaded.program.functions[destroy.0 as usize].is_async;
            let mark = if refused { "destroy refused: " } else { "" };
            let _ = writeln!(trace, "{mark}{} {serial}", self.loaded.program.objects[descriptor].name);
        }
        if self.loaded.program.functions[destroy.0 as usize].is_async {
            if awaits {
                return DestroyStep::Async(primary);
            }
            if let Some(primary) = primary {
                self.roots.push((primary, Repr::Ref));
            }
            let failure = self.failure_new(FailureKind::Program(
                "an object with an async destroy was released in a synchronous scope".into(),
            ));
            if primary.is_some() {
                self.roots.pop();
            }
            return DestroyStep::Next(Some(match primary {
                Some(primary) => self.failure_link(primary, failure, true),
                None => failure,
            }));
        }
        if let Some(primary) = primary {
            self.roots.push((primary, Repr::Ref));
        }
        // A destroy body takes its receiver.
        let invoked = self.invoke(ctx, destroy.0 as usize, &[object]);
        if primary.is_some() {
            self.roots.pop();
        }
        if let Err(error) = invoked {
            crate::runtime::fatal(unsafe { &mut *ctx }, self, error.0);
            return DestroyStep::Stop(primary);
        }
        let ctx = unsafe { &mut *ctx };
        if ctx.status == FAILED {
            ctx.status = OK;
            let failure = ctx.failure;
            primary = Some(match primary {
                Some(primary) => self.failure_link(primary, failure, true),
                None => failure,
            });
        } else if ctx.status != OK {
            return DestroyStep::Stop(primary);
        }
        DestroyStep::Next(primary)
    }

    /// Has `object`'s owner closed it (its identity is dead)?
    pub(crate) fn owner_is_dead(&self, object: Word) -> bool {
        self.resources.enabled && self.owner_of(object) == Some(Owner::Dead)
    }

    /// Devtrace: a Future detached to the root, counted in all and by its function (#1271: what outlives its owner
    /// stays until shutdown).
    fn dev_detached(&self, future: Word) {
        okkama_devtrace::count!("runtime", "future detached to the root");
        okkama_devtrace::count!("runtime", format!(
            "future detached to the root: {}",
            self.loaded.program.functions[self.function_of(future)].symbol
        ));
    }

    /// #817: the root region, made on first use.
    fn root_region(&mut self) -> Word {
        if let Some(root) = self.resources.root {
            return root;
        }
        let root = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        self.resources.root = Some(root);
        root
    }

    /// #817: a Future that outlives its owner (still running) or starts after its group's owner closed: the root
    /// owns it until shutdown.
    pub(crate) fn detach_to_root(&mut self, future: Word) {
        self.dev_detached(future);
        let root = self.root_region();
        self.set_owner(future, Owner::Region(root));
        self.region_push(root, future);
    }

    /// #817: close a Future that nobody can await any more now: its outcome and what it keeps are destroyed.
    pub(crate) fn close_future(&mut self, ctx: *mut Ctx, future: Word) -> Option<Word> {
        let region = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        self.set_owner(future, Owner::Region(region));
        self.region_push(region, future);
        self.region_close(ctx, region, &[], None)
    }

    /// Devtrace: the name of a value's type for a counter by type: an object's, a frame's function, or its kind.
    fn dev_type_name(&self, value: Word) -> String {
        let header = self.heap.header_of(value);
        match heap::kind(header) {
            heap::FRAME => self.loaded.program.functions[self.function_of(value)].symbol.clone(),
            heap::OBJECT => self.loaded.program.objects[heap::payload(header) as usize].name.clone(),
            _ => "another value".to_string(),
        }
    }

    /// Devtrace (#1309, #1311): every identity of the side table a region still owns when the program ends, by the
    /// name recorded at its registration. With `identity reclaimed while owned` (`Resources::forget`) it counts the
    /// identities whose region never closed (an ownership cycle): their sum does not depend on the collector.
    pub(crate) fn dev_left_owned_at_shutdown(&self) {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        if !GATE.on() {
            return;
        }
        for (object, identity) in &self.resources.identities {
            if matches!(identity.owner, Owner::Region(_)) {
                okkama_devtrace::count("runtime", &format!(
                    "identity left owned at shutdown: {}",
                    self.resources.dev_names.get(object).map_or("unnamed", String::as_str)
                ), 1);
            }
        }
    }

    /// Devtrace (#1309, #1311): the name of a side-table identity, recorded when it is registered (when the collector
    /// reclaims it, the object is gone).
    fn dev_name_identity(&mut self, object: Word) {
        static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
        if GATE.on() {
            let name = self.dev_type_name(object);
            self.resources.dev_names.insert(object, name);
        }
    }

    /// #817: the root closer, after shutdown has drained the spawned tasks: the outcomes of detached Futures.
    /// `primary`: the failure the run ends with, if any (#1315: the root closes on that path too, and a destroy's
    /// failure is attached to it as a secondary, as on every close).
    #[cfg(test)]
    pub(crate) fn close_root(&mut self, ctx: *mut Ctx, primary: Option<Word>) -> Option<Word> {
        let mut end = self.end_new();
        self.close_root_awaiting(ctx, primary, &mut end).0
    }

    /// `close_root`, and whether it awaited an async destroy. #1367 (owner, 2026-12-06): the program's end awaits an
    /// async destroy of what the root keeps, as a settling scope does (`await_root_destroy`), on a failing exit too;
    /// the close resumes after it, as a settling scope's does. The root is closing only while the close itself runs:
    /// a Future an async destroy leaves running detaches to a new root, which the end closes next. `end`: what the
    /// end gave up and when it began (`tasks::End`); the frames it gave up are never resumed (`of_the_end`).
    pub(crate) fn close_root_awaiting(&mut self, ctx: *mut Ctx, mut primary: Option<Word>, end: &mut crate::tasks::End)
        -> (Option<Word>, bool) {
        self.prune_root();
        let Some(root) = self.resources.root.take() else { return (primary, false) };
        okkama_devtrace::count!("runtime", "root entries at shutdown", self.region_len(root));
        {
            // #1309: what the root keeps, by type.
            static GATE: okkama_devtrace::Gate = okkama_devtrace::Gate::new("runtime");
            if GATE.on() {
                for index in 0..self.region_len(root) {
                    let entry = self.region_get(root, index);
                    okkama_devtrace::count("runtime", &format!("root entry at shutdown: {}", self.dev_type_name(entry)), 1);
                }
            }
        }
        // #1291: the byte arrays what the root keeps reaches (a request body a detached Future names).
        okkama_devtrace::count!("runtime", "root reaches bytes at shutdown", {
            let entries: Vec<Word> = (0..self.region_len(root)).map(|index| self.region_get(root, index)).collect();
            self.heap.reached_bytes(&entries)
        });
        self.roots.push((root, Repr::Ref));
        let mut awaited = false;
        loop {
            // What the root's synchronous close spawns (a plain destroy's `spawn` or `group.start`) is not the end's to
            // resume, and, before the first destroy the end awaits, neither is a task still listed from before.
            let mark = self.spawned.len();
            self.resources.root_closing = true;
            let closed = self.region_close_until(ctx, root, &[], primary, true);
            self.resources.root_closing = false;
            match closed {
                Closed::Done(done) => {
                    if end.awaited {
                        self.abandon_spawned(mark);
                    }
                    primary = done;
                    break;
                }
                Closed::Async(object, so_far) => {
                    self.abandon_spawned(if end.awaited { mark } else { 0 });
                    end.awaited = true;
                    awaited = true;
                    match self.await_root_destroy(ctx, object, so_far, end) {
                        Ok(next) => primary = next,
                        Err(next) => {
                            primary = next;
                            break;
                        }
                    }
                }
            }
        }
        self.roots.pop();
        (primary, awaited)
    }

    /// #909 2b: pin a static resource; from now on only its scope's `resource.leave`/`resource.unwind` end it.
    pub(crate) fn resource_pin(&mut self, object: Word) {
        if self.owner_of(object) == Some(Owner::Free) {
            self.set_owner(object, Owner::Static);
        }
    }

    /// #909 2b: a static resource's scope ends (`primary`: the failure on the failure path). Destroys it once and
    /// returns the failure to continue with.
    pub(crate) fn resource_close(&mut self, ctx: *mut Ctx, object: Word, primary: Option<Word>) -> Option<Word> {
        if self.owner_of(object) != Some(Owner::Static) {
            return primary;
        }
        if self.hand_to_pin_holder(object, None, None).is_some() {
            return primary;
        }
        self.set_owner(object, Owner::Dead);
        let serial = self.serial_of(object);
        Self::dev_destroyed_static();
        self.roots.push((object, Repr::Ref));
        let primary = match self.destroy_one(ctx, object, serial, primary, false) {
            DestroyStep::Next(primary) | DestroyStep::Stop(primary) | DestroyStep::Async(primary) => primary,
        };
        self.roots.pop();
        primary
    }

    /// #329: a static resource with an async destroy reaches its scope's exit in an async body. Like
    /// [`Self::resource_close`] it closes the identity once (a pin holder may take it instead); `Some` is the
    /// async destroy still to be awaited, with the failure so far, `None` that nothing is left to await.
    pub(crate) fn resource_settle_start(&mut self, ctx: *mut Ctx, object: Word, primary: Option<Word>)
        -> Result<(usize, Option<Word>), Option<Word>> {
        if self.owner_of(object) != Some(Owner::Static) || self.hand_to_pin_holder(object, None, None).is_some() {
            return Err(primary);
        }
        self.set_owner(object, Owner::Dead);
        Self::dev_destroyed_static();
        let descriptor = heap::payload(self.heap.header_of(object)) as usize;
        match self.loaded.program.objects[descriptor].destroy {
            // The async destroy to await, as `destroy_one` would hand it to a settling close (no allocation).
            Some(destroy) if self.loaded.program.functions[destroy.0 as usize].is_async && self.resources.trace.is_none() => {
                Ok((destroy.0 as usize, primary))
            }
            _ => {
                let serial = self.serial_of(object);
                self.roots.push((object, Repr::Ref));
                let step = self.destroy_one(ctx, object, serial, primary, true);
                self.roots.pop();
                match step {
                    DestroyStep::Async(primary) => {
                        let destroy = self.loaded.program.objects[descriptor].destroy.expect("an async destroy");
                        Ok((destroy.0 as usize, primary))
                    }
                    DestroyStep::Next(primary) | DestroyStep::Stop(primary) => Err(primary),
                }
            }
        }
    }

    /// Close `region`, keeping `keep` (and its graph) alive, running destroys.
    /// Returns the primary failure (the given one, a destroy's, or none).
    pub(crate) fn region_close(&mut self, ctx: *mut Ctx, region: Word, keep: &[Word], primary: Option<Word>) -> Option<Word> {
        match self.region_close_until(ctx, region, keep, primary, false) {
            Closed::Done(primary) => primary,
            Closed::Async(..) => unreachable!("a synchronous close awaits nothing"),
        }
    }

    /// The pending async destroy of a settling region and the failure so far.
    pub(crate) fn region_settling(&self, region: Word) -> (Option<Word>, Option<Word>) {
        match self.heap.field(region, 0) {
            UNBOUND => (None, None),
            overflow => {
                let value = self.heap.payload::<RegionValue>(overflow).expect("region");
                (value.settling, value.settled)
            }
        }
    }

    pub(crate) fn set_region_settling(&mut self, region: Word, settling: Option<Word>, settled: Option<Word>) {
        if self.heap.field(region, 0) == UNBOUND {
            if settling.is_none() && settled.is_none() {
                return;
            }
            let overflow = self.heap.allocate_payload(Box::new(RegionValue::default()));
            self.heap.set_field(region, 0, overflow);
        }
        let overflow = self.heap.field(region, 0);
        let value = self.heap.payload_mut::<RegionValue>(overflow).expect("region");
        value.settling = settling;
        value.settled = settled;
    }

    /// #1356, #1360: the early pass of `region_close_until` for a close that has `groups`: each of its `futures` that
    /// can still run and borrows a group of the close that is not discarding leaves now (`lend_runnable`). Out of line
    /// (#1421): the close's loop is what every close runs, and most closes have no group.
    #[inline(never)]
    fn lend_group_borrowers(&mut self, region: Word, groups: &[Word], futures: &[Word], closing: lent::Closing) {
        let borrowed: Vec<Word> = groups.iter().copied()
            .filter(|group| !matches!(self.states.get(group), Some(crate::primitives::State::Group(g)) if g.discarding))
            .collect();
        if borrowed.is_empty() {
            return;
        }
        for &child in futures {
            if closing.kept.contains(&child)
                || !matches!(crate::tasks::get(child, crate::tasks::STATE), crate::tasks::COLD | crate::tasks::RUNNING)
                || self.held_by_discarding_group(child)
            {
                continue;
            }
            okkama_devtrace::count!("runtime", "walk from: a runnable Future of a close with groups (#1356)");
            if self.resource_graph(&[child], Some(region)).iter().any(|object| borrowed.contains(object)) {
                okkama_devtrace::count!("runtime", "a runnable Future takes a group it borrows with it (#1356, #1360)");
                self.lend_runnable(child, region, closing);
            }
        }
    }

    /// #1311: `child`, lent to the group packet `owned` that is closing, is `region`'s now, and its pins must not hand
    /// anything to that packet (nothing would close it again). Until the close's loop reaches the child, its keeper
    /// is where the loop will send it: another group that lists it, the root if it still runs (§20.9: what it
    /// borrows goes with it), else `region`, which closes it (a pin handing to the closing region is dropped).
    /// Out of line (#1421), as `lend_group_borrowers`.
    #[inline(never)]
    fn rekeep_lent_child(&mut self, child: Word, owned: Word, region: Word) {
        if let Some(&holder) = self.resources.lent_holders.get(&child)
            && self.resources.lent_keepers.get(&holder).is_some_and(|lent| lent.keeper == owned)
        {
            let next = match self.resources.identities.get(&child).and_then(|identity| identity.groups.first()) {
                Some(&packet) => packet,
                None if !self.resources.root_closing
                    && heap::kind(self.heap.header_of(child)) == heap::FRAME
                    && crate::tasks::get(child, crate::tasks::STATE) == crate::tasks::RUNNING => self.root_region(),
                None => region,
            };
            if let Some(lent) = self.resources.lent_keepers.get_mut(&holder) {
                lent.keeper = next;
            }
        }
    }

    /// Destroy the region's identities from the last; with `awaits`, stop at
    /// one whose destroy is async (#154), otherwise that one is a failure.
    pub(crate) fn region_close_until(
        &mut self,
        ctx: *mut Ctx,
        region: Word,
        keep: &[Word],
        mut primary: Option<Word>,
        awaits: bool,
    ) -> Closed {
        okkama_devtrace::count!("cleanup-count", "region_close_until");
        let _cost = okkama_devtrace::span!("cleanup-time", "region_close_until");
        // #915: a closing region drops its pins, except those a kept value carries on. #1364: a channel only they kept
        // readable closes into this region.
        if !self.resources.pinned_by.is_empty() {
            let unpinned = self.release_pins_keeping(region, keep);
            if !unpinned.is_empty() {
                self.close_unpinned_into(region, &unpinned);
            }
        }
        let length = self.region_len(region);
        if length == 0 {
            return Closed::Done(primary);
        }
        // The common close keeps all it holds: a constructor, or an action
        // returning what it made. Nothing dies, so nothing is walked.
        if length <= REGION_SLOTS && (0..length).all(|index| keep.contains(&self.region_get(region, index))) {
            for index in 0..length {
                let object = self.region_get(region, index);
                if self.owner_of(object) == Some(Owner::Region(region)) {
                    self.set_owner(object, Owner::Free);
                    let serial = self.serial_of(object);
                    self.freed(serial);
                }
            }
            self.region_clear(region);
            return Closed::Done(primary);
        }
        // #329: one ordinary async-destroy object, no possible kept graph and no private
        // runtime state. No group/Future draining, graph walk or sorting can do work here.
        // Keep the entry until the next close: it roots the receiver across a suspended destroy.
        if awaits && length == 1 && keep.iter().all(|&value| value == UNBOUND || value & 1 != 0) {
            let object = self.region_get(region, 0);
            let header = self.heap.header_of(object);
            if heap::kind(header) == heap::OBJECT
                && !self.states.contains_key(&object)
                && self.loaded.program.objects[heap::payload(header) as usize].destroy
                    .is_some_and(|destroy| self.loaded.program.functions[destroy.0 as usize].is_async)
            {
                okkama_devtrace::count!("cleanup-count", "single async close");
                if let Some(CloseAction::Destroy(object, serial)) = self.region_action(region, object, &[], &HashSet::default()) {
                    self.dev_destroyed(object, region);
                    // An async destroy only selects the body here; rt_region_settle runs it,
                    // roots it, shields cancellation and links failures exactly as on the general path.
                    return match self.destroy_one(ctx, object, serial, primary, true) {
                        DestroyStep::Async(primary) => Closed::Async(object, primary),
                        // #1308: an object whose construction never completed has nothing to await.
                        DestroyStep::Next(primary) | DestroyStep::Stop(primary) => {
                            self.region_clear(region);
                            Closed::Done(primary)
                        }
                    };
                }
                self.region_clear(region);
                return Closed::Done(primary);
            }
        }
        // #1250: a normal exit keeps a packet whole and may form one; an unwind treats a packet as not kept.
        let whole = self.resources.packets_on && primary.is_none();
        // Only a close that keeps one value forms a packet: only it measures (stops in a reused vector).
        let mut info = packets::WalkInfo::default();
        if let [_] = keep {
            info = packets::WalkInfo::measuring(std::mem::take(&mut self.resources.stops));
        }
        let mut kept: HashSet<Word> =
            if keep.is_empty() { HashSet::default() } else {
                okkama_devtrace::count!("runtime", "walk from: region close keep");
                let mut found = self.walk(keep, Some(region), None, whole.then_some(&mut info));
                // #1357: a kept finished Future takes what its result borrows of this region (`finished_keep`; the
                // Futures a measuring walk passed, else those it found). The keep walk is then repeated: values may
                // have changed owner, and a kept packet may have dissolved.
                if self.finished_keep(region, keep, if whole && info.measure { &info.frames } else { &found }) {
                    info = if info.measure {
                        packets::WalkInfo::measuring(std::mem::take(&mut info.stops))
                    } else {
                        packets::WalkInfo::default()
                    };
                    found = self.walk(keep, Some(region), None, whole.then_some(&mut info));
                }
                found.into_iter().chain(info.packets.iter().copied()).collect()
            };
        // Groups add ownership edges, including to bound Futures. Drain
        // dying groups first, withdrawing their edges before deciding which
        // Futures die. The surviving group packets retain a Future when its
        // lexical owner ends; the final owner releases its cache exactly once.
        let (mut groups, mut futures) = std::mem::take(&mut self.resources.close_lists);
        groups.clear();
        futures.clear();
        // #1362: a channel's capabilities after the Futures (`queue_private`).
        let mut capabilities: Vec<Word> = Vec::new();
        for index in 0..self.region_len(region) {
            self.queue_private(self.region_get(region, index), &mut groups, &mut futures, &mut capabilities);
        }
        // Nothing queued changes nothing: the keep walk above stands (#1250 skips its repeat then).
        let drained = !groups.is_empty() || !futures.is_empty() || !capabilities.is_empty();
        // #1356, #1360 (owner, 2026-12-10): a Future of this region that can still run and borrows a group of this close
        // leaves before any group closes, as the loop would send it (its first group, or the root), with what it reaches
        // of this region: the group goes with it, in every declaration order, also when it was started directly in the
        // block or spawned. At the end of the program the end awaits such a group's async destroy (#1367). A discarding
        // group is not such (a member it lets go keeps its path, #1291, #1309), nor is a member a discarding group holds.
        // Only a close with groups has such a Future (`lend_group_borrowers`, out of line: #1421).
        if !groups.is_empty() {
            self.lend_group_borrowers(region, &groups, &futures, lent::Closing { keep, kept: &kept });
        }
        let mut arrived: Vec<Word> = Vec::new();
        loop {
            // The groups first, then the Futures, then the channels' capabilities (#1362: a child that outlives this
            // close takes a bound capability it borrows with it before the capability closes here). #1356: the Futures
            // that came out of a drained region and can still run leave at once, before the next group closes, with
            // what they reach of this region (a sibling group, a Future a packet kept for them).
            // (No drain is set up when nothing arrived, the common turn of the loop: #1421.)
            if !arrived.is_empty() {
                for child in arrived.drain(..) {
                    if !kept.contains(&child) && self.owner_of(child) == Some(Owner::Region(region)) {
                        self.lend_runnable(child, region, lent::Closing { keep, kept: &kept });
                    }
                }
            }
            let object = match groups.pop() {
                Some(group) => group,
                None => match futures.pop().or_else(|| capabilities.pop()) {
                    Some(object) => object,
                    None => break,
                },
            };
            if kept.contains(&object) || !self.owner_of(object)
                .is_some_and(|owner| owner == Owner::Free || owner == Owner::Region(region))
            {
                continue;
            }
            // Only language objects carry a runtime state; a Future never does (#932).
            let frame = heap::kind(self.heap.header_of(object)) == heap::FRAME;
            let group = !frame && matches!(self.states.get(&object), Some(crate::primitives::State::Group(_)));
            // A Future that can still run outlives this close: its group keeps it, or the root (`lend_runnable`).
            if frame && self.lend_runnable(object, region, lent::Closing { keep, kept: &kept }) {
                continue;
            }
            if !group
                && let Some(&home) = self.resources.identities.get(&object).and_then(|identity| identity.groups.first())
            {
                let closing = lent::Closing { keep, kept: &kept };
                // #1291: a finished child its discarding groups let go is closed here, with its scope, as any Future.
                if !(frame && self.let_go_at_close(object)) {
                    okkama_devtrace::count!("runtime", "walk from: region close child");
                    let found = self.resource_graph(&[object], Some(region));
                    // #1311: a finished child whose walk finds the keeper's owner among what this close keeps is
                    // lent as a running one is (G1, G2): what is kept stays with the close, pinned by the child.
                    if !kept.is_empty()
                        && found.iter().any(|&child| self.kept_by_close(child, &kept) && self.owns_region(child, home))
                    {
                        self.lend_survivor(object, region, home, true, Some(closing));
                        continue;
                    }
                    for &child in &found {
                        self.set_owner(child, Owner::Region(home));
                        self.region_push(home, child);
                        self.dev_owned(child, home);
                    }
                    // #1346: what its kept result borrows of other owners stays until the child closes.
                    if frame {
                        self.pin_result_borrows(object, home);
                    }
                    // #1354: so does what the result of a Future taken with it borrows, now or once it finishes.
                    for child in found {
                        if child != object && heap::kind(self.heap.header_of(child)) == heap::FRAME {
                            self.taken_by_keeper(child, home);
                        }
                    }
                    continue;
                }
            }
            // #1347: packets of channels whose unread messages hold only each other's capabilities, closing here too.
            let mut others = Vec::new();
            // #915: a pinned Future or capability goes to its pin's holder instead.
            let regions = match self.hand_to_pin_holder(object, Some(region), Some(lent::Closing { keep, kept: &kept })) {
                // #1312: a capability that went into its own channel's packet, with no capability left outside
                // it: the packet closes here, into this region, with the capability (queued again from it).
                Some(holder) => match if frame { None } else { self.packet_held_only_by_itself(object, holder, &mut others) } {
                    Some(packet) => [Some(packet), None],
                    None if !others.is_empty() => [None, None],
                    None => continue,
                },
                None => {
                    // #1367: a Future the root closer closes while it runs (no other close does: they detach it) is
                    // given up: the end never resumes it after its inputs were destroyed.
                    if frame && self.resources.root_closing
                        && crate::tasks::get(object, crate::tasks::STATE) == crate::tasks::RUNNING
                    {
                        self.abandon(object);
                    }
                    self.set_owner(object, Owner::Dead);
                    if frame && !self.resources.lent_holders.is_empty() && !self.defer_result_pins(object, region) {
                        // #1364: a channel only this child's pins kept readable closes here, with the rest.
                        let unpinned = self.release_lent(object);
                        if !unpinned.is_empty() {
                            self.unpinned_capabilities(&unpinned, &mut others);
                        }
                    }
                    // A channel's last capability closes its unread messages with it (#587).
                    match if frame { None } else { self.channel_released(object, &mut others) } {
                        Some(packet) => [Some(packet), None],
                        None => self.private_regions(object),
                    }
                }
            };
            // #1309: a discarding group closing after its own `cancel()` marks the members still unwinding.
            let lingering = group && matches!(self.states.get(&object),
                Some(crate::primitives::State::Group(g)) if g.discarding && g.cancelled);
            // #1364: a packet that a pin dropped here leaves held by nothing comes after them, into `others`.
            let mut regions = regions.into_iter().flatten();
            let mut next = 0;
            loop {
                let owned = match regions.next() {
                    Some(owned) => owned,
                    None => match others.get(next) {
                        Some(&owned) => {
                            next += 1;
                            owned
                        }
                        None => break,
                    },
                };
                let unpinned = self.release_pins(owned);
                if !unpinned.is_empty() {
                    self.unpinned_capabilities(&unpinned, &mut others);
                }
                // Rehomed identities are no packet members (P1): its packets dissolve into it first.
                self.expand_packets(owned);
                for index in 0..self.region_len(owned) {
                    let child = self.region_get(owned, index);
                    if group && let Some(identity) = self.resources.identities.get_mut(&child) {
                        identity.groups.retain(|&packet| packet != owned);
                    }
                    if lingering {
                        self.mark_lingering(child);
                    }
                    let moved = self.owner_of(child) == Some(Owner::Region(owned));
                    if moved {
                        self.set_owner(child, Owner::Region(region));
                        self.set_rehomed(child);
                        self.region_push(region, child);
                        self.dev_owned(child, region);
                        self.queue_private(child, &mut groups, &mut futures, &mut capabilities);
                        if heap::kind(self.heap.header_of(child)) == heap::FRAME {
                            arrived.push(child);
                        }
                    }
                    // #1311: a child lent to this group's packet that is this region's now (moved here, or taken from
                    // another group's packet earlier in this loop and still listed here) gets its next keeper
                    // (`rekeep_lent_child`).
                    if group && !self.resources.lent_holders.is_empty()
                        && (moved || self.owner_of(child) == Some(Owner::Region(region)))
                    {
                        self.rekeep_lent_child(child, owned, region);
                    }
                }
                self.region_clear(owned);
                if !keep.is_empty() {
                    kept.extend(self.resource_graph(keep, Some(region)));
                }
            }
        }
        self.resources.close_lists = (groups, futures);
        if !keep.is_empty() && drained {
            kept.extend(self.resource_graph(keep, Some(region)));
        }
        if !self.resources.packets.is_empty() {
            self.settle_packets(region, &kept);
        }
        self.region_sort(region);
        // The region and the primary failure stay alive while destroys run.
        self.roots.push((region, Repr::Ref));
        // Only a region that lists a packet can receive a dissolve's members while its destroys run: none is listed
        // when there are no packets now.
        let watched = !self.resources.packets.is_empty();
        if watched {
            self.resources.closing.push(region);
        }
        let mut stopped = false;
        let mut released = std::mem::take(&mut self.resources.released);
        released.clear();
        let mut protected = false;
        let mut index = self.region_len(region);
        loop {
            let action = match self.region_next_action(region, &mut index, keep, &kept) {
                Some(action) => action,
                None if !watched => break,
                None => match self.take_late(region) {
                    // Members a dissolve pushed here while destroys ran (#1250).
                    Some(member) => match self.region_action(region, member, keep, &kept) {
                        Some(action) => action,
                        None => continue,
                    },
                    None => break,
                },
            };
            let (object, serial) = match action {
                CloseAction::Kept(object) => {
                    released.push(object);
                    continue;
                }
                CloseAction::Destroy(object, serial) => (object, serial),
            };
            // #1253: before the first destroy, what the close keeps and only tracks becomes its own too.
            if !protected {
                protected = true;
                self.protect_kept(region, &kept, &mut released);
            }
            self.dev_destroyed(object, region);
            match self.destroy_one(ctx, object, serial, primary, awaits) {
                DestroyStep::Next(next) => primary = next,
                DestroyStep::Async(next) => {
                    if watched {
                        self.end_closing(region);
                    }
                    self.roots.pop();
                    if info.measure {
                        self.resources.stops = info.stops;
                    }
                    self.resources.released = released;
                    return Closed::Async(object, next);
                }
                DestroyStep::Stop(next) => {
                    primary = next;
                    stopped = true;
                    break;
                }
            }
        }
        if watched {
            self.end_closing(region);
        }
        // #1253: what the close keeps goes free only now, after every destroy ran.
        self.release_kept(region, &released);
        self.resources.released = released;
        self.roots.pop();
        // #1346: every destroy here has ended, a result's too: what the results borrowed is no longer kept for them.
        if !self.result_pins.is_empty() {
            self.release_result_pins(region);
        }
        self.region_clear(region);
        if let [root] = keep
            && whole
            && info.plain
            && !drained
            && !stopped
            && primary.is_none()
            && (!info.packets.is_empty() || kept.len() >= self.resources.packet_min)
        {
            self.form_packet(*root, &kept, &info.stops, &info.skipped);
        }
        if info.measure {
            info.stops.clear();
            self.resources.stops = info.stops;
        }
        Closed::Done(primary)
    }

    /// #1250: before a close sorts `region`, a packet it lists and does not keep, free or its own, dissolves into
    /// it, so it destroys the members it tracked one by one, as without packets. A kept packet stays whole: what a
    /// close keeps goes free only after its destroys (#1253), so no member's place among them matters.
    fn settle_packets(&mut self, region: Word, kept: &HashSet<Word>) {
        let entries = |runtime: &Self| -> Vec<Word> {
            (0..runtime.region_len(region)).map(|index| runtime.region_get(region, index)).collect()
        };
        let ours = |runtime: &Self, token: Word| {
            runtime.packet(token).is_some_and(|packet| packet.owner == Owner::Free || packet.owner == Owner::Region(region))
        };
        for token in entries(self) {
            if ours(self, token) && !kept.contains(&token) {
                self.dissolve(token);
            }
        }
    }

    /// #1253: a close that is about to run a destroy owns what it keeps and only tracks (free identities and free
    /// packets), as entries of its own, so no destroy's callee can adopt and destroy a value being returned (a
    /// suspended async close finds them again when it resumes); `release_kept` sets them free after the loop.
    fn protect_kept(&mut self, region: Word, kept: &HashSet<Word>, released: &mut Vec<Word>) {
        let kept: Vec<Word> = kept.iter().copied().collect();
        for entry in kept {
            if self.live_token(entry) {
                if self.resources.packets[&entry].owner == Owner::Free {
                    self.packet_owned(entry, region);
                    self.list_packet(entry, region);
                    released.push(entry);
                }
            } else if self.raw_owner(entry) == Some(Owner::Free) {
                self.write_owner(entry, Owner::Region(region));
                self.region_push(region, entry);
                released.push(entry);
            }
        }
    }

    /// #1253: the kept entries `region` owned (identities and packets' tokens) go free once its destroys have run.
    fn release_kept(&mut self, region: Word, released: &[Word]) {
        for &object in released {
            if let Some(packet) = self.resources.packets.get_mut(&object) {
                if packet.owner == Owner::Region(region) {
                    packet.owner = Owner::Free;
                    let serial = packet.lo;
                    self.freed(serial);
                }
            } else if self.owner_of(object) == Some(Owner::Region(region)) {
                self.set_owner(object, Owner::Free);
                let serial = self.serial_of(object);
                self.freed(serial);
            }
        }
    }

    /// A member a dissolve pushed into closing `region` (#1250).
    fn take_late(&mut self, region: Word) -> Option<Word> {
        let at = self.resources.late.iter().rposition(|&(late, _)| late == region)?;
        Some(self.resources.late.swap_remove(at).1)
    }

    /// `region`'s destroy loop ends: what was late for it is in it.
    fn end_closing(&mut self, region: Word) {
        if let Some(at) = self.resources.closing.iter().rposition(|&closing| closing == region) {
            self.resources.closing.remove(at);
        }
        if !self.resources.late.is_empty() {
            self.resources.late.retain(|&(late, _)| late != region);
        }
        if self.resources.closing.is_empty() {
            self.resources.dissolved.clear();
        }
    }

    /// #1250 M1: was `object` a member of a packet `kept` holds whole, dissolved while the close ran?
    fn kept_by_dissolved(&self, object: Word, kept: &HashSet<Word>) -> bool {
        !self.resources.dissolved.is_empty() && self.resources.dissolved.get(&object).is_some_and(|token| kept.contains(token))
    }

    /// Text of a failure that reached the top, running `Error.text` for
    /// thrown values, formatted as the previous engine's report.
    pub fn describe(&mut self, ctx: *mut Ctx, root: Word) -> String {
        self.roots.push((root, Repr::Ref));
        let mut order = Vec::new();
        let mut pending = vec![root];
        let mut seen = HashSet::default();
        while let Some(next) = pending.pop() {
            if !seen.insert(next) {
                continue;
            }
            let Some(record) = self.failure(next) else { continue };
            pending.extend(record.cause);
            pending.extend(record.secondary.iter().rev().copied());
            order.push(next);
        }
        let mut messages: HashMap<Word, String> = HashMap::default();
        for &failure in &order {
            if let Some(FailureKind::Thrown(object)) = self.failure(failure).map(|f| &f.kind) {
                let object = *object;
                // Error.text takes its receiver and returns a string; one the JIT cannot compile leaves the
                // default message.
                if let Some(function) = self.error_text_method(object)
                    && let Ok(text) = self.invoke(ctx, function, &[object]) {
                        let ctx = unsafe { &mut *ctx };
                        match ctx.status {
                            OK => {
                                messages.insert(failure, self.heap.text(text).to_owned());
                            }
                            // A failure inside `text` leaves the default message.
                            crate::runtime::FAILED => ctx.status = OK,
                            // A budget or an engine failure inside `text` is the
                            // run's outcome, not an "Uncaught" report (#1009).
                            crate::runtime::EXHAUSTED => {
                                self.roots.pop();
                                return self.exhausted_report().0;
                            }
                            _ => {
                                self.roots.pop();
                                return self.fatal.clone().unwrap_or_else(|| "engine failure".into());
                            }
                        }
                    }
            }
        }
        self.roots.pop();
        let mut uncaught = self.uncaught_of(root, &messages);
        let report = self.report(root, &messages, &mut uncaught);
        self.uncaught = uncaught;
        report
    }

    /// Category, error type and message of a reported failure; the message as the plain report shows it (#1470).
    fn uncaught_of(&self, root: Word, messages: &HashMap<Word, String>) -> Option<crate::Uncaught> {
        use okkama_runtime_core::failure::report_text;
        let record = self.failure(root)?;
        let (category, error_type, message) = match &record.kind {
            FailureKind::Cancelled => ("runtime", None, "Operation was cancelled".to_owned()),
            FailureKind::Native(object) => {
                ("runtime", Some("NativeFailure".to_owned()), report_text(self.heap.text(self.heap.field(*object, 3))).into_owned())
            }
            FailureKind::Program(message) => ("runtime", None, report_text(message).into_owned()),
            FailureKind::Panic(message) => ("panic", None, report_text(message).into_owned()),
            FailureKind::Thrown(object) => {
                let header = self.heap.header_of(*object);
                let name = if heap::kind(header) == heap::OBJECT {
                    self.reported_error_name(*object)
                } else {
                    "value".into()
                };
                ("uncaught-error", Some(name), messages.get(&root).map(|text| report_text(text).into_owned()).unwrap_or_default())
            }
        };
        Some(crate::Uncaught {
            category,
            error_type,
            message,
            trace: record.sites(),
            trace_omitted: record.trace_omitted,
            trace_offset: 0,
            cause_traces: Vec::new(),
        })
    }

    fn error_text_method(&self, object: Word) -> Option<usize> {
        let program = &self.loaded.program;
        let header = self.heap.header_of(object);
        if heap::kind(header) != heap::OBJECT {
            return None;
        }
        let (role, declaration) = program.roles.iter().enumerate().find(|(_, r)| r.is_error())?;
        let witness = program.objects[heap::payload(header) as usize].does.iter().find(|w| w.role.0 as usize == role)?;
        let slot = declaration.methods.iter().position(|m| m.name == "text")?;
        Some(witness.slots[slot].0 as usize)
    }

    fn reported_error_name(&self, object: Word) -> String {
        let full = &self.loaded.program.objects[heap::payload(self.heap.header_of(object)) as usize].name;
        full.rsplit("::").next().unwrap_or(full).to_owned()
    }

    /// The plain report: each failure's message as [`report_text`] shows it (#1470: cut at `REPORT_TEXT_LIMIT`).
    fn report(&self, root: Word, messages: &HashMap<Word, String>, uncaught: &mut Option<crate::Uncaught>) -> String {
        const CHAIN_ENTRIES: usize = 64;
        use okkama_runtime_core::failure::report_text;
        use std::fmt::Write;
        let mut output = String::new();
        let mut pending = vec![(root, "", false)];
        let mut root_trace_offset = None;
        let mut shown: HashMap<Word, usize> = HashMap::default();
        let mut next_index = 0;
        while let Some((failure, label, root_cause)) = pending.pop() {
            if root_cause {
                root_trace_offset = Some(output.len());
            }
            if !label.is_empty() {
                let _ = write!(output, "\n{label}\n  ");
            }
            if let Some(index) = shown.get(&failure) {
                let _ = write!(output, "[failure #{index} already shown]");
                continue;
            }
            // The same bound as the other engines' reports (#270).
            if next_index == CHAIN_ENTRIES {
                output.push_str("... further failures not shown");
                break;
            }
            shown.insert(failure, next_index);
            next_index += 1;
            let Some(record) = self.failure(failure) else {
                output.push_str("<invalid failure reference>");
                continue;
            };
            match &record.kind {
                FailureKind::Cancelled => output.push_str("Cancelled: Operation was cancelled"),
                FailureKind::Native(object) => {
                    // Host details use the shared diagnostic contract; a
                    // nested entry keeps them indented under its label.
                    let field = |index| self.heap.text(self.heap.field(*object, index));
                    let text = format!(
                        "NativeFailure: {}\ncode: {}\ndomain: {}\noperation: {}",
                        report_text(field(3)),
                        field(1),
                        field(0),
                        field(2)
                    );
                    output.push_str(&if label.is_empty() { text } else { text.replace('\n', "\n  ") });
                }
                FailureKind::Program(message) => {
                    let _ = write!(output, "RuntimeError: {}", report_text(message));
                }
                FailureKind::Panic(message) => {
                    let _ = write!(output, "Panic: {}", report_text(message));
                }
                FailureKind::Thrown(object) => {
                    let header = self.heap.header_of(*object);
                    // The type's own name, as the other engines print it.
                    let name = if heap::kind(header) == heap::OBJECT {
                        self.reported_error_name(*object)
                    } else {
                        "value".into()
                    };
                    match messages.get(&failure) {
                        Some(message) => {
                            let _ = write!(output, "{name}: {}", report_text(message));
                        }
                        None => {
                            let _ = write!(output, "Uncaught {name}");
                        }
                    }
                }
            }
            // Offsets refer to the plain report. Hosts map these saved stacks
            // to source or SPB terms; secondaries keep their text-only rendering.
            if label == "Caused by:" && let Some(uncaught) = uncaught {
                // A cause cut at the limit says so as the root does (#1034).
                uncaught.cause_traces.push((output.len(), record.sites(), record.trace_omitted));
            }
            if let Some(cause) = record.cause {
                pending.push((cause, "Caused by:", failure == root));
            }
            pending.extend(record.secondary.iter().rev().map(|&s| (s, "Secondary cleanup failure:", false)));
        }
        if let Some(uncaught) = uncaught {
            // Keep secondary reports before the root's stack, as before.
            uncaught.trace_offset = root_trace_offset.unwrap_or(output.len());
        }
        output
    }
}

// ---- helpers called from machine code ----

unsafe fn parts<'a>(ctx: *mut Ctx) -> (&'a mut Ctx, &'a mut Runtime, crate::runtime::Held) {
    // #1333: through `derive`, which checks and holds the loan in debug builds.
    let (runtime, held) = unsafe { crate::runtime::derive(ctx) };
    (unsafe { &mut *ctx }, runtime, held)
}

/// `region.adopt` (own) and `region.track` of `value`.
#[inline(never)]
pub extern "C" fn rt_region_add(ctx: *mut Ctx, region: Word, value: Word, own: u64) -> Word {
    okkama_devtrace::count!("runtime", "rt_region_add");
    let (_, runtime, _held) = unsafe { parts(ctx) };
    runtime.count(|_| "region add".into());
    // #530: machine code enters a region as 0 and the first add that has something to hold makes it.
    let region = match region {
        UNBOUND if (!runtime.may_reach_free(value) || runtime.spent_future(value)) && !runtime.pins_wait_for(value) => {
            return UNBOUND;
        }
        UNBOUND => {
            okkama_devtrace::count!("runtime", "region made at its first add");
            runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS])
        }
        region => region,
    };
    runtime.region_add(region, value, own != 0);
    region
}

/// #530: a region for a transfer into a region machine code has not made yet.
#[inline(never)]
pub extern "C" fn rt_region_new(ctx: *mut Ctx) -> Word {
    let (_, runtime, _held) = unsafe { parts(ctx) };
    runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS])
}

/// `region.leave` of a region that holds something: close it, keeping what the
/// `count` words at `keep` reach.
#[inline(never)]
pub extern "C" fn rt_region_leave(ctx_ptr: *mut Ctx, region: Word, keep: *const Word, count: u64) {
    okkama_devtrace::count!("runtime", "rt_region_leave");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    runtime.count(|_| "region leave".into());
    let keep = if count == 0 { &[][..] } else { unsafe { std::slice::from_raw_parts(keep, count as usize) } };
    if let Some(failure) = runtime.region_close(ctx_ptr, region, keep, None) {
        let ctx = unsafe { &mut *ctx_ptr };
        ctx.failure = failure;
        ctx.status = FAILED;
    }
}

/// #912: one execution of an instrumented site (`OKKAMA_DEV=runtime`): identity requests and region adds by place.
#[inline(never)]
pub extern "C" fn rt_dev_site(ctx_ptr: *mut Ctx, kind: u64, function: u64, pc: u64) {
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    let what = if kind == 0 { "identity requested at" } else { "region add at" };
    let symbol = &runtime.loaded.program.functions[function as usize].symbol;
    okkama_devtrace::count!("runtime", format!("{what} {symbol}:{pc}"));
}

/// #909 2b: pin a static resource.
#[inline(never)]
pub extern "C" fn rt_resource_pin(ctx_ptr: *mut Ctx, object: Word) {
    okkama_devtrace::count!("runtime", "rt_resource_pin");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    runtime.resource_pin(object);
}

/// #909 2b: a static resource's scope ends; its destroy's failure fails the instruction.
#[inline(never)]
pub extern "C" fn rt_resource_leave(ctx_ptr: *mut Ctx, object: Word) {
    okkama_devtrace::count!("runtime", "rt_resource_leave");
    let (_, runtime, _held) = unsafe { parts(ctx_ptr) };
    runtime.count(|_| "resource leave".into());
    if let Some(failure) = runtime.resource_close(ctx_ptr, object, None) {
        let ctx = unsafe { &mut *ctx_ptr };
        ctx.failure = failure;
        ctx.status = FAILED;
    }
}

/// Resource identity of a new object with a destroy-reaching descriptor.
#[inline(never)]
pub extern "C" fn rt_created(ctx: *mut Ctx, descriptor: u64, object: Word) {
    okkama_devtrace::count!("runtime", "rt_created");
    let (_, runtime, _held) = unsafe { parts(ctx) };
    runtime.count(|r| format!("resource {}", r.loaded.program.objects[descriptor as usize].name));
    okkama_devtrace::count!("runtime", format!("identity requested: {}",
        runtime.loaded.program.objects[descriptor as usize].name));
    runtime.created_built(descriptor as usize, object);
}

/// Region instructions and failure links of instruction `pc` (uses at `uses`).
#[inline(never)]
pub extern "C" fn rt_failure_op(ctx_ptr: *mut Ctx, function: u64, pc: u64, uses: *const Word) -> Word {
    okkama_devtrace::count!("runtime", "rt_failure_op");
    let frame = crate::runtime::frame_pointer!();
    let (ctx, runtime, _held) = unsafe { parts(ctx_ptr) };
    // SAFETY: the loaded program is never mutated while machine code runs, so
    // the instruction stays valid while the runtime is borrowed mutably.
    let instruction: &I =
        unsafe { &*(&runtime.loaded.program.functions[function as usize].code[pc as usize] as *const I) };
    runtime.count(|r| format!("region {} in {}", instruction.mnemonic(), r.loaded.program.functions[function as usize].symbol));
    // Uses in visit order; a region may keep many registers, so spill past 16.
    let mut inline = [okkama_sparrow::Register(u32::MAX); 16];
    let mut spilled = Vec::new();
    let mut count = 0;
    instruction.visit(&mut |access| {
        if let okkama_sparrow::Access::Use(register) = access {
            if count < inline.len() {
                inline[count] = register;
            } else {
                if spilled.is_empty() {
                    spilled.extend_from_slice(&inline);
                }
                spilled.push(register);
            }
            count += 1;
        }
    });
    let registers: &[okkama_sparrow::Register] = if count <= inline.len() { &inline[..count] } else { &spilled };
    let words = unsafe { std::slice::from_raw_parts(uses, count) };
    let operands = crate::ops::Operands::new(registers, words);
    let value = |register: &okkama_sparrow::Register| operands.value(register);
    let result = match instruction {
        I::RegionEnter { .. } => runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]),
        I::RegionAdopt { region, value: v } | I::RegionTrack { region, value: v } => {
            runtime.region_add(value(region), value(v), matches!(instruction, I::RegionAdopt { .. }));
            UNBOUND
        }
        I::RegionTransfer { from, to, value: v } => {
            // #530: a region never made holds nothing to transfer.
            if value(from) != UNBOUND {
                runtime.region_transfer(value(from), value(to), value(v));
            }
            UNBOUND
        }
        I::RegionLeave { region, keep } => {
            let keep: Vec<Word> = keep.iter().map(&value).collect();
            if let Some(failure) = runtime.region_close(ctx_ptr, value(region), &keep, None) {
                let ctx = unsafe { &mut *ctx_ptr };
                ctx.failure = failure;
                ctx.status = FAILED;
            }
            UNBOUND
        }
        I::RegionUnwind { region, failure, .. } => {
            let primary = value(failure);
            if value(region) == UNBOUND {
                return primary;
            }
            let kept = runtime.failure_payloads(primary);
            runtime.region_close(ctx_ptr, value(region), &kept, Some(primary)).unwrap_or(primary)
        }
        I::ResourceUnwind { value: v, failure, .. } => {
            let primary = value(failure);
            runtime.resource_close(ctx_ptr, value(v), Some(primary)).unwrap_or(primary)
        }
        I::FailSecondary { primary, cleanup, .. } => runtime.failure_link(value(primary), value(cleanup), true),
        I::FailCaused { new, handled, .. } => runtime.failure_link(value(new), value(handled), false),
        I::Raise { failure } => {
            ctx.failure = value(failure);
            ctx.status = FAILED;
            UNBOUND
        }
        I::Panic { message } => {
            let message = runtime.heap.text(value(message)).to_owned();
            ctx.failure = runtime.failure_new(FailureKind::Panic(message));
            ctx.status = FAILED;
            UNBOUND
        }
        I::RoleNarrow { source, role, message, .. } => {
            let object = value(source);
            let header = runtime.heap.header_of(object);
            let does = heap::kind(header) == heap::OBJECT
                && runtime.loaded.program.objects[heap::payload(header) as usize]
                    .does
                    .iter()
                    .any(|w| w.role == *role);
            if does {
                object
            } else {
                let message = if message.is_empty() { "role witness is missing".to_owned() } else { message.clone() };
                ctx.failure = runtime.failure_new(FailureKind::Program(message));
                ctx.status = FAILED;
                UNBOUND
            }
        }
        _ => {
            return crate::runtime::fatal(ctx, runtime, format!("{} is not a failure or region instruction", instruction.mnemonic()));
        }
    };
    let ctx = unsafe { &mut *ctx_ptr };
    if ctx.status == OK {
        runtime.safepoint(frame, ctx, &[(result, Repr::Ref)]);
    }
    result
}

/// `catch`: the payload (in `scratch`) and 1 when the failure matches.
#[inline(never)]
pub extern "C" fn rt_catch(ctx: *mut Ctx, function: u64, pc: u64, failure: Word) -> u64 {
    okkama_devtrace::count!("runtime", "rt_catch");
    let (ctx, runtime, _held) = unsafe { parts(ctx) };
    let I::Catch { kind, ty, .. } = &runtime.loaded.program.functions[function as usize].code[pc as usize] else {
        return 0;
    };
    if matches!(runtime.failure(failure).map(|f| &f.kind), Some(FailureKind::Cancelled)) {
        // Cancelled matches the builtin `Cancelled` object and the Error role.
        let program = &runtime.loaded.program;
        let builtin = program.objects.iter().position(|o| o.builtin && o.name == "Cancelled");
        let matches = match kind {
            CatchKind::Object => builtin == Some(*ty as usize),
            CatchKind::Role => program.roles.get(*ty as usize).is_some_and(|r| r.is_error()),
            CatchKind::Variant => false,
        };
        // The handler's binding is a `Cancelled` value, built from the builtin object's descriptor; the compiler
        // brings the object along with every catch of the Error role. Without it there is no value to bind (an
        // unbound word would be dispatched on by `e.text()`, #744), so the catch does not match and the
        // cancellation goes on unwinding.
        let (true, Some(descriptor)) = (matches, builtin) else {
            return 0;
        };
        let fields = vec![UNBOUND; program.objects[descriptor].fields.len()];
        ctx.scratch = runtime.heap.object_new(descriptor as u32, &fields);
        return 1;
    }
    if let Some(FailureKind::Native(object)) = runtime.failure(failure).map(|f| &f.kind) {
        // NativeFailure matches its builtin object and the Error role.
        let object = *object;
        let program = &runtime.loaded.program;
        let matches = match kind {
            CatchKind::Object => program.objects.get(*ty as usize).is_some_and(|o| o.is_native_failure()),
            CatchKind::Role => program.roles.get(*ty as usize).is_some_and(|r| r.is_error()),
            CatchKind::Variant => false,
        };
        if matches {
            ctx.scratch = object;
        }
        return u64::from(matches);
    }
    let Some(FailureKind::Thrown(payload)) = runtime.failure(failure).map(|f| &f.kind) else {
        return 0;
    };
    let payload = *payload;
    let header = runtime.heap.header_of(payload);
    if heap::kind(header) != heap::OBJECT {
        return 0;
    }
    let owner = heap::payload(header);
    let matches = match kind {
        CatchKind::Object => owner == *ty,
        CatchKind::Role => runtime.loaded.program.objects[owner as usize].does.iter().any(|w| w.role.0 == *ty),
        CatchKind::Variant => runtime.loaded.program.variants[*ty as usize].cases.iter().any(|(_, o)| o.0 == owner),
    };
    if matches {
        ctx.scratch = payload;
    }
    u64::from(matches)
}

#[cfg(test)]
mod cause_stack_tests {
    use super::*;

    fn runtime() -> Runtime {
        let program = okkama_sparrow::assemble(
            "sparrow 25\nmodule \"cause-stacks\" \"1.0.0\"\ntype t0 int\n\
             function f0 \"main\" {\n registers [t0]\n params []\n result t0\n\
             0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
        ).unwrap();
        Runtime::new(crate::program::Loaded::new(program)).unwrap()
    }

    #[test]
    fn rethrow_reuses_carrier_with_its_trace_causes_and_secondaries() {
        let mut runtime = runtime();
        let payload = runtime.heap.allocate_text("caught");
        let caught = runtime.failure_new(FailureKind::Thrown(payload));
        let cause = runtime.failure_new(FailureKind::Panic("origin".into()));
        let secondary = runtime.failure_new(FailureKind::Panic("cleanup".into()));
        runtime.failure_link(caught, cause, false);
        runtime.failure_link(caught, secondary, true);
        runtime.heap.payload_mut::<Failure>(caught).unwrap().trace.push((1, 2));
        let fresh = runtime.failure_new(FailureKind::Thrown(payload));
        runtime.heap.payload_mut::<Failure>(fresh).unwrap().trace.push((3, 4));
        assert_eq!(runtime.failure_link(fresh, caught, false), caught);
        let record = runtime.failure(caught).unwrap();
        assert_eq!(record.trace, [(1, 2)]);
        assert_eq!(record.cause, Some(cause));
        assert_eq!(record.secondary, [secondary]);
        assert_eq!(runtime.failure_link(caught, caught, false), caught);
    }

    #[test]
    fn distinct_payloads_link_even_when_their_text_is_equal() {
        let mut runtime = runtime();
        let a = runtime.heap.allocate_text("same text");
        let b = runtime.heap.allocate_text("same text");
        assert_ne!(a, b);
        let caught = runtime.failure_new(FailureKind::Thrown(a));
        let fresh = runtime.failure_new(FailureKind::Thrown(b));
        assert_eq!(runtime.failure_link(fresh, caught, false), fresh);
        assert_eq!(runtime.failure(fresh).unwrap().cause, Some(caught));
        assert_eq!(runtime.failure(caught).unwrap().cause, None);
    }

    #[test]
    fn diagnostic_stacks_follow_report_order_and_skip_secondaries() {
        let mut runtime = runtime();
        let a = runtime.heap.allocate_text("root");
        let b = runtime.heap.allocate_text("cause");
        let c = runtime.heap.allocate_text("cleanup");
        let root = runtime.failure_new(FailureKind::Thrown(a));
        let cause = runtime.failure_new(FailureKind::Thrown(b));
        let cleanup = runtime.failure_new(FailureKind::Thrown(c));
        let cleanup_cause = runtime.failure_new(FailureKind::Panic("cleanup cause".into()));
        runtime.failure_link(root, cause, false);
        runtime.failure_link(root, cleanup, true);
        runtime.failure_link(cleanup, cleanup_cause, false);
        for (failure, pc) in [(root, 1), (cause, 2), (cleanup, 3), (cleanup_cause, 4)] {
            runtime.heap.payload_mut::<Failure>(failure).unwrap().trace.push((0, pc));
        }
        let messages = HashMap::default();
        let mut uncaught = runtime.uncaught_of(root, &messages);
        let plain = runtime.report(root, &messages, &mut uncaught);
        let diagnostic = uncaught.unwrap().render_report(&plain, |trace| format!("stack {}\n", trace[0].pc));
        assert_eq!(diagnostic, "Uncaught value\nSecondary cleanup failure:\n  Uncaught value\n\
            Caused by:\n  Panic: cleanup cause\n  stack 4\nstack 1\n\
            Caused by:\n  Uncaught value\n  stack 2");
    }

    #[test]
    fn failure_payloads_collect_thrown_values_of_the_whole_chain() {
        let mut runtime = runtime();
        let a = runtime.heap.allocate_text("root");
        let b = runtime.heap.allocate_text("cause");
        let c = runtime.heap.allocate_text("cleanup");
        let lone = runtime.failure_new(FailureKind::Thrown(a));
        assert_eq!(runtime.failure_payloads(lone), [a]);
        let panic = runtime.failure_new(FailureKind::Panic("lone".into()));
        assert!(runtime.failure_payloads(panic).is_empty());
        assert!(runtime.failure_payloads(a).is_empty(), "not a failure");
        let root = runtime.failure_new(FailureKind::Thrown(a));
        let cause = runtime.failure_new(FailureKind::Thrown(b));
        let cleanup = runtime.failure_new(FailureKind::Thrown(c));
        runtime.failure_link(root, cause, false);
        let mut payloads = runtime.failure_payloads(root);
        payloads.sort_unstable();
        let mut expected = vec![a, b];
        expected.sort_unstable();
        assert_eq!(payloads, expected, "the cause's payload");
        let only_secondary = runtime.failure_new(FailureKind::Panic("primary".into()));
        runtime.failure_link(only_secondary, cleanup, true);
        assert_eq!(runtime.failure_payloads(only_secondary), [c], "a secondary's payload");
    }

    #[test]
    fn native_rethrow_reuses_carrier_but_secondary_link_does_not() {
        let mut runtime = runtime();
        let payload = runtime.heap.allocate_text("native");
        let caught = runtime.failure_new(FailureKind::Native(payload));
        let fresh = runtime.failure_new(FailureKind::Native(payload));
        assert_eq!(runtime.failure_link(fresh, caught, false), caught);
        assert_eq!(runtime.failure_link(fresh, caught, true), fresh);
        assert_eq!(runtime.failure(fresh).unwrap().secondary, [caught]);
    }
}

#[cfg(test)]
#[path = "inert_1183_tests.rs"]
mod inert_tests;

#[cfg(test)]
#[path = "predicates_1444_tests.rs"]
mod predicates_tests;

#[cfg(test)]
mod structure_tests {
    use super::*;

    /// The index table as it is without #1183 (`SPARROW_CORE_INERT=0`): empty indexes are table entries.
    /// `inert_tests` states the same paths with the bit.
    fn runtime() -> Runtime {
        heap::INERT_OVERRIDE.with(|inert| inert.set(Some(false)));
        let program = okkama_sparrow::assemble(
            "sparrow 25\nmodule \"structure\" \"1.0.0\"\ntype t0 int\n\
             function f0 \"main\" {\n registers [t0]\n params []\n result t0\n\
             0: const r0, int 0\n 1: ret r0\n}\nentry f0\n",
        ).unwrap();
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        runtime.resources.enabled = true;
        runtime
    }

    /// Tweed #906: a container's index is dropped when the collector reclaims the container, so a container
    /// later allocated at the same address never walks the old one's children.
    #[test]
    fn a_reclaimed_container_takes_its_structure_index_with_it() {
        let mut runtime = runtime();
        let text = runtime.heap.allocate_text("element");
        let array = runtime.heap.allocate_array(Repr::Ref, &[text, text]);
        runtime.resource_graph(&[array], None);
        assert!(runtime.resources.structure.contains_key(&array), "the walk indexes the array");
        runtime.heap.collect(|_| {});
        let released = runtime.heap.take_released();
        runtime.resources.forget(&released);
        assert!(!runtime.resources.structure.contains_key(&array), "the reclaimed array's index is gone");
    }

    /// The index keeps only children that may hold an identity: strings and scalars are left out.
    #[test]
    fn an_index_leaves_out_children_that_can_hold_no_identity() {
        let mut runtime = runtime();
        let text = runtime.heap.allocate_text("element");
        let inner = runtime.heap.allocate_array(Repr::Ref, &[text]);
        let outer = runtime.heap.allocate_array(Repr::Ref, &[text, inner]);
        runtime.resource_graph(&[outer], None);
        assert_eq!(runtime.resources.structure[&inner].len(), 0);
        // The inner array was indexed (empty) in the same walk, after the outer index was built from what was
        // known then: the outer one keeps it (unknown at that moment), never the string.
        assert_eq!(&*runtime.resources.structure[&outer], &[(inner, Repr::Ref)]);
    }

    /// #1152: a copied slice of an indexed array takes the part of the parent's index inside its range, positions
    /// rebased; what a fresh scan of the slice finds is always in it. A slice of an array never walked waits for
    /// its own first walk, as before.
    #[test]
    fn a_copied_slice_inherits_its_parents_index_inside_its_range() {
        let mut runtime = runtime();
        let text = runtime.heap.allocate_text("leaf");
        let (a, b) = (runtime.heap.allocate_array(Repr::Ref, &[text]), runtime.heap.allocate_array(Repr::Ref, &[text]));
        let filler: Vec<Word> = (0..40).map(|n| if n == 7 { a } else if n == 30 { b } else { text }).collect();
        let parent = runtime.heap.allocate_array(Repr::Ref, &filler);
        let lone = runtime.heap.allocate_array(Repr::Ref, &filler);
        runtime.resource_graph(&[parent], None);
        assert_eq!(&*runtime.resources.positions[&parent], &[7, 30]);
        let small = |n: i64| crate::word::small(n).unwrap();
        let cases = [(0, 8, vec![a], vec![7]), (7, 31, vec![a, b], vec![0, 23]), (8, 30, vec![], vec![]), (30, 40, vec![b], vec![0])];
        for (start, end, children, positions) in cases {
            let slice = crate::ops::slice_array(&mut runtime, parent, small(start), small(end)).unwrap();
            let index: Vec<Word> = runtime.resources.structure[&slice].iter().map(|&(word, _)| word).collect();
            assert_eq!(index, children, "{start}..{end}");
            assert_eq!(&*runtime.resources.positions[&slice], &positions[..], "{start}..{end}");
            let elements = runtime.heap.elements(slice).into_owned();
            let (fresh, _) = runtime.array_structure(&elements, Repr::Ref);
            assert!(fresh.iter().all(|child| runtime.resources.structure[&slice].contains(child)), "{start}..{end}");
            // A slice of the slice inherits in turn.
            if end - start > 2 {
                let inner = crate::ops::slice_array(&mut runtime, slice, small(1), small(end - start)).unwrap();
                let expected: Vec<u32> = positions.iter().filter(|&&p| p >= 1).map(|&p| p - 1).collect();
                assert_eq!(&*runtime.resources.positions[&inner], &expected[..], "{start}..{end} then 1..");
            }
        }
        let unknown = crate::ops::slice_array(&mut runtime, lone, small(0), small(10)).unwrap();
        assert!(!runtime.resources.structure.contains_key(&unknown), "no parent index: indexed by its own first walk");
    }
}

#[cfg(test)]
mod inline_identity_tests {
    use super::*;

    fn runtime() -> Runtime {
        let program = okkama_sparrow::assemble(
            "sparrow 25\nmodule \"inline\" \"1.0.0\"\ntype t0 int\ntype t1 object obj0\n\
             object obj0 \"Vault\" {\n field \"n\" t0\n destroy f1\n}\n\
             function f0 \"main\" {\n registers [t0]\n params []\n result t0\n\
             0: const r0, int 0\n 1: ret r0\n}\n\
             function f1 \"Vault.destroy\" {\n registers [t1]\n params [r0]\n result void\n 0: ret _\n}\n\
             function f2 \"work\" async {\n registers [t0]\n params [r0]\n result t0\n 0: ret r0\n}\n\
             function f3 \"hold\" async {\n registers [t1, t0]\n params [r0]\n result t0\n 0: const r1, int 0\n 1: ret r1\n}\n\
             entry f0\n",
        ).unwrap();
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        runtime.resources.enabled = true;
        runtime
    }

    /// #931: in a program with resources a Future's serial and owner live at the end of its frame, after the
    /// retained arguments; the identity map never sees it, and a collection keeps the words.
    #[test]
    fn a_future_keeps_its_identity_at_the_end_of_its_frame() {
        let mut runtime = runtime();
        let at = runtime.loaded.functions[2].identity_at.expect("a program with resources");
        let argument = runtime.heap.int(5);
        let frame = runtime.future_new(2, &[argument]);
        assert!(!runtime.resources.identities.contains_key(&frame), "no map entry");
        assert_eq!(runtime.serial_of(frame), runtime.resources.serial);
        assert_eq!(runtime.owner_of(frame), Some(Owner::Free));
        assert_eq!(crate::tasks::get(frame, at - 8), argument, "the retained argument comes before the identity");
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.set_owner(frame, Owner::Region(region));
        runtime.heap.collect(|visit| { visit(frame, Repr::Ref); visit(region, Repr::Ref); });
        assert_eq!(runtime.owner_of(frame), Some(Owner::Region(region)));
        assert_eq!(runtime.serial_of(frame), runtime.resources.serial);
        let layout = &runtime.heap.layouts().frames[2];
        assert_eq!(&layout[layout.len() - 2..], &[Repr::Raw, Repr::Raw], "the collector skips the identity words");
    }

    /// #932: adding a Future whose retained inputs reach no free identity finds what the walk finds (the Future
    /// while it is free, else nothing) without walking; an input that may reach one still takes the walk (#578).
    #[test]
    fn a_future_with_leaf_inputs_is_added_without_a_walk() {
        let mut runtime = runtime();
        let walked = |runtime: &mut Runtime, frame: Word| runtime.resource_graph_into(&[frame], None, None);
        let five = runtime.heap.int(5);
        let leaf = runtime.future_new(2, &[five]);
        assert_eq!(runtime.lone_frame(leaf), Some(Some(leaf)));
        assert_eq!(walked(&mut runtime, leaf), [leaf], "the walk agrees");
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.region_add(region, leaf, true);
        assert_eq!(runtime.owner_of(leaf), Some(Owner::Region(region)));
        assert!(runtime.region_contains(region, leaf));
        // Owned elsewhere: neither finds anything, and a tracking add leaves the other region alone.
        assert_eq!(runtime.lone_frame(leaf), Some(None));
        assert!(walked(&mut runtime, leaf).is_empty());
        let other = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.region_add(other, leaf, false);
        assert!(!runtime.region_contains(other, leaf));
        assert_eq!(runtime.owner_of(leaf), Some(Owner::Region(region)));
        // The Future takes its resource input into its INPUTS (#587): the input is no longer free, so the add
        // finds the Future alone, as the walk does.
        let vault = runtime.heap.object_new(0, &[7]);
        runtime.created(0, vault);
        let holder = runtime.future_new(3, &[vault]);
        assert_ne!(runtime.owner_of(vault), Some(Owner::Free));
        assert_eq!(runtime.lone_frame(holder), Some(Some(holder)));
        assert_eq!(walked(&mut runtime, holder), [holder]);
        // A container input may reach a free identity: the add keeps the walk.
        let other_vault = runtime.heap.object_new(0, &[8]);
        runtime.created(0, other_vault);
        let list = runtime.heap.allocate_array(Repr::Ref, &[other_vault]);
        let frame = runtime.future_new(3, &[UNBOUND]);
        let at = runtime.loaded.functions[3].identity_at.unwrap();
        crate::tasks::set(frame, at - 8, list);
        assert_eq!(runtime.lone_frame(frame), None, "a reference array may reach one");
    }

    /// #932: a closing region's entries are sorted by serial, the inline slots rewritten in place and an
    /// overflowing region rebuilt; every entry stays a member exactly once.
    #[test]
    fn a_region_sorts_its_entries_by_serial() {
        let mut runtime = runtime();
        for count in [1, 3, REGION_SLOTS, REGION_SLOTS + 3] {
            let vaults: Vec<Word> = (0..count as u64).map(|n| {
                let vault = runtime.heap.object_new(0, &[n]);
                runtime.created(0, vault);
                vault
            }).collect();
            let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
            // Newest first, then the rest: an order rehoming produces.
            let mut scrambled = vaults.clone();
            scrambled.rotate_right(1);
            scrambled.reverse();
            for &vault in &scrambled {
                runtime.region_push(region, vault);
            }
            runtime.region_sort(region);
            let sorted: Vec<Word> = (0..runtime.region_len(region)).map(|i| runtime.region_get(region, i)).collect();
            assert_eq!(sorted, vaults, "{count} entries");
            assert!(vaults.iter().all(|&vault| runtime.region_contains(region, vault)));
        }
    }

    /// #932: a consumed Future with no regions left (a driver's outcome taken) is not kept by a region; one whose
    /// inputs are still held is, so the region closes them.
    #[test]
    fn a_spent_future_is_not_kept_by_a_region() {
        let mut runtime = runtime();
        let spent = runtime.future_new(2, &[UNBOUND]);
        crate::tasks::set(spent, crate::tasks::STATE, crate::tasks::CONSUMED);
        assert!(runtime.spent_future(spent));
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.region_add(region, spent, false);
        assert!(!runtime.region_contains(region, spent));
        let holding = runtime.future_new(2, &[UNBOUND]);
        crate::tasks::set(holding, crate::tasks::STATE, crate::tasks::CONSUMED);
        let inputs = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        let vault = runtime.heap.object_new(0, &[1]);
        runtime.created(0, vault);
        runtime.region_add(inputs, vault, true);
        runtime.set_held(holding, crate::tasks::Held::Inputs, inputs);
        assert!(!runtime.spent_future(holding));
        runtime.region_add(region, holding, false);
        assert!(runtime.region_contains(region, holding), "its inputs still need a close");
        let running = runtime.future_new(2, &[UNBOUND]);
        assert!(!runtime.spent_future(running), "not consumed");
    }

    /// #528: an object with a destroy of its own carries its serial and owner in two words after its fields;
    /// the identity map never sees it.
    #[test]
    fn an_object_with_a_destroy_keeps_its_identity_in_itself() {
        let mut runtime = runtime();
        assert_eq!(runtime.heap.object_words(0, 1), 2 + heap::IDENTITY_WORDS, "header, one field, identity");
        let vault = runtime.heap.object_new(0, &[7]);
        runtime.created(0, vault);
        assert!(!runtime.resources.identities.contains_key(&vault), "no map entry");
        assert_eq!(runtime.serial_of(vault), runtime.resources.serial);
        assert_eq!(runtime.owner_of(vault), Some(Owner::Free));
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.set_owner(vault, Owner::Region(region));
        assert_eq!(runtime.owner_of(vault), Some(Owner::Region(region)));
        runtime.set_owner(vault, Owner::Dead);
        assert_eq!(runtime.owner_of(vault), Some(Owner::Dead));
        assert_eq!(runtime.heap.field(vault, 0), 7, "the field is untouched");
    }

    /// `obj.next` copies the source's header word; the successor is a new identity whose cache was never rehomed.
    #[test]
    fn a_successor_does_not_inherit_its_sources_rehomed_cache() {
        let mut runtime = runtime();
        let source = runtime.heap.object_new(0, &[1]);
        runtime.created(0, source);
        runtime.set_rehomed(source);
        assert!(runtime.rehomed(source));
        let successor = runtime.heap.object_new(0, &[2]);
        let header = runtime.heap.header_of(source);
        // SAFETY: both are live objects of the same descriptor; this is the copy `obj.next` makes.
        unsafe { *(successor as *mut u64) = header };
        runtime.created(0, successor);
        assert!(!runtime.rehomed(successor));
        assert!(runtime.serial_of(successor) > runtime.serial_of(source));
    }

    /// #529: a slice of a summarized array is summarized at birth; a part that still reaches a free identity, or
    /// a container nobody summarized, leaves the result to be walked.
    #[test]
    fn a_container_made_from_summarized_parts_is_summarized_at_birth() {
        let mut runtime = runtime();
        let vault = runtime.heap.object_new(0, &[7]);
        runtime.created(0, vault);
        let source = runtime.heap.allocate_array(Repr::Ref, &[vault, vault]);
        let slice = runtime.heap.allocate_array(Repr::Ref, &[vault]);
        // Not summarized yet: the result must be walked.
        runtime.inherit_summary(slice, &[(source, Repr::Ref)]);
        assert_eq!(runtime.heap.header_of(slice) & heap::SUMMARY, 0);
        runtime.summarize(source);
        // A free identity among the parts: no summary either.
        runtime.inherit_summary(slice, &[(source, Repr::Ref), (vault, Repr::Ref)]);
        assert_eq!(runtime.heap.header_of(slice) & heap::SUMMARY, 0);
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.set_owner(vault, Owner::Region(region));
        runtime.inherit_summary(slice, &[(source, Repr::Ref), (vault, Repr::Ref), (41, Repr::Int)]);
        assert_ne!(runtime.heap.header_of(slice) & heap::SUMMARY, 0, "owned vault, summarized source");
        assert!(runtime.resources.summaries.contains_key(&slice));
    }

    /// #529: an adopting add takes every free identity a big array reaches, so the array is summarized; a small
    /// one is cheaper to walk again.
    #[test]
    fn an_adopted_big_array_is_summarized_and_a_small_one_is_not() {
        let mut runtime = runtime();
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        let vault = runtime.heap.object_new(0, &[7]);
        runtime.created(0, vault);
        let small = runtime.heap.allocate_array(Repr::Ref, &[vault]);
        runtime.region_add(region, small, true);
        assert_eq!(runtime.heap.header_of(small) & heap::SUMMARY, 0);
        let other = runtime.heap.object_new(0, &[9]);
        runtime.created(0, other);
        let big = runtime.heap.allocate_array(Repr::Ref, &vec![other; SUMMARY_STEPS]);
        runtime.region_add(region, big, true);
        assert_eq!(runtime.owner_of(other), Some(Owner::Region(region)));
        assert_ne!(runtime.heap.header_of(big) & heap::SUMMARY, 0);
    }
}

#[cfg(test)]
#[path = "async_destroy_tests.rs"]
mod async_destroy_tests;

#[path = "packets.rs"]
mod packets;

#[path = "lent.rs"]
mod lent;

#[path = "discarding.rs"]
mod discarding;
pub use discarding::{DISCARDED_STAT, LET_GO_STAT};
pub use lent::{LENT_STEPS_STAT, PINS_PEAK_STAT};
pub use packets::{PACKETS_DISSOLVED_STAT, PACKETS_FORMED_STAT, PACKET_RESEALS_STAT, PACKET_SCANS_STAT};

/// #1347 (F3): the most channels one walk for packets holding only each other takes; a longer one closes nothing.
const CLOSED_CHANNELS_MEMBERS: usize = 256;
/// The `SPARROW_CORE_STATS` line of the steps of those walks (packet entries, records, dependents).
pub const CHANNEL_WALK_STEPS_STAT: &str = "channel walk steps";
/// The `SPARROW_CORE_STATS` line of the most channels one of those walks took.
pub const CHANNEL_WALK_MEMBERS_STAT: &str = "channel walk, most members";

/// The largest `SPARROW_CORE_PACKET_MIN` (#1250).
pub const PACKET_MIN_MAX: usize = 1 << 20;

#[cfg(test)]
#[path = "packet_tests.rs"]
mod packet_tests;

#[cfg(test)]
#[path = "channel_cycle_tests.rs"]
mod channel_cycle_tests;
