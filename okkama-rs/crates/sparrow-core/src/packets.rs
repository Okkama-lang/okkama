//! Kept packets (#1250, design by Fable): a graph a region close keeps travels on as one unit with one owner.
//!
//! A function that returns what it built keeps its result: its region closes, the kept identities become free,
//! and the caller tracks the result, which walks everything it reaches again. A chain built by recursion was
//! quadratic that way (2 000 links: 48 M walk steps). A packet remembers the kept graph instead: its members point
//! at it from their owner words (`Owner::Packet`), and `Runtime::owner_of` answers with the packet's owner, so
//! every comparison of owners keeps its meaning. Tracking, adopting, transferring or keeping the packet's root
//! does the same to all its members at once.
//!
//! Invariants:
//! - **P1.** Members are immutable program-built objects: no Future, group or channel state, pin, rehomed or
//!   static identity, builtin or `once` slot, and no unbound reference field. An identity belongs to at most one
//!   packet; packets do not nest.
//! - **P2.** Every member is reachable from `root` through members and immutable containers.
//! - **P3 (the frontier).** Everything the members reach outside the packet is reached through `frontier`: the
//!   identities owned elsewhere and the summarized containers at which the walk that formed the packet stopped.
//!   A walk that takes the packet whole goes on from there, so it finds what walking the members would find,
//!   whatever became free or owned since. (Fable's design sealed a packet by the newest serial outside instead; a
//!   chain whose outside link is the closing region's own then dissolved at every level, see decisions.md.)
//!   #1254: a walk skips the frontier when nothing in it can be found there (`frontier_quiet`): the packet is sealed
//!   (no frontier identity, no newer than `fmax`, went free or changed owner since it was verified: either starts a
//!   new seal epoch), no frontier identity is owned by the walk's region (`fowners`), and no frontier container is
//!   one the walk would enter (`cmax`). A packet formed from such a walk carries the skipped frontier over.
//! - **P4.** Dissolving writes the packet's owner into each member and pushes the members each listing region
//!   listed into it: exactly the state the runtime would have without packets. When in doubt, dissolve.
//!
//! The whole-packet paths are `region_add`, the keep walk of `region_close_until`, `region_transfer` and
//! `take_outcome`; every other path dissolves a packet it would take from (a walk that meets a member, `set_owner`
//! on one, a pin, a rehomed cache, a region drained by a group or a Future). `SPARROW_CORE_PACKETS=0` forms none.
use super::*;

/// A packet's place in a region and in its members' owner words: a payload with nothing of its own to trace (the
/// packet's data lives in `Resources::packets`, which the collector reads as ephemerons).
#[derive(Debug)]
pub(super) struct PacketToken;

impl Payload for PacketToken {
    fn trace(&self, _visit: &mut dyn FnMut(Word, Repr)) {}
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

/// A kept graph with one owner (see the module header).
#[derive(Debug)]
pub(crate) struct Packet {
    /// The members, the root among them; members absorbed later come after the earlier ones, so a listing's
    /// prefix is what that region tracked.
    pub(super) entries: Vec<Word>,
    pub(super) root: Word,
    /// Free or a region; never `Packet`, `Dead` or `Static`.
    pub(super) owner: Owner,
    /// The oldest and newest member serials.
    pub(super) lo: u64,
    pub(super) hi: u64,
    /// P3: where the members reach outside the packet, once each (`frontier_set`).
    pub(super) frontier: Vec<(Word, Repr)>,
    pub(super) frontier_set: HashSet<Word>,
    /// #1254: the newest serial the frontier can name (an identity's, or a summarized container's summary serial).
    pub(super) fmax: u64,
    /// #1254: the newest summary serial of a container in the frontier (0: none), and the regions that owned the
    /// frontier's identities when it was sealed (an owner change of an identity no newer than `fmax_max` starts a
    /// new epoch, so the list stays exact while the packet is sealed).
    pub(super) cmax: u64,
    pub(super) fowners: Vec<Word>,
    /// #1254: the seal epoch (`Resources::seal_epoch`) at which every frontier entry was known not free and every
    /// container in it summarized; `None` until verified.
    pub(super) sealed: Option<u64>,
    /// The regions that list the token, with the number of members each one tracked then.
    pub(super) listed: Vec<(Word, usize)>,
}

/// What a whole-packet walk found besides identities.
#[derive(Debug, Default)]
pub(super) struct WalkInfo {
    /// Packets met at their root and taken whole (their tokens).
    pub(super) packets: Vec<Word>,
    /// Measure what a packet formed from the walk needs: where it stopped (`stops`) and whether the graph is
    /// immutable (`plain`).
    pub(super) measure: bool,
    pub(super) stops: Vec<(Word, Repr)>,
    /// #1254: packets taken whole whose frontier the walk skipped (`frontier_quiet`); a packet formed from the walk
    /// carries their frontiers over.
    pub(super) skipped: Vec<Word>,
    /// #1252: the Futures the walk passed through (their retained inputs).
    pub(super) frames: Vec<Word>,
    /// No Future, builder, growing buffer, in-place payload or unbound reference field on the way.
    pub(super) plain: bool,
    /// #1313: a lent walk (`lend`): a finished Future reaches its result besides its retained arguments, since the
    /// child that awaits it reads the result after the Future's own inputs are gone.
    pub(super) lent: bool,
    /// #1357: a finished Future is where the walk stops (neither its retained arguments nor its result): what a close
    /// keeps beside the finished Futures it keeps.
    pub(super) beside_finished: bool,
}

impl WalkInfo {
    /// A walk that measures, recording its stops in `stops` (cleared).
    pub(super) fn measuring(mut stops: Vec<(Word, Repr)>) -> Self {
        stops.clear();
        Self { measure: true, plain: true, stops, ..Self::default() }
    }
}

/// Kept identities below which a close does not form a packet: a small graph is cheaper to walk again
/// (`SPARROW_CORE_PACKET_MIN` overrides it).
pub(super) const PACKET_MIN: usize = 8;

/// The `SPARROW_CORE_STATS` lines of packets.
pub const PACKETS_FORMED_STAT: &str = "packets formed";
pub const PACKETS_DISSOLVED_STAT: &str = "packets dissolved";
/// The entries and members a tracking walk looked at to decide whether a region holds a packet's members (M2).
pub const PACKET_SCANS_STAT: &str = "packet member scans";
/// #1254: the frontier entries a reseal verified (after an unseal): work the walk-step count does not see.
pub const PACKET_RESEALS_STAT: &str = "packet frontier entries verified";

impl Runtime {
    fn packet_stat(&mut self, key: &'static str) {
        if let Some(stats) = &mut self.stats {
            *stats.entry(key.to_string()).or_default() += 1;
        }
    }

    /// The owner of a member of the packet of `token` (out of line: no packet on the common paths).
    #[cold]
    #[inline(never)]
    pub(super) fn packet_owner(&self, token: Word) -> Owner {
        self.resources.packets[&token].owner
    }

    /// `object` is to get an owner of its own: a packet it belongs to dissolves first (P4).
    #[cold]
    #[inline(never)]
    pub(super) fn leave_packet(&mut self, object: Word) {
        if let Some(Owner::Packet(token)) = self.raw_owner(object) {
            self.dissolve(token);
        }
    }

    /// The serial a region entry that is no identity stands for: a live token's oldest member, else 0.
    #[cold]
    #[inline(never)]
    pub(super) fn token_serial(&self, entry: Word) -> u64 {
        self.resources.packets.get(&entry).map_or(0, |packet| packet.lo)
    }

    /// The packet of `token`, if it is a live one.
    pub(super) fn packet(&self, token: Word) -> Option<&Packet> {
        self.resources.packets.get(&token)
    }

    /// Is `entry` (a region entry) the token of a live packet? Cheap for identities: only a payload is looked up.
    pub(super) fn live_token(&self, entry: Word) -> bool {
        !self.resources.packets.is_empty()
            && heap::kind(self.heap.header_of(entry)) == heap::PAYLOAD
            && self.resources.packets.contains_key(&entry)
    }

    /// Does `region` hold, as an entry of its own (tracked before the packet took it in), a member of the packet of
    /// `token` whose fields may reach an identity? A tracking walk stops at such an entry and would not find what
    /// is below it; a held member that reaches nothing hides nothing.
    /// It scans the smaller side: the region's entries or the packet's members (M2: a region holding many packets).
    pub(super) fn holds_members_of(&self, region: Word, token: Word) -> bool {
        let reaches = |entry: Word| self.fields_may_reach_identity(heap::payload(self.heap.header_of(entry)) as usize, entry);
        let members = &self.resources.packets[&token].entries;
        let length = self.region_len(region);
        if length <= members.len() {
            self.count_scan(length);
            (0..length).any(|index| {
                let entry = self.region_get(region, index);
                entry != token && self.raw_owner(entry) == Some(Owner::Packet(token)) && reaches(entry)
            })
        } else {
            self.count_scan(members.len());
            members.iter().any(|&member| self.region_contains(region, member) && reaches(member))
        }
    }

    /// `SPARROW_CORE_STATS`: entries and members `holds_members_of` looks at (`PACKET_SCANS_STAT`).
    fn count_scan(&self, steps: usize) {
        self.resources.scans.set(self.resources.scans.get() + steps as u64);
    }

    /// The packet of `token` gets `region` as its owner (#1254: a frontier may name one of its members).
    pub(super) fn packet_owned(&mut self, token: Word, region: Word) {
        let packet = self.resources.packets.get_mut(&token).expect("packet");
        packet.owner = Owner::Region(region);
        let lo = packet.lo;
        if lo <= self.resources.fmax_max {
            self.unseal_frontiers();
        }
    }

    /// `region` lists the packet of `token`: it now tracks every member (P4 pushes them there on a dissolve).
    pub(super) fn list_packet(&mut self, token: Word, region: Word) {
        let mut listed = std::mem::take(&mut self.resources.packets.get_mut(&token).expect("packet").listed);
        // Listings of regions closed since then are dropped here.
        listed.retain(|&(other, _)| other != region && self.region_contains(other, token));
        let packet = self.resources.packets.get_mut(&token).expect("packet");
        listed.push((region, packet.entries.len()));
        packet.listed = listed;
        let lo = packet.lo;
        self.region_push(region, token);
        // A token listed again may stand for older members now (absorbed since): the cached oldest serial of the
        // region's overflow must not stay newer, or a walk through it would skip a summary it must enter.
        self.region_note_oldest(region, lo);
    }

    /// P4: the packet of `token` ends; its members carry its owner and are entries of the regions that listed
    /// them, as if they had never been a packet. Returns the members (empty when it was not a live packet).
    pub(super) fn dissolve(&mut self, token: Word) -> Vec<Word> {
        let Some(packet) = self.resources.packets.remove(&token) else { return Vec::new() };
        okkama_devtrace::count!("runtime", "packet dissolved");
        self.packet_stat(PACKETS_DISSOLVED_STAT);
        for &member in &packet.entries {
            self.write_owner(member, packet.owner);
        }
        // M1: a closing region that keeps this packet whole keeps its members now.
        if !self.resources.closing.is_empty() {
            self.resources.dissolved.extend(packet.entries.iter().map(|&member| (member, token)));
        }
        for &(region, count) in &packet.listed {
            if !self.region_contains(region, token) {
                continue;
            }
            let late = self.resources.closing.contains(&region);
            for &member in &packet.entries[..count] {
                self.region_push(region, member);
                if late {
                    self.resources.late.push((region, member));
                }
            }
        }
        packet.entries
    }

    /// Dissolve every packet `region` lists: for code that reads a region's entries one by one.
    pub(super) fn expand_packets(&mut self, region: Word) {
        if self.resources.packets.is_empty() {
            return;
        }
        let tokens: Vec<Word> =
            (0..self.region_len(region)).map(|index| self.region_get(region, index)).filter(|&entry| self.live_token(entry)).collect();
        for token in tokens {
            self.dissolve(token);
        }
    }

    /// Can `object`, a free identity a close keeps, be a member (P1)?
    fn packable(&self, object: Word) -> bool {
        let header = self.heap.header_of(object);
        heap::kind(header) == heap::OBJECT
            && header & (heap::IDENTITY | heap::PINNED | heap::REHOMED) == heap::IDENTITY
            && self.resources.packable[heap::payload(header) as usize]
            && !self.rehomed(object)
            && !self.states.contains_key(&object)
            && self.raw_owner(object) == Some(Owner::Free)
    }

    /// The close of a region kept `root` alone, and `kept` is what it kept (identities and whole packets), all
    /// free now. When the kept graph is big enough, or holds a packet, it becomes one packet: the largest kept
    /// packet absorbs the rest. `stops` are where the keep walk stopped: the new frontier.
    pub(super) fn form_packet(&mut self, root: Word, kept: &HashSet<Word>, stops: &[(Word, Repr)], skipped: &[Word]) {
        let (mut tokens, mut members) = (Vec::new(), Vec::new());
        for &entry in kept {
            if self.live_token(entry) {
                tokens.push(entry);
            } else if !matches!(self.raw_owner(entry), Some(Owner::Packet(token)) if kept.contains(&token)) {
                members.push(entry);
            }
        }
        if members.is_empty() || (tokens.is_empty() && members.len() < self.resources.packet_min) {
            return;
        }
        // The root is new, or it is a kept packet's root and the new members are what its frontier led to.
        let root_kept = members.contains(&root)
            || matches!(self.raw_owner(root), Some(Owner::Packet(token)) if tokens.contains(&token) && self.resources.packets[&token].root == root);
        if !root_kept || !members.iter().all(|&member| self.packable(member)) {
            return;
        }
        if tokens.iter().any(|token| self.resources.packets[token].owner != Owner::Free) {
            return;
        }
        okkama_devtrace::count!("runtime", "packet formed");
        self.packet_stat(PACKETS_FORMED_STAT);
        // The largest packet absorbs the others: each member moves at most log(n) times.
        tokens.sort_by_key(|token| std::cmp::Reverse(self.resources.packets[token].entries.len()));
        let target = match tokens.first() {
            Some(&token) => token,
            None => {
                let token = self.heap.allocate_payload(Box::new(PacketToken));
                self.heap.watch(token);
                self.resources.packets.insert(token, Packet {
                    entries: Vec::new(),
                    root,
                    owner: Owner::Free,
                    lo: u64::MAX,
                    hi: 0,
                    frontier: Vec::new(),
                    frontier_set: HashSet::default(),
                    fmax: 0,
                    cmax: 0,
                    fowners: Vec::new(),
                    sealed: None,
                    listed: Vec::new(),
                });
                token
            }
        };
        // #1254: the new frontier. A packet whose frontier the walk skipped hands it over as it is (the walk did not
        // see it); one whose frontier the walk took is in `stops` with the rest. The target keeps its own when it
        // was skipped, so a chain that grows by a link costs that link's stops, not the whole frontier again.
        let carried = |token: &Word| skipped.contains(token);
        let mut frontier = Vec::new();
        let mut frontier_set = HashSet::default();
        let (mut fmax, mut cmax, mut fowners, mut sealed) = (0, 0, Vec::new(), true);
        if carried(&target) {
            let packet = self.resources.packets.get_mut(&target).expect("packet");
            frontier = std::mem::take(&mut packet.frontier);
            frontier_set = std::mem::take(&mut packet.frontier_set);
            fowners = std::mem::take(&mut packet.fowners);
            (fmax, cmax) = (packet.fmax, packet.cmax);
            sealed = packet.sealed == Some(self.resources.seal_epoch);
        }
        let mut absorbed = Vec::new();
        for &token in tokens.iter().skip(1) {
            let packet = self.resources.packets.remove(&token).expect("packet");
            if carried(&token) {
                fmax = fmax.max(packet.fmax);
                cmax = cmax.max(packet.cmax);
                for owner in &packet.fowners {
                    if !fowners.contains(owner) {
                        fowners.push(*owner);
                    }
                }
                sealed &= packet.sealed == Some(self.resources.seal_epoch);
                for &(word, repr) in &packet.frontier {
                    if frontier_set.insert(word) {
                        frontier.push((word, repr));
                    }
                }
            }
            // Its listings keep what they tracked, as single entries (P4 for them alone).
            for &(region, count) in &packet.listed {
                if self.region_contains(region, token) {
                    for &member in &packet.entries[..count] {
                        self.region_push(region, member);
                    }
                }
            }
            absorbed.extend(packet.entries);
        }
        absorbed.extend(members);
        let (mut lo, mut hi) = (u64::MAX, 0);
        for &member in &absorbed {
            self.write_owner(member, Owner::Packet(target));
            let serial = self.serial_of(member);
            lo = lo.min(serial);
            hi = hi.max(serial);
        }
        for &(word, repr) in stops {
            if frontier_set.insert(word) {
                frontier.push((word, repr));
                // A new entry is verified here: it was a stop at the walk, and destroys ran since.
                sealed &= self.frontier_note(word, repr, &mut fmax, &mut cmax, &mut fowners);
            }
        }
        let epoch = self.resources.seal_epoch;
        if sealed {
            self.resources.fmax_max = self.resources.fmax_max.max(fmax);
        }
        let packet = self.resources.packets.get_mut(&target).expect("packet");
        packet.entries.extend(absorbed);
        packet.root = root;
        packet.lo = packet.lo.min(lo);
        packet.hi = packet.hi.max(hi);
        packet.frontier = frontier;
        packet.frontier_set = frontier_set;
        packet.fmax = fmax;
        packet.cmax = cmax;
        packet.fowners = fowners;
        packet.sealed = sealed.then_some(epoch);
    }

    /// #1254: may a whole walk (through `via`, if any) skip the frontier of the packet of `token`? Only when nothing
    /// in it can be found: no entry free and every container in it summarized (the packet is sealed in this epoch: no
    /// identity no newer than `fmax` went free or changed owner since its frontier was verified), no identity in it
    /// owned by `via` (not among `fowners`), and no container in it that a walk through `via` would enter (every entry
    /// of `via` newer than its summary). An unsealed packet verifies its frontier once and seals again; otherwise the
    /// walk takes the frontier, as it would without the filter.
    pub(super) fn frontier_quiet(&mut self, token: Word, via: Option<Word>) -> bool {
        let packet = &self.resources.packets[&token];
        if packet.frontier.is_empty() {
            return true;
        }
        if packet.sealed != Some(self.resources.seal_epoch) && !self.reseal(token) {
            return false;
        }
        let packet = &self.resources.packets[&token];
        via.is_none_or(|region| {
            !packet.fowners.contains(&region) && (packet.cmax == 0 || self.region_oldest(region) > packet.cmax)
        })
    }

    /// #1254: verify the frontier of the packet of `token` again (after an unseal): seal it when nothing in it is free
    /// and every container in it is still summarized, with its owners and serials as they are now.
    fn reseal(&mut self, token: Word) -> bool {
        okkama_devtrace::count!("runtime", "packet frontier verified");
        let frontier = std::mem::take(&mut self.resources.packets.get_mut(&token).expect("packet").frontier);
        self.resources.reseals.set(self.resources.reseals.get() + frontier.len() as u64);
        let (mut fmax, mut cmax, mut fowners) = (0, 0, Vec::new());
        let quiet = frontier.iter().all(|&(word, repr)| self.frontier_note(word, repr, &mut fmax, &mut cmax, &mut fowners));
        let epoch = self.resources.seal_epoch;
        let packet = self.resources.packets.get_mut(&token).expect("packet");
        packet.frontier = frontier;
        if !quiet {
            return false;
        }
        (packet.fmax, packet.cmax, packet.fowners, packet.sealed) = (fmax, cmax, fowners, Some(epoch));
        self.resources.fmax_max = self.resources.fmax_max.max(fmax);
        true
    }

    /// #1254: note a frontier entry for a seal: its serial (an identity's own, a summarized container's summary
    /// serial: everything it reaches is no newer) and an identity's owning region. False when a walk could find it as
    /// such: a free identity (a packet member: its packet's owner) or a container no longer summarized.
    fn frontier_note(&self, word: Word, repr: Repr, fmax: &mut u64, cmax: &mut u64, fowners: &mut Vec<Word>) -> bool {
        let Some(object) = repr.pointer(word) else { return true };
        let header = self.heap.header_of(object);
        if heap::kind(header) == heap::OBJECT && header & heap::IDENTITY != 0 {
            *fmax = (*fmax).max(self.serial_of(object));
            return match self.owner_of(object) {
                None | Some(Owner::Free) => false,
                Some(Owner::Region(region)) => {
                    if !fowners.contains(&region) {
                        fowners.push(region);
                    }
                    true
                }
                Some(_) => true,
            };
        }
        let Some(&summary) = self.resources.summaries.get(&object) else { return false };
        *fmax = (*fmax).max(summary);
        *cmax = (*cmax).max(summary);
        true
    }

    /// #1254: an identity no newer than some sealed frontier's `fmax` gets a region as owner (or a packet whose oldest
    /// member is that old): the frontiers' owner lists may be stale, so every packet verifies its frontier again.
    #[cold]
    #[inline(never)]
    pub(super) fn unseal_frontiers(&mut self) {
        okkama_devtrace::count!("runtime", "packet frontiers unsealed");
        self.resources.seal_epoch += 1;
        self.resources.fmax_max = 0;
    }

    /// The collector's ephemerons of packets: a packet lives while its token does (a region lists it) or one of
    /// its members does, and then keeps every member, its root and the regions that list it.
    pub(crate) fn packet_ephemerons(packets: &HashMap<Word, Packet>, marked: &dyn Fn(Word) -> bool, visit: &mut dyn FnMut(Word, Repr)) {
        for (&token, packet) in packets {
            if marked(token) || marked(packet.root) || packet.entries.iter().any(|&member| marked(member)) {
                visit(token, Repr::Ref);
                visit(packet.root, Repr::Ref);
                for &member in &packet.entries {
                    visit(member, Repr::Ref);
                }
                for &(word, repr) in &packet.frontier {
                    visit(word, repr);
                }
                for &(region, _) in &packet.listed {
                    visit(region, Repr::Ref);
                }
            }
        }
    }
}
