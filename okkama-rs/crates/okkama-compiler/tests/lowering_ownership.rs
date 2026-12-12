//! Lowering владения (OIR-2 §7, §19.3): регионы областей, `defer`, `destroy`.

use okkama_compiler::SourceFile;
use okkama_compiler::ir::{self, InstKind, TermKind};
use okkama_compiler::lowering::{self, LoweringError, lower_program};
use okkama_compiler::syntax::{self, ParseOptions, prune};

/// The lowering's regions as the passes after it leave them, without the static pass (#909 2b: it replaces the
/// regions of local resources, and tests/statics.rs covers it).
fn lower(text: &str) -> Result<ir::Module, LoweringError> {
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    lowering::with_passes("regions,tail-calls,fold,hoist,undef,jumps", || lower_program(&prune::strip_test_items(program)))
}

fn module(text: &str) -> ir::Module {
    let module = lower(text).unwrap_or_else(|error| panic!("{text}: {error}"));
    ir::verify(&module).expect("lowering output verifies");
    module
}

fn function<'m>(module: &'m ir::Module, symbol: &str) -> &'m ir::Function {
    module
        .functions
        .iter()
        .find(|function| function.symbol == symbol)
        .expect("function exists")
}

fn count(function: &ir::Function, matches: impl Fn(&InstKind) -> bool) -> usize {
    function
        .blocks
        .iter()
        .flat_map(|block| &block.insts)
        .filter(|inst| matches(&inst.kind))
        .count()
}

const RES: &str =
    "module app v1.0.0; object Res { has n is int; Res(:n); destroy { confirm n > 0; } }";

#[test]
fn modules_without_destroy_emit_no_regions() {
    let text = module("module app v1.0.0; object P { has n is int; P(:n); } main() is int { let p = P(n: 1); 0; }")
        .to_string();
    assert!(!text.contains("region."), "{text}");
}

#[test]
fn bindings_own_and_call_results_are_tracked() {
    let module = module(&format!(
        "{RES} main() is int {{ let r = Res(n: 1); Res(n: 2); 0; }}"
    ));
    let text = module.to_string();
    assert!(text.contains("    destroy = @Res.destroy\n"), "{text}");
    assert!(text.contains("[destroy Res]"), "{text}");
    let main = function(&module, "main");
    // Оба результата конструктора учитываются, `let` принимает первый во владение.
    assert_eq!(
        count(main, |kind| matches!(kind, InstKind::RegionTrack { .. })),
        2
    );
    assert_eq!(
        count(main, |kind| matches!(kind, InstKind::RegionAdopt { .. })),
        1
    );
    // Регион тела закрывается на нормальном пути и на пути отказа. Регион
    // корня `main` ничем не владеет (параметров нет) и убран.
    assert_eq!(count(main, |kind| matches!(kind, InstKind::RegionEnter)), 1);
    assert_eq!(
        count(main, |kind| matches!(kind, InstKind::RegionLeave { .. })),
        1
    );
    assert_eq!(
        count(main, |kind| matches!(kind, InstKind::RegionUnwind { .. })),
        1
    );
    // Конструктор Res ничем не владеет (поле — int): региона у него нет.
    let ctor = function(&module, "Res.new#0");
    assert_eq!(count(ctor, |kind| matches!(kind, InstKind::RegionEnter)), 0);
}

#[test]
fn discarded_await_results_are_tracked_by_the_enclosing_block() {
    // A resource whose field may hold another one stays with its region (the static pass of #909 leaves it), so
    // the regions the lowering chose stay visible.
    let module = module(
        "module app v1.0.0; role Tag { t() is int; } object Mark does Tag { Mark(); t() is int { 1; } destroy { } } \
         object Res { has n is int; has tag is Tag; Res(:n, :tag); destroy { confirm n > 0; } } \
         object Work { Work(); async make() is Res { Res(n: 2, tag: Mark()); } } \
         async main() is int { Res(n: 4, tag: Mark()); { Res(n: 1, tag: Mark()); await Work().make(); \
         Res(n: 3, tag: Mark()); } 0; }"
    );
    let main = function(&module, "main");
    let insts: Vec<_> = main.blocks.iter().flat_map(|block| &block.insts).collect();
    let awaited = insts.iter().find(|inst| matches!(inst.kind, InstKind::AwaitTake(_)))
        .expect("await exists").result.expect("await returns Res");
    let tracked_region = |value| {
        let regions: Vec<_> = insts.iter().filter_map(|inst| match inst.kind {
            InstKind::RegionTrack { region, value: tracked } if tracked == value => Some(region),
            _ => None,
        }).collect();
        assert_eq!(regions.len(), 1, "each temporary is tracked exactly once:\n{module}");
        regions[0]
    };
    let region = tracked_region(awaited);
    let calls: Vec<_> = insts.iter().filter_map(|inst| match &inst.kind {
        InstKind::Call { func, .. } if module.functions[func.0].symbol == "Res.new#0" => inst.result,
        _ => None,
    }).collect();
    assert_eq!(calls.len(), 3, "{module}");
    assert_ne!(tracked_region(calls[0]), region, "outer scope stays separate:\n{module}");
    assert_eq!(tracked_region(calls[1]), region, "preceding temporary shares the region:\n{module}");
    assert_eq!(tracked_region(calls[2]), region, "following temporary shares the region:\n{module}");
    assert_eq!(count(main, |kind| matches!(kind,
        InstKind::RegionLeave { region: closed, keep: None } if *closed == region
    )), 1, "discarded result does not escape the block:\n{module}");
    assert_eq!(count(main, |kind| matches!(kind,
        InstKind::RegionUnwind { region: closed, .. } if *closed == region
    )), 1, "failure also closes the block:\n{module}");
}

#[test]
fn defers_run_on_exits_and_join_failures_as_secondary() {
    let module = module(&format!(
        "{RES} object Log {{ Log(); fail() is void {{ confirm false; }} }} \
         main() is int {{ defer Log().fail(); defer Log().fail(); 0; }}"
    ));
    let main = function(&module, "main");
    // Каждый defer — на нормальном выходе и в цепочке отказа.
    let calls = count(main, |kind| matches!(kind, InstKind::Call { .. }));
    assert!(calls >= 8, "{} calls in\n{module}", calls);
    assert_eq!(
        count(main, |kind| matches!(kind, InstKind::FailSecondary { .. })),
        2,
        "{module}"
    );
    let raises = main
        .blocks
        .iter()
        .filter(|block| matches!(block.term.kind, TermKind::Raise(_)))
        .count();
    // Цепочка отказа заканчивается одним `raise`: блоки, которые только
    // передают отказ дальше, пропускаются.
    assert_eq!(raises, 1, "{module}");
}

#[test]
fn destroy_rules_are_semantic_errors() {
    for (text, expected) in [
        (
            "module app v1.0.0; object Box { has n is int = 0; Box(); next() is ^Box { ^n = n + 1; } \
             destroy { ^n = 1; } } main() is int { 0; }",
            "Successor assignment is not allowed inside destroy",
        ),
        (
            "module app v1.0.0; object Box { Box(); destroy { return; } } main() is int { 0; }",
            "return is only allowed inside an action",
        ),
        (
            "module app v1.0.0; object Box { Box(); destroy { } destroy { } } main() is int { 0; }",
            "Object \"Box\" cannot declare more than one destroy block",
        ),
        (
            "module app v1.0.0; object Counter { has v is int; Counter(:v); inc() is ^Counter { ^v = v + 1; } } \
             main() is int { let c = Counter(v: 1); defer c.inc(); 0; }",
            "Successor action result must be used",
        ),
    ] {
        let error = lower(text).unwrap_err();
        assert!(
            matches!(error, LoweringError::Invalid { .. }),
            "{text}: {error:?}"
        );
        assert_eq!(error.message(), expected, "{text}");
    }
}

#[test]
fn regions_without_identities_are_elided() {
    let module = module(&format!(
        "{RES} object Point {{ has x is int; Point(:x); sum(b is int) is int {{ x + b; }} }} \
         object Holder {{ has res is Res; Holder(:res); lent() is Res {{ res; }} }} \
         main() is int {{ let r = Res(n: 1); let h = Holder(res: Res(n: 3)); Point(x: 2).sum(1); }}"
    ));
    // Только скаляры: регионы не открываются вовсе.
    let sum = function(&module, "Point.sum");
    assert_eq!(count(sum, |kind| matches!(kind, InstKind::RegionEnter)), 0);
    assert_eq!(count(sum, |kind| matches!(kind, InstKind::RegionLeave { .. })), 0);
    assert_eq!(count(sum, |kind| matches!(kind, InstKind::RegionUnwind { .. })), 0);
    // Конструктор, владеющий объектом с destroy, отдаёт его вызывающему:
    // `region.leave …, keep`.
    let holder = function(&module, "Holder.new#0");
    assert_eq!(
        count(holder, |kind| matches!(kind, InstKind::RegionLeave { keep: Some(_), .. })),
        1
    );
    // Объект с destroy по-прежнему принадлежит региону области.
    let main = function(&module, "main");
    assert!(count(main, |kind| matches!(kind, InstKind::RegionAdopt { .. })) >= 1);
    assert!(count(main, |kind| matches!(kind, InstKind::RegionLeave { .. })) >= 1);
}

/// Функции, которые ничего с `destroy` не захватывают, регионы не
/// учитывают, даже если `destroy` в программе есть (#292).
#[test]
fn plain_closures_are_not_tracked() {
    let module = module(&format!(
        "{RES} object Pipeline {{ Pipeline(); adder(amount is int) is (int) is int {{ (value is int) is int {{ value + amount; }}; }} \
         compose(f is (int) is int, g is (int) is int) is (int) is int {{ (value is int) is int {{ g(f(value)); }}; }} }} \
         main() is int {{ let r = Res(n: 1); let p = Pipeline(); let both = p.compose(p.adder(1), p.adder(2)); both(3); }}"
    ));
    for symbol in ["Pipeline.adder", "Pipeline.compose"] {
        let function = function(&module, symbol);
        assert_eq!(count(function, |kind| matches!(kind, InstKind::RegionEnter)), 0, "{symbol}");
        // Без регионов тело — один блок (`ir::cfg::merge_blocks`).
        assert_eq!(function.blocks.len(), 1, "{symbol}");
    }
    let main = function(&module, "main");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::RegionTrack { .. })), 1, "only Res");
}

/// Plainness of a role is per instance (#268, done by #292): `Source<int>`
/// has only plain implementers, so a value known as one is not tracked,
/// although `Source<string>` has one that owns a resource and is.
#[test]
fn role_plainness_is_per_instance() {
    let module = module(&format!(
        "{RES} role Source<T> {{ item() is T; }} \
         object Plain<T> does Source<T> {{ has value is T; Plain(:value); item() is T {{ value; }} }} \
         object Leaky does Source<string> {{ has res is Res; Leaky(:res); item() is string {{ \"x\"; }} }} \
         object Factory {{ Factory(); ints() is Source<int> {{ Plain(value: 1); }} strings(owned is bool) is Source<string> {{ \
             if owned {{ Leaky(res: Res(n: 1)); }} else {{ Plain(value: \"y\"); }} }} }} \
         object Reader {{ Reader(); \
             ints(factory is Factory) is int {{ let source = factory.ints(); source.item(); }} \
             strings(factory is Factory) is int {{ let source = factory.strings(true); source.item().length(); }} }} \
         main() is int {{ let factory = Factory(); let reader = Reader(); reader.ints(factory) + reader.strings(factory); }}"
    ));
    let ownership = |kind: &InstKind| {
        matches!(kind, InstKind::RegionTrack { .. } | InstKind::RegionAdopt { .. } | InstKind::RegionTransfer { .. })
    };
    assert_eq!(count(function(&module, "Reader.ints"), ownership), 0, "Source<int> is plain");
    assert!(count(function(&module, "Reader.strings"), ownership) >= 1, "Source<string> is not");
}

/// Замыкание, захватившее объект с `destroy`, владеет им: функции программы
/// по-прежнему учитываются регионами (#292).
#[test]
fn closures_that_capture_resources_stay_tracked() {
    let module = module(&format!(
        "{RES} object Keeper {{ Keeper(); keep(res is Res) is () is Res {{ () is Res {{ res; }}; }} }} \
         main() is int {{ let keep = Keeper().keep(Res(n: 1)); let res = keep(); 0; }}"
    ));
    let keep = function(&module, "Keeper.keep");
    assert_eq!(count(keep, |kind| matches!(kind, InstKind::RegionTrack { .. })), 1);
    let main = function(&module, "main");
    assert!(count(main, |kind| matches!(kind, InstKind::RegionAdopt { .. })) >= 1);
}

/// `async destroy` (#154): scopes of async functions close with
/// `region.settle`, so the destroy is awaited; synchronous ones keep
/// `region.leave`, and a program without an async destroy never settles.
#[test]
fn async_destroys_are_settled_in_async_functions() {
    let conn = "module app v1.0.0; object Conn { has n is int; Conn(:n); ok() is bool { n > 0; } async destroy { confirm n > 0; } } \
        object Res { has n is int; Res(:n); destroy { confirm n > 0; } }";
    let settled = module(&format!(
        "{conn} object Job {{ Job(); async run() is int {{ let c = Conn(n: 1); confirm c.ok(); 1; }} work() is int {{ let r = Res(n: 1); 2; }} }} \
         async main() is int {{ await Job().run(); }}"
    ));
    let text = settled.to_string();
    let run = function(&settled, "Job.run");
    assert!(count(run, |kind| matches!(kind, InstKind::RegionSettle { .. })) >= 1, "{text}");
    assert!(count(run, |kind| matches!(kind, InstKind::RegionSettleUnwind { .. })) >= 1, "{text}");
    assert_eq!(count(run, |kind| matches!(kind, InstKind::RegionLeave { .. } | InstKind::RegionUnwind { .. })), 0);
    let work = function(&settled, "Job.work");
    assert_eq!(count(work, |kind| matches!(kind, InstKind::RegionSettle { .. } | InstKind::RegionSettleUnwind { .. })), 0);
    // A synchronous close: through its region, or directly for a static resource (#909 2b).
    assert!(count(work, |kind| matches!(kind, InstKind::RegionLeave { .. } | InstKind::ResourceLeave { .. })) >= 1, "{text}");

    let plain = module(&format!(
        "{RES} object Job {{ Job(); async run() is int {{ let r = Res(n: 1); 1; }} }} async main() is int {{ await Job().run(); }}"
    ));
    assert!(!plain.to_string().contains("region.settle"));
}

/// A `reduce` that grows a builder (#243) hands what it pushes to the scope
/// of the `reduce` and never tracks, adopts or keeps the builder (#266).
#[test]
fn reduce_builders_hand_pushed_resources_to_their_scope() {
    let built = module(&format!(
        "{RES} object Maker {{ Maker(); \
         fresh(count is int) is @Res {{ (0..count).reduce([]) -> found, i {{ found + [Res(n: i + 1)]; }}; }} \
         bound(count is int) is %int:Res {{ (0..count).reduce([:]) -> found, i {{ let r = Res(n: i + 1); found + [i: r]; }}; }} }} \
         main() is int {{ let m = Maker(); m.fresh(2).size() + m.bound(2).size(); }}"
    ));
    let text = built.to_string();
    for symbol in ["Maker.fresh", "Maker.bound"] {
        let body = function(&built, symbol);
        let builders: std::collections::HashSet<ir::ValueId> =
            (0..body.values.len()).map(ir::ValueId).filter(|value| body.values[value.0].is_builder()).collect();
        let touches_builder = |kind: &InstKind| match kind {
            InstKind::RegionTrack { value, .. } | InstKind::RegionAdopt { value, .. } | InstKind::RegionTransfer { value, .. } => {
                builders.contains(value)
            }
            InstKind::RegionLeave { keep: Some(value), .. } => builders.contains(value),
            _ => false,
        };
        assert_eq!(count(body, touches_builder), 0, "{symbol}: {text}");
        assert!(count(body, |kind| matches!(kind, InstKind::RegionAdopt { .. })) >= 1, "{symbol}: {text}");
    }
    let bound = function(&built, "Maker.bound");
    assert!(count(bound, |kind| matches!(kind, InstKind::RegionTransfer { .. })) >= 1, "{text}");
}

/// A rebind hands its successor to the binding's scope (#1243): what the
/// successor reaches that a nested scope owns (a payload a `match` bound, a
/// holder's field, a `let`) is transferred out of every nested region, each to
/// the next one out, so the binding's scope, not the nested one, destroys it.
/// A rebind in the binding's own scope has nothing nested to take from.
#[test]
fn a_rebind_hands_what_nested_scopes_own_to_the_bindings_scope() {
    let built = module(&format!(
        "{RES} enum Slot = (full(res is Res), empty); \
         object Holder {{ has res is Res; Holder(:res); lent() is Res {{ res; }} }} \
         object Keeper {{ has kept is @Res = []; Keeper(); keep(r is Res) is ^Keeper {{ ^kept = kept + [r]; }} \
         size() is int {{ kept.size(); }} }} \
         object Probe {{ Probe(); \
         payload() is int {{ let keeper = Keeper(); for 0..2 -> n {{ let s = Slot.full(Res(n: n + 1)); \
         match s {{ case Slot.full(r) {{ keeper = keeper.keep(r); }} case Slot.empty {{ }} }} }} keeper.size(); }} \
         field() is int {{ let keeper = Keeper(); {{ let h = Holder(res: Res(n: 1)); keeper = keeper.keep(h.lent()); }} keeper.size(); }} \
         flat() is int {{ let keeper = Keeper(); let r = Res(n: 1); keeper = keeper.keep(r); keeper.size(); }} }} \
         main() is int {{ let p = Probe(); p.payload() + p.field() + p.flat(); }}"
    ));
    let text = built.to_string();
    // Each rebind's transfers form one chain in one block, right before the adopt of the same value: the
    // innermost region to the next one out, …, the outermost nested region to the region that adopts (#1243).
    for (symbol, depth) in [("Probe.payload", 3), ("Probe.field", 1)] {
        let body = function(&built, symbol);
        let mut chains = 0;
        for block in &body.blocks {
            let insts = &block.insts;
            let mut at = 0;
            while at < insts.len() {
                let InstKind::RegionTransfer { from, value, .. } = insts[at].kind else {
                    at += 1;
                    continue;
                };
                let (mut expected, start) = (from, at);
                while let Some(InstKind::RegionTransfer { from, to, value: moved }) = insts.get(at).map(|inst| &inst.kind) {
                    assert_eq!((*from, *moved), (expected, value), "{symbol}: a broken chain: {text}");
                    assert_ne!(from, to, "{symbol}: {text}");
                    expected = *to;
                    at += 1;
                }
                assert_eq!(at - start, depth, "{symbol}: one transfer per nested scope: {text}");
                assert!(
                    matches!(insts.get(at).map(|inst| &inst.kind),
                        Some(InstKind::RegionAdopt { region, value: adopted }) if *region == expected && *adopted == value),
                    "{symbol}: the chain ends where the adopt of its value follows: {text}"
                );
                chains += 1;
            }
        }
        assert_eq!(chains, 1, "{symbol}: {text}");
    }
    let flat = function(&built, "Probe.flat");
    assert_eq!(count(flat, |kind| matches!(kind, InstKind::RegionTransfer { .. })), 0, "{text}");
}

/// A `reduce` owns its accumulator in a region of its own (#1249): the start and each step's value are adopted
/// there before the loop goes round with them (a step's value in place of the track its block ends with), and the
/// region closes keeping the result, which the scope around only tracks, so it leaves fresh. Only tracked by the
/// scope around, a chain built link by link stayed free and every step's walks went through all of it, and a call
/// the start was passed to adopted and destroyed it. A plain accumulator needs no region.
#[test]
fn a_reduce_owns_its_accumulator_in_a_region_of_its_own() {
    let built = module(&format!(
        "{RES} enum Held = (none_left, held(r is Res, rest is Held)); \
         object Maker {{ Maker(); \
         chain(count is int) is int {{ let c = (0..count).reduce(Held.none_left) -> rest, i {{ Held.held(Res(n: i + 1), rest); }}; 0; }} \
         start(count is int) is int {{ let r = (0..count).reduce(Res(n: 9)) -> acc, i {{ acc; }}; 0; }} \
         plain(count is int) is int {{ (0..count).reduce(0) -> sum, i {{ sum + i; }}; }} }} \
         main() is int {{ let m = Maker(); m.chain(2) + m.start(2) + m.plain(2); }}"
    ));
    let text = built.to_string();
    for symbol in ["Maker.chain", "Maker.start"] {
        let body = function(&built, symbol);
        let root = body.blocks[0]
            .insts
            .iter()
            .find_map(|inst| matches!(inst.kind, InstKind::RegionEnter).then_some(inst.result).flatten())
            .expect("a root region");
        // The regions that adopt a value the loop carries: the start, then each step's value.
        let mut owners = Vec::new();
        for block in &body.blocks {
            let TermKind::Br(target) = &block.term.kind else { continue };
            for inst in &block.insts {
                match inst.kind {
                    InstKind::RegionAdopt { region, value } if target.args.contains(&value) => owners.push(region),
                    InstKind::RegionTrack { value, .. } if target.args.contains(&value) => {
                        panic!("{symbol}: a carried value is tracked, not only adopted: {text}")
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(owners.len(), 2, "{symbol}: the start and each step's value are adopted: {text}");
        assert_eq!(owners[0], owners[1], "{symbol}: {text}");
        let own = owners[0];
        assert_ne!(own, root, "{symbol}: the reduce's region is its own: {text}");
        assert_eq!(
            count(body, |kind| matches!(kind, InstKind::RegionLeave { region, keep: Some(_) } if *region == own)),
            1,
            "{symbol}: the reduce's region closes keeping the result: {text}"
        );
    }
    let plain = function(&built, "Maker.plain");
    assert_eq!(count(plain, |kind| matches!(kind, InstKind::RegionAdopt { .. } | InstKind::RegionTrack { .. })), 0, "{text}");
}

/// Each step of a `reduce` owns the accumulator it is given (#1249, Bible 11.11: a step is an iteration): the step
/// opens a region of its own, the reduce's region transfers the incoming accumulator to it, the step closes keeping
/// its value, and the reduce's region adopts that value (never a track: it would take packets apart, #1250). What
/// the value no longer reaches dies at the end of its step. Over a temporary source the reduce's accumulator has a
/// region apart from the one that owns the source (#1251).
#[test]
fn a_reduce_step_owns_the_incoming_accumulator() {
    let built = module(&format!(
        "{RES} enum Held = (none_left, held(r is Res, rest is Held)); \
         object Maker {{ Maker(); \
         chain(count is int) is int {{ let c = (0..count).reduce(Held.none_left) -> rest, i {{ Held.held(Res(n: i + 1), rest); }}; 0; }} \
         sourced() is int {{ let c = [Res(n: 1), Res(n: 2)].reduce(Held.none_left) -> rest, r {{ Held.held(r, rest); }}; 0; }} }} \
         main() is int {{ let m = Maker(); m.chain(2) + m.sourced(); }}"
    ));
    let text = built.to_string();
    for symbol in ["Maker.chain", "Maker.sourced"] {
        let body = function(&built, symbol);
        let all: Vec<&ir::Inst> = body.blocks.iter().flat_map(|block| &block.insts).collect();
        // The reduce's region: the one that adopts a value the loop carries back.
        let carried: Vec<ir::ValueId> = body
            .blocks
            .iter()
            .filter_map(|block| match &block.term.kind {
                TermKind::Br(target) => Some(target.args.clone()),
                _ => None,
            })
            .flatten()
            .collect();
        let own = all
            .iter()
            .find_map(|inst| match inst.kind {
                InstKind::RegionAdopt { region, value } if carried.contains(&value) => Some(region),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{symbol}: the reduce's region: {text}"));
        let steps: Vec<ir::ValueId> = all
            .iter()
            .filter_map(|inst| match inst.kind {
                InstKind::RegionTransfer { from, to, .. } if from == own => Some(to),
                _ => None,
            })
            .collect();
        assert_eq!(steps.len(), 1, "{symbol}: one step region takes the incoming accumulator: {text}");
        let step = steps[0];
        assert_ne!(step, own, "{symbol}: {text}");
        // The step closes keeping its value, and right after that the reduce's region adopts it, not a track.
        let closes = body.blocks.iter().any(|block| {
            block.insts.windows(2).any(|pair| {
                matches!((&pair[0].kind, &pair[1].kind),
                    (InstKind::RegionLeave { region, keep: Some(kept) }, InstKind::RegionAdopt { region: owner, value })
                    if *region == step && *owner == own && kept == value)
            })
        });
        assert!(closes, "{symbol}: the step closes keeping the value the reduce's region then adopts: {text}");
        assert!(
            !all.iter().any(|inst| matches!(inst.kind, InstKind::RegionTrack { region, .. } if region == own)),
            "{symbol}: nothing is tracked by the reduce's region: {text}"
        );
    }
    // Over a temporary source: the region that owns the literal is not the accumulator's.
    let sourced = function(&built, "Maker.sourced");
    let all: Vec<&ir::Inst> = sourced.blocks.iter().flat_map(|block| &block.insts).collect();
    let literal = all
        .iter()
        .find_map(|inst| matches!(&inst.kind, InstKind::ArrayNew(parts) if !parts.is_empty()).then_some(inst.result).flatten())
        .expect("the literal");
    let source_owner = all
        .iter()
        .find_map(|inst| match inst.kind {
            InstKind::RegionAdopt { region, value } if value == literal => Some(region),
            _ => None,
        })
        .unwrap_or_else(|| panic!("the source is adopted: {text}"));
    assert!(
        !all.iter().any(|inst| matches!(inst.kind, InstKind::RegionTransfer { from, .. } if from == source_owner)),
        "the accumulator is not in the source's region: {text}"
    );
}

/// A fresh value read in place (#1251) is adopted first, so a call its parts are lent to cannot adopt them: the
/// base of an index or of a builtin that lends a part by the scope that reads it, the source of a `for` by the
/// scope around the loop, the source of a functional operation by the operation's own region, which closes keeping
/// the result. A binding read in place and a plain temporary are not adopted again.
#[test]
fn a_temporary_read_in_place_is_adopted_by_its_reader() {
    let built = module(
        "module app v1.0.0; object Res { has n is int; Res(:n); get() is int { n; } destroy { confirm n > 0; } } \
         object Probe { Probe(); count(items is @Res) is int { items.size(); } \
         indexed() is int { [Res(n: 1), Res(n: 2)][0].get(); } \
         first() is int { [Res(n: 1)].first().get(); } \
         looped() is int { for [Res(n: 1)] -> r { r.get(); } 0; } \
         filtered() is int { let kept = [Res(n: 1)].filter() -> r { r.get() > 0; }; kept.size(); } \
         mapped() is int { self.count((0..2).map() -> i { Res(n: i + 1); }); } \
         bound() is int { let xs = [Res(n: 1)]; xs[0].get() + xs.first().get(); } \
         plain() is int { [1, 2][0]; } } \
         main() is int { let p = Probe(); p.indexed() + p.first() + p.looped() + p.filtered() + p.mapped() + p.bound() + p.plain(); }",
    );
    let text = built.to_string();
    let insts = |body: &'_ ir::Function| body.blocks.iter().flat_map(|block| block.insts.clone()).collect::<Vec<_>>();
    // The regions that adopt the value of the function's array literal.
    let adopters = |symbol: &str| {
        let body = function(&built, symbol);
        let all = insts(body);
        let literal = all
            .iter()
            .find_map(|inst| matches!(&inst.kind, InstKind::ArrayNew(parts) if !parts.is_empty()).then_some(inst.result).flatten())
            .unwrap_or_else(|| panic!("{symbol}: an array literal: {text}"));
        all.iter()
            .filter_map(|inst| match inst.kind {
                InstKind::RegionAdopt { region, value } if value == literal => Some(region),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let root = |symbol: &str| {
        function(&built, symbol).blocks[0]
            .insts
            .iter()
            .find_map(|inst| matches!(inst.kind, InstKind::RegionEnter).then_some(inst.result).flatten())
            .unwrap_or_else(|| panic!("{symbol}: a root region: {text}"))
    };
    for symbol in ["Probe.indexed", "Probe.first", "Probe.looped"] {
        assert_eq!(adopters(symbol), vec![root(symbol)], "{symbol}: the reading scope adopts the literal: {text}");
    }
    // The filter's own region adopts its source and closes keeping the result.
    let own = adopters("Probe.filtered");
    assert_eq!(own.len(), 1, "{text}");
    assert_ne!(own[0], root("Probe.filtered"), "the filter's region is its own: {text}");
    let filtered = function(&built, "Probe.filtered");
    assert_eq!(
        count(filtered, |kind| matches!(kind, InstKind::RegionLeave { region, keep: Some(_) } if *region == own[0])),
        1,
        "the filter's region closes keeping the result: {text}"
    );
    // A map's result leaves its own region fresh: the map's region closes keeping it.
    let mapped = function(&built, "Probe.mapped");
    let finished = insts(mapped)
        .iter()
        .find_map(|inst| matches!(inst.kind, InstKind::BuilderFinish(_)).then_some(inst.result).flatten())
        .expect("the map's array");
    assert_eq!(
        count(mapped, |kind| matches!(kind, InstKind::RegionLeave { keep: Some(kept), .. } if *kept == finished)),
        1,
        "{text}"
    );
    // A binding is adopted by its let only.
    assert_eq!(adopters("Probe.bound").len(), 1, "{text}");
    let plain = function(&built, "Probe.plain");
    assert_eq!(count(plain, |kind| matches!(kind, InstKind::RegionAdopt { .. } | InstKind::RegionTrack { .. })), 0, "{text}");
}

const DEFER_KEEPER: &str = "object Keeper { has kept is @Res = []; Keeper(); keep(r is Res) is ^Keeper { ^kept = kept + [r]; } \
     size() is int { kept.size(); } } enum Stop is Error = (now);";

/// Lower `text`, which the ownership linearity check must accept whatever the build (#1245: every defer here is
/// lowered twice, for the normal exit and for the failure path).
fn checked(text: &str) -> ir::Module {
    let built = module(text);
    ir::linearity::check(&built).unwrap_or_else(|error| panic!("{error}: {built}"));
    built
}

/// A rebind in a defer that runs after a `next` left an inner block (#1243): the defer transfers only from the
/// regions still open, not from that block's, closed already; and its failure-path copy closes the scopes it opens
/// (#1245).
#[test]
fn a_rebind_in_a_defer_takes_only_from_open_regions() {
    let built = checked(&format!(
        "{RES} {DEFER_KEEPER} object Probe {{ Probe(); \
         by_next() is int {{ let keeper = Keeper(); for 0..2 -> n {{ let r = Res(n: n + 1); \
         defer if true {{ keeper = keeper.keep(r); 0; }} else {{ 1; }}; if n == 0 {{ next; }} }} keeper.size(); }} }} \
         main() is int {{ Probe().by_next(); }}"
    ));
    let by_next = function(&built, "Probe.by_next");
    assert!(count(by_next, |kind| matches!(kind, InstKind::RegionTransfer { .. })) >= 1, "{built}");
}

/// The regions a rebind's chain of transfers ends in: each `region.adopt` right after a `region.transfer` of the
/// same value, one per lowered copy of the rebind.
fn rebind_homes(body: &ir::Function) -> Vec<ir::ValueId> {
    let mut homes = Vec::new();
    for block in &body.blocks {
        for pair in block.insts.windows(2) {
            if let (InstKind::RegionTransfer { value: moved, .. }, InstKind::RegionAdopt { region, value }) =
                (&pair[0].kind, &pair[1].kind)
                && moved == value
            {
                homes.push(*region);
            }
        }
    }
    homes
}

/// #1245: a binding a scope declares, rebound in that scope's defer. The defer runs on the normal exit and on the
/// failure path; on both the rebound keeper belongs to the scope's own region (one region for every adopt), which
/// is still open (F_0 unwinds it after the defers).
#[test]
fn a_binding_rebound_in_its_scopes_defer_stays_with_that_scope_on_both_paths() {
    let built = checked(&format!(
        "{RES} {DEFER_KEEPER} object Probe {{ Probe(); \
         run(stop is bool) is int {{ {{ let k = Keeper(); \
         defer if true {{ k = k.keep(Res(n: 1)); k.size(); }} else {{ 0; }}; \
         if stop {{ throw Stop.now; }} }} 0; }} }} \
         main() is int {{ Probe().run(false); }}"
    ));
    let run = function(&built, "Probe.run");
    // The defer was lowered twice, and both copies of the rebind hand the keeper to the same region.
    let homes = rebind_homes(run);
    assert_eq!(homes.len(), 2, "{built}");
    assert_eq!(homes[0], homes[1], "one home on both paths: {built}");
}

/// #1245: a binding declared inside a defer and rebound in a block nested below it, on both paths.
#[test]
fn a_binding_declared_in_a_defer_and_rebound_below_it_stays_with_the_defers_block() {
    checked(&format!(
        "{RES} {DEFER_KEEPER} object Probe {{ Probe(); \
         run(stop is bool) is int {{ {{ let r = Res(n: 2); \
         defer if true {{ let k = Keeper(); {{ k = k.keep(r); {{ k = k.keep(Res(n: 3)); }} }} k.size(); }} else {{ 0; }}; \
         if stop {{ throw Stop.now; }} }} 0; }} }} \
         main() is int {{ Probe().run(true); }}"
    ));
}

/// #1245: a loop left by `next` and `last` inside a defer, on the normal exit and on the failure path: each exit
/// closes exactly the iteration's scopes.
#[test]
fn a_loop_left_early_inside_a_failure_path_defer_closes_its_iteration() {
    checked(&format!(
        "{RES} {DEFER_KEEPER} object Probe {{ Probe(); \
         run(stop is bool) is int {{ let keeper = Keeper(); {{ let r = Res(n: 1); \
         defer if true {{ for 0..3 -> i {{ let t = Res(n: i + 1); if i == 0 {{ next; }} \
         keeper = keeper.keep(r); if i == 2 {{ last; }} }} 0; }} else {{ 1; }}; \
         if stop {{ throw Stop.now; }} }} keeper.size(); }} }} \
         main() is int {{ Probe().run(true); }}"
    ));
}

/// #1245: an awaited bound Future inside a defer, on both paths.
#[test]
fn a_bound_await_inside_a_defer_is_closed_on_both_paths() {
    checked(&format!(
        "{RES} {DEFER_KEEPER} object Probe {{ Probe(); \
         async work(n is int) is int {{ n + 1; }} \
         async run(stop is bool) is int {{ {{ let r = Res(n: 1); \
         defer if true {{ let f = self.work(1); let got = await f; got; }} else {{ 0; }}; \
         if stop {{ throw Stop.now; }} }} 0; }} }} \
         async main() is int {{ await Probe().run(true); }}"
    ));
}

/// #1245: what a defer makes directly, outside a block of its own (a reduce or a map collecting resources, an
/// await of a started Future), belongs to the innermost scope still open; when `next` has left an inner block first,
/// that block's region is closed and takes nothing. The check accepts every exit.
#[test]
fn what_a_defer_makes_directly_goes_to_an_open_scope_on_every_exit() {
    checked(&format!(
        "{RES} {DEFER_KEEPER} object Probe {{ Probe(); \
         count(items is @Res) is int {{ items.size(); }} one(r is Res) is int {{ 1; }} \
         found(m is Maybe<Res>) is int {{ 1; }} \
         start(n is int) is Future<Res> {{ self.fresh(n); }} \
         async fresh(n is int) is Res {{ Res(n: n); }} \
         folded(mode is int) is int {{ for 0..1 -> n {{ let r = Res(n: 1); let start is @Res = []; \
         defer self.count((0..2).reduce(start) -> kept, i {{ kept + [Res(n: i + 1)]; }}); \
         defer self.count((0..2).map() -> i {{ Res(n: i + 5); }}); \
         let items is @Res = [Res(n: 92), Res(n: 93)]; \
         defer self.found(items.find() -> x {{ true; }}); \
         if mode == 1 {{ if n == 0 {{ next; }} }} if mode == 2 {{ throw Stop.now; }} }} 0; }} \
         async awaited(mode is int) is int {{ for 0..1 -> n {{ let r = Res(n: 1); \
         defer self.one(await self.start(3)); \
         if mode == 1 {{ if n == 0 {{ next; }} }} if mode == 2 {{ throw Stop.now; }} }} 0; }} }} \
         async main() is int {{ Probe().folded(1) + await Probe().awaited(1); }}"
    ));
}

/// Whether `function` closes its regions with `region.settle` (#328): every
/// close of a body is one or the other, never a mix.
fn settles(module: &ir::Module, symbol: &str) -> bool {
    let body = function(module, symbol);
    let settles = count(body, |kind| matches!(kind, InstKind::RegionSettle { .. } | InstKind::RegionSettleUnwind { .. }));
    let leaves = count(body, |kind| matches!(kind, InstKind::RegionLeave { .. } | InstKind::RegionUnwind { .. }));
    assert!(settles == 0 || leaves == 0, "{symbol} mixes settles and leaves:\n{module}");
    settles > 0
}

/// `async destroy` in a program no longer makes every async body settle
/// (#328): only a body whose regions may take a value that reaches an
/// object with an async destroy does. Anything the analysis cannot rule out
/// — roles such objects do, generics instantiated with them, `any`,
/// closures — still settles.
#[test]
fn only_bodies_that_may_own_an_async_destroy_settle() {
    let prelude = "module app v1.0.0; \
        role Closing { ok() is bool; } \
        role Plain { ok() is bool; } \
        object Conn does Closing { has n is int; Conn(:n); ok() is bool { n > 0; } async destroy { confirm n > 0; } } \
        object Res does Plain { has n is int; Res(:n); ok() is bool { n > 0; } destroy { confirm n > 0; } } \
        object Holder { has conn is Conn; Holder(:conn); ok() is bool { conn.ok(); } } \
        object Box<T> { has item is T; Box(:item); } \
        object Maker { Maker(); async conn() is Conn { Conn(n: 1); } async res() is Res { Res(n: 1); } }";
    let bodies = "object Job { Job(); \
        async unrelated() is int { let r = Res(n: 1); let rs = [Res(n: 2)]; for 0..3 -> i { let inner = Res(n: i + 1); confirm inner.ok(); } confirm r.ok(); rs.size(); } \
        async failing() is int { let r = Res(n: 1); if r.ok() { throw Broken.broken; } 1; } \
        async direct() is int { let c = Conn(n: 1); confirm c.ok(); 1; } \
        async transitive() is int { let h = Holder(conn: Conn(n: 1)); confirm h.ok(); 1; } \
        async array() is int { let all = [Conn(n: 1)]; all.size(); } \
        async map() is int { let all = [\"a\": Conn(n: 1)]; all.size(); } \
        async role() is bool { let c is Closing = Conn(n: 1); c.ok(); } \
        async plain_role() is bool { let p is Plain = Res(n: 1); p.ok(); } \
        async boxed_res() is int { let b = Box(item: Res(n: 1)); 1; } \
        async boxed_conn() is int { let b = Box(item: Conn(n: 1)); 1; } \
        async closure() is int { let r = Res(n: 1); let f = () is bool { r.ok(); }; if f() { 1; } else { 0; } } \
        async returned() is int { let c = await Maker().conn(); confirm c.ok(); 1; } \
        async returned_res() is int { let r = await Maker().res(); confirm r.ok(); 1; } \
        async nested() is int { for 0..2 -> i { let c = Conn(n: i + 1); confirm c.ok(); } 1; } \
        sync_conn() is int { 1; } }";
    let program = format!(
        "{prelude} enum Broken is Error = (broken); {bodies} \
         async main() is int {{ let job = Job(); await job.unrelated(); await job.direct(); 0; }}"
    );
    let module = module(&program);
    for symbol in ["Job.unrelated", "Job.failing", "Job.plain_role", "Job.boxed_res", "Job.closure", "Job.returned_res", "Maker.res"] {
        assert!(!settles(&module, symbol), "{symbol} owns nothing with an async destroy:\n{module}");
    }
    for symbol in [
        "Job.direct", "Job.transitive", "Job.array", "Job.map", "Job.role", "Job.boxed_conn",
        "Job.returned", "Job.nested", "Maker.conn",
    ] {
        assert!(settles(&module, symbol), "{symbol} may own an async destroy:\n{module}");
    }
    // The unrelated body still closes its regions, synchronously, on every
    // exit: block, loop iteration, failure.
    let unrelated = function(&module, "Job.unrelated");
    // A synchronous close goes through its region or, for a static resource (#909 2b), directly.
    let leave = |kind: &InstKind| matches!(kind, InstKind::RegionLeave { .. } | InstKind::ResourceLeave { .. });
    let unwind = |kind: &InstKind| matches!(kind, InstKind::RegionUnwind { .. } | InstKind::ResourceUnwind { .. });
    assert!(count(unrelated, leave) >= 2, "{module}");
    assert!(count(unrelated, unwind) >= 1, "{module}");
    let failing = function(&module, "Job.failing");
    assert!(count(failing, unwind) >= 1, "{module}");

    // A function value hides what it captures: once a value that may reach
    // an async destroy is captured (or boxed as `any`) anywhere, every body
    // owning a function value settles, the one capturing `Res` included.
    let captured = crate::module(&format!(
        "{prelude} object Job {{ Job(); \
         async res_closure() is int {{ let r = Res(n: 1); let f = () is bool {{ r.ok(); }}; if f() {{ 1; }} else {{ 0; }} }} \
         async conn_closure() is int {{ let c = Conn(n: 1); let f = () is bool {{ c.ok(); }}; if f() {{ 1; }} else {{ 0; }} }} \
         async boxed() is int {{ let a is any = Conn(n: 1); 1; }} \
         async plain() is int {{ let r = Res(n: 1); confirm r.ok(); 1; }} }} \
         async main() is int {{ await Job().res_closure(); }}"
    ));
    for symbol in ["Job.res_closure", "Job.conn_closure", "Job.boxed"] {
        assert!(settles(&captured, symbol), "{symbol} owns a value that may hide an async destroy:\n{captured}");
    }
    assert!(!settles(&captured, "Job.plain"), "{captured}");
}

#[test]
fn cold_future_tracks_adopts_and_keeps_retained_dependencies() {
    let module = module(r#"
        module app v1.0.0;
        object Res {
            Res();
            async read(arg is Res) is string { "ok"; }
            destroy {}
        }
        object Box {
            has cold is Future<string>;
            Box(:cold);
        }
        object Factory {
            Factory();
            make() is Future<string> { Res().read(Res()); }
            boxed() is Box { Box(cold: self.make()); }
        }
        main() is int { let cold = Factory().make(); let boxed = Factory().boxed(); 0; }
    "#);
    let make = function(&module, "Factory.make");
    let tracks: Vec<_> = make.blocks.iter().flat_map(|block| &block.insts).filter_map(|inst| {
        if let InstKind::RegionTrack { region, value } = inst.kind { Some((region, value)) } else { None }
    }).collect();
    // Receiver, argument and Future all belong to the same lexical region;
    // both normal closes keep the escaping result, including the root close.
    assert_eq!(tracks.len(), 4, "{module}");
    assert_ne!(tracks[3].0, tracks[0].0, "the root tracks the body result");
    assert_eq!(tracks[3].1, tracks[2].1);
    assert!(tracks[..3].iter().all(|(region, _)| *region == tracks[0].0), "{module}");
    assert!(matches!(make.values[tracks[2].1.0], ir::Type::Future(_)), "{module}");
    for inst in make.blocks.iter().flat_map(|block| &block.insts) {
        if let InstKind::RegionLeave { keep, .. } = inst.kind {
            assert!(keep.is_some_and(|value| matches!(make.values[value.0], ir::Type::Future(_))), "{module}");
        }
    }
    let main = function(&module, "main");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::RegionAdopt { .. })), 2, "{module}");
    // A wrapper with only a Future field is not plain either.
    let boxed = function(&module, "Factory.boxed");
    assert!(count(boxed, |kind| matches!(kind, InstKind::RegionTrack { .. })) >= 2, "{module}");
}

#[test]
fn future_ownership_corpus_lowers_with_stdlib() {
    use okkama_compiler::lowering::{LoadedModule, ModuleLoader, lower_linked};
    use std::path::PathBuf;

    struct CorpusLoader(PathBuf);
    impl ModuleLoader for CorpusLoader {
        fn load(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
            let file = ["std", "t/support"].into_iter()
                .map(|root| self.0.join(root).join(format!("{path}.ok")))
                .find(|file| file.is_file());
            let Some(file) = file else { return Ok(None); };
            let text = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
            let id = file.to_string_lossy().into_owned();
            let source = SourceFile::new(id.clone(), text).unwrap();
            let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
            Ok(Some(LoadedModule { id, source, program: prune::strip_test_items(program) }))
        }
    }

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for file in ["cold-futures", "future-completions", "async-results", "all-futures", "channel-transfer", "raced", "async-destroy"] {
        let path = root.join(format!("tests/ownership-corpus/{file}.ok"));
        let source = SourceFile::new(path.to_string_lossy(), std::fs::read_to_string(&path).unwrap()).unwrap();
        let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
        let module = lower_linked(&program, source.name(), &mut CorpusLoader(root.clone())).unwrap();
        ir::verify(&module).unwrap();
    }

    // Compile the real signals fixture without opening sockets or running it.
    // Both HTTP and HTTPS server factories must take the listener before
    // returning it inside HttpServer, rather than leaving it in a dying cache.
    let path = root.join("okkama-rs/crates/okkama-cli/tests/signals/serve.ok");
    let source = SourceFile::new(path.to_string_lossy(), std::fs::read_to_string(&path).unwrap()).unwrap();
    let program = syntax::parse(&source, &ParseOptions::default()).unwrap();
    let module = lower_linked(&program, source.name(), &mut CorpusLoader(root)).unwrap();
    ir::verify(&module).unwrap();
    let mut listeners = 0;
    for function in module.functions.iter().filter(|function| function.symbol.contains("WebApplication.server")) {
        let insts: Vec<_> = function.blocks.iter().flat_map(|block| &block.insts).collect();
        for inst in &insts {
            if let InstKind::Call { func, .. } = &inst.kind
                && module.functions[func.0].symbol.ends_with("TcpListening.listener")
            {
                let future = inst.result.unwrap();
                assert!(insts.iter().any(|inst| matches!(inst.kind, InstKind::AwaitTake(value) if value == future)));
                listeners += 1;
            }
        }
    }
    assert_eq!(listeners, 2, "HTTP and HTTPS factories take their listeners");
}

#[test]
fn future_outcome_await_tracking_preserves_future_owner() {
    let module = module(&format!(
        "{RES} object Work {{ Work(); async make() is Res {{ Res(n: 1); }} }} \
         async main() is int {{ let f = Work().make(); {{ await f; }} await f; await Work().make(); 0; }}"
    ));
    let main = function(&module, "main");
    let instructions: Vec<_> = main.blocks.iter().flat_map(|block| &block.insts).collect();
    let borrowed = instructions.iter().find(|inst| matches!(inst.kind, InstKind::Await(_)))
        .expect("bound Future borrows").result.unwrap();
    let taken = instructions.iter().find(|inst| matches!(inst.kind, InstKind::AwaitTake(_)))
        .expect("temporary Future takes").result.unwrap();
    assert!(!instructions.iter().any(|inst| matches!(inst.kind,
        InstKind::RegionTrack { value, .. } if value == borrowed)), "{module}");
    assert_eq!(instructions.iter().filter(|inst| matches!(inst.kind,
        InstKind::RegionTrack { value, .. } if value == taken)).count(), 1, "{module}");
}

#[test]
fn fresh_invocations_take_but_aliases_borrow() {
    let module = module(&format!(
        "{RES} object Work {{ Work(); async make() is Res {{ Res(n: 1); }} \
         alias(f is Future<Res>) is Future<Res> {{ f; }} }} \
         async main() is int {{ let w = Work(); let f = w.make(); \
         await f; await f; await w.alias(f); let fs = [f]; await fs.item(0); \
         await w.make(); let action is async () is Res = w.make; await action(); 0; }}"
    ));
    let main = function(&module, "main");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::Await(_))), 4, "{module}");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::AwaitTake(_))), 2, "{module}");
    let text = module.to_string();
    assert!(text.contains("await.take "), "{text}");
    let program = okkama_compiler::codegen::sparrow::generate(&module).unwrap();
    let bytes = okkama_sparrow::encode(&program).unwrap();
    assert_eq!(okkama_sparrow::decode(&bytes).unwrap(), program);
    assert_eq!(okkama_sparrow::assemble(&okkama_sparrow::disassemble(&program)).unwrap(), program);
}

#[test]
fn borrowed_async_outcome_cleanup_settles_the_future_owner() {
    let module = module("module app v1.0.0; \
        object Res { Res(); async destroy {} } \
        object Work { Work(); async make() is Res { Res(); } } \
        async main() is int { let f = Work().make(); { await f; } await f; 0; }");
    assert!(settles(&module, "main"), "{module}");
    assert_eq!(count(function(&module, "main"), |kind| matches!(kind, InstKind::Await(_))), 2);
}

#[test]
fn plain_future_factories_and_unique_bindings_take_at_their_boundary() {
    let module = module(&format!("{RES}
        object Work {{ Work(); async make() is Res {{ Res(n: 1); }}
            future() is Future<Res> {{ self.make(); }}
            relay() is Future<Res> {{ self.future(); }}
            alias(f is Future<Res>) is Future<Res> {{ f; }} }}
        async main() is int {{ let w = Work(); await w.relay();
            let f = w.future(); {{ await f; }}
            let shared = w.make(); await w.alias(shared); await shared;
            let repeated = w.make(); for 0..2 -> i {{ await repeated; }}
            0; }}"));
    let main = function(&module, "main");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::AwaitTake(_))), 2, "{module}");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::Await(_))), 3, "{module}");
    let instructions: Vec<_> = main.blocks.iter().flat_map(|block| &block.insts).collect();
    let (future, result) = instructions.iter().filter_map(|inst| match inst.kind {
        InstKind::AwaitTake(future) => Some((future, inst.result.unwrap())), _ => None,
    }).nth(1).unwrap();
    let home = instructions.iter().find_map(|inst| match inst.kind {
        InstKind::RegionAdopt { region, value } if value == future => Some(region), _ => None,
    }).unwrap();
    assert!(instructions.iter().any(|inst| matches!(inst.kind,
        InstKind::RegionAdopt { region, value } if region == home && value == result)), "{module}");
    assert!(!instructions.iter().any(|inst| matches!(inst.kind,
        InstKind::RegionTrack { value, .. } if value == result)), "{module}");
}

#[test]
fn async_factory_outcomes_require_their_own_freshness_proof() {
    let module = module(&format!("{RES}
        object Work {{ Work(); async make() is Res {{ Res(n: 1); }}
            async fresh() is Future<Res> {{ self.make(); }}
            async alias(f is Future<Res>) is Future<Res> {{ f; }}
            wrapper(f is Future<Res>) is Future<Future<Res>> {{ self.alias(f); }} }}
        async main() is int {{ let w = Work(); let f = w.make();
            await (await w.fresh()); await (await w.alias(f));
            await (await w.wrapper(f)); await f; 0; }}"));
    let main = function(&module, "main");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::AwaitTake(_))), 4, "{module}");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::Await(_))), 3, "{module}");
}

#[test]
fn field_and_closure_publication_prevent_unique_take() {
    let module = module(&format!("{RES}
        object Work {{ Work(); async make() is Res {{ Res(n: 1); }} }}
        object Saved {{ has future is Future<Res>; Saved(:future);
            pending() is Future<Res> {{ future; }} }}
        async main() is int {{
            let stored = Work().make(); let saved = Saved(future: stored);
            await stored; await saved.pending();
            let captured = Work().make();
            let closure = () is Future<Res> {{ captured; }};
            await captured; await closure(); 0;
        }}"));
    let main = function(&module, "main");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::AwaitTake(_))), 0, "{module}");
    assert_eq!(count(main, |kind| matches!(kind, InstKind::Await(_))), 4, "{module}");
}

/// #1303: `self` used as a value in a constructor builds the object there (#279), and the object belongs to the
/// constructor's root region from then on, like the field values it holds: the root adopts it and keeps it at the
/// constructor's normal exit. Left free, a new Future's inputs (`continuing = Helper(self).run();`) or a callee
/// that adopts its parameter took it, and the root's keep stopped at it and closed the fields the root owns.
#[test]
fn a_constructors_early_self_belongs_to_its_root_region() {
    let module = module(&format!("{RES}
        object Helper {{ has up is Holder; Helper(up is Holder) {{ self.up = up; }} async run() is int {{ 1; }} }}
        object Holder {{ has res is Res; has continuing is Future<int>;
            Holder() {{ res = Res(n: 1); continuing = Helper(self).run(); }} }}
        main() is int {{ let h = Holder(); 0; }}"));
    let ctor = function(&module, "Holder.new#0");
    let instructions: Vec<_> = ctor.blocks.iter().flat_map(|block| &block.insts).collect();
    let built = instructions.iter().find_map(|inst| match inst.kind {
        InstKind::ObjNew { .. } => inst.result, _ => None,
    }).expect("the early `self` is built by obj.new");
    let kept = instructions.iter().find_map(|inst| match inst.kind {
        InstKind::RegionLeave { region, keep: Some(value) } if value == built => Some(region),
        _ => None,
    }).expect("the root keeps the object at the constructor's exit");
    let adopted = instructions.iter().position(|inst| matches!(inst.kind,
        InstKind::RegionAdopt { region, value } if region == kept && value == built)).unwrap_or_else(|| panic!("{module}"));
    // Adopted before anything can take it: before the first call that receives it.
    let first_use = instructions.iter().position(|inst| matches!(&inst.kind,
        InstKind::Call { args, .. } if args.contains(&built))).expect("Helper(self)");
    assert!(adopted < first_use, "{module}");
}

/// #1307: the destroy of an object whose constructor hands out `self` (it has `$pending`) starts with a test of
/// `$pending` that returns at once, before its root region opens: an object whose construction failed never existed
/// (Bible 12). An object without `$pending` keeps its destroy as before, with no such test.
#[test]
fn a_pending_objects_destroy_returns_while_construction_is_unfinished() {
    let module = module(&format!("{RES}
        object Leaf {{ has up is Node; Leaf(:up); tag() is int {{ 1; }} }}
        object Node {{ has res is Res; has tag is int; Node() {{ res = Res(n: 1); tag = Leaf(up: self).tag(); }}
            destroy {{ confirm tag > 0; }} }}
        object Slow {{ has res is Res; has tag is int; Slow() {{ res = Res(n: 1); tag = SlowLeaf(up: self).tag(); }}
            async destroy {{ confirm tag > 0; }} }}
        object SlowLeaf {{ has up is Slow; SlowLeaf(:up); tag() is int {{ 1; }} }}
        async main() is int {{ let n = Node(); let s = Slow(); 0; }}"));
    for symbol in ["Node.destroy", "Slow.destroy"] {
        let destroy = function(&module, symbol);
        let entry = &destroy.blocks[0];
        let Some(pending) = entry.insts.iter().find_map(|inst| match inst.kind {
            InstKind::ObjPending { .. } => inst.result, _ => None,
        }) else { panic!("{symbol}: {module}") };
        assert!(!entry.insts.iter().any(|inst| matches!(inst.kind, InstKind::RegionEnter)), "{symbol}: {module}");
        let TermKind::Cond { condition, then_target, .. } = &entry.term.kind else { panic!("{symbol}: {module}") };
        assert_eq!(*condition, pending, "{symbol}: {module}");
        let skip = &destroy.blocks[then_target.block.0];
        assert!(skip.insts.is_empty() && matches!(skip.term.kind, TermKind::Ret(None)), "{symbol}: {module}");
    }
    let plain = function(&module, "Res.destroy");
    assert_eq!(count(plain, |kind| matches!(kind, InstKind::ObjPending { .. })), 0, "{module}");
}
