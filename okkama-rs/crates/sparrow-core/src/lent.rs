//! Lent values (#1252, design by Fable; owner's decision D3 keeps Bible §20.9): every owner a child task borrows
//! from keeps the value until the child ends, and a value whose child outlives its owner lives until the child's
//! keeper (its group, or the root for a detached task) ends.
//!
//! When a region closes while a Future it holds survives it (a group child goes to its group's packet, a running task
//! to the root), the Future takes to that keeper what it reaches of the closing region, as before (#914, #817), and
//! now also *pins* the identities owned by other regions where that walk stops (the stops of the walk, the frontiers
//! of the packets it skipped, #1254, and what summarized containers among them reach). The pins' holder is a region of
//! the Future's own (`lent_holders`), released when the Future completes or closes: a child that has ended keeps
//! nothing, and repeated children do not pile pins up. While a pin is held, the owner that closes hands the identity
//! over (`hand_to_pin_holder`, #915) to the Future's keeper, together with what it reaches of the closing region, and
//! the new stops are pinned in turn.
//!
//! A pinned identity is never a packet member (`pin` dissolves its packet first, #1250).
use super::*;

/// The `SPARROW_CORE_STATS` line of the most pins held at once (#1252: repeated children must not pile them up).
pub const PINS_PEAK_STAT: &str = "pins, most held at once";
/// The stops and container elements a surviving Future's pinning looked at (#1252: bounded per child).
pub const LENT_STEPS_STAT: &str = "lent pin steps";

impl Runtime {
    /// #1252: `future`, which `region`'s close leaves running (to the root) or held by a group (`keeper` is the group's
    /// packet), takes what it reaches of `region` to `keeper` and pins what other owners keep of what it reaches.
    pub(super) fn lend_survivor(&mut self, future: Word, region: Word, keeper: Word, grouped: bool) {
        let holder = match self.resources.lent_holders.get(&future) {
            Some(&holder) => holder,
            None => {
                let holder = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
                self.resources.lent_holders.insert(future, holder);
                holder
            }
        };
        self.resources.lent_keepers.insert(holder, (keeper, future));
        self.lend(&[future], region, keeper, holder, future, grouped);
    }

    /// #1252: `future` completed or closed: it reads nothing more, so its owners keep what it borrowed no longer (what
    /// was already handed to its keeper stays there).
    pub(crate) fn release_lent(&mut self, future: Word) {
        if let Some(holder) = self.resources.lent_holders.remove(&future) {
            okkama_devtrace::count!("runtime", "lent pins released: the child ended");
            self.release_pins(holder);
            self.resources.lent_keepers.remove(&holder);
        }
    }

    /// Take to `keeper` what `roots` reach of `region` (free or its own), and pin with `holder` the identities other
    /// regions own where the walk stops; not what `future` owns itself (its inputs, its cache): that ends with it.
    /// Another Future the walk finds that a group holds stays with its group unless `futures` (a group child's survival,
    /// #914, which took them before too), pinned with `holder` as every Future the walk passes that another owner
    /// keeps: a task given a Future it registers in a group of its
    /// own must not lose it to the root, where that group's close would no longer settle it (peer `waiting`,
    /// `future_outcomes`; its own close drops the pin), while a group another frame closes (an outer scope's) hands
    /// it to the keeper as any pinned value. A Future no group holds (a bound array of tasks lent to a child) goes
    /// with the child, as any lent value does.
    pub(super) fn lend(&mut self, roots: &[Word], region: Word, keeper: Word, holder: Word, future: Word, futures: bool) {
        okkama_devtrace::count!("runtime", "walk from: lent to a surviving Future");
        let mut info = packets::WalkInfo::measuring(Vec::new());
        info.lent = true;
        let found = self.walk(roots, Some(region), None, Some(&mut info));
        let discarding = self.discarding_packet(keeper);
        for child in found {
            if !futures && child != future && self.held_by_a_group(child) {
                // It stays with its group, pinned below with the other Futures the walk passes.
                continue;
            }
            if discarding && child != future {
                // #1291: what a discarding group keeps for a running child stays until the group closes.
                self.dev_kept_by_discarding(child);
            }
            self.set_owner(child, Owner::Region(keeper));
            self.region_push(keeper, child);
            self.dev_owned(child, keeper);
        }
        for &token in &info.packets {
            let packet = &self.resources.packets[&token];
            if packet.owner == Owner::Free || packet.owner == Owner::Region(region) {
                self.packet_owned(token, keeper);
                self.list_packet(token, keeper);
            }
        }
        // The stops, and what a packet taken whole without walking its frontier stops at (#1254).
        let mut stops = std::mem::take(&mut info.stops);
        for &token in &info.skipped {
            if let Some(packet) = self.packet(token) {
                stops.extend(packet.frontier.iter().copied());
            }
        }
        // What a Future the walk passed through owns itself (its inputs, its cache) ends with that task: not lent.
        let mut own = Vec::new();
        for frame in info.frames.iter().copied().chain([future]) {
            for held in [crate::tasks::Held::Inputs, crate::tasks::Held::Owned] {
                let region = self.held(frame, held);
                if region != UNBOUND && !own.contains(&region) {
                    own.push(region);
                }
            }
        }
        self.pin_stops(&stops, keeper, holder, &own);
        // The Futures the walk passed through that another owner keeps (an outer scope, a group, or this region for
        // one its group holds): the walk goes through a Future rather than stopping at it, so they are pinned here.
        // When that owner closes, the pin hands the Future (with its outcome) to the keeper while the child can still
        // read it; a close the child itself runs drops the pin (`hand_to_pin_holder`).
        for frame in info.frames.iter().copied() {
            if frame == future || self.resources.pins.get(&frame).is_some_and(|holders| holders.contains(&holder)) {
                continue;
            }
            let lent = match self.owner_of(frame) {
                Some(Owner::Region(owner)) => owner != keeper && owner != holder && !own.contains(&owner),
                // A group-held Future that is only tracked (free) is pinned too, as b5bf2ba6f did (Fable's review of
                // m2): no program reaches it today (a survivor's inputs are owned or adopted into its INPUTS), but if
                // one does, the child keeps what it reads.
                Some(Owner::Free) => self.held_by_a_group(frame),
                _ => false,
            };
            if lent {
                self.pin(frame, holder);
            }
        }
    }

    /// A Future registered in a group (the group takes it when its lexical owner closes, #914).
    fn held_by_a_group(&self, object: Word) -> bool {
        heap::kind(self.heap.header_of(object)) == heap::FRAME
            && self.resources.identities.get(&object).is_some_and(|identity| !identity.groups.is_empty())
    }

    /// Pin with `holder` every identity in `stops` that a region other than `keeper` owns (a static resource too),
    /// looking through summarized containers for the identities they hold, and through what the regions in `own` own
    /// (#1313: `Reader(lamp).later()` reaches `lamp` only through the receiver its INPUTS own; a Future such a value
    /// holds, `Wrap(Reader(lamp).later())`, is owned there too, and its own inputs are looked at in turn).
    fn pin_stops(&mut self, stops: &[(Word, Repr)], keeper: Word, holder: Word, own: &[Word]) {
        let mut own = own.to_vec();
        let mut pending: Vec<(Word, Repr)> = stops.to_vec();
        let mut seen = Vec::new();
        let mut steps = 0u64;
        while let Some((word, repr)) = pending.pop() {
            steps += 1;
            let Some(object) = repr.pointer(word) else { continue };
            let header = self.heap.header_of(object);
            if heap::kind(header) == heap::OBJECT && header & heap::IDENTITY != 0 {
                let pinned = self.resources.pins.get(&object).is_some_and(|holders| holders.contains(&holder));
                match self.owner_of(object) {
                    // #1313: what a Future owns itself (a fresh receiver or argument in its INPUTS) ends with it and
                    // is not pinned, but the child reads what it holds: its fields are looked at like any stop.
                    Some(Owner::Region(owner)) if own.contains(&owner) => {
                        let descriptor = heap::payload(header) as usize;
                        if self.resources.flags[descriptor] && self.heap.visit(object) {
                            seen.push(object);
                            let layout = &self.heap.layouts().objects[descriptor];
                            for (index, &field) in layout.iter().enumerate() {
                                pending.push((self.heap.field(object, index), field));
                            }
                        }
                    }
                    Some(Owner::Region(owner)) if owner != keeper && owner != holder && !own.contains(&owner) && !pinned => {
                        self.pin(object, holder);
                    }
                    Some(Owner::Static) if !pinned => self.pin(object, holder),
                    _ => {}
                }
                continue;
            }
            if heap::kind(header) == heap::FRAME {
                // #1313: a Future reached through what the survivor owns, and owned there too, runs as part of it.
                let owner = self.owner_of(object);
                let owned = matches!(owner, Some(Owner::Region(owner)) if own.contains(&owner));
                if !owned {
                    // A Future another owner keeps (one made earlier, cold or finished, held by a fresh receiver) is
                    // lent like the Futures the walk passes (`lend`'s frames loop, #1252 m2): its owner's close hands
                    // it, with its outcome, to the keeper while the child can still await it.
                    let lent = match owner {
                        Some(Owner::Region(owner)) => owner != keeper && owner != holder,
                        Some(Owner::Free) => self.held_by_a_group(object),
                        _ => false,
                    };
                    if lent && !self.resources.pins.get(&object).is_some_and(|holders| holders.contains(&holder)) {
                        self.pin(object, holder);
                    }
                    // Its result once it has finished is read by the child, as when the walk passes the Future: its
                    // cache stays with it, and what the result reaches of other owners is pinned (an inner block's
                    // value in the result of a Future an outer group holds closes before that Future's owner).
                    if self.heap.visit(object) {
                        seen.push(object);
                        let cache = self.held(object, crate::tasks::Held::Owned);
                        if cache != UNBOUND && !own.contains(&cache) {
                            own.push(cache);
                        }
                        pending.extend(self.finished_result(object));
                    }
                    continue;
                }
                if self.heap.visit(object) {
                    seen.push(object);
                    for held in [crate::tasks::Held::Inputs, crate::tasks::Held::Owned] {
                        let region = self.held(object, held);
                        if region != UNBOUND && !own.contains(&region) {
                            own.push(region);
                        }
                    }
                    // Its retained arguments, as the walk reads them; once it has finished, its own regions'
                    // entries and its result instead (#1314).
                    if let Some(result) = self.finished_result(object) {
                        self.finished_holdings(object, &mut pending);
                        pending.push(result);
                    } else {
                        let function = heap::payload(header) as usize;
                        let layout = &self.heap.layouts().frames[function];
                        for index in self.retained_arguments(function) {
                            pending.push((self.heap.field(object, index), layout[index]));
                        }
                    }
                }
                continue;
            }
            // A container among the stops is summarized: it holds no free identity, but may hold owned ones. An array
            // of plain values (packed, or of ints or raw words) holds none: skipped, as the walk skips it.
            if !matches!(heap::kind(header), heap::ARRAY | heap::CLOSURE | heap::PAYLOAD)
                || (heap::kind(header) == heap::ARRAY
                    && (header & heap::PACKED != 0 || Repr::from_bits((header >> 9) & 3) != Repr::Ref))
                || !self.heap.visit(object)
            {
                continue;
            }
            seen.push(object);
            match heap::kind(header) {
                heap::ARRAY => {
                    pending.extend(self.heap.elements(object).iter().map(|&element| (element, Repr::Ref)));
                }
                heap::CLOSURE => {
                    let layout = &self.heap.layouts().closures[heap::payload(header) as usize];
                    for (index, &field) in layout.iter().enumerate() {
                        pending.push((self.heap.field(object, index), field));
                    }
                }
                _ => {
                    if let Some(map) = self.heap.payload::<crate::ops::MapValue>(object) {
                        pending.extend(map.entries.values().map(|(_, value)| (*value, map.value)));
                    } else if let Some(boxed) = self.heap.payload::<crate::ops::AnyBox>(object) {
                        pending.push((boxed.value, boxed.repr));
                    }
                }
            }
        }
        for object in seen {
            self.heap.unvisit(object);
        }
        if self.stats.is_some() {
            let held = self.resources.pins.values().map(Vec::len).sum::<usize>() as u64;
            if let Some(stats) = &mut self.stats {
                let peak = stats.entry(PINS_PEAK_STAT.to_string()).or_default();
                *peak = (*peak).max(held);
                *stats.entry(LENT_STEPS_STAT.to_string()).or_default() += steps;
            }
        }
    }
}
