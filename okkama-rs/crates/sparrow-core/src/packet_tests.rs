//! #1250: kept packets. Every test runs the same region operations on two runtimes, one forming packets and one
//! not (`SPARROW_CORE_PACKETS=0`), and checks after every step that they agree: each identity's owner, what each
//! region holds (a listed packet counts as the members its listing tracked), and the destroys in order. The
//! packet runtime must also have taken the whole-packet path the test is about.
use super::*;

// A Res's destroy adopts what its `hold` field names into a region of its own and closes it: a late edge (as an
// Atomic would hold) through which a destroy can reach a newer identity. A Mover's destroy first transfers it out
// of the region its `home` field names.
const PROGRAM: &str = "sparrow 20\nmodule \"packets\" \"1.0.0\"\ntype t0 int\ntype t1 object obj0\ntype t2 object obj1\n\
    type t3 region\ntype t4 object obj3\ntype t5 object obj4\ntype t6 object obj5\ntype t7 array t1\n\
    object obj0 \"Res\" {\n field \"n\" t0\n field \"hold\" t2\n destroy f1\n}\n\
    object obj1 \"Node\" {\n field \"r\" t1\n field \"rest\" t2\n field \"other\" t2\n}\n\
    object obj2 \"End\" {\n}\n\
    object obj3 \"Mover\" {\n field \"hold\" t2\n field \"home\" t3\n destroy f3\n}\n\
    object obj4 \"Releaser\" {\n field \"hold\" t2\n field \"home\" t3\n destroy f4\n}\n\
    object obj5 \"Shelf\" {\n field \"rest\" t6\n field \"items\" t7\n destroy f7\n}\n\
    function f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\n\
    function f1 \"Res.destroy\" {\n registers [t1, t3, t2]\n params [r0]\n result void\n\
     0: region.enter r1\n 1: obj.get r2, r0, 1\n 2: region.adopt r1, r2\n 3: region.leave r1, _\n 4: ret _\n}\n\
    function f2 \"work\" async {\n registers [t0]\n params [r0]\n result t0\n 0: ret r0\n}\n\
    function f3 \"Mover.destroy\" {\n registers [t4, t3, t2, t3]\n params [r0]\n result void\n\
     0: region.enter r1\n 1: obj.get r2, r0, 0\n 2: obj.get r3, r0, 1\n 3: region.transfer r3, r1, r2\n\
     4: region.adopt r1, r2\n 5: region.leave r1, _\n 6: ret _\n}\n\
    function f4 \"Releaser.destroy\" {\n registers [t5, t3, t2, t3]\n params [r0]\n result void\n\
     0: region.enter r1\n 1: obj.get r2, r0, 0\n 2: obj.get r3, r0, 1\n 3: region.transfer r3, r1, r2\n\
     4: region.leave r1, r2\n 5: ret _\n}\n\
    function f5 \"lent\" async {\n registers [t1, t0]\n params [r0]\n result t0\n 0: const r1, int 0\n 1: ret r1\n}\n\
    function f6 \"made\" async {\n registers [t2]\n params [r0]\n result t2\n 0: ret r0\n}\n\
    function f7 \"Shelf.destroy\" {\n registers [t6]\n params [r0]\n result void\n 0: ret _\n}\n\
    entry f0\n";

/// One runtime and the values a test made in it, by index.
struct Side {
    runtime: Box<Runtime>,
    objects: Vec<Word>,
    regions: Vec<Word>,
    end: Word,
    /// An empty region: a Res's `home` by default.
    spare: Word,
    trace: std::path::PathBuf,
}

impl Side {
    fn new(packets: bool) -> Self {
        let program = okkama_sparrow::assemble(PROGRAM).unwrap();
        let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
        runtime.resources.enabled = true;
        runtime.resources.packets_on = packets;
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let trace = std::env::temp_dir().join(format!(
            "packets-{}-{}-{packets}.trace",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        runtime.resources.trace = Some(std::fs::File::create(&trace).unwrap());
        let end = runtime.heap.object_new(2, &[]);
        runtime.roots.push((end, Repr::Ref));
        let spare = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.roots.push((spare, Repr::Ref));
        Self { runtime, objects: Vec::new(), regions: Vec::new(), end, spare, trace }
    }

    fn word(&self, value: Option<usize>) -> Word {
        value.map_or(self.end, |index| self.objects[index])
    }

    fn keep(&mut self, object: Word) -> usize {
        self.runtime.roots.push((object, Repr::Ref));
        self.objects.push(object);
        self.objects.len() - 1
    }

    fn close(&mut self, region: usize, keep: &[usize]) {
        let keep: Vec<Word> = keep.iter().map(|&index| self.objects[index]).collect();
        let region = self.regions[region];
        let mut ctx = Ctx {
            status: OK,
            stack_limit: 0,
            failure: UNBOUND,
            runtime: &mut *self.runtime,
            entry_frame: crate::runtime::frame_pointer!(),
            scratch: UNBOUND,
        };
        let failure = self.runtime.region_close(&mut ctx, region, &keep, None);
        assert!(failure.is_none() && ctx.status == OK, "a destroy failed");
    }

    /// The owner of each object, regions named by index.
    fn owners(&self) -> Vec<String> {
        self.objects.iter().map(|&object| match self.runtime.owner_of(object) {
            None => "-".into(),
            Some(Owner::Region(region)) => match self.regions.iter().position(|&r| r == region) {
                Some(index) => format!("r{index}"),
                None => "elsewhere".into(),
            },
            Some(owner) => format!("{owner:?}"),
        }).collect()
    }

    /// What each region holds, as serials: a live token stands for the members its listing tracked.
    fn holdings(&self) -> Vec<std::collections::BTreeSet<u64>> {
        let runtime = &self.runtime;
        self.regions.iter().map(|&region| {
            let mut held = std::collections::BTreeSet::new();
            for index in 0..runtime.region_len(region) {
                let entry = runtime.region_get(region, index);
                if let Some(packet) = runtime.packet(entry) {
                    let count = packet.listed.iter().find(|&&(r, _)| r == region).map_or(0, |&(_, count)| count);
                    held.extend(packet.entries[..count].iter().map(|&member| runtime.serial_of(member)));
                } else if runtime.raw_owner(entry).is_some() {
                    held.insert(runtime.serial_of(entry));
                }
            }
            held
        }).collect()
    }

    /// #817: the root closer, as at shutdown.
    fn close_root(&mut self) {
        let mut ctx = Ctx {
            status: OK,
            stack_limit: 0,
            failure: UNBOUND,
            runtime: &mut *self.runtime,
            entry_frame: crate::runtime::frame_pointer!(),
            scratch: UNBOUND,
        };
        assert!(self.runtime.close_root(&mut ctx, None).is_none() && ctx.status == OK);
    }

    fn destroys(&self) -> String {
        std::fs::read_to_string(&self.trace).unwrap()
    }

    fn stat(&self, key: &str) -> u64 {
        self.runtime.stats.as_ref().and_then(|stats| stats.get(key).copied()).unwrap_or(0)
    }
}

impl Drop for Side {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.trace);
    }
}

/// The two runtimes in step.
struct Twin {
    on: Side,
    off: Side,
}

impl Twin {
    fn new() -> Self {
        let twin = Self { on: Side::new(true), off: Side::new(false) };
        assert_eq!(twin.on.runtime.resources.serial, twin.off.runtime.resources.serial);
        twin
    }

    fn both<T: PartialEq + std::fmt::Debug>(&mut self, step: impl Fn(&mut Side) -> T) -> T {
        let on = step(&mut self.on);
        let off = step(&mut self.off);
        assert_eq!(on, off);
        self.agree();
        on
    }

    fn agree(&self) {
        assert_eq!(self.on.owners(), self.off.owners(), "owners");
        assert_eq!(self.on.holdings(), self.off.holdings(), "region holdings");
        assert_eq!(self.on.destroys(), self.off.destroys(), "destroys");
    }

    fn res(&mut self) -> usize {
        self.both(|side| {
            let object = side.runtime.heap.object_new(0, &[7, side.end]);
            side.runtime.created(0, object);
            side.keep(object)
        })
    }

    /// A Node of `r` (a Res), `rest` and `other` (Nodes; `None` is the End leaf).
    fn node(&mut self, r: usize, rest: Option<usize>, other: Option<usize>) -> usize {
        self.both(|side| {
            let fields = [side.objects[r], side.word(rest), side.word(other)];
            let object = side.runtime.heap.object_new(1, &fields);
            side.runtime.created_built(1, object);
            side.keep(object)
        })
    }

    fn region(&mut self) -> usize {
        self.both(|side| {
            let region = side.runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
            side.runtime.roots.push((region, Repr::Ref));
            side.regions.push(region);
            side.regions.len() - 1
        })
    }

    fn track(&mut self, region: usize, value: usize) {
        self.both(|side| side.runtime.region_add(side.regions[region], side.objects[value], false));
    }

    fn adopt(&mut self, region: usize, value: usize) {
        self.both(|side| side.runtime.region_add(side.regions[region], side.objects[value], true));
    }

    fn transfer(&mut self, from: usize, to: usize, value: usize) {
        self.both(|side| side.runtime.region_transfer(side.regions[from], side.regions[to], side.objects[value]));
    }

    fn close(&mut self, region: usize, keep: &[usize]) {
        self.both(|side| side.close(region, keep));
    }

    /// A chain of `links` Nodes, each with its own Res, built free; the head's index.
    fn chain(&mut self, links: usize, below: Option<usize>) -> usize {
        let mut rest = below;
        for _ in 0..links {
            let r = self.res();
            rest = Some(self.node(r, rest, None));
        }
        rest.expect("links")
    }

    /// `chain`, returned by a call: built in a callee region that closes keeping it.
    fn returned_chain(&mut self, links: usize, below: Option<usize>) -> usize {
        let callee = self.region();
        let head = self.chain(links, below);
        self.track(callee, head);
        self.close(callee, &[head]);
        head
    }

    fn packets(&self) -> usize {
        self.on.runtime.resources.packets.len()
    }

    fn token_of(&self, object: usize) -> Option<Word> {
        match self.on.runtime.raw_owner(self.on.objects[object]) {
            Some(Owner::Packet(token)) => Some(token),
            _ => None,
        }
    }

    fn walk_steps(&self) -> u64 {
        self.on.stat(WALK_STEPS_STAT)
    }

    fn with_stats(&mut self) {
        self.on.runtime.stats = Some(Box::default());
    }
}

/// A callee's close that keeps a big graph forms a packet; a caller that tracks the result lists the packet, a
/// close that keeps it keeps it whole, and a close that does not dissolves it and destroys every member in reverse
/// creation order, as without packets.
#[test]
fn a_returned_chain_travels_as_one_packet() {
    let mut twin = Twin::new();
    twin.with_stats();
    let head = twin.returned_chain(10, None);
    assert_eq!(twin.packets(), 1, "the callee's close formed a packet");
    let token = twin.token_of(head).expect("the head is a member");
    let caller = twin.region();
    let before = twin.walk_steps();
    twin.track(caller, head);
    assert_eq!(twin.walk_steps() - before, 1, "the track takes the packet at its root");
    assert_eq!(twin.on.runtime.region_len(twin.on.regions[caller]), 1, "one entry: the token");
    // The caller wraps it and returns the wrapper: the packet absorbs the new link.
    let r = twin.res();
    let top = twin.node(r, Some(head), None);
    twin.track(caller, r);
    twin.track(caller, top);
    let before = twin.walk_steps();
    twin.close(caller, &[top]);
    assert!(twin.walk_steps() - before < 10, "the keep walk took the packet whole: {}", twin.walk_steps() - before);
    assert_eq!(twin.token_of(top), Some(token), "the packet absorbed the new link");
    assert_eq!(twin.token_of(r), Some(token));
    // The outermost scope does not keep it: every member dies, newest first.
    let outer = twin.region();
    twin.track(outer, top);
    twin.close(outer, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 11);
    assert_eq!(twin.packets(), 0, "dissolved before its destroys");
    assert_eq!(twin.on.stat(PACKETS_DISSOLVED_STAT), 1);
}

/// Adopting the root owns the packet whole; a transfer moves it whole; the owning region's close destroys it.
#[test]
fn adopt_and_transfer_move_a_packet_whole() {
    let mut twin = Twin::new();
    let head = twin.returned_chain(9, None);
    let token = twin.token_of(head).expect("a packet");
    let inner = twin.region();
    let outer = twin.region();
    twin.adopt(inner, head);
    assert_eq!(twin.on.runtime.resources.packets[&token].owner, Owner::Region(twin.on.regions[inner]));
    twin.transfer(inner, outer, head);
    assert_eq!(twin.on.runtime.resources.packets[&token].owner, Owner::Region(twin.on.regions[outer]));
    twin.close(inner, &[]);
    assert!(twin.on.destroys().is_empty(), "the inner region owns none of it any more");
    twin.close(outer, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 9);
}

/// A step region adopts the accumulator (a packet's root), makes a new link that reaches it and closes keeping
/// the new link (the shape of a reduce that owns each step's accumulator): the packet is owned by the step, kept
/// whole, set free and absorbs the link, so each step costs the same.
#[test]
fn a_step_that_adopts_the_accumulator_and_keeps_the_new_link_stays_linear() {
    let mut twin = Twin::new();
    twin.with_stats();
    let mut accumulator = twin.returned_chain(8, None);
    let mut costs = Vec::new();
    for _ in 0..40 {
        let step = twin.region();
        let before = twin.walk_steps();
        twin.adopt(step, accumulator);
        let r = twin.res();
        twin.adopt(step, r);
        let link = twin.node(r, Some(accumulator), None);
        twin.track(step, link);
        twin.close(step, &[link]);
        costs.push(twin.walk_steps() - before);
        accumulator = link;
    }
    assert_eq!(twin.packets(), 1);
    assert!(costs.iter().all(|&cost| cost == costs[0]), "every step costs the same: {costs:?}");
    let last = twin.region();
    twin.adopt(last, accumulator);
    twin.close(last, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 48);
}

/// A member's subgraph kept on its own (a tail of the chain): the walk meets a member that is not the root, so the
/// packet dissolves and the close keeps exactly that tail.
#[test]
fn keeping_a_sub_chain_dissolves_the_packet() {
    let mut twin = Twin::new();
    twin.with_stats();
    let tail = twin.returned_chain(8, None);
    let head = twin.returned_chain(8, Some(tail));
    assert_eq!(twin.packets(), 1);
    let whole = twin.token_of(head).expect("a packet");
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[tail]);
    assert_eq!(twin.on.stat(PACKETS_DISSOLVED_STAT), 1, "the keep walk met a member below the root");
    assert_eq!(twin.on.destroys().lines().count(), 8, "the head's eight links die, the tail's live");
    // The tail, kept alone, is a packet of its own now.
    let token = twin.token_of(tail).expect("a new packet");
    assert_ne!(token, whole);
    assert_eq!(twin.on.runtime.resources.packets[&token].root, twin.on.objects[tail]);
}

/// The frontier: a region owns an older resource a member reaches (borrowed when the packet formed). A close of
/// that region keeping the root must keep it too: the whole-packet walk goes on from where the members reach out.
#[test]
fn a_kept_packet_keeps_what_its_members_reach_in_the_region() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let older = twin.res();
    twin.adopt(scope, older);
    let shared = twin.node(older, None, None);
    twin.adopt(scope, shared);
    let head = twin.returned_chain(9, Some(shared));
    assert!(twin.token_of(head).is_some());
    assert!(twin.token_of(shared).is_none(), "owned by the scope: outside the packet");
    twin.track(scope, head);
    twin.close(scope, &[head]);
    assert!(twin.on.destroys().is_empty(), "the older resource is kept with the chain");
    assert_eq!(twin.token_of(shared), twin.token_of(head), "and absorbed now that it is free");
}

/// What a member reaches outside the packet becomes free after the packet formed (its owner closed keeping it):
/// a track of the root must take it too.
#[test]
fn an_outside_identity_set_free_later_is_found_through_the_frontier() {
    let mut twin = Twin::new();
    let holder = twin.region();
    let older = twin.res();
    twin.adopt(holder, older);
    let head = twin.returned_chain(9, None);
    let r = twin.res();
    let top = twin.node(r, Some(head), Some(older));
    let wrapper = twin.region();
    twin.track(wrapper, top);
    twin.close(wrapper, &[top]);
    assert_eq!(twin.token_of(top), twin.token_of(head), "absorbed");
    assert!(twin.token_of(older).is_none());
    // The holder lets the older resource go free.
    twin.close(holder, &[older]);
    let scope = twin.region();
    twin.track(scope, top);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 11, "the chain, the new link and the freed resource");
}

/// A region tracked a member one by one before the packet took it in, and that member reaches others: a tracking
/// walk stops there, so the packet is not listed whole (the walk decides, after a dissolve).
#[test]
fn a_region_holding_a_member_that_reaches_others_tracks_by_walking() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let r = twin.res();
    let inner = twin.node(r, None, None);
    twin.track(scope, inner);
    let callee = twin.region();
    let head = twin.chain(9, Some(inner));
    twin.track(callee, head);
    twin.close(callee, &[head]);
    assert_eq!(twin.token_of(inner), twin.token_of(head), "the callee's close took the tracked node in");
    twin.track(scope, head);
    assert_eq!(twin.packets(), 0, "dissolved: the scope holds a member that reaches another");
    twin.close(scope, &[]);
}

/// #1253: a destroy that runs while a close keeps a packet reaches one of its members (newer than the destroyed
/// resource) through a late edge and hands it to a region of its own. The close keeps that member until its
/// destroys have run, so the destroy's region cannot take it: only the resource made between the halves dies (0.7.1
/// set kept identities free before older destroys and lost the member).
#[test]
fn a_destroy_cannot_take_a_member_of_a_packet_its_close_keeps() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let low = twin.returned_chain(5, None);
    let doomed = twin.res();
    let head = twin.returned_chain(5, Some(low));
    assert!(twin.token_of(head).is_some());
    // The doomed resource's destroy reaches a newer member through a late edge and adopts it into its own region.
    let newer = head - 1;
    twin.both(|side| {
        let (doomed, newer) = (side.objects[doomed], side.objects[newer]);
        side.runtime.heap.set_field(doomed, 1, newer);
    });
    twin.adopt(scope, head);
    twin.adopt(scope, doomed);
    twin.close(scope, &[head]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "the resource made between the halves; the member stays kept");
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1 + 10, "the kept chain dies later, whole");
}

/// A pin on a member (a message another owner keeps) takes it out of its packet: the packet dissolves first.
#[test]
fn a_pin_on_a_member_dissolves_its_packet() {
    let mut twin = Twin::new();
    let head = twin.returned_chain(9, None);
    let holder = twin.region();
    let pinned = 3;
    twin.both(|side| {
        let identity = side.objects[pinned];
        let holder = side.regions[holder];
        side.runtime.pin(identity, holder);
    });
    assert_eq!(twin.packets(), 0);
    assert_ne!(twin.on.runtime.heap.header_of(twin.on.objects[pinned]) & heap::PINNED, 0);
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
}

/// A Future's cache owns a packet; the Future dies in a region, which takes its cache's identities as rehomed
/// ones: the cache's packets dissolve into it first (no rehomed member), and every member is destroyed there.
#[test]
fn a_dying_futures_cache_dissolves_its_packets() {
    let mut twin = Twin::new();
    let head = twin.returned_chain(9, None);
    let future = twin.both(|side| {
        let five = side.runtime.heap.int(5);
        let frame = side.runtime.future_new(2, &[five]);
        side.keep(frame)
    });
    let cache = twin.region();
    twin.adopt(cache, head);
    twin.both(|side| {
        let (frame, cache) = (side.objects[future], side.regions[cache]);
        side.runtime.set_held(frame, crate::tasks::Held::Owned, cache);
    });
    let scope = twin.region();
    twin.adopt(scope, future);
    twin.close(scope, &[]);
    assert_eq!(twin.packets(), 0);
    assert_eq!(twin.on.destroys().lines().count(), 9);
}

/// Taking a Future's outcome sets the packet its cache owns free whole.
#[test]
fn taking_an_outcome_sets_its_packet_free_whole() {
    let mut twin = Twin::new();
    let head = twin.returned_chain(9, None);
    let token = twin.token_of(head).expect("a packet");
    let future = twin.both(|side| {
        let five = side.runtime.heap.int(5);
        let frame = side.runtime.future_new(2, &[five]);
        side.keep(frame)
    });
    let cache = twin.region();
    twin.adopt(cache, head);
    twin.both(|side| {
        let (frame, cache) = (side.objects[future], side.regions[cache]);
        side.runtime.set_held(frame, crate::tasks::Held::Owned, cache);
        side.runtime.take_outcome(frame);
    });
    assert_eq!(twin.on.runtime.resources.packets[&token].owner, Owner::Free);
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 9);
}

/// Two returned sub-results under one new node: the larger packet absorbs the smaller, whose listing keeps what it
/// tracked.
#[test]
fn the_larger_packet_absorbs_the_smaller() {
    let mut twin = Twin::new();
    let left = twin.returned_chain(12, None);
    let right = twin.returned_chain(9, None);
    assert_eq!(twin.packets(), 2);
    let scope = twin.region();
    twin.track(scope, right);
    let r = twin.res();
    let top = twin.node(r, Some(left), Some(right));
    let maker = twin.region();
    twin.track(maker, top);
    twin.close(maker, &[top]);
    assert_eq!(twin.packets(), 1);
    assert_eq!(twin.token_of(right), twin.token_of(left));
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 9, "the scope destroys what it tracked of the smaller one");
    // Those members died one by one: their packet dissolved first, so a later close of the rest destroys no
    // member twice.
    let after = twin.region();
    twin.track(after, top);
    twin.close(after, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 9 + 13);
}

/// A region listed a packet; the packet grew in another close (absorbing a new link above it). The region still
/// holds only what it tracked: closing it destroys the old members, not the new link.
#[test]
fn a_listing_keeps_what_it_tracked_when_its_packet_grows() {
    let mut twin = Twin::new();
    let head = twin.returned_chain(9, None);
    let scope = twin.region();
    twin.track(scope, head);
    let r = twin.res();
    let top = twin.node(r, Some(head), None);
    let wrapper = twin.region();
    twin.track(wrapper, top);
    twin.close(wrapper, &[top]);
    assert_eq!(twin.token_of(top), twin.token_of(head));
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 9, "the new link's resource is not the scope's");
}

/// A region tracked a resource alone; a callee took it into a packet; the region keeps the packet's root: the
/// resource it holds as an entry of its own is kept with the packet.
#[test]
fn a_member_tracked_alone_is_kept_with_its_packet() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let r = twin.res();
    twin.track(scope, r);
    let head = twin.chain(8, None);
    let top = twin.node(r, Some(head), None);
    let callee = twin.region();
    twin.track(callee, top);
    twin.close(callee, &[top]);
    assert_eq!(twin.token_of(r), twin.token_of(top), "the callee's packet took the tracked resource in");
    twin.track(scope, top);
    assert!(twin.token_of(top).is_some(), "a held leaf hides nothing: listed whole");
    twin.close(scope, &[top]);
    assert!(twin.on.destroys().is_empty());
}

/// The collector keeps a packet while its token or any member lives, and forgets it with the last of them.
#[test]
fn a_packet_lives_while_a_member_does() {
    let mut side = Side::new(true);
    let mut members = Vec::new();
    let mut rest = side.end;
    for _ in 0..9 {
        let r = side.runtime.heap.object_new(0, &[7, side.end]);
        side.runtime.created(0, r);
        let node = side.runtime.heap.object_new(1, &[r, rest, side.end]);
        side.runtime.created_built(1, node);
        members.push(node);
        rest = node;
        side.runtime.roots.push((node, Repr::Ref));
    }
    let callee = side.runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
    side.runtime.region_add(callee, rest, false);
    side.objects.push(rest);
    side.regions.push(callee);
    side.close(0, &[0]);
    let Some(Owner::Packet(token)) = side.runtime.raw_owner(rest) else { panic!("a packet") };
    side.runtime.roots.clear();
    side.runtime.roots.push((side.end, Repr::Ref));
    side.runtime.roots.push((members[2], Repr::Ref));
    let collect = |side: &mut Side| {
        let packets = &side.runtime.resources.packets;
        let roots: Vec<(Word, Repr)> = side.runtime.roots.clone();
        side.runtime.heap.collect_with(|visit| roots.iter().for_each(|&(w, r)| visit(w, r)),
            |marked, visit| Runtime::packet_ephemerons(packets, marked, visit));
        let released = side.runtime.heap.take_released();
        side.runtime.resources.forget(&released);
    };
    collect(&mut side);
    assert!(side.runtime.resources.packets.contains_key(&token), "a member below the root keeps it");
    assert_eq!(side.runtime.owner_of(members[2]), Some(Owner::Free));
    side.runtime.roots.pop();
    collect(&mut side);
    assert!(!side.runtime.resources.packets.contains_key(&token), "forgotten with its members");
}

/// M1: a destroy that runs while a region closes keeping a packet it owns transfers one of the packet's members
/// (below the root) out of that region: the transfer's walk dissolves the packet in the middle of the loop. The
/// members the region now holds one by one are still kept: they go free with the close, not destroyed by it.
#[test]
fn a_packet_dissolved_while_its_close_runs_stays_kept() {
    let mut twin = Twin::new();
    twin.with_stats();
    let scope = twin.region();
    let doomed = twin.both(|side| {
        let mover = side.runtime.heap.object_new(3, &[side.end, side.spare]);
        side.runtime.created(3, mover);
        side.keep(mover)
    });
    let head = twin.returned_chain(6, None);
    let middle = head - 4;
    twin.both(|side| {
        let (doomed, middle, home) = (side.objects[doomed], side.objects[middle], side.regions[scope]);
        side.runtime.heap.set_field(doomed, 0, middle);
        side.runtime.heap.set_field(doomed, 1, home);
    });
    twin.adopt(scope, head);
    twin.adopt(scope, doomed);
    twin.close(scope, &[head]);
    assert_eq!(twin.on.stat(PACKETS_DISSOLVED_STAT), 1, "the destroy's transfer dissolved the kept packet");
    // The mover and the four links it took (with their resources) die; the rest stays kept.
    assert_eq!(twin.on.destroys().lines().count(), 1 + 4);
    assert!(twin.on.runtime.resources.dissolved.is_empty(), "forgotten when no region closes");
    let after = twin.region();
    twin.track(after, head);
    twin.close(after, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1 + 6);
}

/// M2: a region that tracks many packets (results gathered in one scope) decides for each whether it holds members
/// one by one by looking at the smaller side: the packet's members, not the whole region.
#[test]
fn tracking_many_packets_into_one_region_stays_linear() {
    let mut twin = Twin::new();
    twin.with_stats();
    let scope = twin.region();
    let mut cost = Vec::new();
    for count in [40, 160] {
        let before = twin.on.stat(PACKET_SCANS_STAT);
        for _ in 0..count {
            let head = twin.returned_chain(4, None);
            twin.track(scope, head);
        }
        cost.push(twin.on.stat(PACKET_SCANS_STAT) - before);
    }
    assert!(twin.packets() >= 200);
    assert!(cost[1] <= cost[0] * 5, "scans for 40 and 160 more packets: {cost:?}");
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 200 * 4);
}

/// Should-fix: a token a region lists again after its packet took in older members makes the region's cached
/// oldest serial older too (a walk through the region compares summaries with it).
#[test]
fn listing_a_grown_packet_again_refreshes_the_regions_oldest() {
    let mut twin = Twin::new();
    let older = twin.returned_chain(5, None);
    let head = twin.returned_chain(5, None);
    // Newer resources fill the inline slots, so the head's token lands in the overflow with its cached oldest.
    let scope = twin.region();
    for _ in 0..REGION_SLOTS + 1 {
        let r = twin.res();
        twin.adopt(scope, r);
    }
    twin.track(scope, head);
    // A wrapper over both: the head's packet absorbs the older one.
    let r = twin.res();
    let top = twin.node(r, Some(head), Some(older));
    let wrapper = twin.region();
    twin.track(wrapper, top);
    twin.close(wrapper, &[top]);
    twin.track(scope, top);
    let runtime = &twin.on.runtime;
    let token = twin.token_of(top).expect("a packet");
    assert!(runtime.region_oldest(twin.on.regions[scope]) <= runtime.resources.packets[&token].lo);
    twin.close(scope, &[]);
}

/// The step-owned reduce of #1249's next step: a persistent result region adopts each step's value; the next step
/// transfers the accumulator from it into its own region, makes a link that reaches it and closes keeping the
/// link. The first steps are single identities the result region holds one by one; once the links form a packet,
/// adopt, transfer and keep take it whole and every step costs the same.
#[test]
fn a_step_owned_reduce_by_transfer_and_adopt_is_linear() {
    let mut twin = Twin::new();
    twin.with_stats();
    let result = twin.region();
    let r = twin.res();
    let mut accumulator = twin.node(r, None, None);
    twin.adopt(result, accumulator);
    let mut costs = Vec::new();
    for _ in 0..60 {
        let before = twin.walk_steps();
        let step = twin.region();
        twin.transfer(result, step, accumulator);
        let r = twin.res();
        twin.adopt(step, r);
        let link = twin.node(r, Some(accumulator), None);
        twin.track(step, link);
        twin.close(step, &[link]);
        twin.adopt(result, link);
        costs.push(twin.walk_steps() - before);
        accumulator = link;
    }
    assert_eq!(twin.on.stat(PACKETS_DISSOLVED_STAT), 0, "never taken apart");
    let settled = &costs[10..];
    assert!(settled.iter().all(|&cost| cost == settled[0]), "every step costs the same once a packet formed: {costs:?}");
    twin.close(result, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 61);
}

/// #1253: a close keeps a value it only tracks (a call's result it never bound: free, with its packet). A destroy
/// it runs reaches one of the value's resources through a late edge and adopts it: the close owns what it keeps
/// while its destroys run, so the destroy's region cannot take it; the value goes free afterwards, whole.
#[test]
fn a_tracked_value_a_close_keeps_is_its_own_while_its_destroys_run() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let doomed = twin.res();
    let head = twin.returned_chain(6, None);
    twin.adopt(scope, doomed);
    twin.track(scope, head);
    assert!(twin.token_of(head).is_some(), "tracked whole, free");
    // The edge is written after the adds, as an Atomic's holder would be.
    let newer = head - 1;
    twin.both(|side| {
        let (doomed, newer) = (side.objects[doomed], side.objects[newer]);
        side.runtime.heap.set_field(doomed, 1, newer);
    });
    twin.close(scope, &[head]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "only the doomed resource; the kept chain stays whole");
    assert_eq!(twin.on.runtime.owner_of(twin.on.objects[head]), Some(Owner::Free), "free again after the close");
    let after = twin.region();
    twin.track(after, head);
    twin.close(after, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1 + 6);
}

/// #1253: a kept resource the closing region owns lies between two that die: the newest dies first, then the
/// oldest's destroy reaches the kept one through a late edge and adopts it. The kept one stays the region's until
/// every destroy has run, so it survives both.
#[test]
fn a_kept_resource_between_two_destroys_stays_kept() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let oldest = twin.res();
    let kept = twin.res();
    let newest = twin.res();
    for object in [oldest, kept, newest] {
        twin.adopt(scope, object);
    }
    twin.both(|side| {
        let (oldest, kept) = (side.objects[oldest], side.objects[kept]);
        side.runtime.heap.set_field(oldest, 1, kept);
    });
    twin.close(scope, &[kept]);
    assert_eq!(twin.on.destroys().lines().count(), 2, "the newest and the oldest; the kept one lives");
    assert_eq!(twin.on.runtime.owner_of(twin.on.objects[kept]), Some(Owner::Free));
}

/// A chain whose links each borrow a distinct resource an outer scope owns, built by returns (#1254): the frontier
/// grows by one entry a link, and the walks skip it while nothing in it can be found (sealed, and no entry of the
/// walk's region old enough), so each link costs the same.
fn borrowing_chain(twin: &mut Twin, outer: usize, links: usize) -> (usize, Vec<u64>) {
    let mut costs = Vec::new();
    let mut head: Option<usize> = None;
    for _ in 0..links {
        let borrowed = twin.res();
        twin.adopt(outer, borrowed);
        let before = twin.walk_steps();
        let callee = twin.region();
        if let Some(head) = head {
            twin.track(callee, head);
        }
        let r = twin.res();
        twin.adopt(callee, r);
        let link = twin.node(r, head, Some(borrowed));
        twin.track(callee, link);
        twin.close(callee, &[link]);
        costs.push(twin.walk_steps() - before);
        head = Some(link);
    }
    (head.expect("links"), costs)
}

/// #1254: the frontier of a growing chain of borrowing links is skipped: every link costs the same walk steps.
#[test]
fn a_chain_of_borrowing_links_skips_its_frontier() {
    let mut twin = Twin::new();
    twin.with_stats();
    let outer = twin.region();
    let (head, costs) = borrowing_chain(&mut twin, outer, 60);
    let settled = &costs[10..];
    assert!(settled.iter().all(|&cost| cost == settled[0]), "every link costs the same: {costs:?}");
    let token = twin.token_of(head).expect("a packet");
    assert_eq!(twin.on.runtime.resources.packets[&token].frontier.len(), 60, "one borrowed resource a link");
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 60, "the links' own resources");
    twin.close(outer, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 120);
}

/// #1254: the outer scope lets the borrowed resources go (keeps them, so they are free) after the chain carried its
/// frontier over many links: the seal breaks, and a track of the chain takes them too, as walking it would.
#[test]
fn a_carried_frontier_set_free_is_walked_again() {
    let mut twin = Twin::new();
    twin.with_stats();
    let outer = twin.region();
    let (head, _) = borrowing_chain(&mut twin, outer, 20);
    let borrowed: Vec<usize> = (0..20).map(|link| link * 3).collect();
    twin.close(outer, &borrowed);
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 40, "the links' resources and the freed borrowed ones");
}

/// #1254: a close of the region that owns the borrowed resources, keeping the chain: its entries are old enough to
/// be in the frontier, so the walk takes the frontier and keeps them (they are not destroyed with the region).
#[test]
fn a_close_of_the_frontiers_owner_keeping_the_chain_walks_the_frontier() {
    let mut twin = Twin::new();
    let outer = twin.region();
    let (head, _) = borrowing_chain(&mut twin, outer, 20);
    twin.track(outer, head);
    twin.close(outer, &[head]);
    assert!(twin.on.destroys().is_empty(), "every borrowed resource is reached from the kept chain");
}

/// #1254: an unrelated old resource set free unseals every packet; the next walk verifies the frontier once (its 12
/// entries, counted in `PACKET_RESEALS_STAT`), seals it again and skips it from then on: further walks verify nothing.
#[test]
fn an_unseal_is_followed_by_one_verification() {
    let mut twin = Twin::new();
    twin.with_stats();
    let early = twin.region();
    let old = twin.res();
    twin.adopt(early, old);
    let outer = twin.region();
    let (head, _) = borrowing_chain(&mut twin, outer, 12);
    let token = twin.token_of(head).expect("a packet");
    twin.close(early, &[old]);
    assert_ne!(twin.on.runtime.resources.packets[&token].sealed, Some(twin.on.runtime.resources.seal_epoch));
    let before = twin.on.stat(PACKET_RESEALS_STAT);
    let scope = twin.region();
    twin.track(scope, head);
    assert_eq!(twin.on.runtime.resources.packets[&token].sealed, Some(twin.on.runtime.resources.seal_epoch));
    assert_eq!(twin.on.stat(PACKET_RESEALS_STAT) - before, 12, "one verification of the 12 frontier entries");
    for _ in 0..5 {
        let again = twin.region();
        twin.track(again, head);
        twin.close(again, &[head]);
    }
    assert_eq!(twin.on.stat(PACKET_RESEALS_STAT) - before, 12, "sealed again: no further verification");
    twin.close(scope, &[]);
}

/// #1254: a frontier entry that is a summarized container (a big array of resources another scope owns) loses its
/// summary when they are set free: the frontier is walked again and a track takes them.
#[test]
fn a_frontier_container_that_loses_its_summary_is_walked_again() {
    let mut twin = Twin::new();
    let holder = twin.region();
    let items: Vec<usize> = (0..SUMMARY_STEPS).map(|_| twin.res()).collect();
    let array = twin.both(|side| {
        let words: Vec<Word> = items.iter().map(|&item| side.objects[item]).collect();
        let array = side.runtime.heap.allocate_array(Repr::Ref, &words);
        side.keep(array)
    });
    twin.adopt(holder, array);
    assert_ne!(twin.on.runtime.heap.header_of(twin.on.objects[array]) & heap::SUMMARY, 0, "summarized");
    let callee = twin.region();
    let mut head: Option<usize> = None;
    for _ in 0..6 {
        let r = twin.res();
        head = Some(twin.node(r, head, Some(array)));
    }
    let head = head.expect("links");
    twin.track(callee, head);
    twin.close(callee, &[head]);
    let token = twin.token_of(head).expect("a packet");
    assert_eq!(twin.on.runtime.resources.packets[&token].frontier.len(), 1, "the array");
    twin.close(holder, &[array]);
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 6 + SUMMARY_STEPS);
}

/// #1254: the region that owns the resources of a summarized container in the frontier closes keeping the chain: its
/// entries are older than the summary, so the walk enters the container and keeps them.
#[test]
fn a_close_that_owns_what_a_frontier_container_holds_walks_into_it() {
    let mut twin = Twin::new();
    let holder = twin.region();
    let items: Vec<usize> = (0..SUMMARY_STEPS).map(|_| twin.res()).collect();
    let array = twin.both(|side| {
        let words: Vec<Word> = items.iter().map(|&item| side.objects[item]).collect();
        let array = side.runtime.heap.allocate_array(Repr::Ref, &words);
        side.keep(array)
    });
    twin.adopt(holder, array);
    let callee = twin.region();
    let mut head: Option<usize> = None;
    for _ in 0..6 {
        let r = twin.res();
        head = Some(twin.node(r, head, Some(array)));
    }
    let head = head.expect("links");
    twin.track(callee, head);
    twin.close(callee, &[head]);
    assert!(twin.token_of(head).is_some());
    twin.track(holder, head);
    twin.close(holder, &[head]);
    assert!(twin.on.destroys().is_empty(), "the container's resources are kept with the chain");
}

/// #1254: a borrowed resource moves to another region after the chain sealed its frontier; that region's close keeping
/// the chain must keep it (the owner change unseals the frontier, whose owners are noted again).
#[test]
fn a_frontier_identity_that_changes_owner_is_walked_again() {
    let mut twin = Twin::new();
    let outer = twin.region();
    let (head, _) = borrowing_chain(&mut twin, outer, 12);
    let other = twin.region();
    twin.transfer(outer, other, 0);
    twin.track(other, head);
    twin.close(other, &[head]);
    assert!(twin.on.destroys().is_empty(), "the moved resource is reached from the kept chain");
}

/// #1254: a link borrows the root of another packet; that packet moves to another region (whole) after the chain
/// sealed its frontier; that region's close keeping the chain keeps the borrowed packet too.
#[test]
fn a_frontier_packet_that_changes_owner_is_walked_again() {
    let mut twin = Twin::new();
    let outer = twin.region();
    let lent = twin.returned_chain(5, None);
    twin.adopt(outer, lent);
    let callee = twin.region();
    let mut head: Option<usize> = None;
    for _ in 0..6 {
        let r = twin.res();
        head = Some(twin.node(r, head, Some(lent)));
    }
    let head = head.expect("links");
    twin.track(callee, head);
    twin.close(callee, &[head]);
    assert_ne!(twin.token_of(head), twin.token_of(lent));
    let other = twin.region();
    twin.transfer(outer, other, lent);
    twin.track(other, head);
    twin.close(other, &[head]);
    assert!(twin.on.destroys().is_empty(), "the lent packet is reached from the kept chain");
}

/// #1254: a destroy that runs in the close forming a packet sets one of the new frontier's identities free (moves it
/// out of its owner into a region of its own and leaves keeping it). The packet's frontier is verified when it forms,
/// so it starts unsealed, and a track of the chain then takes the freed identity, as a walk would.
#[test]
fn a_frontier_entry_freed_while_its_packet_forms_is_walked() {
    let mut twin = Twin::new();
    let outer = twin.region();
    let borrowed = twin.res();
    twin.adopt(outer, borrowed);
    let callee = twin.region();
    let releaser = twin.both(|side| {
        let releaser = side.runtime.heap.object_new(4, &[side.end, side.spare]);
        side.runtime.created(4, releaser);
        side.keep(releaser)
    });
    twin.adopt(callee, releaser);
    let mut head: Option<usize> = None;
    for _ in 0..6 {
        let r = twin.res();
        head = Some(twin.node(r, head, Some(borrowed)));
    }
    let head = head.expect("links");
    twin.track(callee, head);
    twin.both(|side| {
        let (releaser, borrowed, outer) = (side.objects[releaser], side.objects[borrowed], side.regions[outer]);
        side.runtime.heap.set_field(releaser, 0, borrowed);
        side.runtime.heap.set_field(releaser, 1, outer);
    });
    twin.close(callee, &[head]);
    assert!(twin.token_of(head).is_some(), "a packet formed");
    assert_eq!(twin.on.runtime.owner_of(twin.on.objects[borrowed]), Some(Owner::Free), "the destroy set it free");
    let scope = twin.region();
    twin.track(scope, head);
    twin.close(scope, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1 + 6 + 1, "the releaser, the links' resources, the freed one");
}

/// #1252: a running Future its scope's close leaves to the root borrows a resource another region owns: it pins it
/// (a lent pin, its keeper the root). The root closes the Future at shutdown (it does not run any more there): its pins
/// go with it, so the lending region then destroys its resource itself. Without that the pin would hand the resource
/// to the closed root, and nothing would destroy it.
#[test]
fn a_lent_future_the_root_closes_releases_its_pins() {
    let mut twin = Twin::new();
    let lender = twin.region();
    let lent = twin.res();
    twin.adopt(lender, lent);
    let future = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[lent]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    let scope = twin.region();
    twin.adopt(scope, future);
    twin.close(scope, &[]);
    assert!(twin.on.runtime.resources.lent_holders.contains_key(&twin.on.objects[future]), "the Future survived, lending");
    assert!(twin.on.runtime.resources.pins.contains_key(&twin.on.objects[lent]), "the borrowed resource is pinned");
    twin.both(|side| side.close_root());
    assert!(twin.on.runtime.resources.lent_holders.is_empty(), "closed: its pins went");
    twin.close(lender, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "the lender destroys its resource");
}

// ---- #1311, #1345 (option B′, Fable's design) -----------------------------------------------------------------------

/// A Future (`lent`, of one argument) made in `side` with `argument`, in `state`.
fn future_of(twin: &mut Twin, argument: usize, state: u64) -> usize {
    twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[argument]]);
        crate::tasks::set(frame, crate::tasks::STATE, state);
        side.keep(frame)
    })
}

/// #1311: `owns_region` follows a Future's private regions and, through what they own, the private regions of the
/// Futures there; a plain object owns no region, and ownership does not run upwards.
#[test]
fn a_future_owns_its_inputs_and_what_they_own_but_not_the_reverse() {
    let mut twin = Twin::new();
    let res = twin.res();
    let outer = future_of(&mut twin, res, crate::tasks::COLD);
    let inner = future_of(&mut twin, res, crate::tasks::COLD);
    let side = &mut twin.on;
    let (outer, inner, res) = (side.objects[outer], side.objects[inner], side.objects[res]);
    let outer_inputs = side.runtime.frame_inputs(outer);
    let inner_inputs = side.runtime.frame_inputs(inner);
    side.runtime.set_owner(inner, Owner::Region(outer_inputs));
    side.runtime.region_push(outer_inputs, inner);
    assert!(side.runtime.owns_region(outer, outer_inputs), "its own inputs");
    assert!(side.runtime.owns_region(outer, inner_inputs), "the inputs of a Future its inputs own");
    assert!(!side.runtime.owns_region(inner, outer_inputs), "not the region that owns it");
    assert!(!side.runtime.owns_region(res, outer_inputs), "a plain object owns no region");
}

/// #1311 (G3): a Future X lent to a running child whose keeper is X's own inputs region (the shape of a group its own
/// child borrows: the child's keeper is the group's packet). When X's owner closes, the pin is dropped and X closes
/// with its owner; honouring it would make X the owner of itself, and nothing would ever close X.
#[test]
fn a_lent_pin_whose_keeper_the_identity_owns_is_dropped() {
    let mut twin = Twin::new();
    let lender = twin.region();
    let res = twin.res();
    let owner = future_of(&mut twin, res, crate::tasks::COLD);
    twin.adopt(lender, owner);
    let child = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[owner]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    let scope = twin.region();
    twin.adopt(scope, child);
    twin.both(|side| {
        let (child, owner) = (side.objects[child], side.objects[owner]);
        let keeper = side.runtime.frame_inputs(owner);
        let scope = side.regions[scope];
        side.runtime.lend_survivor(child, scope, keeper, true, None);
    });
    let on = &twin.on;
    assert!(on.runtime.resources.pins.contains_key(&on.objects[owner]), "the child pins the Future it borrows");
    twin.close(lender, &[]);
    assert_eq!(twin.on.runtime.owner_of(twin.on.objects[owner]), Some(Owner::Dead), "closed with its owner");
}

/// Pins marked to last until the child closes (`until_closed`: a finished child's result pins, #1346) stay when it
/// ends and go when it closes. Any other child's pins go when it ends (#1252), since #1358 (variant C) also those of a
/// child that passed #1311's gate.
#[test]
fn pins_marked_until_closed_last_past_the_childs_end() {
    let mut twin = Twin::new();
    let lender = twin.region();
    let lent = twin.res();
    twin.adopt(lender, lent);
    let child = future_of(&mut twin, lent, crate::tasks::RUNNING);
    let scope = twin.region();
    twin.adopt(scope, child);
    twin.close(scope, &[]);
    assert!(twin.on.runtime.resources.pins.contains_key(&twin.on.objects[lent]), "the running child pins what it borrows");
    twin.both(|side| {
        let holder = side.runtime.resources.lent_holders[&side.objects[child]];
        side.runtime.resources.lent_keepers.get_mut(&holder).expect("lent").until_closed = true;
        side.runtime.release_lent_ended(side.objects[child]);
    });
    assert!(twin.on.runtime.resources.pins.contains_key(&twin.on.objects[lent]), "kept past its end");
    twin.both(|side| { side.runtime.release_lent(side.objects[child]); });
    assert!(!twin.on.runtime.resources.pins.contains_key(&twin.on.objects[lent]), "released when it closes");
}

/// #1345 (G4): a node a running child borrows is pinned while its owner (a callee) returns it; the caller drops the
/// result, so it is free when the caller's region closes. The pin hands it to the child's keeper (the root) with
/// the resource it holds: nothing dies under the child, and the root destroys both, the node first.
#[test]
fn a_free_pinned_identity_goes_to_the_keeper_with_what_it_reaches() {
    let mut twin = Twin::new();
    let callee = twin.region();
    let res = twin.res();
    let node = twin.node(res, None, None);
    twin.adopt(callee, node);
    let child = future_of(&mut twin, node, crate::tasks::RUNNING);
    let scope = twin.region();
    twin.adopt(scope, child);
    twin.close(scope, &[]);
    assert!(twin.on.runtime.resources.pins.contains_key(&twin.on.objects[node]), "the child pins the node");
    twin.close(callee, &[node]);
    let caller = twin.region();
    twin.track(caller, node);
    twin.close(caller, &[]);
    assert_eq!(twin.on.destroys(), "", "nothing destroyed under the running child");
    assert_eq!(twin.on.owners()[res], "elsewhere", "the resource went with the node, to the root");
    // The root closer, at shutdown, destroys the resource once.
    twin.both(|side| side.close_root());
    assert_eq!(twin.on.destroys().lines().count(), 1, "{}", twin.on.destroys());
}

/// #1311 (G1, Fable's rake 1): the close keeps `p`, which reaches a returned chain (a packet) at its head and a Future X
/// whose inputs are the child's keeper; the running child reads `q`, which reaches X and the chain below its head.
/// The child's walk meets the packet below its root and dissolves it, outside any destroy loop, so nothing records
/// its members as kept: the gate takes what is kept from the keep walk again, and the chain stays with the close
/// (pinned by the child), with and without packets alike.
#[test]
fn the_gate_keeps_a_kept_packet_the_childs_walk_dissolves() {
    let mut twin = Twin::new();
    let region = twin.region();
    let head = twin.returned_chain(5, None);
    let below = head - 2;
    let res = twin.res();
    let x = future_of(&mut twin, res, crate::tasks::COLD);
    let rp = twin.res();
    let p = twin.node(rp, Some(head), Some(x));
    let rq = twin.res();
    let q = twin.node(rq, Some(below), Some(x));
    twin.adopt(region, x);
    twin.adopt(region, p);
    twin.adopt(region, q);
    let child = future_of(&mut twin, q, crate::tasks::RUNNING);
    twin.adopt(region, child);
    twin.both(|side| {
        let (region, p, x, child) = (side.regions[region], side.objects[p], side.objects[x], side.objects[child]);
        let mut info = packets::WalkInfo::measuring(Vec::new());
        let found = side.runtime.walk(&[p], Some(region), None, side.runtime.resources.packets_on.then_some(&mut info));
        let kept: HashSet<Word> = found.into_iter().chain(info.packets.iter().copied()).collect();
        let keeper = side.runtime.frame_inputs(x);
        side.runtime.lend_survivor(child, region, keeper, true, Some(lent::Closing { keep: &[p], kept: &kept }));
    });
    let owners = twin.on.owners();
    assert_eq!(owners[below], "r0", "the chain stays with the close: {owners:?}");
    assert_eq!(owners[head], "r0", "{owners:?}");
    assert_eq!(owners[q], "elsewhere", "what the close does not keep goes to the keeper: {owners:?}");
    assert!(twin.on.runtime.resources.pins.contains_key(&twin.on.objects[below]), "pinned by the child");
}

/// #1311: a lent pin whose keeper is the region now closing (the child's group drained in this close, and the child
/// is closed here too) is dropped: the region destroys the identity itself. Honouring it would hand the identity to
/// the very region that is closing, after it had passed it, and nothing would destroy it.
#[test]
fn a_lent_pin_whose_keeper_is_the_closing_region_is_dropped() {
    let mut twin = Twin::new();
    let closing = twin.region();
    let res = twin.res();
    twin.adopt(closing, res);
    let child = future_of(&mut twin, res, crate::tasks::DONE);
    twin.both(|side| {
        let (child, res, closing) = (side.objects[child], side.objects[res], side.regions[closing]);
        let spare = side.spare;
        side.runtime.lend_survivor(child, spare, spare, false, None);
        let holder = side.runtime.resources.lent_holders[&child];
        side.runtime.resources.lent_keepers.get_mut(&holder).expect("lent").keeper = closing;
        side.runtime.pin(res, holder);
    });
    twin.close(closing, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "the closing region destroys it: {}", twin.on.destroys());
}

/// #1353 (fix A): a scope that tracks a free value another holder pins owns it (no callee can take it over as a fresh
/// argument); without another holder's pin it only tracks it, and its own pins (`claim_pins`) do not count.
#[test]
fn a_tracked_free_value_another_holder_pins_is_owned_by_the_scope() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let pinned = twin.res();
    let node = twin.node(pinned, None, None);
    let plain = twin.res();
    let own = twin.res();
    let lone = twin.res();
    twin.both(|side| {
        let (node, own, lone, scope) = (side.objects[node], side.objects[own], side.objects[lone], side.regions[scope]);
        let spare = side.spare;
        side.runtime.pin(node, spare);
        side.runtime.pin(lone, spare);
        side.runtime.pin(own, scope);
    });
    twin.track(scope, lone);
    twin.track(scope, node);
    twin.track(scope, plain);
    twin.track(scope, own);
    let owners = twin.on.owners();
    assert_eq!((owners[node].as_str(), owners[pinned].as_str()), ("r0", "r0"), "owned, with what it reaches: {owners:?}");
    assert_eq!(owners[lone], "r0", "a lone identity (no walk) too: {owners:?}");
    assert_eq!(owners[plain], "Free", "{owners:?}");
    assert_eq!(owners[own], "Free", "its own pin does not count: {owners:?}");
}

/// Twin of `lend`'s survivor (#1252) whose argument is Future `inner` of `lent` (f5), both made in one scope: `inner`
/// has finished (DONE with an int) or is still running, `outer` runs. The scope adopts the resource and both Futures
/// and closes; the destroys that close ran.
fn a_survivor_borrowing_a_future_of(done: bool) -> usize {
    let mut twin = Twin::new();
    let scope = twin.region();
    let lent = twin.res();
    twin.adopt(scope, lent);
    let inner = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[lent]]);
        if done {
            crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::DONE);
            crate::tasks::set(frame, crate::tasks::RESULT, 3);
        } else {
            crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        }
        side.keep(frame)
    });
    twin.adopt(scope, inner);
    let outer = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[inner]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    twin.adopt(scope, outer);
    twin.close(scope, &[]);
    assert!(twin.on.runtime.resources.lent_holders.contains_key(&twin.on.objects[outer]), "the survivor went to the root");
    twin.on.destroys().lines().count()
}

/// #1314 (owner's rule, 2026-12-06): a finished Future a survivor borrows reads its receiver no more, so the
/// resource only that receiver names closes with its scope instead of going to the root with the survivor.
#[test]
fn a_resource_only_a_finished_futures_argument_names_closes_with_its_scope() {
    assert_eq!(a_survivor_borrowing_a_future_of(true), 1, "the scope destroys its resource");
}

/// #1314, the other side (Bible 20.9): a Future that can still run reads its argument, so the survivor keeps it.
#[test]
fn a_resource_a_running_futures_argument_names_goes_with_the_survivor() {
    assert_eq!(a_survivor_borrowing_a_future_of(false), 0, "kept for the survivor");
}

// ---- #1354: Futures a keeper takes with a child ------------------------------------------------------------------

/// A Future of `made` (f6, its result a Node) of `argument`, in `state`.
fn made_of(twin: &mut Twin, argument: usize, state: u64) -> usize {
    twin.both(|side| {
        let frame = side.runtime.future_new(6, &[side.objects[argument]]);
        crate::tasks::set(frame, crate::tasks::STATE, state);
        side.keep(frame)
    })
}

/// A stand-in for a `FutureGroup`: an identity with a group's runtime state, its packet made when it first lists a
/// Future (`group_own`).
fn group(twin: &mut Twin) -> usize {
    twin.both(|side| {
        let end = side.end;
        let object = side.runtime.heap.object_new(1, &[end, end, end]);
        side.runtime.created(1, object);
        side.runtime.state_new(object, crate::primitives::State::Group(Default::default()));
        side.keep(object)
    })
}

/// The keeper of `future`'s lent holder, and whether it lasts until the Future closes; `None` without a holder.
fn holder_of(side: &Side, future: usize) -> Option<(Word, bool)> {
    let holder = side.runtime.resources.lent_holders.get(&side.objects[future])?;
    let lent = side.runtime.resources.lent_keepers.get(holder)?;
    Some((lent.keeper, lent.until_closed))
}

/// The holder of `future` pins `object`.
fn pins(side: &Side, future: usize, object: usize) -> bool {
    let Some(holder) = side.runtime.resources.lent_holders.get(&side.objects[future]) else { return false };
    side.runtime.resources.pins.get(&side.objects[object]).is_some_and(|holders| holders.contains(holder))
}

/// A running child of the scope borrows `made`, a cold Future of `res` (which `lender` owns); the scope closes and the
/// child goes to the root with `made`. Returns (lender, res, made, child).
fn a_child_taking_a_cold_future(twin: &mut Twin) -> (usize, usize, usize, usize) {
    let lender = twin.region();
    let res = twin.res();
    twin.adopt(lender, res);
    let made = made_of(twin, res, crate::tasks::COLD);
    let scope = twin.region();
    twin.adopt(scope, made);
    let child = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[made]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    twin.adopt(scope, child);
    twin.close(scope, &[]);
    (lender, res, made, child)
}

/// #1354: a Future the root takes with a child before it runs gets a holder of its own, without pins (the child's
/// holder pins what it reads); when it publishes a result that borrows `res`, its holder pins `res`, so the lender's
/// close hands `res` to the root instead of destroying it under the result.
#[test]
fn a_future_a_keeper_takes_before_it_runs_pins_what_its_result_borrows_when_it_publishes() {
    let mut twin = Twin::new();
    let (lender, res, made, child) = a_child_taking_a_cold_future(&mut twin);
    let root = twin.on.runtime.resources.root.expect("the child went to the root");
    assert_eq!(holder_of(&twin.on, made), Some((root, false)), "a holder of its own, the root its keeper");
    assert!(!pins(&twin.on, made, res) && pins(&twin.on, child, res), "the child pins what it reads, not the Future");
    // The child ends; the Future publishes a Node of `res`.
    twin.both(|side| { side.runtime.release_lent(side.objects[child]); });
    let node = twin.node(res, None, None);
    twin.both(|side| side.runtime.settle(side.objects[made], crate::tasks::DONE, side.objects[node]));
    assert!(pins(&twin.on, made, res), "the result's borrow is pinned");
    twin.close(lender, &[]);
    assert_eq!(twin.on.destroys(), "", "nothing destroyed under the result");
    assert_eq!(twin.on.owners()[res], "elsewhere", "handed to the root");
    twin.both(|side| side.close_root());
    assert_eq!(twin.on.destroys().lines().count(), 1, "the root destroys it once: {}", twin.on.destroys());
}

/// #1354: a taken Future that never runs keeps no holder past its close; one that fails pins nothing.
#[test]
fn a_taken_future_that_never_runs_or_fails_keeps_nothing() {
    let mut twin = Twin::new();
    let (lender, _, made, child) = a_child_taking_a_cold_future(&mut twin);
    twin.both(|side| { side.runtime.release_lent(side.objects[child]); });
    twin.both(|side| side.close_root());
    assert_eq!(holder_of(&twin.on, made), None, "closed with the root: its holder went");
    twin.close(lender, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "the lender destroys its resource");

    let mut twin = Twin::new();
    let (lender, res, made, child) = a_child_taking_a_cold_future(&mut twin);
    twin.both(|side| { side.runtime.release_lent(side.objects[child]); });
    twin.both(|side| {
        let failure = side.runtime.failure_new(crate::runtime::FailureKind::Panic("failed".into()));
        side.runtime.settle(side.objects[made], crate::tasks::FAILURE_STATE, failure);
    });
    assert_eq!(holder_of(&twin.on, made), None, "a failure drops its holder");
    assert!(!twin.on.runtime.resources.pins.contains_key(&twin.on.objects[res]), "and pins nothing");
    twin.close(lender, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "the lender destroys its resource");
}

/// #1354: a holder a Future has already (here its result's pins, kept for `spare`) follows the Future when a keeper
/// takes it with a child: its keeper is now the root, where the Future lives.
#[test]
fn a_holder_follows_its_future_to_the_keeper_that_takes_it() {
    let mut twin = Twin::new();
    let lender = twin.region();
    let res = twin.res();
    twin.adopt(lender, res);
    let made = made_of(&mut twin, res, crate::tasks::COLD);
    let node = twin.node(res, None, None);
    twin.both(|side| {
        let made = side.objects[made];
        side.runtime.settle(made, crate::tasks::DONE, side.objects[node]);
        let spare = side.spare;
        side.runtime.pin_result_borrows(made, spare);
    });
    let spare = twin.on.spare;
    assert_eq!(holder_of(&twin.on, made), Some((spare, true)), "result pins, kept for `spare`");
    let scope = twin.region();
    twin.adopt(scope, made);
    let child = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[made]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    twin.adopt(scope, child);
    twin.close(scope, &[]);
    let root = twin.on.runtime.resources.root.expect("the child went to the root");
    assert_eq!(holder_of(&twin.on, made), Some((root, true)), "the holder follows the Future");
}

/// #1354: a finished group child closes in its starter's scope and its group takes what it reaches there, a cold Future
/// it was given among them: that Future gets a holder with the group's packet as its keeper.
#[test]
fn a_future_a_finished_group_child_takes_along_is_kept_for_its_result() {
    let mut twin = Twin::new();
    let lender = twin.region();
    let res = twin.res();
    twin.adopt(lender, res);
    let scope = twin.region();
    let made = made_of(&mut twin, res, crate::tasks::COLD);
    twin.adopt(scope, made);
    let readers = group(&mut twin);
    let child = future_of(&mut twin, made, crate::tasks::DONE);
    twin.adopt(scope, child);
    twin.both(|side| side.runtime.group_own(side.objects[readers], side.objects[child]));
    twin.close(scope, &[]);
    let packet = twin.on.runtime.group_mut(twin.on.objects[readers]).expect("group").resources.expect("packet");
    assert_eq!(twin.on.runtime.owner_of(twin.on.objects[made]), Some(Owner::Region(packet)), "the group took it");
    assert_eq!(holder_of(&twin.on, made), Some((packet, false)), "kept for its result");
}

// ---- #1356: a child leaving at its group's drain carries Futures, not groups -------------------------------------

/// #1356: `lend` leaves with the close a group that owns the keeper (a running child borrows its own group, whose
/// packet keeps it), so the group never goes into its own packet; a group that does not own the keeper goes to it.
#[test]
fn lend_leaves_a_group_owning_the_keeper_with_the_close() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let own = group(&mut twin);
    let other = group(&mut twin);
    twin.adopt(scope, own);
    twin.adopt(scope, other);
    let mark = twin.res();
    let child = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[own]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    twin.adopt(scope, child);
    twin.both(|side| {
        let (own, other, child, mark) = (side.objects[own], side.objects[other], side.objects[child], side.objects[mark]);
        side.runtime.group_own(own, child);
        // The other group lists a finished Future of its own, so it has a packet.
        let member = side.runtime.future_new(5, &[mark]);
        crate::tasks::set(member, crate::tasks::STATE, crate::tasks::DONE);
        side.runtime.group_own(other, member);
        let keeper = side.runtime.group_mut(own).expect("group").resources.expect("packet");
        let scope = side.regions[scope];
        side.runtime.lend_survivor(child, scope, keeper, true, None);
    });
    assert_eq!(twin.on.owners()[own], "r0", "its own group stays with the close");
    // A second child, of the same group, borrows the other group: that one goes to the keeper.
    let reader = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[other]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    twin.adopt(scope, reader);
    twin.both(|side| {
        let (own, reader) = (side.objects[own], side.objects[reader]);
        side.runtime.group_own(own, reader);
        let keeper = side.runtime.group_mut(own).expect("group").resources.expect("packet");
        let scope = side.regions[scope];
        side.runtime.lend_survivor(reader, scope, keeper, true, None);
    });
    assert_eq!(twin.on.owners()[other], "elsewhere", "the other group goes to the keeper");
}

/// #1356: a running child lent to `holders`' packet reads a node holding `made`, a cold Future taken to the packet
/// with it, and `other`, a newer group of the outer scope (pinned by the child, so its close hands it to the packet).
/// When the outer scope drains `holders`, the child leaves for the root with the node and `made` at once, before the
/// loop would close `made` (Fable's review R1, R2), and with `other`: since #1356/#1360 (owner, 2026-12-10) a group a
/// running child borrows goes with it, in every declaration order (before, owner 2026-12-06, `other` stayed with the
/// close, which closed it under the child).
#[test]
fn a_child_leaving_at_a_drain_takes_its_futures_and_its_borrowed_group() {
    let mut twin = Twin::new();
    let lender = twin.region();
    let res = twin.res();
    twin.adopt(lender, res);
    let outer = twin.region();
    let holders = group(&mut twin);
    let other = group(&mut twin);
    twin.adopt(outer, holders);
    twin.adopt(outer, other);
    let inner = twin.region();
    let made = made_of(&mut twin, res, crate::tasks::COLD);
    twin.adopt(inner, made);
    let mark = twin.res();
    let node = twin.both(|side| {
        let fields = [side.objects[mark], side.objects[made], side.objects[other]];
        let object = side.runtime.heap.object_new(1, &fields);
        side.runtime.created_built(1, object);
        side.keep(object)
    });
    twin.adopt(inner, node);
    let child = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.objects[node]]);
        crate::tasks::set(frame, crate::tasks::STATE, crate::tasks::RUNNING);
        side.keep(frame)
    });
    twin.adopt(inner, child);
    twin.both(|side| side.runtime.group_own(side.objects[holders], side.objects[child]));
    twin.close(inner, &[]);
    assert!(pins(&twin.on, child, other), "the lent child pins the group it borrows");
    twin.close(outer, &[]);
    let root = twin.on.runtime.resources.root.expect("root");
    let owner = |index: usize| twin.on.runtime.owner_of(twin.on.objects[index]);
    assert_eq!(owner(child), Some(Owner::Region(root)), "{:?}", twin.on.owners());
    assert_eq!(owner(made), Some(Owner::Region(root)), "the Future went with the child: {:?}", twin.on.owners());
    assert_eq!(holder_of(&twin.on, made), Some((root, false)), "kept for its result, at the root");
    assert_eq!(owner(other), Some(Owner::Region(root)), "the group went with the child: {:?}", twin.on.owners());
}

// ---- #1357: a kept finished Future takes what its result borrows (owner's rule, 2026-12-06) ----------------------

/// A Future of `made` (f6) that has finished with `result`, a Node: made through a receiver that is gone (an async
/// body's INPUTS are released when it completes), so its retained argument reaches nothing.
fn finished_made(twin: &mut Twin, result: usize) -> usize {
    twin.both(|side| {
        let frame = side.runtime.future_new(6, &[side.end]);
        side.runtime.settle(frame, crate::tasks::DONE, side.objects[result]);
        side.keep(frame)
    })
}

/// The owner of `object` is region `region` of Future `future` (its cache or its inputs).
fn owned_by(side: &Side, object: usize, future: usize, region: crate::tasks::Held) -> bool {
    let region = side.runtime.held(side.objects[future], region);
    region != UNBOUND && side.runtime.owner_of(side.objects[object]) == Some(Owner::Region(region))
}

/// #1357: the action's scope keeps the finished Future it returns, whose session borrows the scope's pool: the pool
/// goes into the Future's cache instead of closing with the scope under the session, and closes once, with the Future,
/// after the session. A value of another owner the session reaches stays with that owner.
#[test]
fn a_kept_finished_future_takes_what_its_result_borrows_of_the_closing_scope() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let pool = twin.res();
    twin.adopt(scope, pool);
    let lender = twin.region();
    let other = twin.res();
    twin.adopt(lender, other);
    let theirs = twin.node(other, None, None);
    let session = twin.node(pool, Some(theirs), None);
    let made = finished_made(&mut twin, session);
    twin.adopt(scope, made);
    twin.close(scope, &[made]);
    assert_eq!(twin.on.destroys(), "", "nothing destroyed under the session");
    assert!(owned_by(&twin.on, pool, made, crate::tasks::Held::Owned), "the pool is in the cache: {:?}", twin.on.owners());
    assert_eq!(twin.on.owners()[other], "r1", "another owner's value stays with it");
    let caller = twin.region();
    twin.track(caller, made);
    twin.close(caller, &[]);
    assert_eq!(twin.on.destroys().lines().count(), 1, "the pool, once, with the Future: {}", twin.on.destroys());
    assert_eq!(twin.on.owners()[other], "r1");
}

/// #1357, the other side: what the close keeps beside the finished Future (a pair of the Future and the pool) stays
/// beside it, the caller's to own; only what the close would destroy goes into the Future.
#[test]
fn what_the_close_keeps_beside_a_finished_future_stays_beside_it() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let pool = twin.res();
    twin.adopt(scope, pool);
    let session = twin.node(pool, None, None);
    let made = finished_made(&mut twin, session);
    twin.adopt(scope, made);
    let pair = twin.node(pool, Some(made), None);
    twin.adopt(scope, pair);
    twin.close(scope, &[pair]);
    assert_eq!(twin.on.destroys(), "");
    assert_eq!(twin.on.owners()[pool], "Free", "kept beside the Future, as returned");
}

/// #1357 with #1250: the pool is a returned chain, one packet, that the finished Future's session borrows. Given as
/// the Future's argument, it goes into the cache (the walk that takes it dissolves the packet); kept beside the Future
/// in a pair that the scope does not list (so the close drains no Future and walks what it keeps once), it stays with
/// the close whole, member by member, though that walk dissolved its packet: the close walks what it keeps again.
/// Packets on and off agree on owners and destroys at every step, and on the destroys when the Future closes.
#[test]
fn a_borrowed_chain_goes_into_the_future_or_stays_beside_it_with_packets_on_and_off() {
    for beside in [false, true] {
        let mut twin = Twin::new();
        let scope = twin.region();
        let head = twin.returned_chain(10, None);
        twin.adopt(scope, head);
        assert!(twin.packets() > 0, "a packet formed");
        let mark = twin.res();
        let session = twin.node(mark, Some(head), None);
        let made = twin.both(|side| {
            let frame = side.runtime.future_new(6, &[side.objects[head]]);
            side.runtime.settle(frame, crate::tasks::DONE, side.objects[session]);
            side.keep(frame)
        });
        let keep = if beside {
            twin.node(mark, Some(head), Some(made))
        } else {
            twin.adopt(scope, made);
            made
        };
        twin.close(scope, &[keep]);
        assert_eq!(twin.on.destroys(), "", "beside {beside}");
        let below = head - 2;
        if beside {
            assert_eq!((twin.on.owners()[head].as_str(), twin.on.owners()[below].as_str()), ("Free", "Free"),
                "the chain stays beside: {:?}", twin.on.owners());
        } else {
            assert!(owned_by(&twin.on, head, made, crate::tasks::Held::Owned), "{:?}", twin.on.owners());
            assert!(owned_by(&twin.on, below, made, crate::tasks::Held::Owned), "{:?}", twin.on.owners());
        }
        let caller = twin.region();
        twin.track(caller, keep);
        twin.close(caller, &[]);
        assert_eq!(twin.on.destroys().lines().count(), 11, "beside {beside}: {}", twin.on.destroys());
    }
}

/// #1357: a borrowed value goes where it was reached: through what the Future's INPUTS hold (a driver keeps them
/// until it closes, and its outcome can be taken alone, #845) into the INPUTS; through the result of a Future its
/// cache holds into that Future's cache; through a result that is a container (an array) into the cache.
#[test]
fn a_value_a_finished_future_borrows_goes_into_the_region_it_was_reached_through() {
    // Through the INPUTS.
    let mut twin = Twin::new();
    let scope = twin.region();
    let pool = twin.res();
    twin.adopt(scope, pool);
    let receiver = twin.node(pool, None, None);
    let made = twin.both(|side| {
        let frame = side.runtime.future_new(5, &[side.end]);
        let inputs = side.runtime.frame_inputs(frame);
        side.runtime.region_add(inputs, side.objects[receiver], true);
        side.runtime.settle(frame, crate::tasks::DONE, 3);
        side.keep(frame)
    });
    twin.adopt(scope, made);
    twin.close(scope, &[made]);
    assert_eq!(twin.on.destroys(), "");
    assert!(owned_by(&twin.on, pool, made, crate::tasks::Held::Inputs), "{:?}", twin.on.owners());

    // Through the result of a Future its cache holds.
    let mut twin = Twin::new();
    let scope = twin.region();
    let pool = twin.res();
    twin.adopt(scope, pool);
    let inner_session = twin.node(pool, None, None);
    let inner = finished_made(&mut twin, inner_session);
    let mark = twin.res();
    let wrap = twin.node(mark, Some(inner), None);
    let made = finished_made(&mut twin, wrap);
    assert!(owned_by(&twin.on, inner, made, crate::tasks::Held::Owned), "the outer cache holds the inner Future");
    twin.adopt(scope, made);
    twin.close(scope, &[made]);
    assert_eq!(twin.on.destroys(), "");
    assert!(owned_by(&twin.on, pool, inner, crate::tasks::Held::Owned), "{:?}", twin.on.owners());

    // Through a result that is a container.
    let mut twin = Twin::new();
    let scope = twin.region();
    let pool = twin.res();
    twin.adopt(scope, pool);
    let made = twin.both(|side| {
        let array = side.runtime.heap.allocate_array(Repr::Ref, &[side.objects[pool]]);
        let frame = side.runtime.future_new(6, &[side.end]);
        side.runtime.settle(frame, crate::tasks::DONE, array);
        side.keep(frame)
    });
    twin.adopt(scope, made);
    twin.close(scope, &[made]);
    assert_eq!(twin.on.destroys(), "");
    assert!(owned_by(&twin.on, pool, made, crate::tasks::Held::Owned), "{:?}", twin.on.owners());
}

/// #1357: a static resource (#909 2b) a finished result reaches is not taken: its scope's `resource.leave` closes it.
#[test]
fn a_static_resource_a_finished_result_borrows_stays_static() {
    let mut twin = Twin::new();
    let scope = twin.region();
    let lamp = twin.res();
    twin.both(|side| side.runtime.resource_pin(side.objects[lamp]));
    let session = twin.node(lamp, None, None);
    let made = finished_made(&mut twin, session);
    twin.adopt(scope, made);
    twin.close(scope, &[made]);
    assert_eq!(twin.on.owners()[lamp], "Static");
    assert_eq!(twin.on.destroys(), "");
}

/// #1444: a scope holds a Shelf (an identity: it has a destroy) whose fields are the End leaf and the shared empty
/// array; a callee's close then keeps a chain of Shelves over it, which takes the held Shelf into a packet. A held
/// member whose fields reach nothing hides nothing (`holds_members_of`), so tracking the head keeps the packet
/// whole. With a resource in the held Shelf's items, the scope's walk would stop at it: the packet is dissolved.
#[test]
fn a_held_member_with_only_inert_fields_keeps_its_packet_whole() {
    for (with_resource, packets) in [(false, 1), (true, 0)] {
        heap::INERT_OVERRIDE.with(|inert| inert.set(Some(true)));
        let mut twin = Twin::new();
        let scope = twin.region();
        let r = twin.res();
        let shelf = |twin: &mut Twin, rest: Option<usize>, items: Option<usize>| {
            twin.both(|side| {
                let rest = side.word(rest);
                let items = match items {
                    Some(r) => side.runtime.heap.allocate_array(Repr::Ref, &[side.objects[r]]),
                    None => side.runtime.heap.empty_array(2),
                };
                let object = side.runtime.heap.object_new(5, &[rest, items]);
                side.runtime.created(5, object);
                side.keep(object)
            })
        };
        let inner = shelf(&mut twin, None, with_resource.then_some(r));
        twin.track(scope, inner);
        let callee = twin.region();
        let mut head = inner;
        for _ in 0..9 {
            head = shelf(&mut twin, Some(head), None);
        }
        twin.track(callee, head);
        twin.close(callee, &[head]);
        assert_eq!(twin.token_of(inner), twin.token_of(head), "the callee's close took the held Shelf in");
        twin.track(scope, head);
        assert_eq!(twin.packets(), packets, "resource in the held Shelf: {with_resource}");
        twin.close(scope, &[]);
    }
}
