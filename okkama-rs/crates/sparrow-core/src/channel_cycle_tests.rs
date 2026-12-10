//! #1347: channels whose unread messages hold only each other's capabilities close with the last capability
//! outside them (`Runtime::closed_channels`), and a channel held from outside keeps the set open. Each message is a
//! Msg holding a Res (traced when destroyed) and a capability of another channel; capabilities are Cap objects
//! carrying the channel's state, as the channel intrinsics make them.
use super::*;
use crate::primitives::{Channel, State};

const PROGRAM: &str = "sparrow 19\nmodule \"channels\" \"1.0.0\"\ntype t0 int\ntype t1 object obj0\ntype t2 object obj1\n\
    type t3 future t0\n\
    object obj0 \"Res\" {\n field \"n\" t0\n destroy f1\n}\n\
    object obj1 \"Cap\" {\n destroy f2\n}\n\
    object obj2 \"Msg\" {\n field \"r\" t1\n field \"cap\" t2\n}\n\
    object obj3 \"Note\" {\n field \"r\" t1\n field \"later\" t3\n}\n\
    function f0 \"main\" {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\n\
    function f1 \"Res.destroy\" {\n registers [t1]\n params [r0]\n result void\n 0: ret _\n}\n\
    function f2 \"Cap.destroy\" {\n registers [t2]\n params [r0]\n result void\n 0: ret _\n}\n\
    function f3 \"sender\" async {\n registers [t0]\n params []\n result t0\n 0: const r0, int 0\n 1: ret r0\n}\n\
    entry f0\n";

struct World {
    runtime: Box<Runtime>,
    trace: std::path::PathBuf,
    /// A frame with no inputs: what it sends is free, so the packet takes it whole.
    sender: Word,
}

impl World {
    fn new() -> Self {
        let program = okkama_sparrow::assemble(PROGRAM).unwrap();
        let mut runtime = Box::new(Runtime::new(crate::program::Loaded::new(program)).unwrap());
        runtime.resources.enabled = true;
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let trace = std::env::temp_dir().join(format!(
            "channel-cycles-{}-{}.trace",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        runtime.resources.trace = Some(std::fs::File::create(&trace).unwrap());
        let sender = runtime.future_new(3, &[]);
        runtime.roots.push((sender, Repr::Ref));
        Self { runtime, trace, sender }
    }

    fn region(&mut self) -> Word {
        let region = self.runtime.heap.allocate_array(Repr::Ref, &[UNBOUND; 1 + REGION_SLOTS]);
        self.runtime.roots.push((region, Repr::Ref));
        region
    }

    fn channel(&mut self) -> Rc<RefCell<Channel>> {
        Rc::new(RefCell::new(Channel {
            capacity: 4, closed: false, repr: None, messages: Default::default(), senders: Default::default(),
            receivers: Default::default(), packet: UNBOUND, holders: 0, in_packets: 0, hidden: 0,
        }))
    }

    /// A new capability of `channel`, free.
    fn capability(&mut self, channel: &Rc<RefCell<Channel>>) -> Word {
        let object = self.runtime.heap.object_new(1, &[]);
        self.runtime.roots.push((object, Repr::Ref));
        self.runtime.state_new(object, State::Channel(channel.clone()));
        self.runtime.channel_holder(channel, 1, object);
        object
    }

    /// A capability of `channel` that `region` owns (a binding).
    fn bound(&mut self, region: Word, channel: &Rc<RefCell<Channel>>) -> Word {
        let object = self.capability(channel);
        self.runtime.region_add(region, object, true);
        object
    }

    /// Sends, unread, into `channel` a message with a Res and a fresh capability of `of`.
    fn send(&mut self, channel: &Rc<RefCell<Channel>>, of: &Rc<RefCell<Channel>>) -> Word {
        let cap = self.capability(of);
        let res = self.runtime.heap.object_new(0, &[7]);
        self.runtime.created(0, res);
        let message = self.runtime.heap.object_new(2, &[res, cap]);
        self.runtime.created(2, message);
        self.runtime.roots.push((message, Repr::Ref));
        channel.borrow_mut().messages.push_back(message);
        let sender = self.sender;
        self.runtime.message_accept(sender, channel, message, Repr::Ref);
        message
    }

    fn close(&mut self, region: Word) {
        let mut ctx = Ctx {
            status: OK,
            stack_limit: 0,
            failure: UNBOUND,
            runtime: &mut *self.runtime,
            entry_frame: crate::runtime::frame_pointer!(),
            scratch: UNBOUND,
        };
        let failure = self.runtime.region_close(&mut ctx, region, &[], None);
        assert!(failure.is_none() && ctx.status == OK, "a destroy failed");
    }

    /// The Res destroys traced so far.
    fn res_destroyed(&self) -> usize {
        std::fs::read_to_string(&self.trace).unwrap().lines().filter(|line| line.starts_with("Res ")).count()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.trace);
    }
}

fn counts(channel: &Rc<RefCell<Channel>>) -> (usize, usize) {
    let channel = channel.borrow();
    (channel.holders, channel.in_packets)
}

/// Two channels, each with an unread message holding a fresh capability of the other: a capability entering the other
/// channel's packet is counted in `in_packets`. When the bindings close, both packets close with them, once.
/// #1362: a close queues a channel's capability apart from the groups, to be handled after the Futures
/// (`queue_private`), so that a child outliving the close takes a bound capability it borrows before it closes.
#[test]
fn a_close_queues_a_channels_capability_after_the_futures_not_with_the_groups() {
    let mut world = World::new();
    let channel = world.channel();
    let capability = world.capability(&channel);
    let (mut groups, mut futures, mut capabilities) = (Vec::new(), Vec::new(), Vec::new());
    world.runtime.queue_private(capability, &mut groups, &mut futures, &mut capabilities);
    world.runtime.queue_private(world.sender, &mut groups, &mut futures, &mut capabilities);
    assert_eq!((groups, futures, capabilities), (vec![], vec![world.sender], vec![capability]));
}

#[test]
fn two_channels_whose_unread_messages_hold_each_other_close_with_their_bindings() {
    let mut world = World::new();
    let scope = world.region();
    let (x, y) = (world.channel(), world.channel());
    world.bound(scope, &x);
    world.bound(scope, &y);
    world.send(&x, &y);
    world.send(&y, &x);
    assert_eq!((counts(&x), counts(&y)), ((2, 1), (2, 1)), "each: its binding and one capability in the other packet");
    assert_eq!(world.runtime.channel_packets.len(), 2, "both packets are live");
    world.close(scope);
    assert_eq!(world.res_destroyed(), 2, "both messages closed with the bindings");
    assert_eq!((x.borrow().packet, y.borrow().packet), (UNBOUND, UNBOUND));
    assert!(world.runtime.channel_packets.is_empty(), "no live packet left");
    assert_eq!((counts(&x), counts(&y)), ((0, 0), (0, 0)));
}

/// The same cycle, with a third capability of `x` in an outer scope that stays open: whoever holds it can still read
/// `x`'s message and reach `y`, so nothing closes with the inner scope. The outer scope's close closes both.
#[test]
fn a_cycle_a_capability_outside_holds_stays_open_until_that_capability_closes() {
    let mut world = World::new();
    let outer = world.region();
    let inner = world.region();
    let (x, y) = (world.channel(), world.channel());
    world.bound(outer, &x);
    world.bound(inner, &x);
    world.bound(inner, &y);
    world.send(&x, &y);
    world.send(&y, &x);
    world.close(inner);
    assert_eq!(world.res_destroyed(), 0, "held from outside");
    assert_eq!((counts(&x), counts(&y)), ((2, 1), (1, 1)));
    assert!(x.borrow().packet != UNBOUND && y.borrow().packet != UNBOUND);
    world.close(outer);
    assert_eq!(world.res_destroyed(), 2, "closed with the last outside capability");
}

/// `x` and `y` hold each other, and `z`'s packet holds a capability of `x` too; `z` is bound in an outer scope. When
/// the inner scope closes, `x` has capabilities only in packets, but one of them is in `z`'s, which is held from
/// outside: `x` leaves the set, and with it `y`, whose only capability is in `x`'s packet. When `z` closes, its
/// packet takes `x`'s capability out of the packets (`in_packets` drops), the capability dies in that close, and the
/// cycle closes there too: every message once.
#[test]
fn a_member_held_through_a_live_packet_keeps_the_set_open() {
    let mut world = World::new();
    let outer = world.region();
    let inner = world.region();
    let (x, y, z) = (world.channel(), world.channel(), world.channel());
    world.bound(outer, &z);
    world.bound(inner, &x);
    world.bound(inner, &y);
    world.send(&x, &y);
    world.send(&y, &x);
    world.send(&z, &x);
    world.close(inner);
    assert_eq!(world.res_destroyed(), 0, "z's packet can still give x's capability to a reader");
    assert_eq!((counts(&x), counts(&y)), ((2, 2), (1, 1)));
    world.close(outer);
    assert_eq!(world.res_destroyed(), 3, "z's message, then the cycle it held open");
    assert_eq!((x.borrow().packet, y.borrow().packet, z.borrow().packet), (UNBOUND, UNBOUND, UNBOUND));
    assert_eq!((counts(&x), counts(&y), counts(&z)), ((0, 0), (0, 0), (0, 0)));
}

/// A capability delivered out of another channel's packet is counted there no more: the reader holds it.
#[test]
fn a_capability_delivered_from_another_channels_packet_leaves_in_packets() {
    let mut world = World::new();
    let scope = world.region();
    let (x, y) = (world.channel(), world.channel());
    world.bound(scope, &x);
    world.bound(scope, &y);
    let message = world.send(&x, &y);
    assert_eq!(counts(&y), (2, 1));
    let receiver = world.runtime.future_new(3, &[]);
    world.runtime.roots.push((receiver, Repr::Ref));
    let packet = x.borrow().packet;
    world.runtime.message_deliver(packet, receiver, message, Repr::Ref);
    assert_eq!(counts(&y), (2, 0), "the reader's inputs hold it now");
}

/// The capability of `channel`'s message (`send`'s), and its channel.
fn capability_of(world: &World, message: Word) -> Word {
    world.runtime.heap.field(message, 1)
}

/// #1347 (F1): a channel whose own unread message holds its capability, which another holder also pins (an unread
/// message of a channel outside, as `Own(msgs)` sent elsewhere). When the binding closes, that holder can still read
/// the channel: nothing closes. Without the pin the packet closes with the binding (#1312).
#[test]
fn an_own_capability_another_holder_pins_keeps_the_channel_open() {
    for pinned in [true, false] {
        let mut world = World::new();
        let scope = world.region();
        let outside = world.region();
        let x = world.channel();
        world.bound(scope, &x);
        let message = world.send(&x, &x);
        let cap = capability_of(&world, message);
        assert_eq!(counts(&x), (1, 0), "the capability in its own packet is not counted");
        if pinned {
            world.runtime.pin(cap, outside);
        }
        world.close(scope);
        assert_eq!(world.res_destroyed(), usize::from(!pinned), "pinned: {pinned}");
        assert_eq!(x.borrow().packet == UNBOUND, !pinned, "pinned: {pinned}");
    }
}

/// #1347 (F1): two channels holding each other, and `x`'s capability in `y`'s packet is pinned by a holder outside
/// the pair: whoever holds that pin can read `x` and reach `y`, so the pair stays open. A pin by the packet of the
/// other member closes with it: the pair closes.
#[test]
fn a_cycle_member_another_holder_pins_stays_open() {
    for outside_pin in [true, false] {
        let mut world = World::new();
        let scope = world.region();
        let outside = world.region();
        let (x, y) = (world.channel(), world.channel());
        world.bound(scope, &x);
        world.bound(scope, &y);
        world.send(&x, &y);
        let message = world.send(&y, &x);
        let cap = capability_of(&world, message);
        let holder = if outside_pin { outside } else { x.borrow().packet };
        world.runtime.pin(cap, holder);
        world.close(scope);
        assert_eq!(world.res_destroyed(), if outside_pin { 0 } else { 2 }, "outside pin: {outside_pin}");
    }
}

/// #1347 (F3): a chain of channels, each unread message holding the sending end of the next, bound in nested scopes
/// that close from the tail (Fable's p1): every close walks forward along the chain, so each walk is bounded by
/// `CLOSED_CHANNELS_MEMBERS` and the steps grow linearly with the chain. When the head's binding closes, the chain
/// closes by the ordinary cascade, every message once.
#[test]
fn a_walk_along_a_chain_of_channels_is_bounded() {
    let links = CLOSED_CHANNELS_MEMBERS + 44;
    let mut world = World::new();
    world.runtime.stats = Some(Box::default());
    let channels: Vec<_> = (0..links).map(|_| world.channel()).collect();
    let scopes: Vec<_> = (0..links).map(|_| world.region()).collect();
    for (scope, channel) in scopes.iter().zip(&channels) {
        world.bound(*scope, channel);
    }
    for pair in channels.windows(2) {
        world.send(&pair[0], &pair[1]);
    }
    for &scope in scopes.iter().rev() {
        world.close(scope);
    }
    assert_eq!(world.res_destroyed(), links - 1, "every message once");
    let stat = |key: &str| world.runtime.stats.as_ref().and_then(|stats| stats.get(key).copied()).unwrap_or(0);
    assert!(stat(CHANNEL_WALK_MEMBERS_STAT) as usize <= CLOSED_CHANNELS_MEMBERS, "{}", stat(CHANNEL_WALK_MEMBERS_STAT));
    let bound = 4 * links * CLOSED_CHANNELS_MEMBERS;
    assert!(stat(CHANNEL_WALK_STEPS_STAT) as usize <= bound, "{} steps, bound {bound}", stat(CHANNEL_WALK_STEPS_STAT));
}

/// #1364: a channel whose own unread message holds its capability, pinned by a holder outside (F1), stays open when its
/// binding closes. When the region holding that pin closes, nothing can read the channel any more: its packet closes
/// into that region, with its message, once.
#[test]
fn a_channel_closes_when_the_region_holding_the_last_pin_closes() {
    let mut world = World::new();
    let scope = world.region();
    let outside = world.region();
    let x = world.channel();
    world.bound(scope, &x);
    let message = world.send(&x, &x);
    let cap = capability_of(&world, message);
    world.runtime.pin(cap, outside);
    world.close(scope);
    assert_eq!(world.res_destroyed(), 0, "the pin keeps it readable");
    world.close(outside);
    assert_eq!(world.res_destroyed(), 1, "the message, once");
    assert_eq!(x.borrow().packet, UNBOUND);
}

/// #1364: the same pin held by another channel's packet (an unread message of `z`, as `Own(msgs)` sent into it). When
/// `z` closes with its binding, its packet drains into the closing region and its pins go: `x` closes there too.
#[test]
fn a_channel_closes_when_the_packet_holding_the_last_pin_closes() {
    let mut world = World::new();
    let scope = world.region();
    let outer = world.region();
    let (x, z, w) = (world.channel(), world.channel(), world.channel());
    world.bound(scope, &x);
    world.bound(outer, &z);
    world.bound(outer, &w);
    let message = world.send(&x, &x);
    world.send(&z, &w);
    let cap = capability_of(&world, message);
    let holder = z.borrow().packet;
    world.runtime.pin(cap, holder);
    world.close(scope);
    assert_eq!(world.res_destroyed(), 0, "z's unread message can still read x");
    world.close(outer);
    assert_eq!(world.res_destroyed(), 2, "z's message, then x's, once each");
    assert_eq!((x.borrow().packet, z.borrow().packet), (UNBOUND, UNBOUND));
}

/// #1364: a pair of channels holding each other, `x`'s capability in `y`'s packet pinned by an outside holder (F1).
/// When that holder closes, the pair is checked again and closes, both messages once.
#[test]
fn a_cycle_closes_when_its_outside_pin_goes() {
    let mut world = World::new();
    let scope = world.region();
    let outside = world.region();
    let (x, y) = (world.channel(), world.channel());
    world.bound(scope, &x);
    world.bound(scope, &y);
    world.send(&x, &y);
    let message = world.send(&y, &x);
    let cap = capability_of(&world, message);
    world.runtime.pin(cap, outside);
    world.close(scope);
    assert_eq!(world.res_destroyed(), 0);
    world.close(outside);
    assert_eq!(world.res_destroyed(), 2);
    assert_eq!((x.borrow().packet, y.borrow().packet), (UNBOUND, UNBOUND));
}

/// #1363: a channel whose own capability is hidden in the inputs of a Future its unread message holds (`Note(Res,
/// Worker().holds(notes.sending()))`) closes with its binding, as when the message holds the capability: only the
/// reader of the message can await that Future. Not when the Future runs (it can read the channel itself), nor when
/// somebody pins it (whoever holds the pin can await it): a missed close there, never a wrong one.
#[test]
fn a_capability_hidden_in_a_cold_future_of_an_unread_message_counts_inside() {
    for case in ["cold", "running", "pinned"] {
        let mut world = World::new();
        let scope = world.region();
        let outside = world.region();
        let x = world.channel();
        world.bound(scope, &x);
        let future = world.runtime.future_new(3, &[]);
        world.runtime.roots.push((future, Repr::Ref));
        let cap = world.capability(&x);
        let inputs = world.runtime.frame_inputs(future);
        world.runtime.set_owner(cap, Owner::Region(inputs));
        world.runtime.region_push(inputs, cap);
        match case {
            "running" => crate::tasks::set(future, crate::tasks::STATE, crate::tasks::RUNNING),
            "pinned" => world.runtime.pin(future, outside),
            _ => {}
        }
        let res = world.runtime.heap.object_new(0, &[7]);
        world.runtime.created(0, res);
        let message = world.runtime.heap.object_new(3, &[res, future]);
        world.runtime.created(3, message);
        world.runtime.roots.push((message, Repr::Ref));
        x.borrow_mut().messages.push_back(message);
        let sender = world.sender;
        world.runtime.message_accept(sender, &x, message, Repr::Ref);
        assert_eq!(world.runtime.owner_of(future), Some(Owner::Region(x.borrow().packet)), "{case}: the packet owns it");
        assert_eq!(counts(&x), (2, 0), "{case}: the binding and the hidden capability");
        world.close(scope);
        assert_eq!(world.res_destroyed(), usize::from(case == "cold"), "{case}");
        assert_eq!(x.borrow().packet == UNBOUND, case == "cold", "{case}");
    }
}
