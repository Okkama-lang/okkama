# Ownership in Sparrow 0.5 and Tweed, in one page

Champ's static model (OIR-2) was removed on 2026-11-20 (#911). Ownership is Sparrow 0.5's: the lowering emits cleanup
regions, and the runtime tracks resource identities. Tweed (#903) keeps that design and makes it cheap.

## Language rules (the Bible, ch. 11, 12, 18, 20)

- An object with `destroy` (a resource) is released exactly once:
  - at its owner scope's exit, in reverse creation order;
  - also on failure and on cancellation.
- Objects are immutable. A successor `^` makes a changed copy. `Atomic` is the only mutable cell, and it
  borrows: it never extends a lifetime.
- The first binding owns a fresh value. Later bindings, fields and parameters borrow it. A borrow must not
  outlive its owner.
- An un-awaited Future is settled when its owner closes. Groups and collectors hold Futures. `async destroy`
  is awaited.
- Plain values (no reachable `destroy`) need no tracking.

## How it works

| Piece | What | Where |
|---|---|---|
| region | a scope's cleanup record. `region.enter`, then `adopt` (own) or `track` (borrow-follow) of values, `transfer` to another region, `leave`/`unwind`/`settle` at exit | lowering emits them; `ir/regions.rs` drops what plainness proves unneeded; `failures.rs` runs them |
| identity | a registered resource object: serial (creation order) and owner (`Free`, a region). Created by `Runtime::created`/`created_built` | `failures.rs` |
| per-instance decision (#905) | a program-built object without its own destroy, builtin or `once` slot becomes an identity only when its fields, as built, reach one; runtime objects (groups, driver results) stay per type | `created_built`, `fields_may_reach_identity` |
| resource walk | finds the free identities a value reaches (adopt, transfer, keep at close) | `resource_graph_into` |
| structure index (#906) | per immutable container, the children that may hold an identity; found once, dropped with the container (watched); an empty one is the INERT bit instead (#1183) | `structure_of`, `remember_structure`, `inert_or_remember` |
| INERT (#1183) | header bit 30: this immutable container reaches no identity and never will (empty index, for good); set only by `Heap::set_inert` (reference arrays that are not buffers, closures, finished maps and boxes), by a walk or at birth (`arr.slice`, `arr.concat`, `map.new`, `map.merge` of parts that reach none; the shared empties); walks skip it before the visited set; the region-add test reads it, and since #1444 so do identity creation (`created_built` and machine code's inline test), packet member checks, message pins and the lent stop walk. `SPARROW_CORE_INERT=0` sets none; `SPARROW_CORE_CHECK_INERT=1` checks each against a fresh scan | `heap::interesting`, `set_inert`, `inherit_inert` |
| summary | an ownership-state cache of a container that reached no free identity; reset when an old identity becomes free | `summarize`, `freed` |
| identity storage (#528) | an object with a destroy of its own keeps serial and owner in two hidden words after its fields; frames and destroy-less carriers stay in the identity map | `Heap::object_words`, `owner_of`/`set_owner`/`serial_of` |
| static resource (#909 2b) | a call result (constructor or factory) the census places in its scope, in a sync or async body whose region does not settle, of a leaf type (own sync destroy, plain fields), alone in its region, all reachable code dominated by the creation: `resource.pin` instead of track/adopt, `resource.leave`/`resource.unwind` at the scope's exits, no region. An own async destroy (#329): in an async body whose region settles, alone in it: `resource.settle`/`resource.settle_unwind`, a suspension point that awaits the destroy shielded and observed like `region.settle` (pending destroy per frame in `static_settling`, a GC root) | `ir/statics.rs` (pass `statics`), `resource_pin`/`resource_close`/`resource_settle_start` in `failures.rs`, `rt_resource_settle` in `tasks.rs` |
| fast paths (#529) | machine code decides `region.track`/`adopt` and the per-instance identity of `obj.new` from headers (no identity, leaf, summarized container) and calls the helper only when it may matter; `SPARROW_CORE_PLAIN` keeps the helper | `jit.rs` `may_reach_identity`, `field_may_reach_identity` |
| inherited summary (#529) | an adopted big array is summarized at once; `arr.slice`/`arr.concat`/`map.new`/`map.merge` of summarized parts are summarized at birth, so versions of a growing map are never walked | `inherit_summary`, `region_add`, `ops::rt_exec` |
| root (#817) | a Future still running when its owner closes, or started into a group whose owner closed, detaches to the root region (not cancelled); a member started after the owner closed and already finished is closed at the call; the root closer destroys the detached outcomes after shutdown drains the spawned tasks (memo OIR-2-async-remaining §2.4). #1367: it awaits an async destroy (a shielded, observed destroy Future and the scheduler, resuming only its own work: never a frame it gave up, `ABANDONED`, `of_the_end`); what such a destroy leaves (spawned tasks, let-go members, a new root) ends as main's work did | `detach_to_root`, `close_future`, `close_root_awaiting`, `await_root_destroy`, `of_the_end`, `abandon_spawned`, `end_cleanup_round`, `GroupStart` |
| Future inputs (#587, OIR-2 §10.1) | a new Future owns the fresh call arguments in its INPUTS region (a frame word behind the registers, `FunctionInfo::held_at`, #932; borrowed ones keep their owner). An async body's outcome takes what it reaches of them (and input Futures whose caches it borrows); the rest is released when the action completes, before the Future publishes (COMPLETING, async destroys awaited shielded, a destroy failure aborts a reserved result). A driver keeps its INPUTS until the Future closes | `own_inputs`, `own_outcome`, `tasks::complete_action`/`finish_inputs` |
| awaited temporary (#932, OIR-2 §10.3) | a Future made by an async call and taken at once by `await.take` belongs to the awaiting frame: no `region.track` on the normal path. The await gets its own block, whose unwind edge goes to a landing block that tracks it in the scope's region and continues to the handler, so a failure or a cancellation before, during or after the callee closes it as before. A runtime driver keeps fresh inputs past settlement (#587, #845), so for a driver the track follows the take; a spent Future (consumed, no OWNED or INPUTS) is not kept and makes no region | `lowering::futures::own_awaited_temporaries`, `spent_future`, `rt_region_add` |
| driver inputs (#845) | a fresh Future a collector's own sequence makes (`item`) goes to the driver's INPUTS; taking the driver's outcome takes only OWNED, and the inputs close with the driver | `driver_input`, `take_outcome`, `drivers::collect_start` |
| channel packet (#587, OIR-2 §7.3) | an accepted fresh message moves from the send's INPUTS to the channel's packet region; delivery moves it to the receiver's INPUTS (its outcome takes it); a rendezvous hands it straight over. `Channel<T>`, `Sending<T>`, `Receiving<T>` carry `T` (identities when `T` may be a resource: compiler `ir::channel_carriers`, runtime `descriptor_flags`); the last capability to die closes the packet. Borrowed messages stay with their owner. #1312: `holders` counts the capabilities outside the channel's own packet (one inside an unread message does not hold it open); a pin that hands a capability into its own packet with none left outside closes the packet there. #1347: `in_packets` counts the capabilities other channels' packets own (`Runtime::channel_packets` maps a live packet to its channel); when a capability's death or a pin handover leaves a channel with all of `holders` in other packets, `closed_channels` walks forward through the packets and closes the set whose capabilities sit only in each other's packets and are pinned by no holder outside them (F1, `packet_capability_pinned` for `holders == 0`); a work list, at most `CLOSED_CHANNELS_MEMBERS` per walk (F3). #1363: a capability hidden in a Future a packet owns (not running, not pinned) counts inside it (`hidden_capabilities`; `Channel::hidden`, a hint, and `may_be_inside` start the walk). #1364: when the last pin of a capability in a live packet goes (a closing region's own pins, a packet drained in a close, a lent child that ends), its channel is checked again and what closes drains into the closing region or the child's keeper | `message_accept`, `message_deliver`, `channel_released`, `capability_moved`, `packet_held_only_by_itself`, `take_packet`, `closed_channels`, `unpinned_capabilities`, `close_unpinned_into`, `hidden_capabilities`, `hidden_moved`, `drivers::channel` |
| no ownership cycles (#1311, option B′) | an identity is never handed to a region it owns, directly or through its private regions (`owns_region`: a group's packet, a Future's cache and inputs, transitively). A group child whose walk finds, among what its close keeps, the owner of its keeper leaves what is kept with the close and pins it until the child closes (G1, G2; also a finished child); a lent pin whose keeper the identity owns is dropped (G3); a free pinned identity goes to the keeper with what it reaches (G4, #1345). A child rehomed from a group's drained packet gets the keeper the loop sends it to (another group, the root if running, else the closing region). #1353: a scope that receives a free value another holder pins owns it (`region_add`, `pinned_by_another`), so no callee adopts it as a fresh argument. Without such an owner nothing changes | `lent.rs` `lend`, `owns_region`, `kept_by_close`, `Lent::until_closed`, `release_lent_ended`; `hand_to_pin_holder` |
| message pins (#915, Book 20.2) | an accepted message pins each identity another owner keeps (holder: the channel's packet, then the receiving Future's cache, then the region that takes or returns the value via `pending_pins`); an owner that closes while a pin is held hands the identity to the holder; a holder that ends first drops its pin. A holder lists the identity as a tracked entry, so machine code never skips its exit. PINNED header bit; the tables are GC roots | `pin`, `release_pins_keeping`, `claim_pins`, `hand_to_pin_holder`, `message_accept`, `message_deliver` |
| keeper's Futures (#1354, #1356) | a Future a keeper takes with a child (lent, or a finished group child) gets a holder with that keeper: a holder it has follows it, a finished one pins its result's borrows (#1346), one that can still run gets a holder without pins that `publish` turns into result pins. A Future out of a drained packet that can still run leaves (its group, or the root) once the close's groups have closed and before its other Futures, with the Futures it reaches; `lend` never hands the keeper's owner to the keeper | `taken_by_keeper`, `lend_runnable`, `lend`, `region_close_until` |
| finished Future kept by a close (#1357) | a close that keeps a finished Future moves what its result (and its regions' entries) borrows of the closing region, with what that reaches there, into the Future's regions: where it was reached (the cache for the result, the INPUTS for a driver's inputs, a nested Future's cache for its result); not what the close keeps beside the finished Futures (a walk that stops at them, `WalkInfo::beside_finished`), not a static resource, never into a region the value owns. The walk is `holdings_walk`, shared with `pin_stops`; the keep walk runs again after it | `finished_keep`, `result_borrows`, `holdings_walk`, `region_close_until` |
| lazy region (#530) | machine code enters a region as 0; the first add that holds something (`rt_region_add`) or a transfer into it (`rt_region_new`) makes it; leave, unwind and settle skip a region never made. `SPARROW_CORE_PLAIN` makes regions eagerly | `jit.rs` `RegionEnter`, `RegionTransfer` |
| kept packet (#1250) | a close that keeps one value and a graph of ≥ 8 identities (or a packet) makes it one packet: members' owner words name its token (`Owner::Packet`, tagged address), `owner_of` answers with the packet's owner. Track/adopt/transfer/keep take it whole at its root and walk on from its frontier (where its members reach outside); any other path dissolves it into the regions that listed it, which is the state without packets. A close dissolves what it destroys first, so the destroy order is unchanged. GC: ephemerons (alive while the token or a member is). `SPARROW_CORE_PACKETS=0` forms none | `packets.rs` (in `failures`), `walk`, `settle_packets`, `form_packet` |
| close | destroys the owned identities in reverse serial order, owner before fields; async destroys are awaited (`rt_region_settle`). A single ordinary async-destroy object with no possible kept graph skips private-region draining and sorting; both paths select ownership/keep/pins through `region_action` (#329) | `region_close`, `tasks.rs` |

## Late edges (#907)

A summary says "this immutable container reaches no free identity". Values that gain references after they are
built could break that; each one is handled:

| Late edge | Why a summary stays true | Test |
|---|---|---|
| `Atomic.replace` | An Atomic names, it does not own: a resource stored in it keeps its owner, so nothing becomes free; a walk stops at an owned Atomic | `an_atomic_in_a_summarized_container_borrows_a_late_resource` |
| A Future's outcome | Frames are never summarized (a walk counts them as an event), and an adopted array holding Futures is not summarized either; the outcome lives in the frame's private region, and taking it calls `freed`, which drops every summary | the #817/#845 tests |
| Builders and other in-place payloads | Only finished maps and `any` boxes are indexed, summarized or INERT; other payloads change in place and are walked each time. A map builder (`MapValue::building`, #1183) has its values pushed by every walk and is never indexed, summarized or inert. Builders are internal to lowering and never stored in a container | `a_map_builder_is_walked_every_time_and_never_indexed` |
| `obj.init` | An object whose reference field is still unbound when it is created gets an identity (`fields_may_reach_identity`), so a later store is walked | #905 tests |
| `once let` | The compiler refuses a `once` value that can keep a resource | lowering |

A summary inherited at birth (#529) only comes from summarized parts, so it obeys the same rules.

**Measuring.** `OKKAMA_DEV=runtime` counts identities requested and skipped by type, region helpers, walks by
caller and steps, and structure indexes. `bench/ownership/run.py` compares against CPython (#908).

**Checker (#910).** `ir/linearity.rs` checks after the IR passes that each region and static resource is opened
once, used only while open and closed exactly once on every path (failure paths included). Debug builds and
`OKKAMA_VERIFY_OWNERSHIP=1` only. Its first find: an early return's defers tracked fresh values in a nested scope
the return had already closed (fixed in `exit_scopes`). Since #1073 it also refuses a resource (an object
with its own destroy made by `obj.new`, a call or `await.take`) that may be in no region (not tracked, adopted,
transferred or pinned) when the function leaves, other than the value returned or thrown, and a `region.enter` of
a region that may still be open. A `return` through nested scopes re-tracks the kept value in each next region.
Since #1093 a call's result is a resource only where the ownership census (`ir/ownership.rs`, its creation sites)
calls it a new identity: a view field returning its owner's field or a closure returning its argument makes none
(call resolution shared through `ownership::resolved_call`). A call whose callee adopts the parameter owns the
fresh argument (#555; a worker entry's rebuilt receiver), on the call's failure path too, and a branch moves a
resource's state into the block parameter it is passed to. The `statics` pass removes the regions it empties,
so it leaves none open when it runs without `regions`.
Since #1099 lowering tracks a closure's or a view field's result in its scope like any call's (`BodyLowerer::emit`;
since #1102 a bound async action's Future too, which `futures::own_awaited_temporaries` treats as #932 does a direct
call's, a closure not defined in the function counting as a driver), and `lowering::untrack_borrowed_results` drops that track again where the census reports no
creation, so a discarded new resource is destroyed at its scope's end and a borrowed result stays untracked.

**Next.** The static pass (#909 2b) takes a resource alone in its region or the oldest member of one (newer
members close first). Several static resources per region, drop flags for conditional creation and direct JIT
destroy calls are the next steps. One linearity checker runs in debug
and CI only (#910). Late edges stay conservative (#907).
