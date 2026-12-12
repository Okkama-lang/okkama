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
//!
//! #1311 (option B′, Fable's design G1–G4): an identity is never handed to a region it owns itself, directly or
//! through its private regions (`owns_region`). A child whose walk finds, among what its close keeps, the owner of
//! its keeper (its own group, or a value whose group or Future holds that group) leaves what the close keeps with
//! the close (G1) and pins it instead (G2), until the child ends (#1358, variant C: no longer until it closes; what
//! its result borrows is pinned when it publishes, #1346 fix B); a lent pin whose keeper
//! the identity owns is dropped, so the identity closes with its owner (G3, in `hand_to_pin_holder`); a free pinned
//! identity goes to the keeper with what it reaches (G4, #1345). Without such an owner nothing changes.
//!
//! #1354 (Fable's design 2): a Future a keeper takes with a child, not as the child, gets a holder with that keeper
//! (`taken_by_keeper`): a holder it has follows it, a finished one pins what its result borrows (#1346), and one that
//! can still run is kept for `publish` to pin its result's borrows.
//!
//! #1356 (owner, 2026-12-06: the child carries Futures, not a sibling group): a Future that comes out of a drained
//! packet and can still run leaves (`lend_runnable`) once the close's groups have closed and before its other Futures,
//! with the Futures it reaches, so the close does not close a Future the packet kept for it. `lend` never hands the
//! keeper's owner to the keeper.
//!
//! #1357 (owner's rule, 2026-12-06): a close that keeps a finished Future (an action returning `Client(pool).open()`
//! after awaiting it) moves what the Future's result borrows of the closing region into the Future's own regions
//! (`finished_keep`), unless the close keeps it beside the Future: it then lives as long as the result. The walk that
//! finds it is the pins' walk (`holdings_walk`, one rule for both: `pin_stops` pins where it stops, `result_borrows`
//! collects).
use super::*;

/// The `SPARROW_CORE_STATS` line of the most pins held at once (#1252: repeated children must not pile them up).
pub const PINS_PEAK_STAT: &str = "pins, most held at once";
/// The stops and container elements a surviving Future's pinning looked at (#1252: bounded per child).
pub const LENT_STEPS_STAT: &str = "lent pin steps";

/// What the close that runs a `lend` keeps (#1311): the values it returns (`keep`) and what they reach (`kept`).
#[derive(Clone, Copy)]
pub(super) struct Closing<'a> {
    pub(super) keep: &'a [Word],
    pub(super) kept: &'a HashSet<Word>,
}

/// The keeper of a lent holder's Future (its group's packet, or the root), the Future, and whether its pins last
/// until the Future closes rather than until it ends: a finished child's result pins (#1346; since #1358, variant C,
/// not a child that passed #1311's gate any more).
#[derive(Clone, Copy, Debug)]
pub(super) struct Lent {
    pub(super) keeper: Word,
    pub(super) future: Word,
    pub(super) until_closed: bool,
}

impl Runtime {
    /// #1252: `future`, which `region`'s close leaves running (to the root) or held by a group (`keeper` is the group's
    /// packet), takes what it reaches of `region` to `keeper` and pins what other owners keep of what it reaches.
    /// `closing` is what that close keeps (#1311: never handed to a keeper it owns).
    pub(super) fn lend_survivor(&mut self, future: Word, region: Word, keeper: Word, grouped: bool, closing: Option<Closing>) {
        let holder = match self.resources.lent_holders.get(&future) {
            Some(&holder) => holder,
            None => {
                let holder = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
                self.resources.lent_holders.insert(future, holder);
                holder
            }
        };
        let until_closed = self.resources.lent_keepers.get(&holder).is_some_and(|lent| lent.until_closed);
        self.resources.lent_keepers.insert(holder, Lent { keeper, future, until_closed });
        self.lend(&[future], region, keeper, holder, future, grouped, closing);
    }

    /// #1252, §2.4: `object`, a Future the close of `region` holds, outlives that close while it can still run: the
    /// first group that lists it keeps it, or the root while it runs (Bible 20.9), and it takes along what it reaches
    /// of `region` (`lend_survivor`). False when it has ended, or is cold and in no group: the close decides. #1356:
    /// the close also calls it for the Futures that came out of a drained packet, once its groups have closed and
    /// before its other Futures (`region_close_until`).
    ///
    /// #1421: the state's test is inline in the close's loop (the common Future there has ended, and paid a call for
    /// this answer); the rest is `lend_runnable_now`.
    #[inline]
    pub(super) fn lend_runnable(&mut self, object: Word, region: Word, closing: Closing) -> bool {
        let state = crate::tasks::get(object, crate::tasks::STATE);
        if !matches!(state, crate::tasks::COLD | crate::tasks::RUNNING) {
            return false;
        }
        self.lend_runnable_now(object, region, state, closing)
    }

    /// `lend_runnable` for a Future in `state`, COLD or RUNNING.
    #[inline(never)]
    fn lend_runnable_now(&mut self, object: Word, region: Word, state: u64, closing: Closing) -> bool {
        if let Some(&home) = self.resources.identities.get(&object).and_then(|identity| identity.groups.first()) {
            // #1252: a child that can still run keeps what it borrows from other owners too (Bible §20.9).
            // #1311: what this close keeps is not handed to a keeper it owns (G1, `lend`).
            self.lend_survivor(object, region, home, true, Some(closing));
            return true;
        }
        if self.resources.root_closing || state != crate::tasks::RUNNING {
            return false;
        }
        // §2.4: a running Future outlives its owner, detached to the root with what it keeps: what it reaches of this
        // region, and pins on what other owners keep (#1252).
        if crate::tasks::get(object, crate::tasks::FLAGS) & crate::tasks::LINGERING != 0 {
            // #1309: its discarding group told it to stop: the root keeps it only until it ends.
            okkama_devtrace::count!("runtime", "discarding group: member kept past its close");
        } else {
            self.dev_detached(object);
        }
        let root = self.root_region();
        self.lend_survivor(object, region, root, false, None);
        true
    }

    /// #1354: `keeper` takes `frame`, a Future that is not the child it keeps, together with that child (a lent child,
    /// or a finished group child). A holder the Future has already (its result's pins, #1346; its own pins as a lent
    /// child) follows it: its keeper is now `keeper`, where the Future lives. Otherwise a finished Future keeps
    /// what its result borrows (#1346, fix B), and one that can still run gets a holder of its own without pins: while
    /// it runs, the task that can run it holds what it borrows, and when it publishes a result, `publish` finds this
    /// keeper and pins what the result borrows (`lent_keeper_to_end`, `pin_result_borrows`).
    pub(super) fn taken_by_keeper(&mut self, frame: Word, keeper: Word) {
        if let Some(&holder) = self.resources.lent_holders.get(&frame) {
            if let Some(lent) = self.resources.lent_keepers.get_mut(&holder) {
                lent.keeper = keeper;
            }
            return;
        }
        if matches!(crate::tasks::get(frame, crate::tasks::STATE), crate::tasks::COLD | crate::tasks::RUNNING) {
            okkama_devtrace::count!("runtime", "running Future taken by a keeper: kept for its result (#1354)");
            let holder = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
            self.resources.lent_holders.insert(frame, holder);
            self.resources.lent_keepers.insert(holder, Lent { keeper, future: frame, until_closed: false });
            return;
        }
        self.pin_result_borrows(frame, keeper);
    }

    /// #1346 (owner's rule, 2026-12-06): `future` has finished with a result whose cache may borrow values of other
    /// owners (an outer block's pool), and `keeper` keeps it: its group at its starter's close, the keeper of a lent child
    /// whose pins ended when it published, or a survivor's keeper that takes it. What the result borrows is pinned by a
    /// holder of the Future's own, released when its close has ended (`defer_result_pins`): an owner that closes first
    /// hands it to `keeper`, which destroys it after the result (reverse creation order), so the result's destroy still
    /// reads it.
    pub(crate) fn pin_result_borrows(&mut self, future: Word, keeper: Word) {
        let cache = self.held(future, crate::tasks::Held::Owned);
        let Some(result) = self.finished_result(future) else { return };
        if cache == UNBOUND || self.resources.lent_holders.contains_key(&future) {
            return;
        }
        okkama_devtrace::count!("runtime", "finished child: result borrows pinned");
        let holder = self.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        self.resources.lent_holders.insert(future, holder);
        self.resources.lent_keepers.insert(holder, Lent { keeper, future, until_closed: true });
        let mut own = vec![cache];
        let inputs = self.held(future, crate::tasks::Held::Inputs);
        if inputs != UNBOUND {
            own.push(inputs);
        }
        let mut stops = vec![result];
        self.finished_holdings(future, &mut stops);
        self.pin_stops(&stops, keeper, holder, &own);
        if !self.resources.pinned_by.contains_key(&holder) {
            // Nothing borrowed: no holder to keep.
            self.resources.lent_holders.remove(&future);
            self.resources.lent_keepers.remove(&holder);
        }
    }

    /// #1346: `future`, a finished child with result pins, closes in `region`: its cache's destroys run there, maybe
    /// suspended. Its holder stays until `region`'s close has ended (`release_result_pins`), with `region` as the keeper:
    /// an owner that closes meanwhile hands the borrowed value to `region`, whose resumed close destroys it after the
    /// result. False when `future` has no such holder.
    pub(super) fn defer_result_pins(&mut self, future: Word, region: Word) -> bool {
        if crate::tasks::get(future, crate::tasks::STATE) != crate::tasks::DONE {
            return false;
        }
        let Some(&holder) = self.resources.lent_holders.get(&future) else { return false };
        okkama_devtrace::count!("runtime", "finished child: result borrows kept to the end of its close");
        let until_closed = self.resources.lent_keepers.get(&holder).is_some_and(|lent| lent.until_closed);
        self.resources.lent_keepers.insert(holder, Lent { keeper: region, future, until_closed });
        self.result_pins.push((region, future));
        true
    }

    /// #1346: `region`'s close has ended: the result pins it kept go.
    pub(super) fn release_result_pins(&mut self, region: Word) {
        let mut at = 0;
        while at < self.result_pins.len() {
            if self.result_pins[at].0 == region {
                let (_, future) = self.result_pins.swap_remove(at);
                self.release_lent(future);
            } else {
                at += 1;
            }
        }
    }

    /// #1252: `future` completed or closed: it reads nothing more, so its owners keep what it borrowed no longer (what
    /// was already handed to its keeper stays there). #1364: the identities its pins held, for the caller to check.
    pub(crate) fn release_lent(&mut self, future: Word) -> Vec<Word> {
        if let Some(holder) = self.resources.lent_holders.remove(&future) {
            okkama_devtrace::count!("runtime", "lent pins released: the child ended");
            let unpinned = self.release_pins(holder);
            self.resources.lent_keepers.remove(&holder);
            return unpinned;
        }
        Vec::new()
    }

    /// #1346: the keeper of `future`'s lent holder when its pins end with it (not kept until it closes): a
    /// child that publishes a result then keeps what that result borrows on its own (`pin_result_borrows`).
    pub(crate) fn lent_keeper_to_end(&self, future: Word) -> Option<Word> {
        let lent = self.resources.lent_holders.get(&future).and_then(|holder| self.resources.lent_keepers.get(holder))?;
        (!lent.until_closed).then_some(lent.keeper)
    }

    /// `future` completed: its pins go (`release_lent`) unless they last until it closes (`until_closed`, a finished
    /// child's result pins). #1358 (variant C): a child that passed #1311's gate is not such; what its cached result
    /// reaches in its destroy is pinned when it publishes (#1346 fix B).
    pub(crate) fn release_lent_ended(&mut self, future: Word) {
        let until_closed = self.resources.lent_holders.get(&future)
            .and_then(|holder| self.resources.lent_keepers.get(holder))
            .is_some_and(|lent| lent.until_closed);
        if until_closed {
            okkama_devtrace::count!("runtime", "lent pins kept past the end: until the child closes (#1311)");
            return;
        }
        // #1364: a channel only the child's pins kept readable closes into its keeper, which holds the child: it is
        // still open.
        let keeper = self.resources.lent_holders.get(&future)
            .and_then(|holder| self.resources.lent_keepers.get(holder))
            .map(|lent| lent.keeper);
        let unpinned = self.release_lent(future);
        if let Some(keeper) = keeper
            && !unpinned.is_empty()
        {
            self.close_unpinned_into(keeper, &unpinned);
        }
    }

    /// #1311: does `identity` own `target`, through its private regions (a group's packet, a Future's cache and
    /// inputs) and, transitively, those of the identities they own? A plain object owns no region: its fields have
    /// its own owner.
    pub(super) fn owns_region(&mut self, identity: Word, target: Word) -> bool {
        let mut pending: Vec<Word> = self.private_regions(identity).into_iter().flatten().collect();
        let mut seen: Vec<Word> = Vec::new();
        let mut steps = 0u64;
        let mut owns = false;
        while let Some(region) = pending.pop() {
            if region == target {
                owns = true;
                break;
            }
            if seen.contains(&region) {
                continue;
            }
            seen.push(region);
            for index in 0..self.region_len(region) {
                steps += 1;
                let entry = self.region_get(region, index);
                if self.owner_of(entry) == Some(Owner::Region(region)) {
                    pending.extend(self.private_regions(entry).into_iter().flatten());
                }
            }
        }
        okkama_devtrace::count!("runtime", "owns_region steps", steps);
        owns
    }

    /// #1311: does the close keep `object` (itself, its packet whole, or as a member of a kept packet dissolved since)?
    pub(super) fn kept_by_close(&self, object: Word, kept: &HashSet<Word>) -> bool {
        kept.contains(&object)
            || matches!(self.raw_owner(object), Some(Owner::Packet(token)) if kept.contains(&token))
            || self.kept_by_dissolved(object, kept)
    }

    /// #1357 (owner's rule, 2026-12-06: a value a result borrows lives as long as the result needs it, through the end
    /// of the result's own destroy): the close of `region` keeps finished Futures (those among `candidates` it owns or
    /// tracks free), whose results may borrow values of `region` (`Client(pool).open()` returned by the action that
    /// owns `pool`). Such a value, with what it reaches of `region`, goes into the Future's own regions, as an async
    /// body's outcome takes what it reaches of its inputs (`own_outcome`): it then lives as long as the result and is
    /// destroyed after it (it is older). It goes where it was reached (`holdings_walk`'s `via`): the cache for the
    /// result, the INPUTS for what a driver's inputs reach (they close with the driver, while its outcome can be taken
    /// alone, #845). What the close keeps beside its finished Futures, not only through their arguments or results
    /// (a walk from `keep` that stops at them), stays beside them, and nothing goes into a region it owns (#1311). A
    /// static resource is not taken (its scope's `resource.leave` closes it). True when it walked what the results
    /// borrow: values may have moved, and that walk dissolves a packet it meets (P4), one the close keeps too, so the
    /// close walks what it keeps again.
    ///
    /// Out of line (#1421): the close's own loop stays small; a close that keeps nothing never comes here.
    #[inline(never)]
    pub(super) fn finished_keep(&mut self, region: Word, keep: &[Word], candidates: &[Word]) -> bool {
        let mut borrowed: Vec<(Word, Word)> = Vec::new();
        for &frame in candidates {
            if heap::kind(self.heap.header_of(frame)) == heap::FRAME
                && self.owner_of(frame).is_some_and(|owner| owner == Owner::Free || owner == Owner::Region(region))
            {
                if crate::tasks::get(frame, crate::tasks::STATE) == crate::tasks::DONE {
                    self.result_borrows(frame, region, &mut borrowed);
                } else {
                    self.input_borrows(frame, region, &mut borrowed);
                }
            }
        }
        if borrowed.is_empty() {
            return false;
        }
        okkama_devtrace::count!("runtime", "walk from: region close keep, beside its finished Futures (#1357)");
        let mut info = packets::WalkInfo::measuring(Vec::new());
        info.beside_finished = true;
        let direct = self.walk(keep, Some(region), None, Some(&mut info));
        let mut direct: HashSet<Word> = direct.into_iter().chain(info.packets.iter().copied()).collect();
        // A packet kept whole, by its members too: the walk below dissolves a packet it meets, and a member must still
        // be known as kept then (outside a destroy loop a dissolve is not recorded, `kept_by_dissolved`).
        for &token in &info.packets {
            if let Some(packet) = self.packet(token) {
                direct.extend(packet.entries.iter().copied());
            }
        }
        // The borrowed values by the region of a Future they go to (nearly always one: the cache).
        let mut targets: Vec<(Word, Vec<Word>)> = Vec::new();
        for (object, via) in borrowed {
            let target = if heap::kind(self.heap.header_of(via)) == heap::FRAME { self.frame_region(via) } else { via };
            match targets.iter_mut().find(|(region, _)| *region == target) {
                Some((_, roots)) => roots.push(object),
                None => targets.push((target, vec![object])),
            }
        }
        for (target, roots) in targets {
            okkama_devtrace::count!("runtime", "walk from: a kept finished Future takes what its result borrows (#1357)");
            for object in self.walk(&roots, Some(region), None, None) {
                if self.kept_by_close(object, &direct) || self.owns_region(object, target) {
                    continue;
                }
                okkama_devtrace::count!("runtime", "kept finished Future: a value its result borrows goes into it (#1357)");
                self.set_owner(object, Owner::Region(target));
                self.region_push(target, object);
                self.dev_owned(object, target);
            }
        }
        true
    }

    /// #1359 (owner's decision, 2026-12-10: the value lives until the task finishes): what unfinished `future`'s own
    /// inputs borrow of `region` or of nobody, reached through what its INPUTS own (a fresh receiver, `Client(pool)
    /// .count()` returned by the action that owns `pool`, which the close's walk stops at: it is the Future's). It goes
    /// into those INPUTS (reached via them), which close when the task finishes. Nothing when the Future owns no
    /// inputs: its retained arguments are the close's own walk's (`cold_argument` keeps its pool with the Future).
    fn input_borrows(&mut self, future: Word, region: Word, borrowed: &mut Vec<(Word, Word)>) {
        let inputs = self.held(future, crate::tasks::Held::Inputs);
        if inputs == UNBOUND || self.region_len(inputs) == 0 {
            return;
        }
        okkama_devtrace::count!("runtime", "walk from: what a kept unfinished Future's inputs borrow (#1359)");
        let mut pending = Vec::new();
        for index in 0..self.region_len(inputs) {
            pending.push((self.region_get(inputs, index), Repr::Ref, inputs));
        }
        self.holdings_walk(pending, &[inputs], &mut ResultBorrows { region, borrowed });
    }

    /// #1357: what finished `future`'s result borrows of `region` or of nobody, reached through the result and what
    /// the Future owns itself (its regions' entries), into `borrowed` with where each was reached.
    fn result_borrows(&mut self, future: Word, region: Word, borrowed: &mut Vec<(Word, Word)>) {
        let Some((result, repr)) = self.finished_result(future) else { return };
        let mut own = Vec::new();
        for held in [crate::tasks::Held::Inputs, crate::tasks::Held::Owned] {
            let owned = self.held(future, held);
            if owned != UNBOUND {
                own.push(owned);
            }
        }
        // A plain result of a Future that owns nothing borrows nothing (a Future of an int).
        if own.is_empty() && repr.pointer(result).is_none() {
            return;
        }
        okkama_devtrace::count!("runtime", "walk from: what a kept finished Future's result borrows (#1357)");
        let mut pending = Vec::new();
        self.finished_holdings_each(future, |entry, region| pending.push((entry, Repr::Ref, region)));
        pending.push((result, repr, future));
        self.holdings_walk(pending, &own, &mut ResultBorrows { region, borrowed });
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
    ///
    /// #1311 (G1, G2): when `closing` keeps, among what the walk finds, an identity that owns `keeper`, what it keeps
    /// stays with the close and `holder` pins it (the keeper's owner excepted), so no identity goes into a region it
    /// owns; the rest goes to `keeper` as before. Returns whether that gate opened.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn lend(
        &mut self,
        roots: &[Word],
        region: Word,
        keeper: Word,
        holder: Word,
        future: Word,
        futures: bool,
        closing: Option<Closing>,
    ) -> bool {
        okkama_devtrace::count!("runtime", "walk from: lent to a surviving Future");
        let mut info = packets::WalkInfo::measuring(Vec::new());
        info.lent = true;
        let mut found = self.walk(roots, Some(region), None, Some(&mut info));
        // G1: the gate. What the close keeps of the walk, when that holds the keeper's owner (only a group or a Future
        // owns a region, and neither is ever a packet member: `found` sees them).
        let mut gate: Option<(Closing, HashSet<Word>)> = None;
        if let Some(closing) = closing
            && !closing.kept.is_empty()
            && self.resources.root != Some(keeper)
            && found.iter().any(|&object| self.kept_by_close(object, closing.kept) && self.owns_region(object, keeper))
        {
            okkama_devtrace::count!("runtime", "lent gate: the close keeps its keeper's owner (#1311)");
            // What the close keeps, one identity at a time: a kept packet dissolves (a pin would dissolve it anyway,
            // P1), and so does one this walk met below its root; outside a destroy loop neither is recorded as kept
            // (`dissolved`), so its members are taken from the keep walk again (Fable's rake 1, #1250).
            okkama_devtrace::count!("runtime", "walk from: lent gate, what the close keeps");
            let also: HashSet<Word> = self.resource_graph(closing.keep, Some(region)).into_iter().collect();
            // A kept packet this walk took whole: walk again, to find its members one by one.
            if info.packets.iter().any(|token| closing.kept.contains(token)) {
                info = packets::WalkInfo::measuring(std::mem::take(&mut info.stops));
                info.lent = true;
                found = self.walk(roots, Some(region), None, Some(&mut info));
            }
            gate = Some((closing, also));
        }
        let discarding = self.discarding_packet(keeper);
        let root_keeper = self.resources.root == Some(keeper);
        let mut held = Vec::new();
        let mut taken = Vec::new();
        for child in found {
            if !futures && child != future && self.held_by_a_group(child) {
                // It stays with its group, pinned below with the other Futures the walk passes.
                continue;
            }
            if let Some((closing, also)) = &gate
                && (also.contains(&child) || self.kept_by_close(child, closing.kept))
            {
                // G1: it stays with the close; G2: pinned below unless it owns the keeper (it closes with its owner).
                okkama_devtrace::count!("runtime", "lent gate: kept value left with its close (#1311)");
                held.push(child);
                continue;
            }
            // #1356: a group or a Future that owns the keeper stays with the close, which closes it (#1311's
            // invariant for what the close does not keep, too).
            if child != future && !root_keeper && self.owns_region(child, keeper) {
                okkama_devtrace::count!("runtime", "lent: an owner of the keeper left with its close (#1356)");
                continue;
            }
            if discarding && child != future {
                // #1291: what a discarding group keeps for a running child stays until the group closes.
                self.dev_kept_by_discarding(child);
            }
            self.set_owner(child, Owner::Region(keeper));
            self.region_push(keeper, child);
            self.dev_owned(child, keeper);
            // The keeper owns it now: a pin of this child on it would hand it to the keeper again.
            if self.resources.pins.get(&child).is_some_and(|holders| holders.contains(&holder)) {
                self.unpin(child, holder);
            }
            // #1346, #1354: a Future the keeper takes keeps what its result borrows until it closes (below).
            if child != future && heap::kind(self.heap.header_of(child)) == heap::FRAME {
                taken.push(child);
            }
        }
        for &token in &info.packets {
            let Some(packet) = self.packet(token) else { continue };
            if gate.as_ref().is_some_and(|(closing, _)| closing.kept.contains(&token)) {
                continue;
            }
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
        // #1346: the child's pins end with it; a Future taken with it keeps its result's borrows on its own, now if it
        // has finished, else once it does (#1354).
        for frame in taken {
            self.taken_by_keeper(frame, keeper);
        }
        // G2: what the close keeps of the walk is pinned by the child: the close's caller takes it, and when that owner
        // closes in turn the pin hands it to the keeper (or drops, G3, if it owns the keeper). #1358 (owner's decision,
        // 2026-12-10, variant C): the pins end with the child, as any lent child's (no longer until it closes); what
        // its result borrows is pinned then (`publish`, #1346 fix B). So the scope that received the value destroys it
        // when it closes if the child has finished by then, as its twin does (Bible 11.5).
        let opened = gate.is_some();
        if opened {
            for object in held {
                if self.owns_region(object, keeper)
                    || self.resources.pins.get(&object).is_some_and(|holders| holders.contains(&holder))
                {
                    continue;
                }
                self.pin(object, holder);
            }
        }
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
        opened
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
        let pending = stops.iter().map(|&(word, repr)| (word, repr, UNBOUND)).collect();
        let steps = self.holdings_walk(pending, own, &mut Pins { keeper, holder });
        if self.stats.is_some() {
            let held = self.resources.pins.values().map(Vec::len).sum::<usize>() as u64;
            if let Some(stats) = &mut self.stats {
                let peak = stats.entry(PINS_PEAK_STAT.to_string()).or_default();
                *peak = (*peak).max(held);
                *stats.entry(LENT_STEPS_STAT.to_string()).or_default() += steps;
            }
        }
    }

    /// The walk of what a Future holds, shared by its two uses (#1357: one rule in one place): from `pending` (a
    /// value, its representation, and where it was reached), through summarized containers and through what the
    /// regions in `own` own, to the identities and Futures owned elsewhere or by nobody, where `at` decides. An
    /// identity `own` owns is looked into (its fields); so is a Future `own` owns (its regions join `own`; its
    /// retained arguments, or once it has finished its regions' entries and its result, #1314). A Future owned
    /// elsewhere is looked into too once it has finished: its cache joins `own` and its result is walked (a child that
    /// awaits it reads that result). Each step carries `via`: the region of `own` that owns the object it was reached
    /// through, or the Future whose result it was reached through (that Future's cache); `pending`'s own `via`s for
    /// the first values. Returns the steps taken.
    pub(super) fn holdings_walk(
        &mut self,
        mut pending: Vec<(Word, Repr, Word)>,
        own: &[Word],
        at: &mut impl AtHolding,
    ) -> u64 {
        let mut own = own.to_vec();
        let mut seen = Vec::new();
        let mut steps = 0u64;
        while let Some((word, repr, via)) = pending.pop() {
            steps += 1;
            let Some(object) = repr.pointer(word) else { continue };
            let header = self.heap.header_of(object);
            if heap::kind(header) == heap::OBJECT && header & heap::IDENTITY != 0 {
                match self.owner_of(object) {
                    // #1313: what a Future owns itself (a fresh receiver or argument in its INPUTS) ends with it and
                    // is not pinned, but the child reads what it holds: its fields are looked at like any stop.
                    Some(Owner::Region(owner)) if own.contains(&owner) => {
                        let descriptor = heap::payload(header) as usize;
                        if self.resources.flags[descriptor] && self.heap.visit(object) {
                            seen.push(object);
                            let layout = &self.heap.layouts().objects[descriptor];
                            for (index, &field) in layout.iter().enumerate() {
                                pending.push((self.heap.field(object, index), field, owner));
                            }
                        }
                    }
                    owner => at.identity(self, object, owner, via),
                }
                continue;
            }
            if heap::kind(header) == heap::FRAME {
                // #1313: a Future reached through what the survivor owns, and owned there too, runs as part of it.
                let owner = self.owner_of(object);
                let owned = match owner {
                    Some(Owner::Region(owner)) if own.contains(&owner) => owner,
                    _ => UNBOUND,
                };
                if owned == UNBOUND {
                    at.future(self, object, owner, via);
                    // Its result once it has finished is read by the child, as when the walk passes the Future: its
                    // cache stays with it, and what the result reaches of other owners is looked at (an inner block's
                    // value in the result of a Future an outer group holds closes before that Future's owner).
                    if self.heap.visit(object) {
                        seen.push(object);
                        let cache = self.held(object, crate::tasks::Held::Owned);
                        if cache != UNBOUND && !own.contains(&cache) {
                            own.push(cache);
                        }
                        pending.extend(self.finished_result(object).map(|(word, repr)| (word, repr, object)));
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
                    if let Some((result, repr)) = self.finished_result(object) {
                        self.finished_holdings_each(object, |entry, region| pending.push((entry, Repr::Ref, region)));
                        pending.push((result, repr, object));
                    } else {
                        let function = heap::payload(header) as usize;
                        let layout = &self.heap.layouts().frames[function];
                        for index in self.retained_arguments(function) {
                            pending.push((self.heap.field(object, index), layout[index], owned));
                        }
                    }
                }
                continue;
            }
            // A container among the stops is summarized: it holds no free identity, but may hold owned ones. An array
            // of plain values (packed, or of ints or raw words) holds none, nor does an inert container (#1444):
            // skipped, as the walk skips them.
            if !matches!(heap::kind(header), heap::ARRAY | heap::CLOSURE | heap::PAYLOAD) {
                continue;
            }
            if !heap::interesting(header) {
                if header & heap::INERT != 0 {
                    self.check_inert(object, "lent stop");
                }
                continue;
            }
            if !self.heap.visit(object) {
                continue;
            }
            seen.push(object);
            match heap::kind(header) {
                heap::ARRAY => {
                    pending.extend(self.heap.elements(object).iter().map(|&element| (element, Repr::Ref, via)));
                }
                heap::CLOSURE => {
                    let layout = &self.heap.layouts().closures[heap::payload(header) as usize];
                    for (index, &field) in layout.iter().enumerate() {
                        pending.push((self.heap.field(object, index), field, via));
                    }
                }
                _ => {
                    if let Some(map) = self.heap.payload::<crate::ops::MapValue>(object) {
                        pending.extend(map.entries.values().map(|(_, value)| (*value, map.value, via)));
                    } else if let Some(boxed) = self.heap.payload::<crate::ops::AnyBox>(object) {
                        pending.push((boxed.value, boxed.repr, via));
                    }
                }
            }
        }
        for object in seen {
            self.heap.unvisit(object);
        }
        steps
    }
}

/// What `holdings_walk` does where it meets an identity or a Future that no region of its own owns (`owner`, maybe
/// none), reached through `via`.
pub(super) trait AtHolding {
    fn identity(&mut self, runtime: &mut Runtime, object: Word, owner: Option<Owner>, via: Word);
    /// The walk then reads its result if it has finished.
    fn future(&mut self, runtime: &mut Runtime, object: Word, owner: Option<Owner>, via: Word);
}

/// `pin_stops`: a lent holder pins what other owners keep.
struct Pins {
    keeper: Word,
    holder: Word,
}

impl Pins {
    fn pin(&self, runtime: &mut Runtime, object: Word) {
        if !runtime.resources.pins.get(&object).is_some_and(|holders| holders.contains(&self.holder)) {
            runtime.pin(object, self.holder);
        }
    }
}

impl AtHolding for Pins {
    fn identity(&mut self, runtime: &mut Runtime, object: Word, owner: Option<Owner>, _via: Word) {
        match owner {
            Some(Owner::Region(owner)) if owner != self.keeper && owner != self.holder => self.pin(runtime, object),
            Some(Owner::Static) => self.pin(runtime, object),
            _ => {}
        }
    }

    fn future(&mut self, runtime: &mut Runtime, object: Word, owner: Option<Owner>, _via: Word) {
        // A Future another owner keeps (one made earlier, cold or finished, held by a fresh receiver) is lent like the
        // Futures the walk passes (`lend`'s frames loop, #1252 m2): its owner's close hands it, with its outcome, to
        // the keeper while the child can still await it.
        let lent = match owner {
            Some(Owner::Region(owner)) => owner != self.keeper && owner != self.holder,
            Some(Owner::Free) => runtime.held_by_a_group(object),
            _ => false,
        };
        if lent {
            self.pin(runtime, object);
        }
    }
}

/// `result_borrows`: what `region` owns, or nobody does, with where it was reached. A static resource is not among
/// them, nor what another region owns.
struct ResultBorrows<'a> {
    region: Word,
    borrowed: &'a mut Vec<(Word, Word)>,
}

impl ResultBorrows<'_> {
    fn found(&mut self, object: Word, owner: Option<Owner>, via: Word) {
        if owner == Some(Owner::Free) || owner == Some(Owner::Region(self.region)) {
            self.borrowed.push((object, via));
        }
    }
}

impl AtHolding for ResultBorrows<'_> {
    fn identity(&mut self, _: &mut Runtime, object: Word, owner: Option<Owner>, via: Word) {
        self.found(object, owner, via);
    }

    fn future(&mut self, _: &mut Runtime, object: Word, owner: Option<Owner>, via: Word) {
        self.found(object, owner, via);
    }
}

#[cfg(test)]
mod inert_stop_tests {
    use super::*;

    /// The identities a holdings walk meets outside its own regions.
    struct Met(Vec<Word>);

    impl AtHolding for Met {
        fn identity(&mut self, _: &mut Runtime, object: Word, _: Option<Owner>, _: Word) {
            self.0.push(object);
        }
        fn future(&mut self, _: &mut Runtime, _: Word, _: Option<Owner>, _: Word) {}
    }

    /// #1444: among a lent walk's stops, an inert container is skipped (its elements are not pushed) and a container
    /// holding an identity another region owns is looked into: the walk meets exactly that identity.
    #[test]
    fn the_stop_walk_skips_an_inert_container_and_finds_an_owned_identity() {
        heap::INERT_OVERRIDE.with(|inert| inert.set(Some(true)));
        let program = okkama_sparrow::assemble(
            "sparrow 20\nmodule \"lent\" \"1.0.0\"\ntype t0 int\ntype t1 object obj0\n\
             object obj0 \"Vault\" {\n field \"n\" t0\n destroy f1\n}\n\
             function f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\n\
             function f1 \"Vault.destroy\" {\n registers [t1]\n params [r0]\n result void\n 0: ret _\n}\n\
             entry f0\n",
        )
        .unwrap();
        let mut runtime = Runtime::new(crate::program::Loaded::new(program)).unwrap();
        runtime.resources.enabled = true;
        let vault = runtime.heap.object_new(0, &[crate::word::small(1).unwrap()]);
        runtime.created(0, vault);
        let region = runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        runtime.region_add(region, vault, true);
        let text = runtime.heap.allocate_text("leaf");
        let holding = runtime.heap.allocate_array(Repr::Ref, &[vault]);
        let walk = |runtime: &mut Runtime, quiet: Word| {
            let mut met = Met(Vec::new());
            let pending = vec![(quiet, Repr::Ref, UNBOUND), (holding, Repr::Ref, UNBOUND)];
            let steps = runtime.holdings_walk(pending, &[], &mut met);
            (met.0, steps)
        };
        let plain = runtime.heap.allocate_array(Repr::Ref, &[text; 8]);
        let (met, walked) = walk(&mut runtime, plain);
        assert_eq!(met, vec![vault]);
        let inert = runtime.heap.allocate_array(Repr::Ref, &[text; 8]);
        assert!(runtime.heap.set_inert(inert));
        let (met, skipped) = walk(&mut runtime, inert);
        assert_eq!(met, vec![vault]);
        assert_eq!(skipped + 8, walked, "the inert container's elements were walked");
    }
}
