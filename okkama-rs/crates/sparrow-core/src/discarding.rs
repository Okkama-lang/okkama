//! `DiscardingFutureGroup` (#1291, owner's decision B, design by Fable): a group that lets go of a child when it
//! finishes. `FutureGroup` keeps every child listed (with its outcome) until the group closes; a long-running owner
//! (a server's connections, a session's streams) then keeps one finished child per unit of work.
//!
//! A member that settles with no waiter (a success, or the cancellation the group asked for) is queued by `publish`
//! (`DISCARDING_MEMBER`), and the scheduler drains the queue between turns, never inside `publish`. Draining unlists
//! the member from the group's entries, its packet and the identity's `groups`, and closes it (`close_future`) when
//! the group's packet owned it: its frame, its result and what only they reach are freed then, not when the group
//! closes. A member whose lexical owner still holds it is only unlisted: that owner closes it as any Future. A member
//! someone awaits when it settles is delivered and stays listed until the group closes; a failure stays listed and is
//! reported by `wait()` in registration order, as in `FutureGroup`, and so does a failure of the result's destroy.
//! A running group wait treats a member let go (`DISCARDED`) as settled. The group's close is §20.9: a running child
//! goes to the root, with what it borrows. One exception (#1309, Fable's ruling): a group closing after its own
//! `cancel()` marks the members still unwinding that cancellation `LINGERING`, and so does a `cancel()` that comes
//! after the close (an owner's destroy runs after its region closed its groups: `linger_after_close` marks the members
//! already at the root); such a member is let go from the root
//! when it ends with a success or that cancellation (no secondary failure, no async destroy, the root still its
//! owner), and shutdown drains them before the root closes. A failure stays with the root and is reported at the
//! end; what it borrowed stays with the root. Values a closed scope handed to the group for a running child (#914,
//! #1252) stay with the group until it closes; `discarding group: values kept until it closes` counts them (devtrace).
use super::*;
use crate::tasks::{self, CANCEL_REQUESTED, DISCARDED, DISCARDING_MEMBER, LINGERING};

/// The `SPARROW_CORE_STATS` line of the most entries a discarding group listed at once (#1291: finished children
/// must not pile up).
pub const DISCARDED_STAT: &str = "discarding group entries, most at once";
/// The `SPARROW_CORE_STATS` line of the members discarding groups let go.
pub const LET_GO_STAT: &str = "discarding group members let go";

impl Runtime {
    /// `GroupStart` registered `future` in discarding `group` (not an orphan; after `group_own`): it is let go when it
    /// settles with no waiter, or between turns now when it has settled already.
    pub(crate) fn discarding_member(&mut self, group: Word, future: Word) {
        tasks::set(future, tasks::FLAGS, tasks::get(future, tasks::FLAGS) | DISCARDING_MEMBER);
        let groups = self.resources.discard_members.entry(future).or_default();
        if !groups.contains(&group) {
            groups.push(group);
        }
        let (packet, listed) = match self.group_mut(group) {
            Some(g) => (g.resources, g.entries.len() as u64),
            None => (None, 0),
        };
        if let Some(packet) = packet {
            self.resources.discarding_packets.insert(packet);
        }
        if let Some(stats) = &mut self.stats {
            let peak = stats.entry(DISCARDED_STAT.to_string()).or_default();
            *peak = (*peak).max(listed);
        }
        if matches!(tasks::get(future, tasks::STATE), tasks::DONE | tasks::FAILURE_STATE) {
            self.resources.discarded.push(future);
        }
    }

    /// Does a live discarding group list `future` (its packet holds it)? A `FutureGroup` whose owner has closed then
    /// leaves it there instead of detaching it to the root (#817's orphan start).
    pub(crate) fn held_by_discarding_group(&self, future: Word) -> bool {
        tasks::get(future, tasks::FLAGS) & DISCARDING_MEMBER != 0
            && self.resources.discard_members.get(&future)
                .is_some_and(|groups| groups.iter().any(|&group| !self.owner_is_dead(group)))
    }

    /// Devtrace: a value handed to a discarding group for a running child, kept until the group closes; by type.
    pub(super) fn dev_kept_by_discarding(&self, value: Word) {
        okkama_devtrace::count!("runtime", "discarding group: values kept until it closes");
        okkama_devtrace::count!("runtime", {
            let header = self.heap.header_of(value);
            let name = match heap::kind(header) {
                heap::FRAME => self.loaded.program.functions[self.function_of(value)].symbol.clone(),
                heap::OBJECT => self.loaded.program.objects[heap::payload(header) as usize].name.clone(),
                _ => "another value".to_string(),
            };
            format!("discarding group: values kept until it closes: {name}")
        });
    }

    /// Is `packet` a discarding group's (devtrace of the values handed to it)?
    pub(super) fn discarding_packet(&self, packet: Word) -> bool {
        !self.resources.discarding_packets.is_empty() && self.resources.discarding_packets.contains(&packet)
    }

    /// A finished member a closing scope still owns that every group listing it will let go at its next drain (it
    /// settled with no waiter): the scope closes it as any Future instead of handing it, and what it reaches of the
    /// scope, to the group. Only a success; a cancellation the group asked for goes to the group and is let go there.
    pub(super) fn let_go_at_close(&self, future: Word) -> bool {
        if tasks::get(future, tasks::FLAGS) & DISCARDING_MEMBER == 0
            || tasks::get(future, tasks::STATE) != tasks::DONE
            || !self.resources.discarded.contains(&future)
        {
            return false;
        }
        let packets = self.resources.identities.get(&future).map(|identity| identity.groups.as_slice()).unwrap_or(&[]);
        packets.iter().all(|packet| self.resources.discarding_packets.contains(packet)) && !self.holds_async_destroy(future, 0)
    }

    /// The scheduler's drain between turns: let go of the queued members (see the module comment). Stops on a fatal
    /// engine status, leaving the rest queued.
    pub(crate) fn drain_discarded(&mut self, ctx: *mut Ctx) {
        // The queue stays a GC root while destroys run: walk it in place.
        let mut next = 0;
        while next < self.resources.discarded.len() {
            let frame = self.resources.discarded[next];
            next += 1;
            self.let_go(ctx, frame);
            if unsafe { (*ctx).status } != OK {
                break;
            }
        }
        self.resources.discarded.drain(..next);
    }

    /// Let `frame` go from the discarding groups that list it, if its outcome allows.
    fn let_go(&mut self, ctx: *mut Ctx, frame: Word) {
        let flags = tasks::get(frame, tasks::FLAGS);
        if flags & DISCARDING_MEMBER == 0 {
            return;
        }
        tasks::set(frame, tasks::FLAGS, flags & !DISCARDING_MEMBER);
        // A lingering member's closed groups may be reclaimed already (#1309): its mark is on the frame.
        let groups = self.resources.discard_members.remove(&frame).unwrap_or_default();
        let state = tasks::get(frame, tasks::STATE);
        let quiet = state == tasks::FAILURE_STATE && self.failure(tasks::get(frame, tasks::FAILURE))
            .is_some_and(|failure| matches!(failure.kind, FailureKind::Cancelled) && failure.secondary.is_empty());
        // A group that has closed decides nothing any more (§20.9: its running children went to the root).
        let mut leaving: Vec<(Word, Option<Word>)> = Vec::new();
        for group in groups {
            if self.owner_is_dead(group) {
                continue;
            }
            let Some(g) = self.group_mut(group) else { continue };
            let let_go = state == tasks::DONE || (quiet && g.cancelled);
            if let_go && g.entries.contains(&frame) {
                leaving.push((group, g.resources));
            }
        }
        if leaving.is_empty() {
            if flags & LINGERING != 0 {
                self.let_go_past_close(ctx, frame, state == tasks::DONE || quiet);
            }
            return;
        }
        let packets: Vec<Word> = leaving.iter().filter_map(|&(_, packet)| packet).collect();
        let owned_here = matches!(self.owner_of(frame), Some(Owner::Region(owner)) if packets.contains(&owner));
        if owned_here && self.holds_async_destroy(frame, 0) {
            // Nothing between turns can await a destroy: the group's close settles it (its owner awaits it).
            okkama_devtrace::count!("runtime", "discarding group: kept until it closes, an async destroy");
            return;
        }
        for &packet in &packets {
            self.region_remove(packet, frame);
            if let Some(identity) = self.resources.identities.get_mut(&frame) {
                identity.groups.retain(|&listed| listed != packet);
            }
        }
        let mut failure = None;
        if owned_here {
            let another = self.resources.identities.get(&frame).and_then(|identity| identity.groups.first().copied());
            match another {
                // Another group lists it too: that group's packet keeps it now.
                Some(packet) => {
                    self.set_owner(frame, Owner::Region(packet));
                    self.region_push(packet, frame);
                }
                None => {
                    self.roots.push((frame, Repr::Ref));
                    failure = self.close_future(ctx, frame);
                    self.roots.pop();
                    if unsafe { (*ctx).status } != OK {
                        return;
                    }
                }
            }
        }
        if let Some(failure) = failure {
            // The result's destroy failed: that is the child's failure, reported by `wait()` in its place, or at the
            // run's end when nobody awaits it (#1317).
            okkama_devtrace::count!("runtime", "discarding group: a result's destroy failed");
            tasks::set(frame, tasks::RESULT, UNBOUND);
            tasks::set(frame, tasks::FAILURE, failure);
            tasks::set(frame, tasks::STATE, tasks::FAILURE_STATE);
            self.let_go_failed(frame, failure);
            return;
        }
        for (group, _) in leaving {
            if let Some(g) = self.group_mut(group)
                && let Some(index) = g.entries.iter().position(|&entry| entry == frame)
            {
                g.entries.remove(index);
                g.owned.remove(index);
            }
        }
        if self.owner_is_dead(frame) {
            // Closed: no outcome remains to read (an await of it fails as a consumed Future would).
            tasks::set(frame, tasks::RESULT, UNBOUND);
            tasks::set(frame, tasks::FAILURE, UNBOUND);
            tasks::set(frame, tasks::STATE, tasks::CONSUMED);
        }
        tasks::set(frame, tasks::FLAGS, tasks::get(frame, tasks::FLAGS) | DISCARDED);
        okkama_devtrace::count!("runtime", "discarding group: member let go");
        okkama_devtrace::count!("runtime", format!(
            "discarding group: member let go: {}",
            self.loaded.program.functions[self.function_of(frame)].symbol
        ));
        self.count(|_| LET_GO_STAT.to_string());
    }

    /// #1317: a member's result destroy failed as its group let it go. The run's end reports the failure unless
    /// someone awaits the member first (`let_go_failures`), not shutdown's search of the spawned tasks: that may have
    /// dropped the frame while it was DONE (`prune_spawned`), or have run already (a member ending at shutdown).
    fn let_go_failed(&mut self, frame: Word, failure: Word) {
        self.spawned.retain(|&task| task != frame);
        self.let_go_failures.push((frame, failure));
        // #1320: findable by its record until delivered (a DONE member's let-go failure is new to `failed_tasks`).
        let tasks = self.failed_tasks.entry(failure).or_default();
        if !tasks.contains(frame) {
            tasks.push(frame);
        }
    }

    /// #1309: a group closing after its own `cancel()` marks `child`, a member still unwinding that cancellation, so
    /// that the root keeps it only until it ends (`let_go_past_close`).
    /// Whether it marked `child`.
    pub(crate) fn mark_lingering(&self, child: Word) -> bool {
        if heap::kind(self.heap.header_of(child)) != heap::FRAME {
            return false;
        }
        let flags = tasks::get(child, tasks::FLAGS);
        let marked = tasks::get(child, tasks::STATE) == tasks::RUNNING
            && flags & DISCARDING_MEMBER != 0
            && flags & CANCEL_REQUESTED != 0;
        if marked {
            tasks::set(child, tasks::FLAGS, flags | LINGERING);
        }
        marked
    }

    /// #1309: a discarding group cancelled after it closed. A region closes its groups before it runs the destroys of
    /// its objects, so an owner whose destroy calls `cancel()` (a client left in its scope) cancels a group whose
    /// running members went to the root at its close: they are marked as if it had closed cancelled.
    pub(crate) fn linger_after_close(&self, group: Word, entries: &[Word]) {
        let Some(root) = self.resources.root else { return };
        if !self.owner_is_dead(group) {
            return;
        }
        for &entry in entries {
            if self.owner_of(entry) == Some(Owner::Region(root)) && self.mark_lingering(entry) {
                okkama_devtrace::count!("runtime", "discarding group: cancelled after its close");
            }
        }
    }

    /// #1309: a member kept past its group's close has ended. A success, or the cancellation the group asked for
    /// with no secondary failure, leaves the root and is closed; anything else stays with the root, which reports a
    /// failure at the end (§20.9). What it borrowed stays with the root, as for any detached Future.
    fn let_go_past_close(&mut self, ctx: *mut Ctx, frame: Word, quiet: bool) {
        tasks::set(frame, tasks::FLAGS, tasks::get(frame, tasks::FLAGS) & !LINGERING);
        let Some(root) = self.resources.root else { return };
        if !quiet || self.owner_of(frame) != Some(Owner::Region(root)) {
            return;
        }
        if self.holds_async_destroy(frame, 0) {
            okkama_devtrace::count!("runtime", "discarding group: kept to the end, an async destroy");
            return;
        }
        self.region_remove(root, frame);
        self.roots.push((frame, Repr::Ref));
        let failure = self.close_future(ctx, frame);
        self.roots.pop();
        if unsafe { (*ctx).status } != OK {
            return;
        }
        if let Some(failure) = failure {
            // The outcome's destroy failed: the child's failure, back with the root, which reports it at the end.
            okkama_devtrace::count!("runtime", "discarding group: a result's destroy failed");
            tasks::set(frame, tasks::RESULT, UNBOUND);
            tasks::set(frame, tasks::FAILURE, failure);
            tasks::set(frame, tasks::STATE, tasks::FAILURE_STATE);
            self.let_go_failed(frame, failure);
            self.set_owner(frame, Owner::Region(root));
            self.region_push(root, frame);
            return;
        }
        tasks::set(frame, tasks::RESULT, UNBOUND);
        tasks::set(frame, tasks::FAILURE, UNBOUND);
        tasks::set(frame, tasks::STATE, tasks::CONSUMED);
        tasks::set(frame, tasks::FLAGS, tasks::get(frame, tasks::FLAGS) | DISCARDED);
        okkama_devtrace::count!("runtime", "discarding group: member let go after its close");
        okkama_devtrace::count!("runtime", format!(
            "discarding group: member let go after its close: {}",
            self.loaded.program.functions[self.function_of(frame)].symbol
        ));
        self.count(|_| LET_GO_STAT.to_string());
    }

    /// #1939: the root keeps a detached Future for what its close still has to do: report its failure, destroy what its
    /// outcome or its inputs hold. One that ended with nothing of that leaves the root's list, and the collector frees
    /// it when no one else reaches it; its owner stays the root, so a Future somebody still holds is awaited as before.
    /// Without this a server that starts a task per request keeps every one of them, with all its registers reach. What
    /// the task borrowed stays with the root (Bible 20.9).
    ///
    /// Runs on every collection (as `prune_spawned`) and before the root closes, so that what the close does not depend
    /// on when the collector ran. Linear in the root's entries, which the collection traces anyway.
    pub(crate) fn prune_root(&mut self) {
        let Some(root) = self.resources.root else { return };
        let length = self.region_len(root);
        let mut kept = Vec::with_capacity(length);
        for index in 0..length {
            let entry = self.region_get(root, index);
            if !self.ended_with_nothing_to_close(entry) {
                kept.push(entry);
            }
        }
        if kept.len() == length {
            return;
        }
        okkama_devtrace::count!("runtime", "ended Future let go from the root (#1939)", length - kept.len());
        self.region_clear(root);
        // The list only gets shorter: what needed an overflow has one, so nothing is allocated here.
        for entry in kept {
            self.region_push(root, entry);
        }
    }

    /// Is `entry` a Future that ended, whose failure (if any) needs no report, with an empty cache and no inputs left,
    /// that holds no pin, is not pinned, and that no group lists?
    fn ended_with_nothing_to_close(&self, entry: Word) -> bool {
        if heap::kind(self.heap.header_of(entry)) != heap::FRAME {
            return false;
        }
        let ended = match tasks::get(entry, tasks::STATE) {
            tasks::DONE | tasks::CONSUMED => true,
            tasks::FAILURE_STATE => !self.undelivered(entry),
            _ => false,
        };
        ended
            && tasks::get(entry, tasks::FLAGS) & (DISCARDING_MEMBER | LINGERING) == 0
            && [tasks::Held::Owned, tasks::Held::Inputs].into_iter().all(|held| {
                let region = self.held(entry, held);
                region == UNBOUND || self.region_len(region) == 0
            })
            && !self.resources.lent_holders.contains_key(&entry)
            && !self.resources.pins.contains_key(&entry)
            && self.resources.identities.get(&entry).is_none_or(|identity| identity.groups.is_empty())
    }

    /// May closing `frame` meet an async destroy (its cache, its inputs, the Futures they hold)? Conservative: a
    /// packet, a group or a channel among them counts.
    fn holds_async_destroy(&self, frame: Word, depth: usize) -> bool {
        for held in [tasks::Held::Owned, tasks::Held::Inputs] {
            let region = self.held(frame, held);
            if region == UNBOUND {
                continue;
            }
            for index in 0..self.region_len(region) {
                let entry = self.region_get(region, index);
                if !self.resources.packets.is_empty() && self.live_token(entry) {
                    return true;
                }
                let header = self.heap.header_of(entry);
                match heap::kind(header) {
                    heap::FRAME if depth >= 4 || self.holds_async_destroy(entry, depth + 1) => return true,
                    heap::OBJECT => {
                        if self.states.contains_key(&entry) {
                            return true;
                        }
                        let descriptor = heap::payload(header) as usize;
                        if self.loaded.program.objects[descriptor].destroy
                            .is_some_and(|destroy| self.loaded.program.functions[destroy.0 as usize].is_async)
                        {
                            return true;
                        }
                    }
                    _ => {}
                }
            }
        }
        false
    }

    /// Remove `object` from `region`'s list (order is not kept: a close sorts by serial).
    fn region_remove(&mut self, region: Word, object: Word) {
        let length = self.region_len(region);
        let Some(index) = (0..length).find(|&index| self.region_get(region, index) == object) else { return };
        let last = self.region_get(region, length - 1);
        if length <= REGION_SLOTS {
            self.heap.set_field(region, index + 1, last);
            self.heap.set_field(region, length, UNBOUND);
            return;
        }
        // The last entry is in the overflow: it takes the removed one's place.
        let overflow = self.heap.field(region, 0);
        let value = self.heap.payload_mut::<RegionValue>(overflow).expect("region");
        value.entries.pop();
        if index < REGION_SLOTS {
            value.members.remove(&last);
        } else {
            value.members.remove(&object);
            if index - REGION_SLOTS < value.entries.len() {
                value.entries[index - REGION_SLOTS] = last;
            }
        }
        if value.entries.is_empty() {
            value.oldest = None;
        }
        if index < REGION_SLOTS {
            self.heap.set_field(region, index + 1, last);
        }
    }

    /// The collector reclaimed `released`: a discarding group among them no longer lists its members.
    pub(crate) fn discarding_released(&mut self, released: &[Word]) {
        if self.resources.discard_members.is_empty() && self.resources.discarding_packets.is_empty() {
            return;
        }
        for object in released {
            self.resources.discard_members.remove(object);
            let Some(crate::primitives::State::Group(group)) = self.states.get(object) else { continue };
            if !group.discarding {
                continue;
            }
            if let Some(packet) = group.resources {
                self.resources.discarding_packets.remove(&packet);
            }
            for entry in group.entries.clone() {
                if let Some(groups) = self.resources.discard_members.get_mut(&entry) {
                    groups.retain(|&listed| listed != *object);
                    if groups.is_empty() {
                        self.resources.discard_members.remove(&entry);
                    }
                }
            }
        }
    }
}
