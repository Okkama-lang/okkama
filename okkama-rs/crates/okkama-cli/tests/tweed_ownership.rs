//! Tweed #905: whether an object is tracked is decided per instance. These programs fix what must not change:
//! a resource reached through a role field of an object travels with that object, and objects that reach no
//! resource cost nothing. The result encodes the order of events (a log of digits), so a resource destroyed early,
//! late or twice changes it.
mod tree;
#[path = "sparrow_support/mod.rs"]
mod support;
use okkama_compiler::{SourceFile, ir, lowering, syntax};
use std::path::PathBuf;

struct Stdlib(PathBuf);
impl lowering::ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<lowering::LoadedModule>, String> {
        let file = self.0.join(format!("{path}.ok"));
        if !file.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let id = file.to_string_lossy().into_owned();
        let source = SourceFile::new(id.clone(), text).unwrap();
        let program = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
        Ok(Some(lowering::LoadedModule { id, source, program: syntax::prune::strip_test_items(program) }))
    }
}

fn lower(text: &str) -> ir::Module {
    let text = format!("module app v1.0.0; import \"async/atomic\" take Atomic; {text}");
    let source = SourceFile::new("tweed.ok", text).unwrap();
    let program = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../std");
    lowering::lower_linked(&program, source.name(), &mut Stdlib(root)).unwrap()
}

const LEDGERS: &str = r#"
    object Log {
        has n is Atomic<int>;
        Log(:n);
        add(digit is int) is void { n.replace(n.value() * 10 + digit); }
        value() is int { n.value(); }
    }
    role Ledger { balance() is int; }
    object Account does Ledger {
        Account();
        balance() is int { 1; }
    }
    object Vault does Ledger {
        has log is Log;
        has id is int;
        Vault(:log, :id);
        balance() is int { 2; }
        destroy { log.add(id); }
    }
    object Record {
        has ledger is Ledger;
        Record(:ledger);
        total() is int { ledger.balance(); }
    }
"#;

#[test]
fn a_resource_inside_a_record_leaves_with_the_records_array_and_closes_with_its_new_owner() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Maker {
            Maker();
            make(log is Log) is @Record {
                [Record(ledger: Account()), Record(ledger: Vault(log: log, id: 3)), Record(ledger: Account())];
            }
        }
        object Probe {
            Probe();
            run(log is Log) is int {
                let records = Maker().make(log);
                let before = log.value();
                records[1].total() * 100 + records[0].total() * 10 + before;
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let result = Probe().run(log);
            result * 10 + log.value();
        }
    "#));
    // Inside run the vault is alive (log 0): 2·100 + 1·10 + 0 = 210; it closes when run's scope ends: log 3.
    support::assert_value(&module, "2103");
}

#[test]
fn records_holding_only_plain_ledgers_never_close_anything() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Probe {
            Probe();
            run(log is Log, n is int) is int {
                let records = (0..n).map() -> i { Record(ledger: Account()); };
                records.reduce(0) -> sum, record { sum + record.total(); };
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let fee = Vault(log: log, id: 7);
            Probe().run(log, 50) * 10 + log.value() + fee.balance() * 0;
        }
    "#));
    // 50 plain records: 50·10, nothing closed inside run; the fee closes after main's result is computed.
    support::assert_value(&module, "500");
}

#[test]
fn a_resource_nested_two_objects_deep_is_found_through_both() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Folder {
            has record is Record;
            Folder(:record);
            total() is int { record.total(); }
        }
        object Maker {
            Maker();
            make(log is Log) is Folder { Folder(record: Record(ledger: Vault(log: log, id: 4))); }
        }
        object Probe {
            Probe();
            run(log is Log) is int {
                let folder = Maker().make(log);
                folder.total() * 10 + log.value();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let result = Probe().run(log);
            result * 10 + log.value();
        }
    "#));
    // Alive inside run (2·10 + 0), closed when run's scope ends (log 4).
    support::assert_value(&module, "204");
}

#[test]
fn indexed_containers_reclaimed_and_reallocated_never_lend_their_index_to_a_new_container() {
    // #906: many rounds build and drop arrays of records (one with a vault) and transfer each through a call,
    // which walks it through its structure index; every vault closes exactly once.
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Shelf {
            has records is @Record;
            Shelf(:records);
            total() is int { records.reduce(0) -> sum, record { sum + record.total(); }; }
        }
        object Maker {
            Maker();
            shelf(log is Log, round is int) is Shelf {
                let records = (0..64).map() -> i {
                    let ledger is Ledger = if i == round % 64 { Vault(log: log, id: 1); } else { Account(); };
                    Record(ledger: ledger);
                };
                Shelf(records: records);
            }
        }
        object Probe {
            Probe();
            round(log is Log, round is int) is int { Maker().shelf(log, round).total(); }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let sum = (0..400).reduce(0) -> sum, round { sum + Probe().round(log, round); };
            // Each round: 63 accounts (1) and a vault (2) = 65; every vault closes exactly once (a digit 1 each).
            let ones = (0..400).reduce(0) -> digits, round { digits * 10 + 1; };
            if log.value() == ones { sum; } else { -1; }
        }
    "#));
    support::assert_value(&module, "26000");
}

#[test]
fn the_ownership_benchmark_shape_repeated_keeps_its_result_and_closes_every_vault_once() {
    // #906: 11-ownership's shape (records behind role fields, shelves of slices built by reduce, a view per
    // round over both), repeated: the same result every time and every vault closed exactly once. (The
    // reclaimed-index invariant itself is the unit test `structure_tests` in sparrow-core.)
    let module = lower(&format!("{LEDGERS}{}", r#"
        object View {
            has records is @Record;
            has shelves is %int:@Record;
            has at is int;
            View(:records, :shelves, :at);
            total() is int {
                let shelf = shelves[at % shelves.size()] else records;
                records[at].total() + shelf[at % shelf.size()].total();
            }
        }
        object Store {
            has records is @Record;
            has shelves is %int:@Record;
            Store(log is Log, racks is int) {
                let all = (0..racks * 20).map() -> i {
                    let ledger is Ledger = if i % 200 == 0 { Vault(log: log, id: 1); } else { Account(); };
                    Record(ledger: ledger);
                };
                let first is %int:@Record = [0: all.slice(0, 20)];
                records = all;
                shelves = (1..racks).reduce(first) -> found, shelf {
                    found + [shelf: all.slice(shelf * 20, shelf * 20 + 20)];
                };
            }
            sum(log is Log, rounds is int) is int {
                (0..rounds).reduce(0) -> sum, round {
                    let fee = Vault(log: log, id: 1);
                    let view = View(records: records, shelves: shelves, at: (round * 7919) % records.size());
                    sum + view.total() + fee.balance();
                };
            }
        }
        object Probe {
            Probe();
            once(log is Log) is int { Store(log, 100).sum(log, 30); }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let sums = (0..12).map() -> repeat { Probe().once(log); };
            let first = sums[0];
            let same = sums.reduce(true) -> all, sum { all && sum == first; };
            // Per repetition 10 store vaults and 30 fees close: 40 digits 1, 480 in all.
            let ones = (0..480).reduce(0) -> digits, round { digits * 10 + 1; };
            if same && log.value() == ones { first; } else { -1; }
        }
    "#));
    let value = support::value(&module);
    assert_ne!(value, "-1", "a result changed between repetitions or a vault did not close exactly once");
}

#[test]
fn a_resource_borrowed_by_a_bound_child_in_the_callers_group_closes_once_at_the_end() {
    // #905 regression (the Bible's 20-keeps): a FutureGroup is a runtime object whose members arrive after it is
    // made, so it is tracked per type, never judged a leaf at creation.
    borrowed_by_a_child_in_the_callers_group("let child = Reader().later(lamp, gate);\n        group.start(child);");
}

#[test]
fn a_resource_borrowed_by_a_temporary_child_in_the_callers_group_closes_once_at_the_end() {
    // #914: a child started as a temporary keeps what it borrows, as a bound one does (the Bible, 20.9).
    borrowed_by_a_child_in_the_callers_group("group.start(Reader().later(lamp, gate));");
}

/// The lent lamp is read by the child after `lend` returns and closes once, at the program's end. Run through
/// the binary: the close comes after main returns. `start` is how `lend` starts the child.
fn borrowed_by_a_child_in_the_callers_group(start: &str) {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/scope" take FutureGroup;
import "async/event" take Event;
object Lamp {
    has name is string;
    Lamp(:name);
    label() is string { name; }
    destroy { Stdout().writeln("off: " + name); }
}
object Reader {
    Reader();
    async later(lamp is Lamp, gate is Event) is int { await gate.wait(); Stdout().writeln("reads " + lamp.label()); 1; }
}
object Desk {
    Desk();
    async lend(group is FutureGroup<int>, gate is Event) is void {
        let lamp = Lamp(name: "lent");
        START
        Stdout().writeln("lend ends");
    }
}
async main() is int {
    let gate = Event();
    let group is FutureGroup<int> = FutureGroup();
    await Desk().lend(group, gate);
    gate.set();
    await group.wait();
    Stdout().writeln("main ends");
    0;
}
"#
    .replace("START", start);
    let dir = std::env::temp_dir().join(format!("tweed-keeps-{}-{}", std::process::id(), start.len()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("keeps.ok");
    std::fs::write(&file, &program).unwrap();
    let output = tree::okkama()
        .args(["run", file.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "lend ends\nreads lent\nmain ends\noff: lent\n",
        "stderr: {}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_group_child_reads_a_lamp_through_its_fresh_receiver_after_the_starter_ends() {
    // #1313 (Bible 20.9): the lamp reaches the running child only through the receiver its Future owns; it stays
    // with the group until the group closes, while the receiver itself ends with the child.
    through_a_fresh_receiver(
        "group",
        "let lamp = Lamp(name: \"lent\");\n        group.start(Reader(lamp).later(gate, done));",
        "lend ends\nreads lent\nreader ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_group_child_started_in_an_inner_block_reads_a_lamp_of_the_action_through_its_fresh_receiver() {
    // #1313: the block that leaves the child running does not own the lamp; the action that owns it closes later,
    // while the child still waits, and must not destroy what the child reads.
    through_a_fresh_receiver(
        "block",
        "let lamp = Lamp(name: \"lent\");\n        { group.start(Reader(lamp).later(gate, done)); }",
        "lend ends\nreads lent\nreader ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_spawned_task_reads_a_lamp_through_its_fresh_receiver_after_the_spawner_ends() {
    // #1313: a running task detached to the root keeps what its fresh receiver borrows until the program ends.
    through_a_fresh_receiver(
        "spawn",
        "let lamp = Lamp(name: \"lent\");\n        let task = spawn Reader(lamp).later(gate, done);",
        "lend ends\nreads lent\nreader ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_group_child_reads_a_lamp_through_a_future_its_fresh_receiver_holds() {
    // #1313: the receiver's Future is the survivor's own too; what that Future's receiver borrows is lent as well.
    through_a_fresh_receiver(
        "nested",
        "let lamp = Lamp(name: \"lent\");\n        group.start(Wrap(Reader(lamp).later(gate, done)).settled());",
        "lend ends\nreads lent\nreader ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_group_child_awaits_a_cold_future_of_the_starter_through_its_fresh_receiver() {
    // #1313: `pending` belongs to `lend` and has not run; the child runs it after `lend` ended, and it reads `lamp`.
    // Both stay as when the child is given `pending` directly: the Future goes to the group, the lamp with it.
    through_a_fresh_receiver(
        "cold-group",
        "let lamp = Lamp(name: \"lent\");\n        let pending = Other(lamp).value();\n        \
         group.start(Holder(pending).later(gate, done));",
        "lend ends\nother runs with lent\nother ends\nholder got 7\nholder ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_spawned_task_awaits_a_cold_future_of_the_spawner_through_its_fresh_receiver() {
    // #1313: the cold-Future twin of the group case, for a task detached to the root.
    through_a_fresh_receiver(
        "cold-spawn",
        "let lamp = Lamp(name: \"lent\");\n        let pending = Other(lamp).value();\n        \
         let task = spawn Holder(pending).later(gate, done);",
        "lend ends\nother runs with lent\nother ends\nholder got 7\nholder ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_group_child_awaits_a_finished_future_of_the_starter_through_its_fresh_receiver() {
    // #1313: `pending` has finished with a lamp before `lend` ends; its result is read by the child afterwards and
    // closes once, with what keeps the Future.
    through_a_fresh_receiver(
        "done-group",
        "let pending = spawn Maker().lit();\n        group.start(LampHolder(pending).later(gate, done));",
        "lend ends\nholder got result\nmain ends\noff: result\n",
    );
}

#[test]
fn a_spawned_task_awaits_a_finished_future_of_the_spawner_through_its_fresh_receiver() {
    // #1313: the finished-Future twin of the group case, for a task detached to the root.
    through_a_fresh_receiver(
        "done-spawn",
        "let pending = spawn Maker().lit();\n        let task = spawn LampHolder(pending).later(gate, done);",
        "lend ends\nholder got result\nmain ends\noff: result\n",
    );
}

#[test]
fn a_group_child_reads_the_result_of_a_finished_future_whose_receiver_held_the_lamp() {
    // #1313 (the result edge): `pending` has finished; its receiver `Caster(lamp)` is gone, and only its result
    // reaches `lamp`. The child reads that result after `lend` ended: the lamp stays with the group.
    through_a_fresh_receiver(
        "result-group",
        "let lamp = Lamp(name: \"lent\");\n        let pending = spawn Caster(lamp).wrapped();\n        \
         group.start(ShadeReader().later(pending, gate, done));",
        RESULT_READ,
    );
}

#[test]
fn a_spawned_task_reads_the_result_of_a_finished_future_whose_receiver_held_the_lamp() {
    // #1313: the result-edge twin of the group case, for a task detached to the root.
    through_a_fresh_receiver(
        "result-spawn",
        "let lamp = Lamp(name: \"lent\");\n        let pending = spawn Caster(lamp).wrapped();\n        \
         let task = spawn ShadeReader().later(pending, gate, done);",
        RESULT_READ,
    );
}

#[test]
fn a_group_child_reads_through_its_fresh_receiver_the_result_of_a_finished_future_of_the_starter() {
    // #1313: the same finished Future held by the child's fresh receiver: the Future is pinned, and its owner's close
    // hands it to the group with what its result reaches.
    through_a_fresh_receiver(
        "result-held-group",
        "let lamp = Lamp(name: \"lent\");\n        let pending = spawn Caster(lamp).wrapped();\n        \
         group.start(ShadeHolder(pending).later(gate, done));",
        RESULT_READ,
    );
}

#[test]
fn a_spawned_task_reads_through_its_fresh_receiver_the_result_of_a_finished_future_of_the_spawner() {
    // #1313: the fresh-receiver twin for a task detached to the root.
    through_a_fresh_receiver(
        "result-held-spawn",
        "let lamp = Lamp(name: \"lent\");\n        let pending = spawn Caster(lamp).wrapped();\n        \
         let task = spawn ShadeHolder(pending).later(gate, done);",
        RESULT_READ,
    );
}

#[test]
fn a_group_child_reads_the_result_of_a_finished_future_its_fresh_receiver_owns() {
    // #1313: the finished Future is fresh, owned by the child's receiver; the child's own inputs are looked through,
    // and that Future's result reaches the lamp. The Future and its shade are the child's: they end with it.
    through_a_fresh_receiver(
        "result-owned",
        "let lamp = Lamp(name: \"lent\");\n        \
         group.start(ShadeHolder(spawn Caster(lamp).wrapped()).later(gate, done));",
        "lend ends\nreads shade of lent\nshade ends\nmain ends\noff: lent\n",
    );
}

#[test]
fn a_group_child_reads_the_result_of_an_outer_groups_finished_future_reaching_an_inner_blocks_lamp() {
    // #1313: `pending` belongs to `lend`'s group `outer` once the block closes; its result reaches the block's lamp.
    // The child given `pending` directly keeps the lamp; so does one whose fresh receiver holds it (the next twins).
    through_a_fresh_receiver("outer-direct-group", &outer_result("group.start(ShadeReader().later(pending, gate, done));"),
        RESULT_READ);
}

#[test]
fn a_group_child_reads_through_its_fresh_receiver_the_result_of_an_outer_groups_finished_future() {
    // #1313: the Future the receiver holds is another owner's and finished: its result is looked through too.
    through_a_fresh_receiver("outer-held-group", &outer_result("group.start(ShadeHolder(pending).later(gate, done));"),
        RESULT_READ);
}

#[test]
fn a_spawned_task_reads_the_result_of_an_outer_groups_finished_future_reaching_an_inner_blocks_lamp() {
    // #1313: the direct twin for a task detached to the root.
    through_a_fresh_receiver("outer-direct-spawn",
        &outer_result("let task = spawn ShadeReader().later(pending, gate, done);"), RESULT_READ);
}

#[test]
fn a_spawned_task_reads_through_its_fresh_receiver_the_result_of_an_outer_groups_finished_future() {
    // #1313: the fresh-receiver twin for a task detached to the root.
    through_a_fresh_receiver("outer-held-spawn",
        &outer_result("let task = spawn ShadeHolder(pending).later(gate, done);"), RESULT_READ);
}

/// #1313: an inner block of `lend` makes a lamp and `pending` (`Caster(lamp).wrapped()`, finished once started), hands
/// `pending` to `lend`'s group `outer` and starts the child with `start`.
fn outer_result(start: &str) -> String {
    format!(
        "let outer is FutureGroup<Shade> = FutureGroup();\n        {{\n            let lamp = Lamp(name: \"lent\");\n            \
         let pending = Caster(lamp).wrapped();\n            outer.start(pending);\n            {start}\n        }}"
    )
}

/// What a child reading a finished Future's shade of `lamp` after `lend` ends prints: the shade and the lamp close
/// after the child, with what keeps the Future, newest first.
const RESULT_READ: &str = "lend ends\nreads shade of lent\nmain ends\nshade ends\noff: lent\n";

#[test]
fn a_finished_child_with_a_fresh_receiver_keeps_nothing_past_its_starters_end() {
    // #1313, the other side: a child that has ended reads nothing more, so the lamp closes with `lend`'s scope.
    through_a_fresh_receiver(
        "finished",
        "let lamp = Lamp(name: \"lent\");\n        group.start(Reader(lamp).later(gate, done));\n        \
         gate.set();\n        await done.wait();",
        "reads lent\nreader ends\nlend ends\noff: lent\nmain ends\n",
    );
}

/// #1313: `lend` starts a child whose fresh receiver holds a lamp of `lend` (`start`; `Wrap` holds such a child,
/// `Holder` and `LampHolder` a Future of `lend`); the child reads it after `gate`. Run with the linearity check on,
/// with and without collector stress; the log is the order of events.
fn through_a_fresh_receiver(name: &str, start: &str, expected: &str) {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/scope" take FutureGroup;
import "async/event" take Event;
object Lamp {
    has name is string;
    Lamp(:name);
    label() is string { name; }
    destroy { Stdout().writeln("off: " + name); }
}
object Shade {
    has lamp is Lamp;
    Shade(lamp is Lamp) { self.lamp = lamp; }
    label() is string { "shade of " + lamp.label(); }
    destroy { Stdout().writeln("shade ends"); }
}
object Caster {
    has lamp is Lamp;
    Caster(lamp is Lamp) { self.lamp = lamp; }
    async wrapped() is Shade { Shade(lamp); }
}
object ShadeReader {
    ShadeReader();
    async later(pending is Future<Shade>, gate is Event, done is Event) is int {
        await gate.wait();
        let got = await pending;
        Stdout().writeln("reads " + got.label());
        done.set();
        1;
    }
}
object ShadeHolder {
    has pending is Future<Shade>;
    ShadeHolder(pending is Future<Shade>) { self.pending = pending; }
    async later(gate is Event, done is Event) is int {
        await gate.wait();
        let got = await pending;
        Stdout().writeln("reads " + got.label());
        done.set();
        1;
    }
}
object Reader {
    has lamp is Lamp;
    Reader(lamp is Lamp) { self.lamp = lamp; }
    async later(gate is Event, done is Event) is int {
        await gate.wait();
        Stdout().writeln("reads " + lamp.label());
        done.set();
        1;
    }
    destroy { Stdout().writeln("reader ends"); }
}
object Wrap {
    has inner is Future<int>;
    Wrap(inner is Future<int>) { self.inner = inner; }
    async settled() is int { await inner; }
}
object Other {
    has lamp is Lamp;
    Other(lamp is Lamp) { self.lamp = lamp; }
    async value() is int { Stdout().writeln("other runs with " + lamp.label()); 7; }
    destroy { Stdout().writeln("other ends"); }
}
object Holder {
    has pending is Future<int>;
    Holder(pending is Future<int>) { self.pending = pending; }
    async later(gate is Event, done is Event) is int {
        await gate.wait();
        let got = await pending;
        Stdout().writeln("holder got " + got.string());
        done.set();
        got;
    }
    destroy { Stdout().writeln("holder ends"); }
}
object Maker {
    Maker();
    async lit() is Lamp { Lamp(name: "result"); }
}
object LampHolder {
    has pending is Future<Lamp>;
    LampHolder(pending is Future<Lamp>) { self.pending = pending; }
    async later(gate is Event, done is Event) is int {
        await gate.wait();
        let got = await pending;
        Stdout().writeln("holder got " + got.label());
        done.set();
        1;
    }
}
object Desk {
    Desk();
    async lend(group is FutureGroup<int>, gate is Event, done is Event) is void {
        START
        Stdout().writeln("lend ends");
    }
}
async main() is int {
    let gate = Event();
    let done = Event();
    let group is FutureGroup<int> = FutureGroup();
    await Desk().lend(group, gate, done);
    gate.set();
    await done.wait();
    await group.wait();
    Stdout().writeln("main ends");
    0;
}
"#
    .replace("START", start);
    let dir = std::env::temp_dir().join(format!("tweed-1313-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("receiver.ok");
    std::fs::write(&file, &program).unwrap();
    for stress in ["0", "1"] {
        let output = tree::okkama()
            .args(["run", file.to_str().unwrap()])
            .env("OKKAMA_VERIFY_OWNERSHIP", "1")
            .env("SPARROW_CORE_GC_STRESS", stress)
            .output()
            .unwrap();
        assert!(output.status.success(), "stress {stress}: {}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), expected, "stress {stress}, start: {start}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #909 2b: whether `symbol` destroys its resources directly (no region operations left).
fn is_static(module: &ir::Module, symbol: &str) -> bool {
    let function = module.functions.iter().find(|function| function.symbol == symbol).expect(symbol);
    let text = ir::print::function_text(module, function);
    text.contains("resource.leave") && !text.contains("region.")
}

#[test]
fn a_local_resource_closes_once_when_its_scope_ends_before_the_caller_reads_the_log() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Probe {
            Probe();
            run(log is Log) is int {
                let vault = Vault(log: log, id: 3);
                let before = log.value();
                vault.balance() * 10 + before;
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let result = Probe().run(log);
            result * 10 + log.value();
        }
    "#));
    assert!(is_static(&module, "Probe.run"), "the vault never leaves run");
    // Inside run the vault is alive (log 0): 2·10 + 0 = 20; it closed when run's scope ended: log 3.
    support::assert_value(&module, "203");
}

const BRITTLE: &str = r#"
    enum Stop is Error = (now(code is int));
    object Brittle {
        has id is int;
        Brittle(:id);
        id() is int { id; }
        destroy { throw Stop.now(id); }
    }
"#;

#[test]
fn a_local_resource_closes_on_the_failure_path_before_the_caller_catches() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        enum Stop is Error = (now(code is int));
        object Probe {
            Probe();
            run(log is Log) is int {
                let vault = Vault(log: log, id: 3);
                confirm log.value() > 0 else throw Stop.now(4);
                vault.balance();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            try { Probe().run(log); } catch Stop.now(code) { code * 10 + log.value(); };
        }
    "#));
    assert!(is_static(&module, "Probe.run"));
    // The throw leaves run with the vault alive; it closes on the way out (log 3) before the catch reads the log.
    support::assert_value(&module, "43");
}

#[test]
fn a_failing_destroy_of_a_local_resource_fails_its_scope() {
    let module = lower(&format!("{BRITTLE}{}", r#"
        object Probe {
            Probe();
            run() is int { let brittle = Brittle(id: 5); brittle.id() * 10; }
        }
        main() is int { try { Probe().run(); } catch Stop.now(code) { code; }; }
    "#));
    assert!(is_static(&module, "Probe.run"));
    support::assert_value(&module, "5");
}

#[test]
fn a_destroy_failing_on_the_failure_path_stays_secondary_to_the_failure_in_flight() {
    let module = lower(&format!("{BRITTLE}{}", r#"
        object Probe {
            Probe();
            run(stop is bool) is int {
                let brittle = Brittle(id: 5);
                confirm !stop else throw Stop.now(7);
                brittle.id();
            }
        }
        main() is int { try { Probe().run(true); } catch Stop.now(code) { code; }; }
    "#));
    assert!(is_static(&module, "Probe.run"));
    // The catch sees the primary failure (7); the destroy's own (5) rides along as secondary.
    support::assert_value(&module, "7");
}

/// #329: an async-destroy guard alone in its scope settles directly (`resource.settle`), with no region.
fn is_settled_static(module: &ir::Module, symbol: &str) -> bool {
    let function = module.functions.iter().find(|function| function.symbol == symbol).expect(symbol);
    let text = ir::print::function_text(module, function);
    text.contains("resource.pin") && text.contains("resource.settle") && !text.contains("region.")
}

/// The header `lower` adds itself; a CLI run needs it in the file.
const ASYNC_HEADER: &str = "module app v1.0.0;\nimport \"async/atomic\" take Atomic;\n";

const ASYNC_GUARDS: &str = r#"
import "io/stdout" take Stdout;
import "async/event" take Event;
enum Stop is Error = (now(code is int));
object Guard {
    has name is string;
    has log is Atomic<string>;
    has gate is Event;
    has fails is bool;
    Guard(:name, :log, :gate, :fails);
    async destroy {
        await gate.wait();
        log.replace(log.value() + name);
        confirm !fails else throw Stop.now(9);
    }
}
object Work {
    Work();
    async use(log is Atomic<string>, gate is Event, fails is bool, stop is bool) is int {
        let guard = Guard(name: "g", log: log, gate: gate, fails: fails);
        defer log.replace(log.value() + "d");
        confirm !stop else throw Stop.now(7);
        1;
    }
}
"#;

/// #329: a guard with an async destroy alone in its scope is static: it settles at the scope's exit after the
/// defers, exactly once, on the normal path, on the failure path and under cancellation, and the scope waits for
/// a destroy that suspends.
#[test]
fn an_async_destroy_guard_settles_statically_like_its_region_did() {
    let program = format!("{ASYNC_GUARDS}{}", r#"
async main() is int {
    let log = Atomic("");
    let work = Work();
    confirm await work.use(log, Event(ready: true), false, false) == 1;
    let gate = Event();
    let task = spawn Work().use(log, gate, false, false);
    confirm log.value() == "dgd";
    task.cancel();
    gate.set();
    confirm await task == 1;
    let code = try { await work.use(log, Event(ready: true), false, true); } catch Stop.now(code) { code; };
    Stdout().writeln(log.value() + " " + code.string());
    0;
}
"#);
    let module = lower(&program);
    assert!(is_settled_static(&module, "Work.use"), "the guard never leaves use");
    assert_eq!(stdout_of("async-static-guard", &format!("{ASYNC_HEADER}{program}")), "dgdgdg 7\n");
}

/// #329: a failing async destroy of a static guard fails its scope on the normal path, and stays secondary to a
/// failure in flight.
#[test]
fn a_failing_async_destroy_of_a_static_guard_fails_its_scope_or_rides_along() {
    let program = format!("{ASYNC_GUARDS}{}", r#"
async main() is int {
    let log = Atomic("");
    let work = Work();
    let normal = try { await work.use(log, Event(ready: true), true, false); } catch Stop.now(code) { code; };
    let failing = try { await work.use(log, Event(ready: true), true, true); } catch Stop.now(code) { code; };
    Stdout().writeln(log.value() + " " + normal.string() + " " + failing.string());
    0;
}
"#);
    let module = lower(&program);
    assert!(is_settled_static(&module, "Work.use"));
    assert_eq!(stdout_of("async-static-guard-fails", &format!("{ASYNC_HEADER}{program}")), "dgdg 9 7\n");
}

/// Run `program` through the CLI binary; its standard output.
fn stdout_of(name: &str, program: &str) -> String {
    let dir = std::env::temp_dir().join(format!("tweed-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    let output = tree::okkama()
        .args(["run", file.to_str().unwrap()])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// #817 (memo OIR-2-async-remaining §2.4): a member started after its group's owner closed settles on its own,
/// a finished one releasing its outcome at the call; a registered member still running when the owner closes
/// detaches to the root, and the root closer destroys its outcome at shutdown, after the cancelled tasks.
#[test]
fn members_that_outlive_their_groups_owner_still_close_their_outcomes() {
    let output = stdout_of("late-members", r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/scope" take FutureGroup;
import "async/event" take Event;
object Res { has name is string; Res(:name); label() is string { name; } destroy { Stdout().writeln("destroy " + name); } }
object Maker {
    Maker();
    async make(name is string) is Res { Stdout().writeln("make " + name); Res(name: name); }
}
object Holding {
    Holding();
    async held(name is string, gate is Event) is Res { let r = Res(name: name); await gate.wait(); r; }
}
object Late {
    Late();
    async run(group is FutureGroup<Res>, gate is Event, hold is Event, done is Event) is Res {
        await gate.wait();
        group.start(Maker().make("late done"));
        Stdout().writeln("after late done");
        group.start(Holding().held("late running", hold));
        Stdout().writeln("after late running, active " + group.active().string());
        done.set();
        Res(name: "late body");
    }
}
object Helper {
    Helper();
    async go(gate is Event, hold is Event, done is Event) is void {
        let group is FutureGroup<Res> = FutureGroup();
        group.start(Late().run(group, gate, hold, done));
        Stdout().writeln("owner closes");
    }
}
async main() is int {
    let gate = Event();
    let hold = Event();
    let done = Event();
    await Helper().go(gate, hold, done);
    gate.set();
    await done.wait();
    Stdout().writeln("end");
    0;
}
"#);
    assert_eq!(output, "owner closes\nmake late done\ndestroy late done\nafter late done\n\
        after late running, active 2\nend\ndestroy late running\ndestroy late body\n");
}


/// #845: the Futures a collector's own sequence makes (`item`) belong to the collector's driver; their outcomes are
/// destroyed once, newest first, when the scope awaiting the collector ends.
#[test]
fn futures_a_collectors_sequence_makes_close_with_the_awaiting_scope() {
    let output = stdout_of("sequence-futures", r#"module app v1.0.0;

import "io/stdout" take Stdout;
import "async/collect" take Raced;
import "collections/sequence" take Sequencing, EmptySequence;
import "collections/iteration" take Cursor;

object Res {
    has name is string;
    Res(:name);
    label() is string { name; }
    destroy { Stdout().writeln("destroy " + name); }
}

object Maker {
    Maker();
    async make(name is string) is Res {
        Stdout().writeln("make " + name);
        Res(name: name);
    }
}

object Made does Cursor<Future<Res>> {
    has at is int;
    has count is int;
    Made(:at, :count);
    available() is bool { at < count; }
    item() is Future<Res> { Maker().make("m" + at.string()); }
    successor() is Cursor<Future<Res>> { Made(at: at + 1, count: count); }
}

object Making does Sequencing<Future<Res>> {
    has count is int;
    Making(:count);
    cursor() is Cursor<Future<Res>> { Made(at: 0, count: count); }
    size() is int { count; }
    item(index is int) is Future<Res> {
        Stdout().writeln("item " + index.string());
        Maker().make("m" + index.string());
    }
    first() is Future<Res> { Maker().make("first"); }
    last() is Future<Res> { Maker().make("last"); }
}

async main() is int {
    {
        let won = await Raced(origins: Making(count: 2)).winner();
        Stdout().writeln("won " + won.label());
    }
    Stdout().writeln("after");
    0;
}
"#);
    assert_eq!(output, "item 0\nitem 1\nmake m0\nmake m1\nwon m0\ndestroy m1\ndestroy m0\nafter\n");
}

/// #907, late edges: an Atomic inside a big summarized container gains a resource after the container was built.
/// An Atomic names, it does not own: the resource closes once, with the scope that made it. (A `once let` slot
/// cannot keep a resource at all: the compiler refuses it.)
#[test]
fn an_atomic_in_a_summarized_container_borrows_a_late_resource() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Slot {
            has cell is Atomic<Ledger>;
            Slot(:cell);
            put(ledger is Ledger) is void { cell.replace(ledger); }
        }
        object Probe {
            Probe();
            fill(n is int) is @Slot {
                (0..n).map() -> i { let plain is Ledger = Account(); Slot(cell: Atomic(plain)); };
            }
            late(log is Log, slots is @Slot) is int {
                let fee = Vault(log: log, id: 3);
                slots[5].put(fee);
                log.value();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let slots = Probe().fill(100);
            let during = Probe().late(log, slots);
            100 + during * 10 + log.value();
        }
    "#));
    // The fee is alive inside `late` (log 0) and closes once when `late` ends (log 3), whatever holds its name.
    support::assert_value(&module, "103");
}

/// #910 found it: an early return from a nested scope runs the defers of the scopes it leaves; a fresh resource a
/// defer makes belongs to the defer's own scope (still open), not to the nested one the return already closed.
#[test]
fn a_resource_made_by_a_defer_on_an_early_return_closes_once() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Probe {
            Probe();
            run(log is Log, early is bool) is int {
                defer Vault(log: log, id: 5).balance();
                if early {
                    let inner = 7;
                    return inner;
                }
                2;
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let result = Probe().run(log, true);
            result * 10 + log.value();
        }
    "#));
    // The defer's vault is made and destroyed on the way out of `run` (log 5).
    support::assert_value(&module, "75");
}

/// #909 2b: a resource from a factory (not a constructor) and a local resource of an async body are static too;
/// each closes once when its scope ends.
#[test]
fn factory_and_async_local_resources_close_once_with_their_scope() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Factory {
            has log is Log;
            Factory(:log);
            vault(id is int) is Vault { Vault(log: log, id: id); }
        }
        object Probe {
            Probe();
            run(log is Log) is int {
                let vault = Factory(log: log).vault(3);
                vault.balance() * 10 + log.value();
            }
            async later(log is Log) is int {
                let vault = Vault(log: log, id: 4);
                vault.balance() * 10 + log.value();
            }
        }
        async main() is int {
            let log = Log(n: Atomic(0));
            let first = Probe().run(log);
            let second = await Probe().later(log);
            first * 1000 + second * 10 + log.value();
        }
    "#));
    assert!(is_static(&module, "Probe.run"), "a factory's fresh vault");
    assert!(is_static(&module, "Probe.later"), "an async body's vault");
    // run: 2·10 + 0 = 20, its vault closes (log 3); later: 2·10 + 3 = 23, its vault closes (log 34).
    support::assert_value(&module, "20264");
}

/// #909 2b with a shared region: the static vault is the oldest member, newer dynamic ones share its scope. At the
/// scope's end they close first, then the vault: reverse creation order, also on the failure path.
#[test]
fn a_static_resource_sharing_its_region_closes_after_its_newer_neighbours() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        enum Stop is Error = (now(code is int));
        object Probe {
            Probe();
            run(log is Log, stop is bool) is int {
                let vault = Vault(log: log, id: 3);
                let record = Record(ledger: Vault(log: log, id: 4));
                confirm !stop else throw Stop.now(9);
                vault.balance() + record.total();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let normal = Probe().run(log, false);
            let after_normal = log.value();
            let failed = try { Probe().run(log, true); } catch Stop.now(code) { code; };
            normal * 100000 + after_normal * 100 + failed * 10 + log.value() % 10;
        }
    "#));
    let run = module.functions.iter().find(|function| function.symbol == "Probe.run").unwrap();
    assert!(ir::print::function_text(&module, run).contains("resource.leave"), "the oldest vault is static");
    // Normal exit: 2 + 2 = 4, the newer vault (4) closes first, then the static one (3): log 43. Failure: the same
    // order again (log 4343), the catch sees 9.
    support::assert_value(&module, "404393");
}

/// A fresh argument belongs to the action it is passed to and dies when that action returns (Bible 11), so a
/// temporary the caller only tracks is never static: the callee must still be able to adopt it.
#[test]
fn a_fresh_argument_dies_when_the_action_it_was_passed_to_returns() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Desk {
            Desk();
            adopt(vault is Vault) is int { vault.balance(); }
        }
        object Probe {
            Probe();
            run(log is Log) is int {
                let balance = Desk().adopt(Vault(log: log, id: 3));
                balance * 10 + log.value();
            }
        }
        main() is int { Probe().run(Log(n: Atomic(0))); }
    "#));
    // The vault is destroyed when `adopt` returns, before `run` reads the log: 2·10 + 3.
    support::assert_value(&module, "23");
}

/// #530: a region is made at its first add or transfer that holds something. A field built in a constructor's
/// body moves to the constructor's root region, made by that transfer; the vaults close once, newest first, with
/// the object's owner.
#[test]
fn a_region_made_by_its_first_transfer_closes_what_it_took() {
    let module = lower(&format!("{LEDGERS}{}", r#"
        object Shelf {
            has vaults is @Vault;
            Shelf(log is Log, count is int) {
                let made = (0..count).map() -> i { Vault(log: log, id: i + 1); };
                vaults = made;
            }
            total() is int { vaults.reduce(0) -> sum, vault { sum + vault.balance(); }; }
        }
        object Probe {
            Probe();
            run(log is Log) is int { let shelf = Shelf(log: log, count: 3); shelf.total() * 1000 + log.value(); }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let inside = Probe().run(log);
            inside * 1000 + log.value();
        }
    "#));
    // Inside run: 3 vaults × 2 = 6, none closed (log 0); after run: closed newest first, 3 2 1.
    support::assert_value(&module, "6000321");
}

/// #587 (OIR-2 §7.3): a channel's unread message closes with its last capability. Here that is a fresh endpoint
/// in the INPUTS of a task still running when its scope ends: detached to the root, cancelled at shutdown, its
/// completion releases the endpoint and the message, once.
#[test]
fn channel_message_closes_with_a_detached_tasks_endpoint() {
    let output = stdout_of("channel-root", r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/channel" take Channel, Receiving;
import "async/event" take Event;
object Msg {
    has name is string;
    Msg(:name);
    destroy { Stdout().writeln("destroy " + name); }
}
object Reader {
    Reader();
    async hold(receiving is Receiving<Msg>, gate is Event) is void { await gate.wait(); Stdout().writeln("never"); }
}
async main() is int {
    let gate = Event();
    {
        let channel is Channel<Msg> = Channel(capacity: 1);
        await channel.sending().send(Msg(name: "m"));
        spawn Reader().hold(channel.receiving(), gate);
        Stdout().writeln("scope ends");
    }
    Stdout().writeln("main ends");
    0;
}
"#);
    assert_eq!(output, "scope ends\nmain ends\ndestroy m\n");
}

/// #587: an async body publishes only after its unretained inputs are released; an async destroy there suspends
/// the task, shielded: a cancellation requested meanwhile does not undo the completed action.
#[test]
fn input_cleanup_suspends_shielded_before_publication() {
    let output = stdout_of("input-cleanup", r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
object Slow {
    has name is string;
    has gate is Event;
    Slow(:name, :gate);
    async destroy { await gate.wait(); Stdout().writeln("destroy " + name); }
}
object Work {
    Work();
    async use(input is Slow) is int { Stdout().writeln("action ends"); 7; }
}
async main() is int {
    let gate = Event();
    let task = spawn Work().use(Slow(name: "s", gate: gate));
    Stdout().writeln("spawned");
    task.cancel();
    gate.set();
    let result = await task;
    confirm result == 7;
    Stdout().writeln("published");
    0;
}
"#);
    assert_eq!(output, "action ends\nspawned\ndestroy s\npublished\n");
}

/// #846: a granted LockGuard or Permit is a resource. Its owner releases it at scope exit, early return and
/// unwinding; a temporary lives until its scope ends; a Future's cache keeps it across borrowed awaits; a returned
/// guard follows its taker; `close()` then `destroy` gives the capacity back once; a cancelled wait grants nothing.
#[test]
fn lock_guards_and_permits_are_released_by_their_owner() {
    let output = stdout_of("grants", r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/lock" take Lock, LockGuard;
import "async/semaphore" take Semaphore, Permit;
enum Stop is Error = (now);
object Work {
    Work();
    async acquire(lock is Lock) is LockGuard { await lock.guard(); }
    async early(lock is Lock, leave is bool) is int {
        let guard = await lock.guard();
        if leave { return 1; }
        2;
    }
    async failing(lock is Lock) is int {
        let guard = await lock.guard();
        throw Stop.now;
    }
}
async main() is int {
    let out = Stdout();
    let lock = Lock();
    {
        let guard = await lock.guard();
        out.writeln("held " + (if lock.locked() { "yes"; } else { "no"; }));
    }
    out.writeln("scope exit releases " + (if lock.locked() { "no"; } else { "yes"; }));
    await Work().early(lock, true);
    out.writeln("early return releases " + (if lock.locked() { "no"; } else { "yes"; }));
    try { await Work().failing(lock); } catch e is Stop { out.writeln("unwind releases " + (if lock.locked() { "no"; } else { "yes"; })); }
    { await lock.guard(); out.writeln("temporary held " + (if lock.locked() { "yes"; } else { "no"; })); }
    out.writeln("temporary releases " + (if lock.locked() { "no"; } else { "yes"; }));
    {
        let future = lock.guard();
        await future;
        out.writeln("cached held " + (if lock.locked() { "yes"; } else { "no"; }));
        await future;
        out.writeln("borrowed await keeps " + (if lock.locked() { "yes"; } else { "no"; }));
    }
    out.writeln("future owner releases " + (if lock.locked() { "no"; } else { "yes"; }));
    {
        let guard = await Work().acquire(lock);
        out.writeln("returned guard held " + (if lock.locked() { "yes"; } else { "no"; }));
        guard.close();
        out.writeln("close releases " + (if lock.locked() { "no"; } else { "yes"; }));
    }
    out.writeln("destroy after close no-op " + (if lock.locked() { "no"; } else { "yes"; }));
    {
        let guard = await lock.guard();
        let waiting = lock.guard();
        waiting.cancel();
        try { await waiting; } catch e is Cancelled { out.writeln("cancelled wait"); }
    }
    out.writeln("after cancelled wait free " + (if lock.locked() { "no"; } else { "yes"; }));
    let sem = Semaphore(permits: 2);
    {
        let a = await sem.permit();
        let b = await sem.permit();
        out.writeln("permits " + (if sem.permits() == 0 { "0"; } else if sem.permits() == 1 { "1"; } else if sem.permits() == 2 { "2"; } else { "many"; }));
        a.close();
        out.writeln("permits " + (if sem.permits() == 0 { "0"; } else if sem.permits() == 1 { "1"; } else if sem.permits() == 2 { "2"; } else { "many"; }));
    }
    out.writeln("permits " + (if sem.permits() == 0 { "0"; } else if sem.permits() == 1 { "1"; } else if sem.permits() == 2 { "2"; } else { "many"; }));
    0;
}
"#);
    assert_eq!(output, "held yes\nscope exit releases yes\nearly return releases yes\nunwind releases yes\ntemporary held yes\ntemporary releases yes\ncached held yes\nborrowed await keeps yes\nfuture owner releases yes\nreturned guard held yes\nclose releases yes\ndestroy after close no-op yes\ncancelled wait\nafter cancelled wait free yes\npermits 0\npermits 1\npermits 2\n");
}

/// #329: the single async-destroy path preserves Book 20.3, returned values,
/// exceptional exits and a cancellation requested while cleanup is suspended.
#[test]
fn single_async_destroy_lifecycle() {
    let output = stdout_of("single-async-destroy", r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
import "async/event" take Event;
enum Stop is Error = (now);
object Guard {
    has name is string;
    has log is Atomic<string>;
    has gate is Event;
    Guard(:name, :log, :gate);
    async destroy { await gate.wait(); log.replace(log.value() + name); }
}
object Work {
    Work();
    async use(log is Atomic<string>, gate is Event, fail is bool) is int {
        let guard = Guard(name: "g", log: log, gate: gate);
        defer log.replace(log.value() + "d");
        if fail { throw Stop.now; }
        1;
    }
    async make(log is Atomic<string>) is Guard {
        Guard(name: "k", log: log, gate: Event(ready: true));
    }
    async two(log is Atomic<string>) is void {
        let older = Guard(name: "a", log: log, gate: Event(ready: true));
        let newer = Guard(name: "b", log: log, gate: Event(ready: true));
        defer log.replace(log.value() + "d");
    }
}
async main() is int {
    let log = Atomic("");
    let work = Work();
    confirm await work.use(log, Event(ready: true), false) == 1;
    confirm log.value() == "dg";
    { let kept = await work.make(log); confirm log.value() == "dg"; }
    confirm log.value() == "dgk";
    let gate = Event();
    let task = spawn Work().use(log, gate, false);
    confirm log.value() == "dgkd";
    task.cancel();
    confirm log.value() == "dgkd";
    gate.set();
    confirm await task == 1;
    confirm log.value() == "dgkdg";
    try { await work.use(log, Event(ready: true), true); }
    catch e is Stop { log.replace(log.value() + "c"); }
    confirm log.value() == "dgkdgdgc";
    await work.two(log);
    Stdout().writeln(log.value());
    0;
}
"#);
    assert_eq!(output, "dgkdgdgcdba\n");
}

/// #1099: a closure or cap-field call that makes a resource hands it to its scope like any call, so a result
/// nobody takes is destroyed once when that scope ends; a result that is someone else's (a cap field reading its
/// owner's field, a closure returning its argument) is not destroyed again. The digits: 3 closure, 4 cap field,
/// 5 borrowed field, 6 closure argument, 7 role call; `run` returns the log as it is inside its scope, plus 1.
const DISCARDED: &str = r#"
    object Bank {
        has log is Log;
        Bank(:log);
        cap Open { vault is Vault { Vault(log: log, id: 4); } }
    }
    object Safe {
        has vault is Vault;
        Safe(:vault);
        cap View { vault is Vault { vault; } }
    }
    role Maker { make(log is Log) is Vault; }
    object Factory does Maker {
        Factory();
        make(log is Log) is Vault { Vault(log: log, id: 7); }
    }
"#;

fn discarded(body: &str, asynchronous: bool) -> ir::Module {
    let (run, main) = if asynchronous {
        ("async run(log is Log) is int", "async main() is int { let log = Log(n: Atomic(0)); \
            let result = await Probe().run(log); result * 100000 + log.value(); }")
    } else {
        ("run(log is Log) is int", "main() is int { let log = Log(n: Atomic(0)); \
            let result = Probe().run(log); result * 100000 + log.value(); }")
    };
    lower(&format!("{LEDGERS}{DISCARDED} object Probe {{ Probe(); {run} {{ {body} log.value() + 1; }} }} {main}"))
}

#[test]
fn a_discarded_closure_result_is_destroyed_when_its_scope_ends() {
    for asynchronous in [false, true] {
        let module = discarded("let f = () is Vault { Vault(log: log, id: 3); }; f();", asynchronous);
        support::assert_value(&module, "100003");
    }
}

#[test]
fn a_discarded_cap_field_result_is_destroyed_when_its_scope_ends() {
    for asynchronous in [false, true] {
        let module = discarded("let open = Bank(log: log)::Open; open::vault;", asynchronous);
        support::assert_value(&module, "100004");
    }
}

#[test]
fn a_borrowed_cap_field_or_closure_result_is_destroyed_once_by_its_owner() {
    for asynchronous in [false, true] {
        let module = discarded("let view = Safe(vault: Vault(log: log, id: 5))::View; view::vault; \
            let same = (v is Vault) is Vault { v; }; same(Vault(log: log, id: 6));", asynchronous);
        // Newest first at the scope's end: the closure's argument (6), then the safe's vault (5).
        support::assert_value(&module, "100065");
    }
}

#[test]
fn a_discarded_role_call_result_is_destroyed_when_its_scope_ends() {
    for asynchronous in [false, true] {
        let module = discarded("let maker is Maker = Factory(); maker.make(log);", asynchronous);
        support::assert_value(&module, "100007");
    }
}

/// #1102: the Future of a bound async action's call owns the call's fresh arguments (#587) like a direct call's,
/// and is lazy: never awaited (bound to a name nobody uses; a statement that drops it is refused since #1194), it
/// runs nothing, and it closes with its scope, which releases what it owns. Awaited,
/// bound or spawned, its argument is released once as before. Digits: 1 direct call, 2 bound call, 3 bound call in
/// an inner block (released when that block ends: the log is 3 inside run after it), 4 awaited, 5 bound to a name,
/// 6 spawned and awaited; `run` returns the log inside its scope.
fn discarded_futures(asynchronous: bool) -> ir::Module {
    let awaited = if asynchronous {
        "let taking is async (Vault) is int = Taker().take; await taking(Vault(log: log, id: 4)); \
         let kept = taking(Vault(log: log, id: 5)); await spawn taking(Vault(log: log, id: 6));"
    } else {
        ""
    };
    let (run, main) = if asynchronous {
        ("async run(log is Log) is int", "async main() is int { let log = Log(n: Atomic(0)); \
            let result = await Probe().run(log); result * 10000000 + log.value(); }")
    } else {
        ("run(log is Log) is int", "main() is int { let log = Log(n: Atomic(0)); \
            let result = Probe().run(log); result * 10000000 + log.value(); }")
    };
    lower(&format!("{LEDGERS} object Taker {{ Taker(); async take(vault is Vault) is int {{ vault.balance(); }} }} \
        object Probe {{ Probe(); {run} {{ let first = Taker().take(Vault(log: log, id: 1)); \
        let bound is async (Vault) is int = Taker().take; let second = bound(Vault(log: log, id: 2)); \
        {{ let inner is async (Vault) is int = Taker().take; let third = inner(Vault(log: log, id: 3)); }} {awaited} \
        log.value(); }} }} {main}"))
}

#[test]
fn a_discarded_future_of_a_bound_async_action_releases_its_argument_with_its_scope() {
    // Inside run: the inner block's 3 is released; at run's end, newest first, 2 then 1.
    support::assert_value(&discarded_futures(false), "30000321");
}

#[test]
fn a_bound_async_action_releases_its_argument_once_however_its_future_is_used() {
    // Inside run: 3 (inner block), 4 (awaited), 6 (spawned, awaited); at run's end, newest first, 5, 2, 1.
    support::assert_value(&discarded_futures(true), "3460346521");
}

/// #1243: a value a nested scope owns, stored by a successor into an object an outer binding keeps, moves to the
/// binding's scope with the rebind: usable while the keeper lives, destroyed once at the keeper's scope's end,
/// after its last use. Digits: a use logs the tag's id, its destroy id + 5, 9 marks the end of the loop or blocks.
const KEEPER: &str = r#"
    object Tag {
        has log is Log;
        has id is int;
        Tag(:log, :id);
        use() is int { log.add(id); id; }
        destroy { log.add(id + 5); }
    }
    object Holder {
        has tag is Tag;
        Holder(:tag);
        lent() is Tag { tag; }
    }
    enum Slot = (full(tag is Tag), pair(first is Tag, second is Tag));
    object Keeper {
        has kept is @Tag = [];
        has holders is @Holder = [];
        Keeper();
        keep(t is Tag) is ^Keeper { ^kept = kept + [t]; }
        hold(h is Holder) is ^Keeper { ^holders = holders + [h]; }
        total() is int {
            let direct = kept.reduce(0) -> s, t { s + t.use(); };
            let held = holders.reduce(0) -> s, h { s + h.lent().use(); };
            direct + held;
        }
    }
"#;

#[test]
fn a_payload_a_match_binds_and_a_successor_keeps_closes_with_the_rebound_binding() {
    let module = lower(&format!("{LEDGERS}{KEEPER}{}", r#"
        object Probe {
            Probe();
            run(log is Log) is int {
                let keeper = Keeper();
                for 0..2 -> n {
                    let s = if n == 0 { Slot.full(Tag(log: log, id: 1)); } else { Slot.pair(Tag(log: log, id: 2), Tag(log: log, id: 3)); };
                    match s {
                        case Slot.full(t) { keeper = keeper.keep(t); }
                        case Slot.pair(a, b) { keeper = keeper.keep(b); }
                    }
                }
                log.add(9);
                keeper.total();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let total = Probe().run(log);
            total * 1000000 + log.value();
        }
    "#));
    // The unkept 2 closes with its iteration (7); 9; the uses 1, 3; at run's end 3 (8), then 1 (6).
    support::assert_value(&module, "4791386");
}

#[test]
fn a_field_or_a_let_a_successor_keeps_closes_with_the_rebound_binding() {
    let module = lower(&format!("{LEDGERS}{KEEPER}{}", r#"
        object Probe {
            Probe();
            run(log is Log) is int {
                let keeper = Keeper();
                { let h = Holder(tag: Tag(log: log, id: 1)); keeper = keeper.keep(h.lent()); }
                { let t = Tag(log: log, id: 2); keeper = keeper.keep(t); }
                log.add(9);
                keeper.total();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let total = Probe().run(log);
            total * 1000000 + log.value();
        }
    "#));
    // Nothing closes with the blocks; 9; the uses 1, 2; at run's end 2 (7), then 1 (6).
    support::assert_value(&module, "3091276");
}

/// #1243 review: the transfers of a rebind are chained, so a holder an inner arm makes keeps the payload the loop's
/// body owns (straight to the binding's scope, the holder moved without it); and a defer that stores a block's `let`
/// as the block ends keeps it.
#[test]
fn a_holder_an_inner_arm_makes_and_a_defer_keep_what_outer_scopes_own() {
    let module = lower(&format!("{LEDGERS}{KEEPER}{}", r#"
        object Probe {
            Probe();
            run(log is Log) is int {
                let keeper = Keeper();
                for 0..2 -> n {
                    let s = Slot.full(Tag(log: log, id: n + 1));
                    match s {
                        case Slot.full(t) { let h = Holder(tag: t); keeper = keeper.hold(h); }
                        case Slot.pair(a, b) { log.add(0); }
                    }
                }
                {
                    let t = Tag(log: log, id: 3);
                    defer if true { keeper = keeper.keep(t); 0; } else { 1; };
                }
                log.add(9);
                keeper.total();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let total = Probe().run(log);
            total * 10000000 + log.value();
        }
    "#));
    // Nothing closes before 9; the uses 3, then 1, 2; at run's end 3 (8), 2 (7), 1 (6).
    support::assert_value(&module, "69312876");
}

/// #1243 review: a constructor binds a field, two branches deep, to a holder of a value the outer branch owns. The
/// field's transfers are chained to the constructor's root, so the value leaves the branch with the holder, moves to
/// the caller with the object and closes once, after its last use.
#[test]
fn a_field_bound_deep_in_a_constructor_keeps_what_an_outer_branch_owns() {
    let module = lower(&format!("{LEDGERS}{KEEPER}{}", r#"
        object Built {
            has holder is Holder;
            Built(log is Log) {
                if log.value() == 0 {
                    let t = Tag(log: log, id: 1);
                    if true {
                        let h = Holder(tag: t);
                        holder = h;
                    }
                }
                else {
                    holder = Holder(tag: Tag(log: log, id: 2));
                }
            }
            use() is int { holder.lent().use(); }
        }
        object Probe {
            Probe();
            run(log is Log) is int {
                let b = Built(log);
                log.add(9);
                b.use();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let used = Probe().run(log);
            used * 1000 + log.value();
        }
    "#));
    // 9; the use 1; at run's end 1 closes (6).
    support::assert_value(&module, "1916");
}

/// #1245: a defer that stores a block's `let` runs on the failure path too, while the block's region is still
/// open; the value moves out of it with the rebind, so after the catch the keeper still uses it, and it closes
/// once, at the keeper's scope's end.
#[test]
fn a_defer_on_the_failure_path_keeps_what_its_block_owns() {
    let module = lower(&format!("{LEDGERS}{KEEPER}{}", r#"
        enum Stop is Error = (now);
        object Probe {
            Probe();
            run(log is Log) is int {
                let keeper = Keeper();
                let got = try {
                    {
                        let t = Tag(log: log, id: 3);
                        defer if true { keeper = keeper.keep(t); 0; } else { 1; };
                        throw Stop.now;
                    }
                    0;
                }
                catch e is Stop {
                    1;
                };
                log.add(9);
                got * 10 + keeper.total();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            let total = Probe().run(log);
            total * 1000 + log.value();
        }
    "#));
    // Caught (1), kept (3); 9; the use 3; at run's end 3 closes (8).
    support::assert_value(&module, "13938");
}

/// #1245: a loop left by `next` and `last` inside a defer that keeps two of its values; the normal exit and the
/// failure path give the same order: 2 closes with its iteration (7), the uses 3 and 4, then the defer's block
/// closes 4 (9) and 3 (8), then the scope's own 1 (6).
#[test]
fn a_loop_in_a_defer_closes_the_same_on_both_paths() {
    let module = lower(&format!("{LEDGERS}{KEEPER}{}", r#"
        enum Stop is Error = (now);
        object Probe {
            Probe();
            run(log is Log, fail is bool) is int {
                let got = try {
                    let outer = Tag(log: log, id: 1);
                    defer if true {
                        let keeper = Keeper();
                        for 2..5 -> i {
                            let t = Tag(log: log, id: i);
                            if i == 2 { next; }
                            keeper = keeper.keep(t);
                            if i == 4 { last; }
                        }
                        keeper.total();
                    } else { 0; };
                    if fail { throw Stop.now; }
                    0;
                }
                catch e is Stop {
                    1;
                };
                got;
            }
        }
        main() is int {
            let a = Log(n: Atomic(0));
            let b = Log(n: Atomic(0));
            let normal = Probe().run(a, false);
            let failed = Probe().run(b, true);
            a.value() * 10000000 + b.value() * 10 + normal * 10 + failed;
        }
    "#));
    support::assert_value(&module, "7349867349861");
}

/// The resource walk steps of `program` with `LINKS` replaced by `links`, run through the CLI with
/// `SPARROW_CORE_STATS`; its standard output must be `expected` with `LINKS` replaced too.
fn walk_steps(name: &str, program: &str, links: usize, expected: &str) -> u64 {
    let dir = std::env::temp_dir().join(format!("tweed-{name}-{links}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program.replace("LINKS", &links.to_string())).unwrap();
    let output = tree::okkama()
        .args(["run", file.to_str().unwrap()])
        .env("SPARROW_CORE_STATS", "1")
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected.replace("LINKS", &links.to_string()), "{stderr}");
    stderr
        .lines()
        .find_map(|line| line.trim().strip_suffix(sparrow_core::failures::WALK_STEPS_STAT))
        .and_then(|count| count.trim().parse().ok())
        .unwrap_or_else(|| panic!("no walk steps: {stderr}"))
}

/// #1249: a chain of resource holders built one link at a time by `reduce` (a recursive variant, an object with a
/// `Maybe`) costs the resource walks a bounded number of steps per link. The `reduce` owns its accumulator in a
/// region of its own, as a rebind's scope does (#1243); only tracked by the scope around, the chain stayed free and
/// every step walked all of it (5 000 links 0.9 s, 40 000 links 60 s). Each resource is destroyed once, after the
/// chain's last use.
#[test]
fn a_chain_built_by_reduce_walks_each_link_a_bounded_number_of_times() {
    let header = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
object Res {
    has closed is Atomic<int>;
    Res(:closed);
    destroy { closed.replace(closed.value() + 1); }
}
"#;
    let variant = format!("{header}{}", r#"
enum Held = (none_left, held(r is Res, rest is Held));
object Count {
    Count();
    links(h is Held) is int {
        match h { case Held.held(_r, rest) { 1 + self.links(rest); } case Held.none_left { 0; } };
    }
}
object Probe {
    has closed is Atomic<int>;
    Probe(:closed);
    run() is string {
        let chain = (0..LINKS).reduce(Held.none_left) -> rest, i { Held.held(Res(closed: closed), rest); };
        Count().links(chain).string() + " " + closed.value().string();
    }
}
main() is int {
    let closed = Atomic(0);
    let inside = Probe(closed: closed).run();
    Stdout().writeln(inside + " " + closed.value().string());
    0;
}
"#);
    let maybe = format!("{header}{}", r#"
object Node {
    has r is Res;
    has tail is Maybe<Node>;
    Node(:r, :tail);
}
object Probe {
    has closed is Atomic<int>;
    Probe(:closed);
    run() is string {
        let head is Maybe<Node> = (0..LINKS).reduce(Maybe<Node>.none) -> rest, i {
            Maybe.some(Node(r: Res(closed: closed), tail: rest));
        };
        closed.value().string();
    }
}
main() is int {
    let closed = Atomic(0);
    let inside = Probe(closed: closed).run();
    Stdout().writeln(inside + " " + closed.value().string());
    0;
}
"#);
    for (name, program, expected) in [("chain-variant", &variant, "LINKS 0 LINKS\n"), ("chain-maybe", &maybe, "0 LINKS\n")] {
        let short = walk_steps(name, program, 500, expected);
        let long = walk_steps(name, program, 2000, expected);
        // Linear: four times the links, about four times the steps (quadratic would be sixteen). The fix takes 31
        // (variant) and 51 (Maybe) steps a link; the quadratic walk took 6 000 a link at 2 000 links.
        assert!(long <= short * 5, "{name}: {short} walk steps for 500 links, {long} for 2000");
        assert!(long <= 2000 * 100, "{name}: {long} walk steps for 2000 links");
    }
}

/// #1250: a chain of resource holders built by recursion costs the resource walks a bounded number of steps per
/// link. A callee's close keeps its result whole as a packet (`sparrow_core::failures` packets), which the caller
/// tracks, adopts or keeps at its root and which absorbs each new link; before, every level walked the whole chain
/// again (2 000 links: 48 M steps, 1.7 s). Shapes: a variant built by recursion, `let rest = ` the recursive call,
/// an object with a `Maybe` built through a constructor, a tree of two sub-results, async recursion, an accumulator
/// passed down and returned (a reduce by hand), and a successor rebound in a loop. Each resource is destroyed once.
#[test]
fn a_chain_built_by_recursion_walks_each_link_a_bounded_number_of_times() {
    let header = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
object Res {
    has n is int;
    has closed is Atomic<int>;
    Res(:n, :closed);
    destroy { closed.replace(closed.value() + 1); }
}
enum Held = (none_left, held(r is Res, rest is Held));
enum Tree = (leaf, node(r is Res, left is Tree, right is Tree));
object Node {
    has r is Res;
    has tail is Maybe<Node>;
    Node(:r, :tail);
}
object Chain {
    has head is Held = Held.none_left;
    Chain();
    push(r is Res) is ^Chain { ^head = Held.held(r, head); }
    top() is Held { head; }
}
object Count {
    Count();
    links(h is Held) is int {
        match h { case Held.held(_r, rest) { 1 + self.links(rest); } case Held.none_left { 0; } };
    }
    nodes(t is Tree) is int {
        match t { case Tree.node(_r, l, r) { 1 + self.nodes(l) + self.nodes(r); } case Tree.leaf { 0; } };
    }
}
object Maker {
    has closed is Atomic<int>;
    Maker(:closed);
    chain(i is int) is Held {
        if i == 0 { return Held.none_left; }
        Held.held(Res(n: i, closed: closed), self.chain(i - 1));
    }
    bound(i is int) is Held {
        if i == 0 { return Held.none_left; }
        let rest = self.bound(i - 1);
        Held.held(Res(n: i, closed: closed), rest);
    }
    maybe(i is int) is Maybe<Node> {
        if i == 0 { return Maybe<Node>.none; }
        Maybe.some(Node(r: Res(n: i, closed: closed), tail: self.maybe(i - 1)));
    }
    tree(n is int) is Tree {
        if n == 0 { return Tree.leaf; }
        let half = ((n - 1) / 2).int();
        Tree.node(Res(n: n, closed: closed), self.tree(half), self.tree(n - 1 - half));
    }
    async later(i is int) is Held {
        if i == 0 { return Held.none_left; }
        Held.held(Res(n: i, closed: closed), await self.later(i - 1));
    }
    fold(acc is Held, i is int) is Held {
        if i == 0 { return acc; }
        self.fold(Held.held(Res(n: i, closed: closed), acc), i - 1);
    }
}
"#;
    let run = |body: &str| format!("{header}{}", r#"
object Probe {
    has closed is Atomic<int>;
    Probe(:closed);
    async run() is string {
        let m = Maker(closed: closed);
        BODY
    }
}
async main() is int {
    let closed = Atomic(0);
    let inside = await Probe(closed: closed).run();
    Stdout().writeln(inside + " " + closed.value().string());
    0;
}
"#.replace("BODY", body));
    let shapes = [
        ("recursion-variant", "let c = m.chain(LINKS); Count().links(c).string() + \" \" + closed.value().string();"),
        ("recursion-let-rest", "let c = m.bound(LINKS); Count().links(c).string() + \" \" + closed.value().string();"),
        ("recursion-maybe", "let c = m.maybe(LINKS); \
            let some = match c { case Maybe.some(_n) { \"some\"; } case Maybe.none { \"none\"; } }; \
            some + \" \" + closed.value().string();"),
        ("recursion-tree", "let t = m.tree(LINKS); Count().nodes(t).string() + \" \" + closed.value().string();"),
        ("recursion-async", "let c = await m.later(LINKS); Count().links(c).string() + \" \" + closed.value().string();"),
        ("recursion-fold", "let c = m.fold(Held.none_left, LINKS); Count().links(c).string() + \" \" + closed.value().string();"),
        ("rebound-successor", "let c = Chain(); for 1..=LINKS -> i { c = c.push(Res(n: i, closed: closed)); } \
            Count().links(c.top()).string() + \" \" + closed.value().string();"),
    ];
    for (name, body) in shapes {
        let program = run(body);
        let expected = if name == "recursion-maybe" { "some 0 LINKS\n" } else { "LINKS 0 LINKS\n" };
        let short = walk_steps(name, &program, 500, expected);
        let long = walk_steps(name, &program, 2000, expected);
        // Linear: four times the links, about four times the steps (quadratic would be sixteen). Measured per link
        // at 2 000 links: 8-9 (variant, let, async), 12 (Maybe), 17 (fold), 22 (successor), 34 (tree); 24 000 before.
        assert!(long <= short * 5, "{name}: {short} walk steps for 500 links, {long} for 2000");
        assert!(long <= 2000 * 64, "{name}: {long} walk steps for 2000 links");
    }
}

/// #1250: a call's result a caller makes a static resource (`resource.pin`, done in machine code) may come back as a
/// member of a kept packet (here, with `SPARROW_CORE_PACKET_MIN=1`, a packet of the result alone). Machine code then
/// reads an owner word with the packet tag: it leaves the pin to the runtime, which dissolves the packet and pins
/// the resource, so it is destroyed at the end of its scope, as without packets.
#[test]
fn a_static_resource_that_comes_back_in_a_packet_is_still_pinned() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
object Handle {
    has name is string;
    Handle(:name) { Stdout().writeln("open " + name); }
    label() is string { name; }
    destroy { Stdout().writeln("close " + name); }
}
object Opener {
    Opener();
    kept(name is string) is Handle {
        let temp = Handle(name: name + ".tmp");
        Handle(name: name);
    }
}
main() is int {
    let kept = Opener().kept("report");
    Stdout().writeln("caller holds " + kept.label());
    Stdout().writeln("end of main");
    0;
}
"#;
    let dir = std::env::temp_dir().join(format!("tweed-static-packet-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    for (switch, value) in [("SPARROW_CORE_PACKET_MIN", "1"), ("SPARROW_CORE_PACKETS", "0")] {
        let output = tree::okkama().args(["run", file.to_str().unwrap()]).env(switch, value).output().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "open report.tmp\nopen report\nclose report.tmp\ncaller holds report\nend of main\nclose report\n",
            "{switch}={value}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1254: a chain built by recursion whose links each borrow a distinct resource the caller owns: the packet's
/// frontier grows by one entry a link, and the walks skip it while nothing in it can be found (no entry free or owned
/// by the walk's region), so the steps stay linear (before: 2 000 links, 8 M steps). Every resource is destroyed once.
#[test]
fn a_chain_of_links_borrowing_outer_resources_walks_each_link_a_bounded_number_of_times() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
object Res {
    has n is int;
    has closed is Atomic<int>;
    Res(:n, :closed);
    destroy { closed.replace(closed.value() + 1); }
}
enum Held = (none_left, held(r is Res, outer is Res, rest is Held));
object Count {
    Count();
    links(h is Held) is int {
        match h { case Held.held(_r, _o, rest) { 1 + self.links(rest); } case Held.none_left { 0; } };
    }
}
object Maker {
    has closed is Atomic<int>;
    Maker(:closed);
    // Each link holds a resource of its own and borrows a distinct one the caller owns.
    chain(i is int, outers is @Res) is Held {
        if i == 0 { return Held.none_left; }
        Held.held(Res(n: i, closed: closed), outers[i - 1], self.chain(i - 1, outers));
    }
}
object Probe {
    has closed is Atomic<int>;
    Probe(:closed);
    run() is string {
        let outers is @Res = (0..LINKS).map() -> i { Res(n: 0 - i, closed: closed); };
        let c = Maker(closed: closed).chain(LINKS, outers);
        Count().links(c).string() + " " + closed.value().string();
    }
}
main() is int {
    let closed = Atomic(0);
    let inside = Probe(closed: closed).run();
    Stdout().writeln(inside + " " + closed.value().string());
    0;
}
"#;
    let short = walk_steps("borrowing", program, 500, "500 0 1000\n");
    let long = walk_steps("borrowing", program, 2000, "2000 0 4000\n");
    // Measured: 10 steps a link; 4 000 a link at 2 000 links before.
    assert!(long <= short * 5, "{short} walk steps for 500 links, {long} for 2000");
    assert!(long <= 2000 * 64, "{long} walk steps for 2000 links");
}

/// #1251: a fresh cursor item is read in place by its step. It is not tracked by the scope around the loop; the
/// step's region adopts it, so a call the body lends it to cannot adopt it, and one the step keeps moves out with
/// its value. Each item is destroyed once, after the step's last use of it.
#[test]
fn a_fresh_cursor_item_is_owned_by_its_step() {
    let module = lower(r#"
        import "collections/iteration" take Iterating, Cursor;
        object Log {
            has n is Atomic<int>;
            Log(:n);
            add(digit is int) is void { n.replace(n.value() * 10 + digit); }
            value() is int { n.value(); }
        }
        object Res {
            has log is Log;
            has id is int;
            Res(:log, :id);
            number() is int { id; }
            destroy { log.add(id); }
        }
        object Fresh does Cursor<Res> {
            has at is int;
            has log is Log;
            Fresh(:at, :log);
            available() is bool { at <= 2; }
            item() is Res { Res(log: log, id: at); }
            successor() is Cursor<Res> { Fresh(at: at + 1, log: log); }
        }
        object Freshes does Iterating<Res> {
            has log is Log;
            Freshes(:log);
            cursor() is Cursor<Res> { Fresh(at: 1, log: log); }
        }
        object Probe {
            Probe();
            see(r is Res) is int { r.number(); }
            run(log is Log) is int {
                for Freshes(log: log) -> r {
                    self.see(r);
                    log.add(self.see(r) + 4);
                }
                log.value();
            }
        }
        main() is int {
            let log = Log(n: Atomic(0));
            Probe().run(log);
        }
    "#);
    let run = module.functions.iter().find(|function| function.symbol == "Probe.run").expect("Probe.run");
    let insts: Vec<&ir::Inst> = run.blocks.iter().flat_map(|block| &block.insts).collect();
    let items: Vec<ir::ValueId> = insts
        .iter()
        .filter(|inst| matches!(&inst.kind, ir::InstKind::CallRole { slot, args, .. } if args.is_empty() && *slot == 1))
        .filter_map(|inst| inst.result)
        .collect();
    let adopted = |value: ir::ValueId| insts.iter().any(|inst| matches!(inst.kind, ir::InstKind::RegionAdopt { value: v, .. } if v == value));
    let tracked = |value: ir::ValueId| insts.iter().any(|inst| matches!(inst.kind, ir::InstKind::RegionTrack { value: v, .. } if v == value));
    assert!(items.iter().any(|&item| adopted(item) && !tracked(item)), "{}", ir::print::function_text(&module, run));
    // Each item lives through both calls of its step: 1 + 4 = 5, then 1; 2 + 4 = 6, then 2.
    support::assert_value(&module, "5162");
}

/// #1252: a value lent to many children one after another, each child still running when the block that started it
/// ends: each pins the value while it can run, and its pins go when it ends, so the pins held at once do not grow
/// with the number of children (`PINS_PEAK_STAT`); the value is destroyed once, when its owner ends.
#[test]
fn pins_on_a_value_lent_to_repeated_children_do_not_pile_up() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
import "async/event" take Event;
import "async/scope" take FutureGroup;
object Res {
    has log is Atomic<string>;
    Res(log is Atomic<string>) { self.log = log; }
    destroy { log.replace(log.value() + "c "); }
}
object Worker {
    has done is Event;
    Worker(done is Event) { self.done = done; }
    async one(r is Res, gate is Event) is int { await gate.wait(); done.set(); 0; }
}
object Probe {
    has log is Atomic<string>;
    Probe(log is Atomic<string>) { self.log = log; }
    async repeated(group is FutureGroup<int>, count is int) is int {
        let r = Res(log);
        for 1..=count -> i {
            let gate = Event();
            let done = Event();
            {
                let child = Worker(done).one(r, gate);
                group.start(child);
            }
            gate.set();
            await done.wait();
        }
        log.replace(log.value() + "left ");
        0;
    }
}
async main() is int {
    let log = Atomic("");
    let group is FutureGroup<int> = FutureGroup();
    await Probe(log).repeated(group, LINKS);
    await group.wait();
    Stdout().writeln(log.value());
    0;
}
"#;
    let peak = |count: usize| {
        let dir = std::env::temp_dir().join(format!("tweed-lent-{count}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, program.replace("LINKS", &count.to_string())).unwrap();
        let output = tree::okkama().args(["run", file.to_str().unwrap()]).env("SPARROW_CORE_STATS", "1").output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "left c \n", "{stderr}");
        stderr
            .lines()
            .find_map(|line| line.trim().strip_suffix(sparrow_core::failures::PINS_PEAK_STAT))
            .and_then(|count| count.trim().parse::<u64>().ok())
            .unwrap_or_else(|| panic!("no pins line: {stderr}"))
    };
    let (few, many) = (peak(5), peak(50));
    assert_eq!(few, many, "pins held at once: {few} for 5 children, {many} for 50");
    assert!(many <= 2, "{many} pins held at once");
}

/// #1252: a big array of the action's resources (summarized when the action takes it) lent to many children one
/// after another, each from an inner block: each child pins what the array holds once, so the pinning work grows with
/// the children and the array, never with both squared (`LENT_STEPS_STAT`), and the pins held at once stay bounded.
#[test]
fn pinning_a_lent_array_costs_the_same_for_every_child() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
import "async/event" take Event;
import "async/scope" take FutureGroup;
object Res {
    has n is int;
    has closed is Atomic<int>;
    Res(n is int, closed is Atomic<int>) { self.n = n; self.closed = closed; }
    number() is int { n; }
    destroy { closed.replace(closed.value() + 1); }
}
object Worker {
    has done is Event;
    Worker(done is Event) { self.done = done; }
    async many(items is @Res, gate is Event) is int {
        await gate.wait();
        done.set();
        items.size();
    }
}
object Probe {
    has closed is Atomic<int>;
    Probe(closed is Atomic<int>) { self.closed = closed; }
    async repeated(group is FutureGroup<int>, count is int) is int {
        let items = (1..=64).map() -> i { Res(i, closed); };
        for 1..=count -> i {
            let gate = Event();
            let done = Event();
            {
                let child = Worker(done).many(items, gate);
                group.start(child);
            }
            gate.set();
            await done.wait();
        }
        closed.value();
    }
}
async main() is int {
    let closed = Atomic(0);
    let group is FutureGroup<int> = FutureGroup();
    let during = await Probe(closed).repeated(group, LINKS);
    await group.wait();
    Stdout().writeln(during.string() + " " + closed.value().string());
    0;
}
"#;
    let run = |count: usize| {
        let dir = std::env::temp_dir().join(format!("tweed-lent-array-{count}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, program.replace("LINKS", &count.to_string())).unwrap();
        let output = tree::okkama().args(["run", file.to_str().unwrap()]).env("SPARROW_CORE_STATS", "1").output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(String::from_utf8_lossy(&output.stdout), "0 64\n", "{stderr}");
        let stat = |key: &str| stderr.lines()
            .find_map(|line| line.trim().strip_suffix(key))
            .and_then(|count| count.trim().parse::<u64>().ok())
            .unwrap_or_else(|| panic!("no {key}: {stderr}"));
        (stat(sparrow_core::failures::LENT_STEPS_STAT), stat(sparrow_core::failures::PINS_PEAK_STAT))
    };
    let ((few, few_pins), (many, many_pins)) = (run(5), run(50));
    // Ten times the children, ten times the work (65 steps a child: the array and its 64 resources).
    assert!(many <= few * 11, "pinning steps: {few} for 5 children, {many} for 50");
    assert_eq!(few_pins, many_pins, "pins held at once: {few_pins} for 5 children, {many_pins} for 50");
}

/// #1313: what a fresh receiver holds is looked through for what the child borrows, but an array of plain values
/// holds no identity and is not read element by element (`LENT_STEPS_STAT` stays far below its length).
#[test]
fn a_fresh_receivers_array_of_ints_costs_one_lent_step() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
import "async/scope" take FutureGroup;
object Lamp {
    has name is string;
    Lamp(:name);
    destroy { Stdout().writeln("off: " + name); }
}
object Tally {
    has lamp is Lamp;
    has counts is @int;
    Tally(lamp is Lamp, counts is @int) { self.lamp = lamp; self.counts = counts; }
    async later(gate is Event) is int { await gate.wait(); Stdout().writeln("counts " + counts.size().string()); 1; }
}
object Desk {
    Desk();
    async lend(group is FutureGroup<int>, gate is Event) is void {
        let lamp = Lamp(name: "lent");
        let counts = (1..=20000).map() -> i { i * 3; };
        group.start(Tally(lamp, counts).later(gate));
    }
}
async main() is int {
    let gate = Event();
    let group is FutureGroup<int> = FutureGroup();
    await Desk().lend(group, gate);
    gate.set();
    await group.wait();
    Stdout().writeln("main ends");
    0;
}
"#;
    let dir = std::env::temp_dir().join(format!("tweed-1313-ints-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    let output = tree::okkama().args(["run", file.to_str().unwrap()]).env("SPARROW_CORE_STATS", "1").output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "counts 20000\nmain ends\noff: lent\n", "{stderr}");
    let steps = stderr
        .lines()
        .find_map(|line| line.trim().strip_suffix(sparrow_core::failures::LENT_STEPS_STAT))
        .and_then(|count| count.trim().parse::<u64>().ok())
        .unwrap_or_else(|| panic!("no lent steps: {stderr}"));
    assert!(steps < 100, "{steps} lent pin steps for a receiver holding 20000 ints");
}

/// #1291: a DiscardingFutureGroup lets go of each child that finishes with no waiter: N children one after another
/// leave the group listing a constant number of entries (`DISCARDED_STAT`), each child's result is destroyed when it
/// finishes (before the group is waited for), and the children the group's own `cancel()` stops are let go as well
/// (`LET_GO_STAT` = all of them; the one `wait()` is awaiting when it ends too: a group's wait reads no result).
#[test]
fn a_discarding_group_lists_a_constant_number_of_finished_children() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
import "async/event" take Event;
import "async/internal/discarding" take DiscardingFutureGroup;
object Res {
    has closed is Atomic<int>;
    Res(closed is Atomic<int>) { self.closed = closed; }
    destroy { closed.replace(closed.value() + 1); }
}
object Child {
    Child();
    async step(gate is Event, done is Event, closed is Atomic<int>) is Res {
        await gate.wait();
        done.set();
        Res(closed);
    }
    async never(gate is Event, closed is Atomic<int>) is Res { await gate.wait(); Res(closed); }
}
object Starter {
    Starter();
    start(group is DiscardingFutureGroup<Res>, gate is Event, done is Event, closed is Atomic<int>) is void {
        group.start(Child().step(gate, done, closed));
    }
    idle(group is DiscardingFutureGroup<Res>, gate is Event, closed is Atomic<int>) is void {
        group.start(Child().never(gate, closed));
    }
}
async main() is int {
    let closed = Atomic(0);
    let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
    for 1..=LINKS -> i {
        let gate = Event();
        let done = Event();
        Starter().start(group, gate, done, closed);
        gate.set();
        await done.wait();
    }
    let never = Event();
    for 1..=3 -> i {
        Starter().idle(group, never, closed);
    }
    let before = closed.value();
    group.cancel();
    await group.wait();
    Stdout().writeln(before.string() + " " + group.active().string());
    0;
}
"#;
    let run = |count: usize| {
        let dir = std::env::temp_dir().join(format!("tweed-discarding-{count}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, program.replace("LINKS", &count.to_string())).unwrap();
        let output = tree::okkama().args(["run", file.to_str().unwrap()]).env("SPARROW_CORE_STATS", "1").output().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let stderr = String::from_utf8_lossy(&output.stderr);
        // Each child's result is destroyed between its turn and the next: all of them before the group is waited for.
        assert_eq!(String::from_utf8_lossy(&output.stdout), format!("{count} 0\n"), "{stderr}");
        let stat = |key: &str| stderr.lines()
            .find_map(|line| line.trim().strip_suffix(key))
            .and_then(|count| count.trim().parse::<u64>().ok())
            .unwrap_or_else(|| panic!("no {key}: {stderr}"));
        (stat(sparrow_core::failures::DISCARDED_STAT), stat(sparrow_core::failures::LET_GO_STAT))
    };
    let ((few_entries, few_gone), (many_entries, many_gone)) = (run(100), run(10_000));
    assert_eq!(few_entries, many_entries, "entries at once: {few_entries} for 100 children, {many_entries} for 10000");
    assert!(many_entries <= 5, "entries at once: {many_entries}");
    assert_eq!((few_gone, many_gone), (103, 10_003), "children let go");
}

/// #1291, Bible §20.9 unchanged: a DiscardingFutureGroup's child still running when the group's owner closes goes to
/// the root; it finishes later and the root closer destroys its result at the end of the program. A child that
/// finished while the scope that made it still holds it is only unlisted: that scope destroys it when it closes.
#[test]
fn a_discarding_groups_running_child_at_its_close_goes_to_the_root() {
    let output = stdout_of("discarding-root", r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/internal/discarding" take DiscardingFutureGroup;
import "async/event" take Event;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
object Res { has name is string; Res(:name); destroy { Stdout().writeln("destroy " + name); } }
object Holding {
    Holding();
    async held(name is string, gate is Event) is Res { await gate.wait(); Stdout().writeln("done " + name); Res(name: name); }
}
object Helper {
    Helper();
    async go(gate is Event) is void {
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        group.start(Holding().held("running", gate));
        group.start(Holding().held("finished", Event(ready: true)));
        await SystemClock().wait(Duration(seconds: rat(1, 1000)));
        Stdout().writeln("owner closes");
    }
}
async main() is int {
    let gate = Event();
    await Helper().go(gate);
    gate.set();
    await SystemClock().wait(Duration(seconds: rat(1, 1000)));
    Stdout().writeln("main ends");
    0;
}
"#);
    assert_eq!(output, "done finished\nowner closes\ndestroy finished\ndone running\nmain ends\ndestroy running\n");
}

/// #1309 (Fable's ruling): the program of the `lingering_*` tests. A discarding group's owner starts one worker of
/// `SHAPE` and closes in the same turn: `group.cancel()` first (`close`), never (`uncancelled`), or from its destroy,
/// which runs after the scope closed the group (`dropped`). `plain` puts the worker in a `FutureGroup` instead.
const LINGERING: &str = r#"module app v1.0.0;
import "async/event" take Event;
import "async/scope" take FutureGroup;
import "async/internal/discarding" take DiscardingFutureGroup;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
import "io/stdout" take Stdout;
enum Broken is Error = (cleanup);
object Res { has name is string; Res(:name); name() is string { name; } destroy { Stdout().writeln("destroyed " + name); } }
object Failing { Failing(); destroy { throw Broken.cleanup; } }
object Worker {
    has stopped is Event;
    has mark is Res;
    Worker(stopped is Event) { self.stopped = stopped; mark = Res(name: "worker"); }
    async quiet() is bool { await stopped.wait(); true; }
    async failing() is bool { let held = Failing(); await stopped.wait(); true; }
    async throwing() is bool {
        try { await stopped.wait(); } catch e is Cancelled { throw Broken.cleanup; }
        true;
    }
    async borrowing(lamp is Res) is bool { await stopped.wait(); Stdout().writeln("read " + lamp.name()); true; }
}
object Owner {
    has stopped is Event;
    has lamp is Res;
    has group is DiscardingFutureGroup<bool>;
    has plain is FutureGroup<bool>;
    has dropping is bool;
    Owner(dropping is bool) {
        self.dropping = dropping;
        stopped = Event();
        lamp = Res(name: "lamp");
        group = DiscardingFutureGroup();
        plain = FutureGroup();
    }
    start(worker is string) is void {
        if worker == "quiet" { group.start(Worker(stopped).quiet()); }
        else if worker == "failing" { group.start(Worker(stopped).failing()); }
        else if worker == "throwing" { group.start(Worker(stopped).throwing()); }
        else if worker == "borrowing" { group.start(Worker(stopped).borrowing(lamp)); }
        else if worker == "self-cancelled" { let work = Worker(stopped).quiet(); group.start(work); work.cancel(); }
        else { plain.start(Worker(stopped).quiet()); }
    }
    cancel() is void { group.cancel(); plain.cancel(); }
    destroy { if dropping { self.cancel(); } }
}
object Round {
    Round();
    async one() is int {
        let owner = Owner(dropping: "CLOSE" == "dropped");
        owner.start("WORKER");
        if "CLOSE" == "close" { owner.cancel(); }
        1;
    }
}
async main() is int {
    await Round().one();
    Stdout().writeln("round ends");
    PAUSE
    Stdout().writeln("main ends");
    0;
}
"#;

/// Runs `LINGERING` for `worker` and `close`, plainly and under collector stress (`SPARROW_CORE_GC_STRESS`), under
/// `OKKAMA_DEV=runtime`: the exit status, stdout, stderr and the devtrace summary of each run; both runs must agree.
/// `main` pauses after the round, so the worker ends before the program does.
fn lingering(worker: &str, close: &str) -> (i32, String, String, String) {
    lingering_with(worker, close, "await SystemClock().wait(Duration(seconds: rat(1, 200)));")
}

/// `lingering` with `pause` after the round (empty: the worker ends while shutdown settles the tasks).
fn lingering_with(worker: &str, close: &str, pause: &str) -> (i32, String, String, String) {
    let program = LINGERING.replace("WORKER", worker).replace("CLOSE", close).replace("PAUSE", pause);
    let mut runs = Vec::new();
    for stress in ["0", "1"] {
        // Two tests run the same worker and close with different pauses: the directory names the pause too.
        let kind = if pause.is_empty() { "at-shutdown" } else { "paused" };
        let dir = std::env::temp_dir()
            .join(format!("tweed-lingering-{worker}-{close}-{kind}-{stress}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, &program).unwrap();
        let output = tree::okkama()
            .args(["run", file.to_str().unwrap()])
            .env("OKKAMA_DEV", "runtime")
            .env("OKKAMA_DEV_OUT", dir.join("dev"))
            .env("SPARROW_CORE_GC_STRESS", stress)
            .output()
            .unwrap();
        let summary = std::fs::read_to_string(dir.join("dev/summary.txt")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        runs.push((
            output.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
            summary,
        ));
    }
    let stressed = runs.pop().unwrap();
    let plain = runs.pop().unwrap();
    assert_eq!((plain.0, &plain.1), (stressed.0, &stressed.1), "under collector stress: {}", stressed.2);
    for counter in ["root entries at shutdown", "discarding group: member let go after its close"] {
        assert_eq!(devtrace_count(&plain.3, counter), devtrace_count(&stressed.3, counter), "{counter}: {}", stressed.3);
    }
    plain
}

/// A devtrace summary's counter, 0 when absent.
fn devtrace_count(summary: &str, name: &str) -> u64 {
    summary.lines().find(|line| line.trim_start().starts_with(name))
        .and_then(|line| line.split_whitespace().last()).and_then(|n| n.parse::<u64>().ok()).unwrap_or(0)
}

/// #1309, the twin of `a_discarding_groups_running_child_at_its_close_goes_to_the_root` with `cancel()`: a member its
/// discarding group cancelled, still unwinding when the owner closes, goes to the root only until it ends: it is let
/// go then (its worker destroyed before `main ends`), not counted as detached, and the root keeps nothing at shutdown.
#[test]
fn a_discarding_groups_cancelled_child_leaves_the_root_when_it_ends() {
    let (status, stdout, stderr, summary) = lingering("quiet", "close");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "destroyed lamp\nround ends\ndestroyed worker\nmain ends\n");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close: Worker.quiet"), 1, "{summary}");
    assert_eq!(devtrace_count(&summary, "future detached to the root"), 0, "{summary}");
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 0, "{summary}");
}

/// #1309: a cancelled member that ends only while shutdown settles the tasks leaves the root before the root closes:
/// the root keeps nothing at shutdown.
#[test]
fn a_cancelled_discarding_child_ending_at_shutdown_leaves_the_root_first() {
    let (status, stdout, stderr, summary) = lingering_with("quiet", "close", "");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "destroyed lamp\nround ends\nmain ends\ndestroyed worker\n");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close: Worker.quiet"), 1, "{summary}");
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 0, "{summary}");
}

/// #1309: an owner whose destroy cancels its discarding group (a client left in its scope) cancels it after the scope
/// has closed the group, so its member went to the root first: the cancellation marks it as well, and it is let go
/// when it ends.
#[test]
fn a_discarding_group_cancelled_by_its_owners_destroy_lets_its_child_go() {
    let (status, stdout, stderr, summary) = lingering("quiet", "dropped");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "destroyed lamp\nround ends\ndestroyed worker\nmain ends\n");
    assert_eq!(devtrace_count(&summary, "discarding group: cancelled after its close"), 1, "{summary}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close: Worker.quiet"), 1, "{summary}");
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 0, "{summary}");
}

/// #1309: the dropped twin of `a_cancelled_discarding_child_that_fails_stays_with_the_root_and_is_reported`: a member
/// cancelled by its owner's destroy that ends with its own failure stays with the root and is reported (exit 1).
#[test]
fn a_dropped_owners_cancelled_child_that_fails_stays_with_the_root_and_is_reported() {
    let (status, stdout, stderr, summary) = lingering("throwing", "dropped");
    assert_eq!(status, 1, "{stdout}");
    assert!(stderr.contains("Broken.cleanup"), "{stderr}");
    assert!(stdout.ends_with("main ends\n"), "{stdout}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close"), 0, "{summary}");
}

/// #1309: the dropped twin of `a_cancelled_discarding_childs_borrowed_value_stays_with_the_root`: what the member
/// borrows stays with the root to the end; the member is let go when it ends.
#[test]
fn a_dropped_owners_cancelled_childs_borrowed_value_stays_with_the_root() {
    let (status, stdout, stderr, summary) = lingering("borrowing", "dropped");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "round ends\ndestroyed worker\nmain ends\ndestroyed lamp\n");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close: Worker.borrowing"), 1);
}

/// #1309, §20.9 unchanged without `cancel()`: the running member goes to the root, and the end of the program stops it
/// (its worker is destroyed then).
#[test]
fn an_uncancelled_discarding_groups_running_child_goes_to_the_root() {
    let (status, stdout, stderr, summary) = lingering("quiet", "uncancelled");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "destroyed lamp\nround ends\nmain ends\ndestroyed worker\n");
    assert_eq!(devtrace_count(&summary, "future detached to the root: Worker.quiet"), 1, "{summary}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close"), 0, "{summary}");
    // #1939: it ended with nothing left to close or report, so the root lets it go.
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 0, "{summary}");
}

/// #1309: only the group's own `cancel()` counts: a member cancelled on its own, still unwinding when its uncancelled
/// group closes, goes to the root as before.
#[test]
fn a_member_cancelled_on_its_own_goes_to_the_root() {
    let (status, _, stderr, summary) = lingering("self-cancelled", "uncancelled");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close"), 0, "{summary}");
    assert_eq!(devtrace_count(&summary, "future detached to the root: Worker.quiet"), 1, "{summary}");
    // #1939: it ended with nothing left to close or report, so the root lets it go.
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 0, "{summary}");
}

/// #1309: a cancelled member that ends with its own failure is not let go: it stays with the root, which reports the
/// failure at the end of the program (exit 1).
#[test]
fn a_cancelled_discarding_child_that_fails_stays_with_the_root_and_is_reported() {
    let (status, stdout, stderr, summary) = lingering("throwing", "close");
    assert_eq!(status, 1, "{stdout}");
    assert!(stderr.contains("Broken.cleanup"), "{stderr}");
    assert!(stdout.ends_with("main ends\n"), "{stdout}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close"), 0, "{summary}");
}

/// #1309: a cancelled member whose cleanup fails while it unwinds (a secondary failure) is not let go either.
#[test]
fn a_cancelled_discarding_child_whose_cleanup_fails_stays_with_the_root() {
    let (_, stdout, _, summary) = lingering("failing", "close");
    assert!(stdout.ends_with("main ends\n"), "{stdout}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close"), 0, "{summary}");
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 1, "{summary}");
}

/// #1309, §20.9: what a cancelled member borrows from the closing scope stays with the root: the member is let go
/// when it ends, the borrowed lamp is destroyed after `main ends`.
#[test]
fn a_cancelled_discarding_childs_borrowed_value_stays_with_the_root() {
    let (status, stdout, stderr, summary) = lingering("borrowing", "close");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "round ends\ndestroyed worker\nmain ends\ndestroyed lamp\n");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close: Worker.borrowing"), 1);
}

/// #1309: the rule is the discarding kind's: a `FutureGroup` cancelled before its owner closes still leaves its
/// running child to the root.
#[test]
fn a_cancelled_future_groups_running_child_still_goes_to_the_root() {
    let (status, stdout, stderr, summary) = lingering("plain", "close");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "destroyed lamp\nround ends\ndestroyed worker\nmain ends\n");
    assert_eq!(devtrace_count(&summary, "future detached to the root: Worker.quiet"), 1, "{summary}");
    assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close"), 0, "{summary}");
    // #1939: it ended with nothing left to close or report, so the root lets it go.
    assert_eq!(devtrace_count(&summary, "root entries at shutdown"), 0, "{summary}");
}

/// #1303: a constructor that stores a Future made from a collaborator built from `self`
/// (`continuing = Helper(self).run();`, the HTTP/2 server stream's shape). `program` with `BODY` replaced, run under
/// `OKKAMA_DEV=runtime`: its stdout and the devtrace summary.
fn constructor_self_future(name: &str, body: &str) -> (String, String) {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
object Res { has name is string; Res(:name); label() is string { name; } destroy { Stdout().writeln("destroy " + name); } }
object Stream {
    has group is FutureGroup<bool>;
    has gate is Event;
    has res is Res;
    has continuing is Future<bool>;
    Stream(gate is Event) {
        self.gate = gate;
        group = FutureGroup();
        res = Res(name: "res");
        continuing = Helper(self).run();
    }
    start() is void { group.start(self.run()); }
    async run() is bool { await gate.wait(); Stdout().writeln("child reads " + res.label()); true; }
    async settled() is bool { await group.wait(); true; }
}
object Helper {
    has stream is Stream;
    Helper(stream is Stream) { self.stream = stream; }
    async run() is bool { true; }
}
async main() is int {
    let gate = Event();
    BODY
    Stdout().writeln("main ends");
    0;
}
"#
    .replace("BODY", body);
    let dir = std::env::temp_dir().join(format!("tweed-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    let output = tree::okkama()
        .args(["run", file.to_str().unwrap()])
        .env("OKKAMA_DEV", "runtime")
        .env("OKKAMA_DEV_OUT", dir.join("dev"))
        .output()
        .unwrap();
    let summary = std::fs::read_to_string(dir.join("dev/summary.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    (String::from_utf8_lossy(&output.stdout).into_owned(), summary)
}

/// #1303: the object keeps its own FutureGroup, so a child started in it settles with the group: nothing goes to the
/// root, and the resource is destroyed once, when the scope that owns the object ends. Before #1303 the new Future's
/// inputs took the object, the constructor's root closed the group (dead), and every start was an orphan (#817)
/// that went to the root.
#[test]
fn a_constructor_storing_a_future_made_from_self_keeps_its_group() {
    let (stdout, summary) = constructor_self_future("ctor-self-future", r#"{
        let entry = Stream(gate);
        entry.start();
        gate.set();
        await entry.settled();
        Stdout().writeln("settled");
    }"#);
    assert_eq!(stdout, "child reads res\nsettled\ndestroy res\nmain ends\n");
    assert!(!summary.contains("future detached to the root"), "{summary}");
    assert!(!summary.contains("root entries at shutdown"), "{summary}");
}

/// #1303: a child still running when the scope that owns the object ends keeps what it borrows (Bible 20.9): the
/// running child goes to the root then, with the resource, which the root destroys after main. Before #1303 the
/// child was an orphan from its start and the owner's close destroyed the resource while the child could still read
/// it.
#[test]
fn a_running_child_of_a_constructor_made_group_keeps_the_objects_resource() {
    let (stdout, summary) = constructor_self_future("ctor-self-future-running", r#"{
        let entry = Stream(gate);
        entry.start();
        Stdout().writeln("scope ends");
    }
    gate.set();
    await SystemClock().wait(Duration(seconds: rat(1, 100)));"#);
    assert_eq!(stdout, "scope ends\nchild reads res\nmain ends\ndestroy res\n");
    assert!(summary.contains("future detached to the root: Stream.run"), "{summary}");
}

/// #1307: a constructor that fails after `self` escaped. The object never existed (Bible 12): its destroy does not
/// run, though a region owns it and the destroy reads a field the constructor never bound (before #1307 that read
/// trapped, or the destroy ran on the half-built object); the field it had bound closes. A keeper that still names
/// the object is refused at its first call, and nothing is destroyed twice.
#[test]
fn a_failed_constructors_object_is_never_destroyed_and_stays_refused() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/atomic" take Atomic;
enum Refused is Error = (no);
object Res { has n is int; Res(:n); number() is int { n; } destroy { Stdout().writeln("res " + n.string()); } }
object Leaf { has up is Node; Leaf(:up); tag() is int { 1; } }
object Keeper { has kept is Node; Keeper(:kept); asked() is int { kept.tag(); } }
object Node {
    has res is Res;
    has tag is int;
    has later is Res;
    Node(ok is bool, keepers is Atomic<@Keeper>) {
        res = Res(n: 1);
        tag = Leaf(up: self).tag();
        keepers.replace([Keeper(kept: self)]);
        confirm ok else throw Refused.no;
        later = Res(n: 2);
    }
    tag() is int { tag; }
    destroy { Stdout().writeln("node destroy runs"); Stdout().writeln("later " + later.number().string()); }
}
main() is int {
    let empty is @Keeper = [];
    let keepers = Atomic(empty);
    let outcome = try { let node = Node(false, keepers); "built"; } catch e is Refused { "refused"; };
    Stdout().writeln(outcome);
    Stdout().writeln("asks");
    keepers.value()[0].asked();
}
"#;
    let dir = std::env::temp_dir().join(format!("tweed-failed-ctor-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    let output = tree::okkama().args(["run", file.to_str().unwrap()]).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "res 1\nrefused\nasks\n", "stderr: {stderr}");
    assert!(!output.status.success());
    assert!(stderr.contains("Action \"tag\" on object \"Node\" was called before its construction completed"), "{stderr}");
}

/// #1475 (Bible 12.10): a call on an unfinished receiver through a role or a bound action fails before its
/// arguments are evaluated, as a direct call does; on the JIT and on the interpreter. A finished receiver, and a
/// closure that is not a bound action, are untouched.
#[test]
fn a_call_on_an_unfinished_receiver_fails_before_its_arguments_on_every_route() {
    let head = r#"module app v1.0.0;
import "io/stdout" take Stdout;
role R { read(value is int) is int; }
object Echo { Echo(); value() is int { Stdout().writeln("argument"); 1; } }
object Node does R {
    has child is Child;
    Node() { child = Child(self); }
    read(value is int) is int { value; }
}
"#;
    let routes = [
        ("direct", "Child(n is Node) { n.read(Echo().value()); }"),
        ("role", "Child(n is R) { n.read(Echo().value()); }"),
        ("bound", "Child(n is Node) { let action is (int) is int = n.read; action(Echo().value()); }"),
        ("bound-role", "Child(n is R) { let action is (int) is int = n.read; action(Echo().value()); }"),
    ];
    for (route, ctor) in routes {
        let program = format!("{head}object Child {{ {ctor} }}\nmain() is int {{ Stdout().writeln(\"start\"); Node(); 0; }}\n");
        let dir = std::env::temp_dir().join(format!("pending-route-{route}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, program).unwrap();
        for interpret in ["0", "1"] {
            let output = tree::okkama().args(["run", file.to_str().unwrap()])
                .env("SPARROW_CORE_INTERPRET", interpret).output().unwrap();
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert_eq!(String::from_utf8_lossy(&output.stdout), "start\n", "{route} interpret={interpret}: {stderr}");
            assert!(!output.status.success(), "{route}");
            assert!(stderr.contains("Action \"read\" on object \"Node\" was called before its construction completed"),
                "{route} interpret={interpret}: {stderr}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
    // Finished receivers and plain closures in a program that has an unfinished one: the checks pass.
    let program = format!("{head}object Child {{ Child(n is R) {{}} }}\nmain() is int {{
    let n = Node();
    let r is R = n;
    let bound is (int) is int = n.read;
    let role_bound is (int) is int = r.read;
    let plain = (v is int) is int {{ v + 1; }};
    Stdout().writeln((r.read(Echo().value()) + bound(2) + role_bound(3) + plain(4)).string());
    0;
}}\n");
    let dir = std::env::temp_dir().join(format!("pending-route-finished-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    for interpret in ["0", "1"] {
        let output = tree::okkama().args(["run", file.to_str().unwrap()])
            .env("SPARROW_CORE_INTERPRET", interpret).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&output.stdout), "argument\n11\n",
            "interpret={interpret}: {}", String::from_utf8_lossy(&output.stderr));
        assert!(output.status.success());
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1308: `program`'s `MAIN` replaced, run on the JIT and on the interpreter: (stdout, stderr, success) of each.
fn async_destroy_runs(name: &str, main: &str) -> Vec<(String, String, bool)> {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
enum Refused is Error = (no);
object Res { has n is int; Res(:n); destroy { Stdout().writeln("res " + n.string()); } }
object Leaf { has up is Slow; Leaf(:up); tag() is int { 1; } }
object Slow {
    has res is Res;
    has tag is int;
    Slow(ok is bool) { res = Res(n: 1); tag = Leaf(up: self).tag(); confirm ok else throw Refused.no; }
    tag() is int { tag; }
    async destroy { Stdout().writeln("slow destroy"); }
}
object User { User(); use(s is Slow) is int { s.tag(); } }
MAIN
"#
    .replace("MAIN", main);
    let dir = std::env::temp_dir().join(format!("tweed-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    let runs = ["0", "1"].iter().map(|interpret| {
        let output = tree::okkama().args(["run", file.to_str().unwrap()])
            .env("SPARROW_CORE_INTERPRET", interpret).output().unwrap();
        (String::from_utf8_lossy(&output.stdout).into_owned(), String::from_utf8_lossy(&output.stderr).into_owned(),
            output.status.success())
    }).collect();
    let _ = std::fs::remove_dir_all(&dir);
    runs
}

/// #1308 (#1307's async case): an object with an async destroy whose constructor fails after `self` escaped never
/// existed either. The constructor's root unwinds synchronously, where an async destroy is refused before its body
/// (and the #1307 prologue) could run; the runtime gives an object whose `$pending` is unbound no destroy at all, so
/// the failure is the constructor's alone and its field closes. Both engines.
#[test]
fn a_failed_constructors_object_with_an_async_destroy_adds_no_cleanup_failure() {
    for (stdout, stderr, success) in async_destroy_runs("failed-async-ctor", "async main() is int { let s = Slow(false); 0; }") {
        assert!(!success);
        assert_eq!(stdout, "res 1\n", "stderr: {stderr}");
        assert!(stderr.contains("Refused.no") && !stderr.contains("Secondary cleanup failure")
            && !stderr.contains("async destroy"), "{stderr}");
    }
}

/// #1308's control: a completed object with an async destroy released by a synchronous scope (a synchronous callee
/// that owns its fresh argument) is still refused: only an object that never existed has no destroy. Both engines.
#[test]
fn a_completed_object_with_an_async_destroy_is_still_refused_in_a_synchronous_scope() {
    for (stdout, stderr, success) in async_destroy_runs("sync-async-destroy", "async main() is int { User().use(Slow(true)) - 1; }") {
        assert!(!success, "{stdout}");
        assert!(!stdout.contains("slow destroy"), "{stdout}");
        assert!(stderr.contains("an object with an async destroy was released in a synchronous scope"), "{stderr}");
    }
}

/// #1315: the program of the `lent_at_failure` tests. `Desk.lend` lends `lamp` to a spawned child that outlives it,
/// so the root keeps the lamp to the end of the program (Bible 20.9). The child (`CHILD`) fails when shutdown cancels
/// it (`at_shutdown`), fails on its own before `main` ends (`early`), or stops quietly (`quiet`); the lamp's destroy
/// fails when `FAILING`; `main` ends with `END`.
const LENT_AT_FAILURE: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
enum Refused is Error = (because(reason is string));
enum Broken is Error = (cleanup);
object Lamp {
    has name is string;
    has failing is bool;
    Lamp(:name, :failing);
    label() is string { name; }
    destroy {
        Stdout().writeln("off: " + name);
        if failing { throw Broken.cleanup; }
    }
}
object Reader {
    Reader();
    async at_shutdown(lamp is Lamp, gate is Event) is int {
        try { await gate.wait(); } catch e is Cancelled {
            Stdout().writeln("fails reading " + lamp.label());
            throw Refused.because("cancelled reading " + lamp.label());
        }
        1;
    }
    async early(lamp is Lamp, gate is Event) is int {
        await gate.wait();
        Stdout().writeln("fails reading " + lamp.label());
        throw Refused.because("read " + lamp.label());
    }
    async quiet(lamp is Lamp, gate is Event) is int { await gate.wait(); lamp.label().length(); }
}
object Desk {
    Desk();
    async lend(gate is Event, failing is bool) is void {
        let lamp = Lamp(name: "lent", failing: failing);
        let child = spawn Reader().CHILD(lamp, gate);
        Stdout().writeln("lend ends");
    }
}
async main() is int {
    let gate = Event();
    await Desk().lend(gate, FAILING);
    if "CHILD" == "early" { gate.set(); }
    await SystemClock().wait(Duration(seconds: rat(1, 200)));
    Stdout().writeln("main ends");
    END
}
"#;

/// Runs `LENT_AT_FAILURE` on the JIT, under collector stress (`SPARROW_CORE_GC_STRESS`) and on the interpreter
/// (`SPARROW_CORE_INTERPRET`), with `SPARROW_TRACE_DESTROY` and `OKKAMA_DEV=runtime`: the exit status, stdout,
/// stderr, the destroy trace and the devtrace summary. The three runs must agree on all but the summary.
fn lent_at_failure(child: &str, failing: bool, end: &str) -> (i32, String, String, Vec<String>, String) {
    let program = LENT_AT_FAILURE.replace("CHILD", child).replace("FAILING", &failing.to_string()).replace("END", end);
    three_engines(&format!("lent-at-failure-{child}-{failing}-{}", end.len()), &program)
}

/// A directory of its own for one call of a helper that runs a program (`three_engines`, `run_with`): `name`, the
/// process and a counter. The tests run as threads of one process, and two tests may run the same program shape under
/// the same `name` (#1362's test runs `tasks.ok`'s fresh forms that #1347's test runs too). With `name` and the process
/// alone they shared one directory, and one call's `remove_dir_all` took the other's destroy trace while its program
/// ran: an empty trace against the other engines' (CI, Linux "Tests (debug)").
fn run_dir(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("tweed-{name}-{}-{call}", std::process::id()))
}

/// `run_dir`: calls under one `name`, from several threads at once, each get a directory of their own; and two
/// `three_engines` of one program under one `name` running at once each read their own destroy trace (PR #1390's CI:
/// with the directory named by `name` and the process alone, one call removed the other's trace while it ran).
#[test]
fn helper_runs_under_one_name_at_once_keep_their_own_directories() {
    let dirs: Vec<PathBuf> = std::thread::scope(|scope| {
        let threads: Vec<_> = (0..8).map(|_| scope.spawn(|| (0..4).map(|_| run_dir("one-name")).collect::<Vec<_>>())).collect();
        threads.into_iter().flat_map(|thread| thread.join().unwrap()).collect()
    });
    let mut distinct = dirs.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(distinct.len(), dirs.len(), "a directory given to two calls: {dirs:?}");
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/channel_cycles/tasks.ok"))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", "\"group_fresh\"").replace("Environment().text(\"TWIN\")", "\"0\"");
    let (first, second) = std::thread::scope(|scope| {
        let first = scope.spawn(|| three_engines("one-name-runs", &program));
        let second = scope.spawn(|| three_engines("one-name-runs", &program));
        (first.join().unwrap(), second.join().unwrap())
    });
    assert_eq!(first.0, 0, "{}", first.2);
    assert_eq!(first.3.len(), 2, "both messages' parts traced: {:?}", first.3);
    assert_eq!((second.0, &second.1, &second.2, &second.3), (first.0, &first.1, &first.2, &first.3));
}

/// Runs `program` on the JIT, under collector stress and on the interpreter, as `lent_at_failure` describes; `name`
/// names its directory.
fn three_engines(name: &str, program: &str) -> (i32, String, String, Vec<String>, String) {
    let mut runs = Vec::new();
    // One directory for the three runs, so that the report's paths agree; its own for this call.
    let dir = run_dir(name);
    for variables in [[("SPARROW_CORE_GC_STRESS", "0"), ("SPARROW_CORE_INTERPRET", "0")],
        [("SPARROW_CORE_GC_STRESS", "1"), ("SPARROW_CORE_INTERPRET", "0")],
        [("SPARROW_CORE_GC_STRESS", "0"), ("SPARROW_CORE_INTERPRET", "1")]]
    {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, program).unwrap();
        let trace = dir.join("destroys.txt");
        // #1396: every memo hit of the program's end is checked by its full walk (on in a debug build only).
        let output = tree::okkama()
            .args(["run", file.to_str().unwrap()])
            .env("SPARROW_TRACE_DESTROY", &trace)
            .env("OKKAMA_DEV", "runtime")
            .env("OKKAMA_DEV_OUT", dir.join("dev"))
            .env("SPARROW_CORE_CHECK_END", "1")
            .envs(variables)
            .output()
            .unwrap();
        let destroyed = std::fs::read_to_string(&trace).unwrap_or_default().lines().map(str::to_string).collect();
        let summary = std::fs::read_to_string(dir.join("dev/summary.txt")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        // The report, without the devtrace's own lines after it (the counters differ between engines).
        let stderr = String::from_utf8_lossy(&output.stderr);
        let report = stderr.split("okkama-dev:").next().unwrap_or_default().to_string();
        runs.push((output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned(), report,
            destroyed, summary));
    }
    let plain = runs.remove(0);
    for (config, run) in ["gc-stress", "interp"].into_iter().zip(&runs) {
        assert_eq!((run.0, &run.1, &run.2, &run.3), (plain.0, &plain.1, &plain.2, &plain.3), "{config}: {}", run.4);
    }
    plain
}

/// The exactly-once census over a destroy trace: every traced identity once, and the lent lamp among them; and the
/// lamp's destroy body actually ran once (its line on stdout), not only its trace line.
fn assert_lamp_destroyed_once(destroyed: &[String], stdout: &str) {
    let mut identities = destroyed.to_vec();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "an identity destroyed twice: {destroyed:?}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Lamp ")).count(), 1, "{destroyed:?}");
    assert_eq!(stdout.lines().filter(|line| *line == "off: lent").count(), 1, "the destroy body ran: {stdout}");
}

/// #1315, Bible 11.4 and 20.9: a program that ends with the failure of a spawned child still closes the root, so the
/// lamp lent to that child is destroyed exactly once, after the child failed and `main` ended. The exit status and
/// the report are the child's failure alone.
#[test]
fn a_value_lent_to_a_spawned_child_is_destroyed_once_when_the_childs_failure_ends_the_program() {
    let (status, stdout, stderr, destroyed, summary) = lent_at_failure("at_shutdown", false, "0;");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\nfails reading lent\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with("Refused: Refused.because(\"cancelled reading lent\")\n"), "{stderr}");
    assert!(!stderr.contains("Secondary cleanup failure"), "{stderr}");
    assert_lamp_destroyed_once(&destroyed, &stdout);
    assert_eq!(devtrace_count(&summary, "root entry at shutdown: Lamp"), 1, "{summary}");
}

/// #1315: the same when the child failed on its own before `main` ended and nobody awaited it (§20.13).
#[test]
fn a_value_lent_to_a_spawned_child_that_failed_early_is_destroyed_once_at_the_end() {
    let (status, stdout, stderr, destroyed, _) = lent_at_failure("early", false, "0;");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nfails reading lent\nmain ends\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with("Refused: Refused.because(\"read lent\")\n"), "{stderr}");
    assert!(!stderr.contains("Secondary cleanup failure"), "{stderr}");
    assert_lamp_destroyed_once(&destroyed, &stdout);
}

/// #1315, Bible 11.14: a destroy that fails while the root closes on that path is a secondary failure, reported
/// after the child's failure, which stays primary and keeps the exit status.
#[test]
fn a_root_destroy_failing_after_a_spawned_childs_failure_is_a_secondary_failure() {
    let (status, stdout, stderr, destroyed, _) = lent_at_failure("at_shutdown", true, "0;");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\nfails reading lent\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with(
        "Refused: Refused.because(\"cancelled reading lent\")\nSecondary cleanup failure:\n  Broken: Broken.cleanup\n"
    ), "{stderr}");
    assert_eq!(stderr.matches("Broken.cleanup").count(), 1, "{stderr}");
    assert_lamp_destroyed_once(&destroyed, &stdout);
}

/// #1315: the same rule when `main` itself fails and the child stops quietly: `main`'s failure is primary, the
/// failing destroy of the root's lamp its secondary (before, the destroy's failure replaced it).
#[test]
fn a_root_destroy_failing_after_mains_failure_is_a_secondary_failure() {
    let (status, stdout, stderr, destroyed, _) =
        lent_at_failure("quiet", true, "throw Refused.because(\"main gives up\");");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with(
        "Refused: Refused.because(\"main gives up\")\nSecondary cleanup failure:\n  Broken: Broken.cleanup\n"
    ), "{stderr}");
    assert_lamp_destroyed_once(&destroyed, &stdout);
}

/// #1315's control: a run that ends normally closes the root as before, the lamp destroyed once after `main ends`.
#[test]
fn a_value_lent_to_a_quiet_spawned_child_is_destroyed_once_at_a_normal_end() {
    let (status, stdout, stderr, destroyed, _) = lent_at_failure("quiet", false, "0;");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "lend ends\nmain ends\noff: lent\n");
    assert_lamp_destroyed_once(&destroyed, &stdout);
}

/// #1315 (Fable's review) and #1318 (owner, 2026-12-04): when `main` and a spawned child both fail, the root still
/// closes, the lent lamp destroyed exactly once; the child's failure is primary, `main`'s follows it as a secondary,
/// then the lamp's failing destroy.
#[test]
fn a_lent_value_is_destroyed_once_when_main_and_a_spawned_child_both_fail() {
    let (status, stdout, stderr, destroyed, _) =
        lent_at_failure("at_shutdown", true, "throw Refused.because(\"main gives up\");");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\nfails reading lent\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"cancelled reading lent\")\n",
        "Secondary cleanup failure:\n  Refused: Refused.because(\"main gives up\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.cleanup\n",
    )), "{stderr}");
    assert_eq!(stderr.matches("Broken.cleanup").count(), 1, "{stderr}");
    assert_eq!(stderr.matches("main gives up").count(), 1, "{stderr}");
    assert_lamp_destroyed_once(&destroyed, &stdout);
}

/// #1317 and #1315: the program of the `let_go_*` tests. `Round` starts a worker in std's internal discarding group
/// and cancels it, so the worker lingers at the root (#1309) until it ends with an `Outcome`; the outcome's destroy
/// fails when `SPOILED`. `PAUSE` waits until it has ended (`ended`, set as it returns; the group lets it go between
/// turns, before `main` runs again), else it ends while shutdown settles the tasks;
/// `CHILD` may start a spawned child that fails when shutdown cancels it; `main` ends with `END`.
const LET_GO: &str = r#"module app v1.0.0;
import "async/event" take Event;
import "async/internal/discarding" take DiscardingFutureGroup;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
import "io/stdout" take Stdout;
enum Refused is Error = (because(reason is string));
enum Broken is Error = (cleanup);
object Outcome {
    has spoiled is bool;
    Outcome(:spoiled);
    destroy {
        Stdout().writeln("outcome destroyed");
        if spoiled { throw Broken.cleanup; }
    }
}
object Worker {
    has stopped is Event;
    has spoiled is bool;
    has ended is Event;
    Worker(:stopped, :spoiled, :ended);
    async run() is Outcome {
        try { await stopped.wait(); } catch e is Cancelled {
            await SystemClock().wait(Duration(seconds: rat(1, 1000)));
        }
        ended.set();
        Outcome(spoiled: spoiled);
    }
}
object Owner {
    has group is DiscardingFutureGroup<Outcome>;
    has stopped is Event;
    Owner() { group = DiscardingFutureGroup(); stopped = Event(); }
    start(spoiled is bool, ended is Event) is void {
        group.start(Worker(stopped: stopped, spoiled: spoiled, ended: ended).run());
    }
    cancel() is void { group.cancel(); }
}
object Round {
    Round();
    async one(spoiled is bool, ended is Event) is int {
        let owner = Owner();
        owner.start(spoiled, ended);
        owner.cancel();
        1;
    }
}
object Child {
    Child();
    async fails(gate is Event) is int {
        try { await gate.wait(); } catch e is Cancelled { throw Refused.because("child"); }
        1;
    }
}
async main() is int {
    let gate = Event();
    let ended = Event();
    CHILD
    await Round().one(SPOILED, ended);
    Stdout().writeln("round ends");
    PAUSE
    Stdout().writeln("main ends");
    END
}
"#;

/// `LET_GO` with its outcome `spoiled`, the worker ending `early` (before `main` ends) or at shutdown, a failing
/// spawned `child`, and `main`'s `end`, on the three engines.
fn let_go(spoiled: bool, early: bool, child: bool, end: &str) -> (i32, String, String, Vec<String>, String) {
    let pause = if early { "await ended.wait();" } else { "" };
    let spawn = if child { "let child = spawn Child().fails(gate);" } else { "" };
    let program = LET_GO.replace("SPOILED", &spoiled.to_string()).replace("PAUSE", pause).replace("CHILD", spawn)
        .replace("END", end);
    three_engines(&format!("let-go-{spoiled}-{early}-{child}-{}", end.len()), &program)
}

/// The outcome's destroy ran exactly once: one trace line, and its body's line on stdout once.
fn assert_outcome_destroyed_once(destroyed: &[String], stdout: &str) {
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Outcome ")).count(), 1, "{destroyed:?}");
    assert_eq!(stdout.lines().filter(|line| *line == "outcome destroyed").count(), 1, "the destroy body ran: {stdout}");
}

/// #1317: a lingering member whose outcome's destroy fails when it ends before `main` does fails the run, on every
/// engine and under collector stress (which used to drop the finished frame from the spawned tasks first: exit 0).
#[test]
fn a_let_go_members_failing_destroy_before_shutdown_fails_the_run() {
    let (status, stdout, stderr, destroyed, _) = let_go(true, true, false, "0;");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "round ends\noutcome destroyed\nmain ends\n", "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.cleanup\n") && !stderr.contains("Secondary"), "{stderr}");
    assert_outcome_destroyed_once(&destroyed, &stdout);
}

/// #1317: the same when the member ends while shutdown settles the tasks (it used to be lost: exit 0).
#[test]
fn a_let_go_members_failing_destroy_at_shutdown_fails_the_run() {
    let (status, stdout, stderr, destroyed, summary) = let_go(true, false, false, "0;");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "round ends\nmain ends\noutcome destroyed\n", "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.cleanup\n"), "{stderr}");
    assert_outcome_destroyed_once(&destroyed, &stdout);
    assert_eq!(devtrace_count(&summary, "discarding group: a result's destroy failed"), 1, "{summary}");
}

/// #1317: on a failing exit the let-go failure is a secondary of `main`'s failure, at shutdown and before it.
#[test]
fn a_let_go_members_failing_destroy_is_a_secondary_of_mains_failure() {
    for early in [false, true] {
        let (status, stdout, stderr, destroyed, _) = let_go(true, early, false, "throw Refused.because(\"main\");");
        assert_eq!(status, 1, "{stderr}");
        assert!(stderr.starts_with(
            "Refused: Refused.because(\"main\")\nSecondary cleanup failure:\n  Broken: Broken.cleanup\n"
        ), "early {early}: {stderr}");
        assert_outcome_destroyed_once(&destroyed, &stdout);
    }
}

/// #1317: and a secondary of a spawned child's unobserved failure (§20.13).
#[test]
fn a_let_go_members_failing_destroy_is_a_secondary_of_a_spawned_childs_failure() {
    for early in [false, true] {
        let (status, stdout, stderr, destroyed, _) = let_go(true, early, true, "0;");
        assert_eq!(status, 1, "{stderr}");
        assert!(stderr.starts_with(
            "Refused: Refused.because(\"child\")\nSecondary cleanup failure:\n  Broken: Broken.cleanup\n"
        ), "early {early}: {stderr}");
        assert_outcome_destroyed_once(&destroyed, &stdout);
    }
}

/// #1315 (Fable's review): on a failing exit shutdown's drain still lets a lingering member go before the root
/// closes, as on a normal exit: it is let go (not closed by the root), its outcome destroyed once.
#[test]
fn a_lingering_member_ending_at_shutdown_is_let_go_on_a_failing_exit_too() {
    for (child, end) in [(false, "throw Refused.because(\"main\");"), (true, "0;")] {
        let (status, stdout, stderr, destroyed, summary) = let_go(false, false, child, end);
        assert_eq!(status, 1, "{stdout}");
        assert_eq!(stdout, "round ends\nmain ends\noutcome destroyed\n", "{stderr}");
        assert!(stderr.starts_with("Refused: Refused.because(") && !stderr.contains("Secondary"), "{stderr}");
        assert_outcome_destroyed_once(&destroyed, &stdout);
        assert_eq!(devtrace_count(&summary, "discarding group: member let go after its close: Worker.run"), 1,
            "child {child}: {summary}");
        assert_eq!(devtrace_count(&summary, "root entry at shutdown: Worker.run"), 0, "child {child}: {summary}");
    }
}

/// #1319: `SPARROW_TRACE_DESTROY` marks an async destroy a synchronous scope refuses (its body never runs) as
/// `destroy refused:`, so a census does not count it as destroyed; the synchronous destroy of its field is a plain
/// line. Both engines.
#[test]
fn the_destroy_trace_marks_a_refused_async_destroy_apart() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
object Res { has n is int; Res(:n); destroy { Stdout().writeln("res " + n.string()); } }
object Slow {
    has res is Res;
    Slow() { res = Res(n: 1); }
    async destroy { Stdout().writeln("slow destroy"); }
}
object User { User(); use(s is Slow) is int { 1; } }
async main() is int { User().use(Slow()) - 1; }
"#;
    let dir = std::env::temp_dir().join(format!("tweed-refused-trace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    for interpret in ["0", "1"] {
        let trace = dir.join(format!("destroys-{interpret}.txt"));
        let output = tree::okkama().args(["run", file.to_str().unwrap()])
            .env("SPARROW_TRACE_DESTROY", &trace).env("SPARROW_CORE_INTERPRET", interpret).output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
        // The refused destroy's body never ran; the field's ran once.
        assert!(!output.status.success() && !stdout.contains("slow destroy"), "{stdout}");
        assert_eq!(stdout.lines().filter(|line| *line == "res 1").count(), 1, "{stdout}");
        assert!(stderr.contains("an object with an async destroy was released in a synchronous scope"), "{stderr}");
        let lines: Vec<String> = std::fs::read_to_string(&trace).unwrap().lines().map(str::to_string).collect();
        assert_eq!(lines.iter().filter(|line| line.starts_with("destroy refused: Slow ")).count(), 1, "{lines:?}");
        assert!(!lines.iter().any(|line| line.starts_with("Slow ")), "{lines:?}");
        assert_eq!(lines.iter().filter(|line| line.starts_with("Res ")).count(), 1, "{lines:?}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// #1317 (Fable's review): the live group's path. `Owner` keeps its discarding group to the end of `main`; its member
/// ends with an `Outcome` whose destroy fails as the group lets it go. `main` then `WAIT`s.
const LIVE_LET_GO: &str = r#"module app v1.0.0;
import "async/event" take Event;
import "async/internal/discarding" take DiscardingFutureGroup;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
import "io/stdout" take Stdout;
enum Broken is Error = (cleanup);
object Outcome { Outcome(); destroy { Stdout().writeln("outcome destroyed"); throw Broken.cleanup; } }
object Worker {
    has ended is Event;
    Worker(:ended);
    async run() is Outcome { await SystemClock().wait(Duration(seconds: rat(1, 1000))); ended.set(); Outcome(); }
}
object Owner {
    has group is DiscardingFutureGroup<Outcome>;
    Owner() { group = DiscardingFutureGroup(); }
    start(ended is Event) is void { group.start(Worker(ended: ended).run()); }
    async settle() is void { await group.wait(); }
}
async main() is int {
    let owner = Owner();
    let ended = Event();
    owner.start(ended);
    await ended.wait();
    WAIT
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1317: a live group's member whose outcome's destroy fails as the group lets it go, nobody calling `wait()`:
/// the run fails with it on every engine and under collector stress (which used to drop the finished frame first).
#[test]
fn a_live_groups_let_go_member_with_a_failing_destroy_fails_the_run() {
    let (status, stdout, stderr, _, _) = three_engines("live-let-go-none", &LIVE_LET_GO.replace("WAIT", ""));
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "outcome destroyed\nmain ends\n", "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.cleanup\n") && !stderr.contains("Secondary"), "{stderr}");
}

/// #1317: `wait()` reports that failure in the member's place; handled there, it is not the run's (exit 0), and
/// unhandled it is reported once.
#[test]
fn a_live_groups_let_go_failure_that_wait_reports_is_not_reported_again() {
    let caught = "try { await owner.settle(); } catch e is Broken { Stdout().writeln(\"caught by wait\"); }";
    let (status, stdout, stderr, _, _) = three_engines("live-let-go-caught", &LIVE_LET_GO.replace("WAIT", caught));
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "outcome destroyed\ncaught by wait\nmain ends\n", "{stderr}");
    let (status, stdout, stderr, _, _) =
        three_engines("live-let-go-thrown", &LIVE_LET_GO.replace("WAIT", "await owner.settle();"));
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "outcome destroyed\n", "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.cleanup\n") && !stderr.contains("Secondary"), "{stderr}");
}

/// #1317 (Fable's review): a lingering member's Future lent to a spawned `Reader`, which awaits it after the root let
/// it go and its outcome's destroy failed; the reader `READS` it.
const LENT_LET_GO: &str = r#"module app v1.0.0;
import "async/event" take Event;
import "async/internal/discarding" take DiscardingFutureGroup;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
import "io/stdout" take Stdout;
enum Broken is Error = (cleanup);
object Outcome { Outcome(); destroy { Stdout().writeln("outcome destroyed"); throw Broken.cleanup; } }
object Worker {
    has stopped is Event;
    has ended is Event;
    Worker(:stopped, :ended);
    async run() is Outcome {
        try { await stopped.wait(); } catch e is Cancelled {
            await SystemClock().wait(Duration(seconds: rat(1, 1000)));
        }
        ended.set();
        Outcome();
    }
}
object Reader {
    Reader();
    async reads(work is Future<Outcome>, gate is Event) is int {
        await gate.wait();
        READS
        1;
    }
}
object Owner {
    has group is DiscardingFutureGroup<Outcome>;
    has stopped is Event;
    Owner() { group = DiscardingFutureGroup(); stopped = Event(); }
    add(work is Future<Outcome>) is void { group.start(work); }
    cancel() is void { group.cancel(); }
    stop() is Event { stopped; }
}
object Round {
    Round();
    async one(gate is Event, ended is Event) is int {
        let owner = Owner();
        let work = Worker(stopped: owner.stop(), ended: ended).run();
        owner.add(work);
        owner.cancel();
        let reader = spawn Reader().reads(work, gate);
        1;
    }
}
async main() is int {
    let gate = Event();
    let ended = Event();
    await Round().one(gate, ended);
    await ended.wait();
    gate.set();
    await SystemClock().wait(Duration(seconds: rat(1, 50)));
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1317 (Fable's review): a let-go failure delivered to an awaiter that handles it is that awaiter's, as an
/// awaited spawned task's failure is: the run ends normally.
#[test]
fn a_let_go_failure_an_awaiter_handles_is_not_the_runs() {
    let reads = "try { await work; } catch e is Broken { Stdout().writeln(\"caught\"); }";
    let (status, stdout, stderr, _, _) = three_engines("lent-let-go-caught", &LENT_LET_GO.replace("READS", reads));
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "outcome destroyed\ncaught\nmain ends\n", "{stderr}");
}

/// #1317 (Fable's review): rethrown by the awaiter, it fails the run once, through the awaiter's failure: never as a
/// secondary of itself.
#[test]
fn a_let_go_failure_an_awaiter_rethrows_is_reported_once() {
    let (status, stdout, stderr, _, _) =
        three_engines("lent-let-go-thrown", &LENT_LET_GO.replace("READS", "await work;"));
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "outcome destroyed\nmain ends\n", "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.cleanup\n") && !stderr.contains("Secondary"), "{stderr}");
}

/// #1318: the program of the `ending_*` tests. `main` holds a `Guard` whose destroy fails when `GUARD`, and lends a
/// lamp whose destroy fails when `LAMP` to a spawned child that fails when shutdown cancels it when `CHILD`; `main`
/// fails when `MAIN`.
const ENDING: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
enum Refused is Error = (because(reason is string));
enum Broken is Error = (guard, lamp);
object Lamp {
    has failing is bool;
    Lamp(:failing);
    destroy { Stdout().writeln("lamp off"); if failing { throw Broken.lamp; } }
}
object Guard {
    has failing is bool;
    Guard(:failing);
    destroy { Stdout().writeln("guard off"); if failing { throw Broken.guard; } }
}
object Reader {
    Reader();
    async reads(lamp is Lamp, gate is Event, fails is bool) is int {
        try { await gate.wait(); } catch e is Cancelled { if fails { throw Refused.because("child"); } }
        1;
    }
}
object Desk {
    Desk();
    async lend(gate is Event, fails is bool, failing is bool) is void {
        let lamp = Lamp(failing: failing);
        let child = spawn Reader().reads(lamp, gate, fails);
    }
}
async main() is int {
    let gate = Event();
    let guard = Guard(failing: GUARD);
    await Desk().lend(gate, CHILD, LAMP);
    Stdout().writeln("main ends");
    if MAIN { throw Refused.because("main"); }
    0;
}
"#;

/// `ENDING` with a failing `child`, `main`, guard and lamp, on the three engines: the status, stdout and stderr.
fn ending(child: bool, main: bool, guard: bool, lamp: bool) -> (i32, String, String) {
    let program = ENDING.replace("CHILD", &child.to_string()).replace("MAIN", &main.to_string())
        .replace("GUARD", &guard.to_string()).replace("LAMP", &lamp.to_string());
    let name = format!("ending-{child}-{main}-{guard}-{lamp}");
    let (status, stdout, stderr, destroyed, _) = three_engines(&name, &program);
    assert_eq!(stdout, "main ends\nguard off\nlamp off\n", "{stderr}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Lamp ") || line.starts_with("Guard ")).count(), 2,
        "{destroyed:?}");
    (status, stdout, stderr)
}

/// Each of `parts` appears exactly once among the report's failures (its head, before the primary's source excerpt).
fn assert_once(stderr: &str, parts: &[&str]) {
    let head = stderr.split("\n  --> ").next().unwrap_or_default();
    for part in parts {
        assert_eq!(head.matches(part).count(), 1, "{part}: {stderr}");
    }
}

/// #1318 (owner, 2026-12-04): when a task's failure ends the run and `main` failed too, the task's failure stays
/// first; `main`'s failure and its scope's failing destroy follow as secondaries, then the root's, each once. The exit
/// status is unchanged.
#[test]
fn ending_with_a_tasks_failure_keeps_mains_failure_and_its_cleanup_as_secondaries() {
    let (status, _, stderr) = ending(true, true, true, true);
    assert_eq!(status, 1, "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"child\")\n",
        "Secondary cleanup failure:\n  Refused: Refused.because(\"main\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.guard\n",
        "Secondary cleanup failure:\n  Broken: Broken.lamp\n",
    )), "{stderr}");
    assert_once(&stderr, &["\"child\"", "\"main\"", "Broken.guard", "Broken.lamp"]);
    // A succeeding `main` whose scope's destroy fails has failed as well: that failure follows the task's.
    let (status, _, stderr) = ending(true, false, true, false);
    assert_eq!(status, 1, "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"child\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.guard\n",
    )), "{stderr}");
    assert_once(&stderr, &["\"child\"", "Broken.guard"]);
}

/// #1318: `main` failing alone is reported as before: its failure, its scope's failing destroy, then the root's.
#[test]
fn ending_with_mains_failure_alone_is_unchanged() {
    let (status, _, stderr) = ending(false, true, true, true);
    assert_eq!(status, 1, "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"main\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.guard\n",
        "Secondary cleanup failure:\n  Broken: Broken.lamp\n",
        "  --> ",
    )), "{stderr}");
    assert_once(&stderr, &["\"main\"", "Broken.guard", "Broken.lamp"]);
}

/// #1318: a task failing alone is reported as before: its failure, then the root's failing destroy.
#[test]
fn ending_with_a_tasks_failure_alone_is_unchanged() {
    let (status, _, stderr) = ending(true, false, false, true);
    assert_eq!(status, 1, "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"child\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.lamp\n",
        "  --> ",
    )), "{stderr}");
    assert_once(&stderr, &["\"child\"", "Broken.lamp"]);
}

/// #1318 with #1317: a task's failure, `main`'s and a let-go member's failing destroy, before or at shutdown: the
/// task's first, then `main`'s, then the let-go failure, each once.
#[test]
fn ending_with_a_tasks_and_mains_failure_and_a_let_go_failure_reports_each_once() {
    for early in [false, true] {
        let (status, stdout, stderr, destroyed, _) = let_go(true, early, true, "throw Refused.because(\"main\");");
        assert_eq!(status, 1, "{stderr}");
        assert!(stderr.starts_with(concat!(
            "Refused: Refused.because(\"child\")\n",
            "Secondary cleanup failure:\n  Refused: Refused.because(\"main\")\n",
            "Secondary cleanup failure:\n  Broken: Broken.cleanup\n",
            "  --> ",
        )), "early {early}: {stderr}");
        assert_once(&stderr, &["\"child\"", "\"main\"", "Broken.cleanup"]);
        assert_outcome_destroyed_once(&destroyed, &stdout);
    }
}

/// #1320 (owner, 2026-12-04): the program of the `delivery_*` tests. A spawned `Job` fails when it is cancelled; a
/// spawned `Waiter` awaits it with `WAITS`; `main` then runs `MAIN` and ends with `END`.
const DELIVERY: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
enum Refused is Error = (because(reason is string));
object Job {
    Job();
    async fails(gate is Event) is int {
        try { await gate.wait(); } catch e is Cancelled {
            Stdout().writeln("job fails");
            throw Refused.because("job");
        }
        1;
    }
}
object Waiter {
    Waiter();
    async waits(job is Future<int>) is int {
        WAITS
        1;
    }
}
async main() is int {
    let gate = Event();
    let job = spawn Job().fails(gate);
    let waiter = spawn Waiter().waits(job);
    MAIN
    Stdout().writeln("main ends");
    END
}
"#;

fn delivery(name: &str, waits: &str, main: &str, end: &str) -> (i32, String, String) {
    let program = DELIVERY.replace("WAITS", waits).replace("MAIN", main).replace("END", end);
    let (status, stdout, stderr, _, _) = three_engines(&format!("delivery-{name}"), &program);
    (status, stdout, stderr)
}

/// The cancellation of the only waiter, caught: the job's failure reaches no one.
const CANCEL_THE_WAITER: &str =
    "waiter.cancel(); try { await waiter; } catch e is Cancelled { Stdout().writeln(\"waiter cancelled\"); }";

/// #1320: every waiter of a task is cancelled before its failure is delivered (the job fails while it unwinds the
/// cancellation its sole awaiter passed on): the failure reached no one, so the run reports it (exit 1). It used to
/// count as observed when the waiter started waiting (exit 0).
#[test]
fn delivery_a_failure_whose_waiters_were_all_cancelled_is_reported() {
    let (status, stdout, stderr) = delivery("cancelled", "await job;", CANCEL_THE_WAITER, "0;");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "job fails\nwaiter cancelled\nmain ends\n", "{stderr}");
    assert!(stderr.starts_with("Refused: Refused.because(\"job\")\n") && !stderr.contains("Secondary"), "{stderr}");
}

/// #1320: delivered and caught, the failure is the waiter's: no report, exit 0.
#[test]
fn delivery_a_failure_delivered_and_caught_is_not_reported() {
    let waits = "try { await job; } catch e is Refused { Stdout().writeln(\"caught\"); }";
    let (status, stdout, stderr) = delivery("caught", waits, "gate.set(); job.cancel(); await waiter;", "0;");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "job fails\ncaught\nmain ends\n", "{stderr}");
    assert!(!stderr.contains("Refused"), "{stderr}");
}

/// #1320: delivered and rethrown by a waiter nobody awaits, the failure is reported exactly once (the waiter's).
#[test]
fn delivery_a_failure_delivered_and_rethrown_is_reported_once() {
    let (status, stdout, stderr) = delivery("rethrown", "await job;", "job.cancel(); gate.set();", "0;");
    assert_eq!(status, 1, "{stdout}");
    assert!(stderr.starts_with("Refused: Refused.because(\"job\")\n") && !stderr.contains("Secondary"), "{stderr}");
    let head = stderr.split("\n  --> ").next().unwrap_or_default();
    assert_eq!(head.matches("Refused.because").count(), 1, "{stderr}");
}

/// #1320 with #1318: `main` fails too: the undelivered task failure is primary, `main`'s its secondary, each once.
#[test]
fn delivery_an_undelivered_failure_and_mains_follow_1318s_order() {
    let (status, _, stderr) =
        delivery("main-fails", "await job;", CANCEL_THE_WAITER, "throw Refused.because(\"main\");");
    assert_eq!(status, 1, "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"job\")\n",
        "Secondary cleanup failure:\n  Refused: Refused.because(\"main\")\n",
        "  --> ",
    )), "{stderr}");
}

/// #1320: the program of the group `delivery_*` tests. `Owner`'s group (`GROUP`, a `FutureGroup` or std's internal
/// discarding group) holds a `Member` that, cancelled, ends with `ENDS`; a spawned `Settler` awaits the group's
/// `wait()` and is cancelled; `main` then runs `MAIN`.
const GROUP_DELIVERY: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
import "async/scope" take FutureGroup;
import "async/internal/discarding" take DiscardingFutureGroup;
enum Refused is Error = (because(reason is string));
enum Broken is Error = (cleanup);
object Outcome { Outcome(); destroy { Stdout().writeln("outcome destroyed"); throw Broken.cleanup; } }
object Member {
    Member();
    async runs(gate is Event) is Outcome {
        try { await gate.wait(); } catch e is Cancelled { ENDS }
        Outcome();
    }
}
object Owner {
    has group is GROUP<Outcome>;
    Owner() { group = GROUP(); }
    start(gate is Event) is void { group.start(Member().runs(gate)); }
    async settle() is void { await group.wait(); }
}
object Settler { Settler(); async settle(owner is Owner) is void { await owner.settle(); } }
async main() is int {
    let gate = Event();
    let owner = Owner();
    owner.start(gate);
    let settling = spawn Settler().settle(owner);
    settling.cancel();
    MAIN
    Stdout().writeln("main ends");
    0;
}
"#;

fn group_delivery(name: &str, group: &str, ends: &str, main: &str) -> (i32, String, String) {
    let program = GROUP_DELIVERY.replace("GROUP", group).replace("ENDS", ends).replace("MAIN", main);
    let (status, stdout, stderr, _, _) = three_engines(&format!("group-delivery-{name}"), &program);
    (status, stdout, stderr)
}

/// #1320: a group's `wait()` is cancelled (its waiter is never awaited), then a member fails while it unwinds that
/// cancellation: the wait carries the failure as a secondary of its cancellation to a waiter no one awaits, so the
/// run reports it (it used to count as observed when `wait()` sealed the group: exit 0).
#[test]
fn delivery_a_member_failing_after_its_groups_wait_was_cancelled_is_reported() {
    let fails = "Stdout().writeln(\"member fails\"); throw Refused.because(\"member\");";
    let (status, stdout, stderr) = group_delivery("member", "FutureGroup", fails, "");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "main ends\nmember fails\n", "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Cancelled: Operation was cancelled\n",
        "Secondary cleanup failure:\n  Refused: Refused.because(\"member\")\n",
    )), "{stderr}");
    // Delivered to `main` as a secondary of the cancellation it catches, the failure is handled (Bible 11.14).
    let caught = "try { await settling; } catch e is Cancelled { Stdout().writeln(\"wait cancelled\"); }";
    let (status, stdout, stderr) = group_delivery("member-caught", "FutureGroup", fails, caught);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "member fails\nwait cancelled\nmain ends\n", "{stderr}");
}

/// #1320 with #1317: a member of std's internal discarding group, let go with a failing destroy of its outcome after
/// the group's `wait()` was cancelled: reported once, the outcome destroyed once (its body ran).
#[test]
fn delivery_a_let_go_failure_after_a_cancelled_wait_is_reported() {
    let (status, stdout, stderr) = group_delivery("let-go", "DiscardingFutureGroup", "", "");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout.lines().filter(|line| *line == "outcome destroyed").count(), 1, "{stdout}");
    let head = stderr.split("\n  --> ").next().unwrap_or_default();
    assert_eq!(head.matches("Broken: Broken.cleanup").count(), 1, "{stderr}");
}

/// #1320: a collector that passes over a failure by design has it delivered: a race's loser that failed after the
/// winner settled, and `FirstSuccessful`'s failures before its success, are not reported (exit 0, as before).
#[test]
fn delivery_failures_a_collector_passes_over_are_not_reported() {
    let program = r#"module app v1.0.0;
import "async/collect" take Raced, FirstSuccessful;
import "io/stdout" take Stdout;
enum Broken is Error = (broken);
object Source {
    Source();
    async value(v is int) is int { v; }
    async broken() is int { throw Broken.broken; }
}
async main() is int {
    let race is @Future<int> = [Source().value(2), Source().broken()];
    Stdout().writeln("winner " + (await Raced(origins: race).winner()).string());
    let mixed is @Future<int> = [Source().broken(), Source().value(3)];
    Stdout().writeln("first success " + (await FirstSuccessful(origins: mixed).outcome()).string());
    0;
}
"#;
    let (status, stdout, stderr, _, _) = three_engines("delivery-collectors", program);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "winner 2\nfirst success 3\n", "{stderr}");
}

/// #1320 (Fable's review): the program of the wrapper `delivery_*` tests. `Source.broken()` fails at once; `bounded`
/// makes a `Within` around it; `main` runs `MAIN`.
const WRAPPED: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/collect" take AllFutures, Raced, FirstSuccessful;
import "async/scope" take FutureGroup;
import "async/timeout" take Within;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
enum Refused is Error = (because(reason is string));
object Source {
    Source();
    async value(v is int) is int { v; }
    async broken() is int { throw Refused.because("origin"); }
}
object Wrap {
    Wrap();
    bounded() is Within<int> {
        Within(origin: Source().broken(), limit: Duration(seconds: rat(10, 1)), clock: SystemClock());
    }
}
async main() is int {
    MAIN
    Stdout().writeln("main ends");
    0;
}
"#;

fn wrapped(name: &str, main: &str) -> (i32, String, String) {
    let (status, stdout, stderr, _, _) = three_engines(&format!("wrapped-{name}"), &WRAPPED.replace("MAIN", main));
    (status, stdout, stderr)
}

/// #1320 (Fable's review): a spawned wrapper (`Within`, `AllFutures`, a wrapper started in a group) whose origin's
/// failure `main` awaits and catches: delivered through the wrapper to the origin too, so not reported (exit 0).
#[test]
fn delivery_a_spawned_wrappers_caught_failure_is_not_reported() {
    let cases = [
        ("within", "let w = spawn Wrap().bounded().outcome();
            try { await w; } catch e is Refused { Stdout().writeln(\"caught\"); }"),
        ("all", "let origins is @Future<int> = [Source().value(1), Source().broken()];
            let w = spawn AllFutures(origins: origins).results();
            try { await w; } catch e is Refused { Stdout().writeln(\"caught\"); }"),
        ("group", "let group is FutureGroup<int> = FutureGroup();
            group.start(Wrap().bounded().outcome());
            try { await group.wait(); } catch e is Refused { Stdout().writeln(\"caught\"); }"),
    ];
    for (name, main) in cases {
        let (status, stdout, stderr) = wrapped(name, main);
        assert_eq!(status, 0, "{name}: {stderr}");
        assert_eq!(stdout, "caught\nmain ends\n", "{name}: {stderr}");
    }
}

/// #1320 (Fable's review): a collector passing over a nested wrapper's failure delivers the origin's too: a race
/// lost by a `Within` and `FirstSuccessful` past one are not reported (exit 0).
#[test]
fn delivery_a_collector_passing_over_a_nested_wrapper_delivers_its_origin() {
    let cases = [
        ("race", "let race is @Future<int> = [Source().value(2), Wrap().bounded().outcome()];
            Stdout().writeln(\"winner \" + (await Raced(origins: race).winner()).string());"),
        ("first", "let mixed is @Future<int> = [Wrap().bounded().outcome(), Source().value(3)];
            Stdout().writeln(\"winner \" + (await FirstSuccessful(origins: mixed).outcome()).string());"),
    ];
    for (name, main) in cases {
        let (status, stdout, stderr) = wrapped(name, main);
        assert_eq!(status, 0, "{name}: {stderr}");
        assert!(stdout.starts_with("winner ") && stdout.ends_with("main ends\n"), "{name}: {stdout}");
    }
}

/// #1335 (Fable's review): a `Within` whose limit has passed at once (a zero limit) asks its origin to stop and waits
/// for its slow cleanup; `main` returns meanwhile, so the end of the run cancels the wrapper. Its outcome is that
/// cancellation alone, a quiet one: nothing is reported (exit 0). Before, its own `TimedOut` went with it as a
/// "Secondary cleanup failure" and the run failed (exit 1).
#[test]
fn a_timed_out_wrapper_cancelled_at_the_end_of_the_run_is_not_reported() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
import "async/timeout" take Within;
import "time/clock" take SystemClock;
import "time/duration" take Duration;
object Origin {
    has gate is Event;
    Origin(:gate);
    async slow() is int {
        defer await SystemClock().wait(Duration(seconds: rat(50, 1000)));
        await gate.wait();
        7;
    }
}
async main() is int {
    let bounded is Within<int> = Within(origin: Origin(gate: Event()).slow(), limit: Duration(seconds: 0.rat()),
        clock: SystemClock());
    let outcome is async () is int = bounded.outcome;
    let task = spawn outcome();
    Stdout().writeln("main ends, done " + task.done().string());
    0;
}
"#;
    let (status, stdout, stderr, _, _) = three_engines("timed-out-wrapper-at-the-end", program);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "main ends, done false\n", "{stderr}");
    assert!(!stderr.contains("TimedOut") && !stderr.contains("Cancelled"), "{stderr}");
}

/// #1320 (coordinator and Fable): two spawned relays rethrow the same record (both awaited one Future that is not
/// spawned). Delivered through the first, the record is delivered: the second is not reported (exit 0). Before #1320
/// the second relay was reported (exit 1).
#[test]
fn delivery_a_record_delivered_through_one_task_is_delivered_for_every_task_that_carries_it() {
    let program = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/event" take Event;
enum Refused is Error = (because(reason is string));
object Source { Source(); async broken(gate is Event) is int { await gate.wait(); throw Refused.because("shared"); } }
object Relay { Relay(); async relays(origin is Future<int>) is int { await origin; } }
async main() is int {
    let gate = Event();
    let origin = Source().broken(gate);
    let first = spawn Relay().relays(origin);
    let second = spawn Relay().relays(origin);
    gate.set();
    try { await first; } catch e is Refused { Stdout().writeln("caught"); }
    Stdout().writeln("main ends");
    0;
}
"#;
    let (status, stdout, stderr, _, _) = three_engines("delivery-shared-record", program);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "caught\nmain ends\n", "{stderr}");
}

// ---- #1311, #1312, #1345 (option B′, Fable's design G1–G4 and rule C) -----------------------------------------------
//
// Every expectation is the output of the shape's twin on v0.7.4 (ff74aa0aa), not of the fixed runtime: for a group,
// the object bound where it is used and starting its own action itself (`let op = Op(..); op.launch(..)`); for a
// pinned result, the same result bound to a name; for a channel, an unread message without a capability of its own
// channel. On v0.7.4 the cyclic shapes ran no destroy at all, and the dropped pinned result destroyed its parts first.

/// An object owning a group, the factories that return it while a child of that group borrows it, and the shapes.
const GROUP_CYCLES: &str = r#"module app v1.0.0;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;
enum Oops is Error = (no);
object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}
object Op {
    has mark is Res;
    has group is FutureGroup<int>;
    Op(name is string) { mark = Res(name); group = FutureGroup(); }
    group() is FutureGroup<int> { group; }
    label() is string { mark.label(); }
    async work() is int { 1; }
    async pump(gate is Event) is int { await gate.wait(); Stdout().writeln("pump reads " + mark.label()); 2; }
    async late(gate is Event) is int { await gate.wait(); throw Oops.no; 3; }
    async bad() is int { throw Oops.no; 1; }
    destroy { Stdout().writeln("destroy of Op " + mark.label()); }
}
object Helper {
    has op is Op;
    Helper(op is Op) { self.op = op; }
    async work() is int { 3; }
}
object Outside {
    Outside();
    async run(op is Op) is int { 4; }
}
object Pair {
    has a is Op;
    has b is Op;
    Pair(a is Op, b is Op) { self.a = a; self.b = b; }
}
object Outer {
    has inner is Op;
    has group is FutureGroup<int>;
    Outer(name is string) { inner = Op(name + " inner"); group = FutureGroup(); }
    group() is FutureGroup<int> { group; }
    inner() is Op { inner; }
    async run(gate is Event) is int { inner.group().start(inner.pump(gate)); await gate.wait(); 4; }
    destroy { Stdout().writeln("destroy of Outer"); }
}
object Lamp {
    has bulb is Res;
    has shade is Res;
    Lamp(name is string) { bulb = Res(name + " bulb"); shade = Res(name + " shade"); }
    label() is string { bulb.label() + ", " + shade.label(); }
    destroy { Stdout().writeln("off: " + bulb.label()); }
}
object Shop {
    Shop();
    async lamp(name is string) is Lamp { let lamp = Lamp(name); lamp; }
}
object Lit {
    has lamp is Lamp;
    has group is FutureGroup<int>;
    Lit(lamp is Lamp) { self.lamp = lamp; group = FutureGroup(); }
    group() is FutureGroup<int> { group; }
    async glow(gate is Event) is int { await gate.wait(); Stdout().writeln("glows " + lamp.label()); 5; }
    destroy { Stdout().writeln("destroy of Lit"); }
}
object Sided {
    has mark is Res;
    has side is FutureGroup<Res>;
    has group is FutureGroup<int>;
    Sided(name is string) { mark = Res(name); side = FutureGroup(); group = FutureGroup(); }
    side() is FutureGroup<Res> { side; }
    group() is FutureGroup<int> { group; }
    async res(name is string) is Res { Res(name); }
    async work() is int { 1; }
    destroy { Stdout().writeln("destroy of Sided " + mark.label()); }
}
object Factory {
    Factory();
    async sided() is Sided {
        let sided = Sided("sided");
        let r = sided.res("side");
        sided.side().start(r);
        await r;
        let p = sided.work();
        sided.group().start(p);
        await p;
        sided;
    }
    async lit(gate is Event) is Lit {
        let lamp = await Shop().lamp("lit");
        let lit = Lit(lamp);
        lit.group().start(lit.glow(gate));
        lit;
    }
    async own_done() is Op {
        let op = Op("own_done");
        let pending = op.work();
        op.group().start(pending);
        let value = await pending;
        op;
    }
    async own_waited() is Op { let op = Op("own_waited"); op.group().start(op.work()); await op.group().wait(); op; }
    async argument() is Op { let op = Op("argument"); op.group().start(Outside().run(op)); op; }
    async helper_bound() is Op { let op = Op("helper_bound"); let helper = Helper(op); op.group().start(helper.work()); op; }
    make() is Op { let op = Op("sync_factory"); op.group().start(op.work()); op; }
    async mutual() is Pair {
        let a = Op("mutual a");
        let b = Op("mutual b");
        a.group().start(b.work());
        b.group().start(a.work());
        Pair(a, b);
    }
    async running(gate is Event) is Op { let op = Op("running"); op.group().start(op.pump(gate)); op; }
    async cancelled(gate is Event) is Op { let op = Op("cancelled"); op.group().start(op.pump(gate)); op.group().cancel(); op; }
    async twice(gate is Event) is Op { let op = await self.running(gate); op; }
    async group_only(gate is Event) is FutureGroup<int> { let op = await self.running(gate); op.group(); }
    async failing(gate is Event) is Op { let op = Op("failing"); op.group().start(op.late(gate)); op; }
    async fail_cyclic() is Op { let op = Op("fail_cyclic"); op.group().start(op.bad()); op; }
    async nested(gate is Event) is Outer { let outer = Outer("nested"); outer.group().start(outer.run(gate)); outer; }
}
async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    {
        if shape == "own_done" { let op = await Factory().own_done(); }
        if shape == "own_waited" { let op = await Factory().own_waited(); }
        if shape == "argument" { let op = await Factory().argument(); }
        if shape == "helper_bound" { let op = await Factory().helper_bound(); }
        if shape == "sync_factory" { let op = Factory().make(); }
        if shape == "sync_factory_waited" { let op = Factory().make(); await op.group().wait(); }
        if shape == "mutual" { let pair = await Factory().mutual(); }
        if shape == "running_dropped" { let op = await Factory().running(gate); }
        if shape == "running_waited" { let op = await Factory().running(gate); gate.set(); await op.group().wait(); }
        if shape == "running_discarded" { await Factory().running(gate); }
        if shape == "cancelled" { let op = await Factory().cancelled(gate); }
        if shape == "cancelled_waited" {
            let op = await Factory().cancelled(gate);
            let outcome = try { await op.group().wait(); "waited"; } catch e is Error { "failed"; };
        }
        if shape == "twice_waited" { let op = await Factory().twice(gate); gate.set(); await op.group().wait(); }
        if shape == "twice_dropped" { let op = await Factory().twice(gate); }
        if shape == "group_only_waited" { let group = await Factory().group_only(gate); gate.set(); await group.wait(); }
        if shape == "group_only_dropped" { let group = await Factory().group_only(gate); }
        if shape == "failing_waited" {
            let op = await Factory().failing(gate);
            gate.set();
            let outcome = try { await op.group().wait(); "waited"; } catch e is Oops { "caught"; };
            Stdout().writeln(outcome);
        }
        if shape == "failing_dropped" { let op = await Factory().failing(gate); gate.set(); }
        if shape == "fail_cyclic" { let op = await Factory().fail_cyclic(); }
        if shape == "nested_waited" {
            let outer = await Factory().nested(gate);
            gate.set();
            await outer.group().wait();
            await outer.inner().group().wait();
        }
        if shape == "nested_dropped" { let outer = await Factory().nested(gate); }
        if shape == "sided" { let sided = await Factory().sided(); }
        if shape == "twin_sided" {
            let sided = Sided("sided");
            let r = sided.res("side");
            sided.side().start(r);
            await r;
            let p = sided.work();
            sided.group().start(p);
            await p;
        }
        if shape == "lit_dropped" { let lit = await Factory().lit(gate); }
        if shape == "lit_waited" { let lit = await Factory().lit(gate); gate.set(); await lit.group().wait(); }
        if shape == "twin_lit_dropped" { let lamp = await Shop().lamp("lit"); let lit = Lit(lamp); lit.group().start(lit.glow(gate)); }
        if shape == "twin_lit_waited" {
            let lamp = await Shop().lamp("lit");
            let lit = Lit(lamp);
            lit.group().start(lit.glow(gate));
            gate.set();
            await lit.group().wait();
        }
        Stdout().writeln("block ends");
    }
    Stdout().writeln("main ends");
    0;
}
"#;

/// The sum of the devtrace counters `identity left owned at shutdown: <type>` (#1309): identities nothing closed.
fn left_owned_at_shutdown(summary: &str) -> u64 {
    summary.lines().filter(|line| line.trim_start().starts_with("identity left owned at shutdown"))
        .filter_map(|line| line.split_whitespace().last()?.parse::<u64>().ok()).sum()
}

/// Runs `program` with `SHAPE` replaced on the three engines; checks the census: every identity destroyed once, none
/// left owned at shutdown. Returns the exit status, stdout, the report and the destroy trace by type (serials cut).
fn cycle_shape(name: &str, program: &str, shape: &str) -> (i32, String, String, Vec<String>) {
    let (status, stdout, stderr, destroyed, summary) =
        three_engines(&format!("cycle-{name}-{shape}"), &program.replace("SHAPE", shape));
    let mut once = destroyed.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), destroyed.len(), "{shape}: an identity destroyed twice: {destroyed:?}");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {stdout}\n{summary}");
    let types = destroyed.iter().map(|line| line.split_whitespace().next().unwrap_or_default().to_string()).collect();
    (status, stdout, stderr, types)
}

/// `cycle_shape` of `GROUP_CYCLES`, which must exit 0 and print `expected`, destroying the Op and its mark.
fn group_cycle(shape: &str, expected: &str) {
    let (status, stdout, stderr, types) = cycle_shape("group", GROUP_CYCLES, shape);
    assert_eq!(status, 0, "{shape}: {stderr}");
    assert_eq!(stdout, expected, "{shape}: {stderr}");
    assert!(types.contains(&"Op".to_string()) && types.contains(&"Res".to_string()), "{shape}: {types:?}");
}

/// #1311: the object's own Future in its own group, finished (awaited, or the group waited) before the object is
/// returned. Twin (n6 `done`): its destroy at its owner's close, before `block ends`.
#[test]
fn an_object_returned_after_its_own_child_finished_closes_with_its_new_owner() {
    for (shape, name) in [("own_done", "own_done"), ("own_waited", "own_waited"), ("argument", "argument"),
        ("helper_bound", "helper_bound"), ("sync_factory", "sync_factory"), ("sync_factory_waited", "sync_factory")]
    {
        group_cycle(shape, &format!("destroy of Op {name}\ndestroyed {name}\nblock ends\nmain ends\n"));
    }
    // The object also holds a second group, with a finished child of its own whose result is a resource.
    for shape in ["sided", "twin_sided"] {
        let (status, stdout, stderr, _) = cycle_shape("group", GROUP_CYCLES, shape);
        assert_eq!((status, stdout.as_str()), (0, "destroyed side\ndestroy of Sided sided\ndestroyed sided\nblock ends\n\
            main ends\n"), "{shape}: {stderr}");
    }
}

/// #1311: two objects that start each other's actions, each in its own group. Twin (both bound in place): both
/// destroyed at the block's end, in reverse creation order.
#[test]
fn two_objects_each_holding_the_others_child_close_with_their_owner() {
    group_cycle("mutual", "destroy of Op mutual b\ndestroyed mutual b\ndestroy of Op mutual a\ndestroyed mutual a\n\
        block ends\nmain ends\n");
}

/// #1311: the child still runs when the object is returned. Twin (n6 `running_*`): dropped, the running child keeps
/// the object until the program ends (Bible 20.9); with the group waited, the object closes with its owner.
#[test]
fn an_object_returned_while_its_own_child_runs_lives_as_its_bound_twin() {
    let dropped = "block ends\nmain ends\ndestroy of Op running\ndestroyed running\n";
    let waited = "pump reads running\ndestroy of Op running\ndestroyed running\nblock ends\nmain ends\n";
    for (shape, expected) in [("running_dropped", dropped), ("running_discarded", dropped), ("running_waited", waited),
        ("twice_dropped", dropped), ("twice_waited", waited)]
    {
        group_cycle(shape, expected);
    }
}

/// #1311 (G2): only the group goes up; its object ends in the action while the child still reads it. Twin as above:
/// the child keeps the object (it goes to the group with the handover of its pin), to the group's end.
#[test]
fn a_returned_group_whose_child_reads_its_dropped_object_keeps_the_object_for_the_child() {
    group_cycle("group_only_waited", "pump reads running\ndestroy of Op running\ndestroyed running\nblock ends\nmain ends\n");
    group_cycle("group_only_dropped", "block ends\nmain ends\ndestroy of Op running\ndestroyed running\n");
}

/// #1311: the group was cancelled before the object left. Twin (n6 `cancelled`): dropped, the object lives until the
/// end (the cancelled child still unwinds, §20.9); waited, it closes with its owner.
#[test]
fn an_object_whose_group_was_cancelled_lives_as_its_bound_twin() {
    group_cycle("cancelled", "block ends\nmain ends\ndestroy of Op cancelled\ndestroyed cancelled\n");
    group_cycle("cancelled_waited", "destroy of Op cancelled\ndestroyed cancelled\nblock ends\nmain ends\n");
}

/// #1311: the child fails after the object left. Twin (n6 `failing_*`): `wait()` catches the failure and the object
/// closes with its owner; dropped, it lives until the end, and the failure of an unwaited group child is not reported.
#[test]
fn an_object_whose_own_child_fails_after_it_left_lives_as_its_bound_twin() {
    group_cycle("failing_waited", "caught\ndestroy of Op failing\ndestroyed failing\nblock ends\nmain ends\n");
    group_cycle("failing_dropped", "block ends\nmain ends\ndestroy of Op failing\ndestroyed failing\n");
}

/// #1311: the child fails before the object is returned: the failure ends the program (exit 1, `Oops`), and the
/// object is still destroyed once, with its owner. Twin: p2 `fail_local` (the object dies in the factory's close).
#[test]
fn an_object_whose_own_child_failed_is_destroyed_once_and_the_failure_reported() {
    let (status, stdout, stderr, types) = cycle_shape("group", GROUP_CYCLES, "fail_cyclic");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "destroy of Op fail_cyclic\ndestroyed fail_cyclic\nblock ends\nmain ends\n", "{stderr}");
    assert!(stderr.starts_with("Oops: Oops.no\n"), "{stderr}");
    assert_eq!(types, ["Op", "Res"]);
}

/// #1311: nested groups: the outer object's own action, in its own group, starts the inner object's action in the
/// inner group. Twin (the outer object bound in place): as the plain shapes, with the inner group closed too.
#[test]
fn nested_objects_with_groups_close_as_their_bound_twin() {
    group_cycle("nested_waited", "pump reads nested inner\ndestroy of Outer\ndestroy of Op nested inner\n\
        destroyed nested inner\nblock ends\nmain ends\n");
    group_cycle("nested_dropped", "block ends\nmain ends\ndestroy of Outer\ndestroy of Op nested inner\n\
        destroyed nested inner\n");
}

/// #1311: the object holds a lamp a callee returned (a kept packet when `SPARROW_CORE_PACKET_MIN` is 1, see
/// `the_gate_treats_a_kept_packet_as_its_members`), and its own child reads the lamp. The twins (`twin_lit_*`, bound
/// in place) run in the same program and print the same.
#[test]
fn an_object_holding_a_returned_lamp_lives_as_its_bound_twin() {
    for (shape, expected) in [("lit_dropped", "block ends\nmain ends\ndestroy of Lit\noff: lit bulb\ndestroyed lit shade\n\
            destroyed lit bulb\n"),
        ("lit_waited", "glows lit bulb, lit shade\ndestroy of Lit\noff: lit bulb\ndestroyed lit shade\ndestroyed lit bulb\n\
            block ends\nmain ends\n")]
    {
        for shape in [shape.to_string(), format!("twin_{shape}")] {
            let (status, stdout, stderr, types) = cycle_shape("group", GROUP_CYCLES, &shape);
            assert_eq!((status, stdout.as_str()), (0, expected), "{shape}: {stderr}");
            assert_eq!(types, ["Lit", "Lamp", "Res", "Res"], "{shape}");
        }
    }
}

/// A group its own child borrows (as an argument), the group's owner closing first; and a group returned with such a
/// child.
const OWN_GROUP: &str = r#"module app v1.0.0;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;
object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}
object Crawler {
    has mark is Res;
    Crawler(mark is Res) { self.mark = mark; }
    async crawl(group is FutureGroup<int>, gate is Event) is int {
        await gate.wait();
        Stdout().writeln("crawl ends " + mark.label());
        1;
    }
    async quick(group is FutureGroup<int>, depth is int) is int { depth; }
    launch(group is FutureGroup<int>, gate is Event) is void { group.start(self.crawl(group, gate)); }
}
object Factory {
    Factory();
    async crawling() is FutureGroup<int> {
        let group is FutureGroup<int> = FutureGroup();
        let crawler = Crawler(Res("crawler bound"));
        group.start(crawler.quick(group, 1));
        group;
    }
    async crawling_fresh() is FutureGroup<int> {
        let group is FutureGroup<int> = FutureGroup();
        group.start(Crawler(Res("crawler fresh")).quick(group, 1));
        group;
    }
}
async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    {
        if shape == "inner_block" {
            let group is FutureGroup<int> = FutureGroup();
            {
                let crawler = Crawler(Res("crawler"));
                group.start(crawler.crawl(group, gate));
            }
            Stdout().writeln("inner ends");
        }
        if shape == "callee" {
            let group is FutureGroup<int> = FutureGroup();
            let crawler = Crawler(Res("crawler"));
            crawler.launch(group, gate);
        }
        if shape == "mutual_groups" {
            let a is FutureGroup<int> = FutureGroup();
            let b is FutureGroup<int> = FutureGroup();
            {
                let one = Crawler(Res("one"));
                let two = Crawler(Res("two"));
                a.start(one.crawl(b, gate));
                b.start(two.crawl(a, gate));
            }
            Stdout().writeln("inner ends");
        }
        if shape == "returned_bound" { let group = await Factory().crawling(); await group.wait(); }
        if shape == "returned_fresh" { let group = await Factory().crawling_fresh(); await group.wait(); }
        Stdout().writeln("block ends");
    }
    gate.set();
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1311 (G3): a running child borrows its own group, and the group's owner closes first (the child bound in an inner
/// block, or started by a callee). Twin (the child does not borrow the group): the group closes with its owner, the
/// running child goes to the root with what it borrows, destroyed after `main ends`.
#[test]
fn a_group_its_own_running_child_borrows_closes_with_its_owner() {
    for (shape, expected) in [("inner_block", "inner ends\nblock ends\nmain ends\ndestroyed crawler\n"),
        ("callee", "block ends\nmain ends\ndestroyed crawler\n"),
        ("mutual_groups", "inner ends\nblock ends\nmain ends\ndestroyed two\ndestroyed one\n")]
    {
        let (status, stdout, stderr, types) = cycle_shape("own-group", OWN_GROUP, shape);
        assert_eq!((status, stdout.as_str()), (0, expected), "{shape}: {stderr}");
        assert!(types.iter().all(|name| name == "Res") && !types.is_empty(), "{shape}: {types:?}");
    }
}

/// #1311 (G1): a group returned with a finished child that was given the group. Twin (the child not given it): the
/// crawler closes with the factory's scope, before `block ends`.
#[test]
fn a_returned_group_given_to_its_child_closes_with_its_new_owner() {
    for (shape, name) in [("returned_bound", "crawler bound"), ("returned_fresh", "crawler fresh")] {
        let (status, stdout, stderr, _) = cycle_shape("own-group", OWN_GROUP, shape);
        assert_eq!((status, stdout), (0, format!("destroyed {name}\nblock ends\nmain ends\n")), "{shape}: {stderr}");
    }
}

/// #1345 (G4): an action returns a lamp whose parts a running child reads through a pin; the caller drops the result,
/// binds it, or passes it on.
const PINNED_RESULT: &str = r#"module app v1.0.0;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;
object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}
object Lamp {
    has bulb is Res;
    has shade is Res;
    Lamp(name is string) { bulb = Res(name + " bulb"); shade = Res(name + " shade"); }
    label() is string { bulb.label() + ", " + shade.label(); }
    destroy { Stdout().writeln("off: " + bulb.label()); }
}
object Reader {
    Reader();
    async later(lamp is Lamp, gate is Event) is int { await gate.wait(); Stdout().writeln("reads " + lamp.label()); 1; }
}
object Maker {
    Maker();
    launch(group is FutureGroup<int>, lamp is Lamp, gate is Event) is void { group.start(Reader().later(lamp, gate)); }
    spawning(lamp is Lamp, gate is Event) is void { spawn Reader().later(lamp, gate); }
    async pinned(group is FutureGroup<int>, gate is Event) is Lamp {
        let lamp = Lamp("pinned");
        self.launch(group, lamp, gate);
        lamp;
    }
    async spawned(gate is Event) is Lamp {
        let lamp = Lamp("spawned");
        self.spawning(lamp, gate);
        lamp;
    }
    consume(lamp is Lamp) is int { 1; }
}
async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    let group is FutureGroup<int> = FutureGroup();
    {
        if shape == "dropped" { await Maker().pinned(group, gate); }
        if shape == "bound" { let lamp = await Maker().pinned(group, gate); }
        if shape == "argument" { let n = Maker().consume(await Maker().pinned(group, gate)); }
        if shape == "spawned_dropped" { await Maker().spawned(gate); }
        if shape == "spawned_bound" { let lamp = await Maker().spawned(gate); }
        Stdout().writeln("block ends");
    }
    gate.set();
    await group.wait();
    await SystemClock().wait(Duration(seconds: rat(1, 200)));
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1345: a dropped result goes to the child's keeper with its parts, as the bound one does (the twin): the child reads
/// the whole lamp, and the lamp's destroy runs before its parts', once, after `main ends`. Before, the parts were
/// destroyed at the block's end, under the reading child.
#[test]
fn a_dropped_result_a_child_reads_through_a_pin_keeps_its_parts() {
    let program = PINNED_RESULT.replace("import \"io/stdout\"",
        "import \"time/clock\" take SystemClock;\nimport \"time/duration\" take Duration;\nimport \"io/stdout\"");
    for (shape, name) in [("dropped", "pinned"), ("bound", "pinned"), ("argument", "pinned"),
        ("spawned_dropped", "spawned"), ("spawned_bound", "spawned")]
    {
        let (status, stdout, stderr, types) = cycle_shape("pinned", &program, shape);
        let expected = format!("block ends\nreads {name} bulb, {name} shade\nmain ends\noff: {name} bulb\n\
            destroyed {name} shade\ndestroyed {name} bulb\n");
        assert_eq!((status, stdout), (0, expected), "{shape}: {stderr}");
        assert_eq!(types, ["Lamp", "Res", "Res"], "{shape}");
    }
}

/// Unread channel messages holding a capability of their own channel (#1312), and their twins.
const OWN_CHANNEL: &str = r#"module app v1.0.0;
import "async/channel" take Channel, Sending;
import "io/stdout" take Stdout;
object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}
object Job {
    has mark is Res;
    has more is Sending<Job>;
    Job(mark is Res, more is Sending<Job>) { self.mark = mark; self.more = more; }
    more() is Sending<Job> { more; }
    label() is string { mark.label(); }
}
object Parcel {
    has mark is Res;
    has home is Channel<Parcel>;
    Parcel(mark is Res, home is Channel<Parcel>) { self.mark = mark; self.home = home; }
}
object Letter {
    has mark is Res;
    Letter(mark is Res) { self.mark = mark; }
}
object Desk {
    Desk();
    async keep() is Job {
        let jobs is Channel<Job> = Channel(capacity: 2);
        await jobs.sending().send(Job(Res("first"), jobs.sending()));
        let job = await jobs.receiving().item();
        await jobs.sending().send(Job(Res("second"), jobs.sending()));
        job;
    }
    async keep_twin() is Job {
        let jobs is Channel<Job> = Channel(capacity: 2);
        let other is Channel<Job> = Channel(capacity: 2);
        await jobs.sending().send(Job(Res("first"), jobs.sending()));
        let job = await jobs.receiving().item();
        await jobs.sending().send(Job(Res("second"), other.sending()));
        job;
    }
}
async main() is int {
    let shape = "SHAPE";
    {
        if shape == "delivered" { let job = await Desk().keep(); Stdout().writeln("kept " + job.label()); }
        if shape == "twin_delivered" { let job = await Desk().keep_twin(); Stdout().writeln("kept " + job.label()); }
        if shape == "fresh" {
            let jobs is Channel<Job> = Channel(capacity: 2);
            await jobs.sending().send(Job(Res("fresh"), jobs.sending()));
        }
        if shape == "fresh_two" {
            let jobs is Channel<Job> = Channel(capacity: 2);
            await jobs.sending().send(Job(Res("fresh one"), jobs.sending()));
            await jobs.sending().send(Job(Res("fresh two"), jobs.sending()));
        }
        if shape == "bound" {
            let jobs is Channel<Job> = Channel(capacity: 2);
            let more = jobs.sending();
            await jobs.sending().send(Job(Res("bound"), more));
        }
        if shape == "channel" {
            let parcels is Channel<Parcel> = Channel(capacity: 2);
            await parcels.sending().send(Parcel(Res("channel"), parcels));
        }
        if shape == "closed" {
            let jobs is Channel<Job> = Channel(capacity: 2);
            await jobs.sending().send(Job(Res("closed"), jobs.sending()));
            jobs.sending().close();
        }
        if shape == "read" {
            let jobs is Channel<Job> = Channel(capacity: 2);
            await jobs.sending().send(Job(Res("read"), jobs.sending()));
            let job = await jobs.receiving().item();
            Stdout().writeln("read " + job.label());
        }
        if shape == "read_resend" {
            let jobs is Channel<Job> = Channel(capacity: 2);
            await jobs.sending().send(Job(Res("first"), jobs.sending()));
            let job = await jobs.receiving().item();
            await job.more().send(Job(Res("second"), jobs.sending()));
            Stdout().writeln("read " + job.label());
        }
        if shape == "plain" {
            let letters is Channel<Letter> = Channel(capacity: 2);
            await letters.sending().send(Letter(Res("plain")));
        }
        Stdout().writeln("block ends");
    }
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1312 (rule C): an unread message holding a capability of its own channel (fresh, bound, or the channel itself) is
/// destroyed with the last capability outside it, at the block's end, as an unread message without one (`plain`, the
/// twin). Two unread messages: newest first. A message read is unchanged; a second one sent through the capability the
/// reader received is destroyed before the first (the reader's) at the block's end. A capability delivered out of the
/// packet holds it open again (`delivered`: the action returns the received job, whose capability outlives the
/// channel's binding; the unread second message lives until the job dies, as in its twin, whose second message holds
/// another channel's capability).
#[test]
fn an_unread_message_holding_its_own_channel_is_destroyed_with_the_channels_last_outside_capability() {
    for (shape, expected) in [("plain", "destroyed plain\nblock ends\nmain ends\n"),
        ("fresh", "destroyed fresh\nblock ends\nmain ends\n"),
        ("fresh_two", "destroyed fresh two\ndestroyed fresh one\nblock ends\nmain ends\n"),
        ("bound", "destroyed bound\nblock ends\nmain ends\n"),
        ("channel", "destroyed channel\nblock ends\nmain ends\n"),
        ("closed", "destroyed closed\nblock ends\nmain ends\n"),
        ("read", "read read\ndestroyed read\nblock ends\nmain ends\n"),
        ("read_resend", "read first\ndestroyed second\ndestroyed first\nblock ends\nmain ends\n"),
        ("twin_delivered", "kept first\ndestroyed second\ndestroyed first\nblock ends\nmain ends\n"),
        ("delivered", "kept first\ndestroyed second\ndestroyed first\nblock ends\nmain ends\n")]
    {
        let (status, stdout, stderr, types) = cycle_shape("channel", OWN_CHANNEL, shape);
        assert_eq!((status, stdout.as_str()), (0, expected), "{shape}: {stderr}");
        assert!(!types.is_empty() && types.iter().all(|name| name == "Res"), "{shape}: {types:?}");
    }
}

/// Runs `program` once on the JIT with `variables`: stdout, the destroy trace and the devtrace summary.
fn run_with(name: &str, program: &str, variables: &[(&str, &str)]) -> (String, Vec<String>, String) {
    let dir = run_dir(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("main.ok");
    std::fs::write(&file, program).unwrap();
    let trace = dir.join("destroys.txt");
    let output = tree::okkama()
        .args(["run", file.to_str().unwrap()])
        .env("SPARROW_TRACE_DESTROY", &trace)
        .env("OKKAMA_DEV", "runtime")
        .env("OKKAMA_DEV_OUT", dir.join("dev"))
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    let destroyed = std::fs::read_to_string(&trace).unwrap_or_default().lines().map(str::to_string).collect();
    let summary = std::fs::read_to_string(dir.join("dev/summary.txt")).unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    (String::from_utf8_lossy(&output.stdout).into_owned(), destroyed, summary)
}

/// #1311 with kept packets (#1250, Fable's rake 1): with a packet formed for every kept graph
/// (`SPARROW_CORE_PACKET_MIN=1`), what the factory's close keeps is one packet the child's walk takes whole; the gate
/// dissolves it, so its members stay with the close and are pinned one by one. Same output and destroys as without.
#[test]
fn the_gate_treats_a_kept_packet_as_its_members() {
    for shape in ["own_done", "running_dropped", "running_waited", "group_only_waited", "group_only_dropped",
        "nested_waited", "mutual", "lit_dropped", "lit_waited"]
    {
        let program = GROUP_CYCLES.replace("SHAPE", shape);
        let (stdout, destroyed, _) = run_with(&format!("cycle-packets-{shape}"), &program, &[]);
        let (packed, packed_destroyed, summary) =
            run_with(&format!("cycle-packets-{shape}-1"), &program, &[("SPARROW_CORE_PACKET_MIN", "1")]);
        assert_eq!((&packed, &packed_destroyed), (&stdout, &destroyed), "{shape}");
        assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
    }
}

// ---- #1353 (fix A of the joint review; owner, 2026-12-06) ----------------------------------------------------------
//
// A free value another holder still reads through a pin (a child of a group, through the pins of #1252 and G2) is
// owned by the scope that receives it, never taken over by a callee as a fresh argument. The value is destroyed when
// that scope closes if the reader has finished, otherwise when the last hold ends (the child's keeper: its group or
// the root, Bible 20.9); always exactly once. Expectations: the same program with the result bound to a name.

/// Fable's probe j11: an object returned with its own child running in its group, the result dropped.
const DROPPED_RUNNING: &str = r#"module app v1.0.0;


import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;

object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}

object Op {
    has mark is Res;
    has group is FutureGroup<int>;
    Op(name is string) { mark = Res(name); group = FutureGroup(); }
    group() is FutureGroup<int> { group; }
    label() is string { mark.label(); }
    async pump(gate is Event, done is Event) is int {
        await gate.wait();
        Stdout().writeln("pump reads " + mark.label());
        Stdout().writeln("pump reads again " + mark.label());
        done.set();
        2;
    }
    destroy { Stdout().writeln("destroy of Op " + mark.label()); }
}

object Outside {
    Outside();
    async run(op is Op, gate is Event, done is Event) is int {
        await gate.wait();
        Stdout().writeln("outside reads " + op.label());
        Stdout().writeln("outside reads again " + op.label());
        done.set();
        4;
    }
}

object Factory {
    Factory();
    async running(gate is Event, done is Event) is Op { let op = Op("running"); op.group().start(op.pump(gate, done)); op; }
    async argument(gate is Event, done is Event) is Op {
        let op = Op("argument");
        op.group().start(Outside().run(op, gate, done));
        op;
    }
}

async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    let done = Event();
    {
        if shape == "discarded_pump" { await Factory().running(gate, done); gate.set(); await done.wait(); }
        if shape == "bound_pump" { let op = await Factory().running(gate, done); gate.set(); await done.wait(); }
        if shape == "discarded_argument" { await Factory().argument(gate, done); gate.set(); await done.wait(); }
        if shape == "bound_argument" { let op = await Factory().argument(gate, done); gate.set(); await done.wait(); }
        if shape == "discarded_pump_after" { await Factory().running(gate, done); }
        Stdout().writeln("block ends");
    }
    gate.set();
    Stdout().writeln("main ends");
    0;
}
"#;

/// Fable's probe j7: #1345's lamp, read by the child inside the block that dropped it.
const DROPPED_READ: &str = r#"module app v1.0.0;


import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;

object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}

object Lamp {
    has bulb is Res;
    has shade is Res;
    Lamp(name is string) { bulb = Res(name + " bulb"); shade = Res(name + " shade"); }
    label() is string { bulb.label() + ", " + shade.label(); }
    destroy { Stdout().writeln("off: " + bulb.label()); }
}

object Reader {
    Reader();
    async later(lamp is Lamp, gate is Event) is int {
        await gate.wait();
        Stdout().writeln("reads " + lamp.label());
        Stdout().writeln("reads again " + lamp.label());
        1;
    }
}

object Maker {
    Maker();
    launch(group is FutureGroup<int>, lamp is Lamp, gate is Event) is void {
        group.start(Reader().later(lamp, gate));
    }
    async pinned_then_returned(group is FutureGroup<int>, gate is Event) is Lamp {
        let lamp = Lamp("pinned");
        self.launch(group, lamp, gate);
        lamp;
    }
}

async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    let group is FutureGroup<int> = FutureGroup();
    {
        if shape == "discarded_read_in_block" { await Maker().pinned_then_returned(group, gate); gate.set(); await group.wait(); }
        if shape == "bound_read_in_block" { let lamp = await Maker().pinned_then_returned(group, gate); gate.set(); await group.wait(); }
        if shape == "discarded_read_after" { await Maker().pinned_then_returned(group, gate); }
        Stdout().writeln("block ends");
    }
    gate.set();
    await group.wait();
    Stdout().writeln("main ends");
    0;
}
"#;

/// Fable's probe j4: a child whose result borrows the object returned with it.
const DROPPED_RESULT: &str = r#"module app v1.0.0;


import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;

object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}

object Session {
    has op is Op;
    Session(op is Op) { self.op = op; }
    destroy { Stdout().writeln("session returns to " + op.label()); }
}

object Op {
    has mark is Res;
    has group is FutureGroup<Session>;
    Op(name is string) { mark = Res(name); group = FutureGroup(); }
    group() is FutureGroup<Session> { group; }
    label() is string { mark.label(); }
    async session() is Session { Session(self); }
    async slow_session(tick is Event, done is Event) is Session { await tick.wait(); done.set(); Session(self); }
    destroy { Stdout().writeln("destroy of Op " + mark.label()); }
}

object Tag {
    has mark is Res;
    Tag(mark is Res) { self.mark = mark; }
    destroy { Stdout().writeln("tag of " + mark.label()); }
}

object Mop {
    has mark is Res;
    has group is FutureGroup<Tag>;
    Mop(name is string) { mark = Res(name); group = FutureGroup(); }
    group() is FutureGroup<Tag> { group; }
    async tag() is Tag { Tag(mark); }
    async count() is Tag { Tag(Res("fresh")); }
    destroy { Stdout().writeln("destroy of Mop " + mark.label()); }
}

object Factory {
    Factory();
    async own_result() is Op { let op = Op("own"); let p = op.session(); op.group().start(p); await p; op; }
    async own_result_waited() is Op { let op = Op("own"); op.group().start(op.session()); await op.group().wait(); op; }
    async group_only_result() is FutureGroup<Session> {
        let op = Op("own");
        let p = op.session();
        op.group().start(p);
        await p;
        op.group();
    }
    async running_result(tick is Event, done is Event) is Op {
        let op = Op("own");
        op.group().start(op.slow_session(tick, done));
        op;
    }
    async running_group_only(tick is Event, done is Event) is FutureGroup<Session> {
        let op = Op("own");
        op.group().start(op.slow_session(tick, done));
        op.group();
    }
    async own_tag() is Mop { let op = Mop("own"); let p = op.tag(); op.group().start(p); await p; op; }
    async group_only_tag() is FutureGroup<Tag> { let op = Mop("own"); let p = op.tag(); op.group().start(p); await p; op.group(); }
    async group_only_fresh() is FutureGroup<Tag> { let op = Mop("own"); let p = op.count(); op.group().start(p); await p; op.group(); }
}

async main() is int {
    let shape = "SHAPE";
    let tick = Event();
    let done = Event();
    {
        if shape == "own_result" { let op = await Factory().own_result(); }
        if shape == "twin_own_result" { let op = Op("own"); let p = op.session(); op.group().start(p); await p; }
        if shape == "own_result_waited" { let op = await Factory().own_result_waited(); }
        if shape == "own_result_discarded" { await Factory().own_result(); }
        if shape == "group_only_result" { let group = await Factory().group_only_result(); }
        if shape == "running_result" { let op = await Factory().running_result(tick, done); tick.set(); await done.wait(); }
        if shape == "twin_running_result" {
            let op = Op("own");
            op.group().start(op.slow_session(tick, done));
            tick.set();
            await done.wait();
        }
        if shape == "running_result_discarded" { await Factory().running_result(tick, done); tick.set(); await done.wait(); }
        if shape == "running_result_never" { let op = await Factory().running_result(tick, done); }
        if shape == "running_group_only" { let group = await Factory().running_group_only(tick, done); tick.set(); await done.wait(); }
        if shape == "own_tag" { let op = await Factory().own_tag(); }
        if shape == "twin_own_tag" { let op = Mop("own"); let p = op.tag(); op.group().start(p); await p; }
        if shape == "group_only_tag" { let group = await Factory().group_only_tag(); }
        if shape == "group_only_fresh" { let group = await Factory().group_only_fresh(); }
        Stdout().writeln("block ends");
    }
    Stdout().writeln("main ends");
    0;
}
"#;

/// `cycle_shape`, then the same program once more with `OKKAMA_VERIFY_OWNERSHIP=1` (the compiler's full ownership
/// check), which must print the same.
fn verified_shape(name: &str, program: &str, shape: &str) -> (i32, String, String, Vec<String>) {
    let run = cycle_shape(name, program, shape);
    let (stdout, _, summary) = run_with(&format!("verify-{name}-{shape}"), &program.replace("SHAPE", shape),
        &[("OKKAMA_VERIFY_OWNERSHIP", "1")]);
    assert_eq!(stdout, run.1, "{shape} under OKKAMA_VERIFY_OWNERSHIP=1");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
    run
}

/// #1353, #1311: the dropped object is read by its own child before the block ends; the reader has finished when the
/// block closes, so the object is destroyed with the block, after the reads, as the bound twin. Before fix A the
/// first call on the object's part took the dropped object over and destroyed its part under the reader.
#[test]
fn a_dropped_object_its_child_reads_in_the_block_is_destroyed_with_the_block() {
    for (shape, twin) in [("discarded_pump", "bound_pump"), ("discarded_argument", "bound_argument")] {
        let (status, expected, _, _) = verified_shape("dropped-running", DROPPED_RUNNING, twin);
        assert_eq!(status, 0);
        let (status, stdout, stderr, types) = verified_shape("dropped-running", DROPPED_RUNNING, shape);
        assert_eq!((status, &stdout), (0, &expected), "{shape}: {stderr}");
        assert_eq!(types, ["Op", "Res"], "{shape}");
    }
    let (_, expected, _, _) = cycle_shape("dropped-running", DROPPED_RUNNING, "bound_pump");
    assert_eq!(expected, "pump reads running\npump reads again running\ndestroy of Op running\ndestroyed running\n\
        block ends\nmain ends\n");
}

/// #1353, the owner's second case: the reader still reads when the block closes, so the destroy waits for the last
/// hold (the child's group, after `main ends`), once.
#[test]
fn a_dropped_object_its_child_still_reads_at_the_blocks_end_is_destroyed_after_the_last_hold() {
    let (status, stdout, stderr, types) = verified_shape("dropped-running", DROPPED_RUNNING, "discarded_pump_after");
    assert_eq!((status, stdout.as_str()), (0, "block ends\nmain ends\ndestroy of Op running\ndestroyed running\n"), "{stderr}");
    assert_eq!(types, ["Op", "Res"]);
}

/// #1353 (j7): the lamp the caller dropped is read twice by the child before the block ends: it is destroyed after
/// the reads, with the block, its own destroy first, as when it is bound. On v0.7.4 it was destroyed first. Read only
/// after the block (`discarded_read_after`, #1345): destroyed after `main ends`.
#[test]
fn a_dropped_lamp_a_child_reads_inside_the_block_lives_until_the_block_ends() {
    let (_, expected, _, _) = verified_shape("dropped-read", DROPPED_READ, "bound_read_in_block");
    assert_eq!(expected, "reads pinned bulb, pinned shade\nreads again pinned bulb, pinned shade\noff: pinned bulb\n\
        destroyed pinned shade\ndestroyed pinned bulb\nblock ends\nmain ends\n");
    let (status, stdout, stderr, types) = verified_shape("dropped-read", DROPPED_READ, "discarded_read_in_block");
    assert_eq!((status, stdout), (0, expected), "{stderr}");
    assert_eq!(types, ["Lamp", "Res", "Res"]);
    let (status, stdout, stderr, _) = verified_shape("dropped-read", DROPPED_READ, "discarded_read_after");
    assert_eq!((status, stdout.as_str()), (0, "block ends\nreads pinned bulb, pinned shade\nreads again pinned bulb, pinned shade\n\
        main ends\noff: pinned bulb\ndestroyed pinned shade\ndestroyed pinned bulb\n"), "{stderr}");
}

/// #1353, #1311 (j4): the running child's result borrows the object; the caller drops the object. As the bound twin:
/// the result's destroy reads the object, then the object goes, before the block ends; nothing is left owned.
#[test]
fn a_dropped_object_a_running_childs_result_borrows_closes_as_its_bound_twin() {
    let expected = "session returns to own\ndestroy of Op own\ndestroyed own\nblock ends\nmain ends\n";
    for shape in ["twin_running_result", "running_result", "running_result_discarded", "own_result", "own_result_discarded"] {
        let (status, stdout, stderr, _) = verified_shape("dropped-result", DROPPED_RESULT, shape);
        assert_eq!((status, stdout.as_str()), (0, expected), "{shape}: {stderr}");
    }
}

/// A running child borrows a sibling group of the same block, older than its own group, and that group has a finished
/// child whose result is a resource. When the block closes, the child's group drains first and the child will go to
/// the root: what it borrows goes with it (Bible 20.9), so the sibling group and its child's result are destroyed
/// after `main ends`, once. On v0.7.4 the pin handed the group to the drained packet and nothing destroyed it. Twin
/// (the child does not borrow the group): destroyed with the block.
const SIBLING_GROUP: &str = r#"module app v1.0.0;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;
object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    destroy { Stdout().writeln("destroyed " + name); }
}
object Maker {
    Maker();
    async res(name is string) is Res { Res(name); }
}
object Watcher {
    Watcher();
    async watch(group is FutureGroup<Res>, gate is Event) is int { await gate.wait(); Stdout().writeln("watched"); 1; }
    async plain(gate is Event) is int { await gate.wait(); Stdout().writeln("watched"); 1; }
}
async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    {
        let other is FutureGroup<Res> = FutureGroup();
        let holders is FutureGroup<int> = FutureGroup();
        { let r = Maker().res("kept by other"); other.start(r); await r; }
        if shape == "lent" { holders.start(Watcher().watch(other, gate)); }
        if shape == "lent_inner" { { holders.start(Watcher().watch(other, gate)); } }
        if shape == "twin" { holders.start(Watcher().plain(gate)); }
        Stdout().writeln("block ends");
    }
    gate.set();
    Stdout().writeln("main ends");
    0;
}
"#;

#[test]
fn a_sibling_group_a_running_child_borrows_goes_with_the_child() {
    let (status, stdout, stderr, _) = verified_shape("sibling", SIBLING_GROUP, "twin");
    assert_eq!((status, stdout.as_str()), (0, "block ends\ndestroyed kept by other\nmain ends\n"), "{stderr}");
    for shape in ["lent", "lent_inner"] {
        let (status, stdout, stderr, types) = verified_shape("sibling", SIBLING_GROUP, shape);
        assert_eq!((status, stdout.as_str()), (0, "block ends\nmain ends\ndestroyed kept by other\n"), "{shape}: {stderr}");
        assert_eq!(types, ["Res"], "{shape}");
    }
}

/// #1314: `lend` hands a child a Future that has already finished (or one it awaits later) and borrows `lamp`, then
/// ends while the child waits on `gate`; the child awaits the Future after that. The owner's rule (2026-12-06): a
/// finished Future does not keep alive what is no longer needed; a value its result borrows lives as long as the result
/// needs it, through the end of the result's own destroy. Every case runs on the JIT, under collector stress and on
/// the interpreter, and destroys every identity exactly once.
const FINISHED_LENT: &str = r#"module app v1.0.0;
import "io/stdout" take Stdout;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "async/collect" take Raced;
object Lamp {
    has name is string;
    Lamp(:name);
    label() is string { name; }
    async shine() is int { 1; }
    async slow(tick is Event) is int { await tick.wait(); 2; }
    async shade() is Shade { Shade(self); }
    destroy { Stdout().writeln("off: " + name); }
}
object Shade {
    has lamp is Lamp;
    Shade(lamp is Lamp) { self.lamp = lamp; }
    label() is string { "shade of " + lamp.label(); }
    destroy { Stdout().writeln("shade ends"); }
}
object Watcher {
    Watcher();
    async later(f is Future<int>, gate is Event, done is Event) is int {
        await gate.wait();
        let v = await f;
        Stdout().writeln("watcher got " + v.string());
        done.set();
        v;
    }
}
object ShadeReader {
    ShadeReader();
    async later(pending is Future<Shade>, gate is Event, done is Event) is int {
        await gate.wait();
        let got = await pending;
        Stdout().writeln("reads " + got.label());
        done.set();
        1;
    }
}
object Rewrap {
    Rewrap();
    async again(inner is Future<Shade>) is Shade { await inner; }
}
object Desk {
    Desk();
    async lend(group is FutureGroup<int>, gate is Event, done is Event) is void {
        START
        Stdout().writeln("lend ends");
    }
}
async main() is int {
    let gate = Event();
    let done = Event();
    let group is FutureGroup<int> = FutureGroup();
    await Desk().lend(group, gate, done);
    gate.set();
    await done.wait();
    await group.wait();
    Stdout().writeln("main ends");
    0;
}
"#;

/// Runs `FINISHED_LENT` with `start` on the three engines: exit 0, exactly `expected` on stdout, the lamps ("off:
/// lent") destroyed `lamps` times and every traced identity once.
fn finished_lent_exactly(name: &str, start: &str, expected: &str, lamps: usize) {
    let program = FINISHED_LENT.replace("START", start);
    let (status, stdout, stderr, destroyed, _) = three_engines(&format!("finished-lent-{name}"), &program);
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, expected, "{stderr}");
    let mut identities = destroyed.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "an identity destroyed twice: {destroyed:?}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Lamp ")).count(), lamps, "{destroyed:?}");
}

/// Runs `FINISHED_LENT` with `start` (a Future that has not finished when `lend` ends) on the three engines: exit 0,
/// `read` printed once, `lamp` destroyed once and not before `lend ends` (the child can still run the Future, Bible
/// 20.9), and every traced identity destroyed once.
fn finished_lent(name: &str, start: &str, read: &str) {
    let program = FINISHED_LENT.replace("START", start);
    let (status, stdout, stderr, destroyed, _) = three_engines(&format!("finished-lent-{name}"), &program);
    assert_eq!(status, 0, "{stderr}");
    let lines: Vec<&str> = stdout.lines().collect();
    let position = |line: &str| lines.iter().position(|&l| l == line).unwrap_or_else(|| panic!("no {line:?}: {stdout}"));
    assert_eq!(lines.iter().filter(|&&line| line == read).count(), 1, "{stdout}");
    assert!(position("off: lent") > position("lend ends"), "the lamp outlives its owner's scope: {stdout}");
    assert!(position("off: lent") > position(read), "the lamp outlives the read: {stdout}");
    assert_lamp_destroyed_once(&destroyed, &stdout);
}

/// A finished Future's int read after `lend` ends: the lamp only its receiver named closes with `lend`'s scope.
const INT_READ: &str = "lend ends\noff: lent\nwatcher got 1\nmain ends\n";

#[test]
fn a_group_child_awaits_a_finished_future_that_borrowed_a_lamp_of_its_starter() {
    // #1314's shape: `f` has finished and names its borrowed receiver `lamp`; the child reads only its int, so the
    // lamp is not kept for it.
    finished_lent_exactly("group", "let lamp = Lamp(name: \"lent\");\n        let f = lamp.shine();\n        await f;\n        \
        group.start(Watcher().later(f, gate, done));", INT_READ, 1);
}

#[test]
fn a_spawned_task_awaits_a_finished_future_that_borrowed_a_lamp_of_its_spawner() {
    // #1314: the same for a task detached to the root.
    finished_lent_exactly("spawn", "let lamp = Lamp(name: \"lent\");\n        let f = lamp.shine();\n        await f;\n        \
        let t = spawn Watcher().later(f, gate, done);", INT_READ, 1);
}

#[test]
fn a_child_started_in_a_block_awaits_a_finished_future_that_borrowed_a_lamp_of_the_action() {
    // #1314: the block that leaves the child running owns `f`; the action around it owns `lamp`, which closes with it.
    finished_lent_exactly("block", "let lamp = Lamp(name: \"lent\");\n        \
        { let f = lamp.shine(); await f; group.start(Watcher().later(f, gate, done)); }", INT_READ, 1);
}

#[test]
fn a_lamp_of_a_block_closes_with_the_block_when_the_childs_future_has_finished() {
    // #1314: the block owns both the lamp and the finished `f`; the lamp closes at the block's end.
    finished_lent_exactly("inner-block", "{ let lamp = Lamp(name: \"lent\"); let f = lamp.shine(); await f; \
        group.start(Watcher().later(f, gate, done)); Stdout().writeln(\"block ends\"); }",
        "block ends\noff: lent\nlend ends\nwatcher got 1\nmain ends\n", 1);
}

#[test]
fn children_started_in_a_loop_do_not_keep_the_lamps_of_their_finished_futures() {
    // #1314: each iteration's lamp closes with its iteration, not with the group.
    let start = "for 1..=3 -> n {\n            let lamp = Lamp(name: \"lent\");\n            let f = lamp.shine();\n            \
        await f;\n            group.start(Watcher().later(f, gate, done));\n        }";
    finished_lent_exactly("loop", start,
        "off: lent\noff: lent\noff: lent\nlend ends\nwatcher got 1\nwatcher got 1\nwatcher got 1\nmain ends\n", 3);
}

#[test]
fn a_child_awaits_a_future_that_finishes_after_its_block_closed_and_before_the_action_ends() {
    // #1314: `f` is still waiting on `tick` when the block closes (the child can still run it, so the lamp is kept for
    // the child) and finishes before `lend` ends; the child reads its int afterwards.
    finished_lent("running", "let tick = Event();\n        let lamp = Lamp(name: \"lent\");\n        \
        let f = lamp.slow(tick);\n        { group.start(Watcher().later(f, gate, done)); }\n        tick.set();\n        \
        await f;", "watcher got 2");
}

#[test]
fn a_child_awaits_a_cold_future_that_borrows_a_lamp_of_its_starter() {
    // #1314: the Future is made in the start expression and runs only when the child awaits it.
    finished_lent("cold", "let lamp = Lamp(name: \"lent\");\n        \
        group.start(Watcher().later(lamp.shine(), gate, done));", "watcher got 1");
}

/// A finished Future's Shade of the lamp read after `lend` ends: the result needs the lamp, so both stay with the
/// Future's keeper, and the lamp outlives the Shade's destroy.
const SHADE_READ: &str = "lend ends\nreads shade of lent\nmain ends\nshade ends\noff: lent\n";

#[test]
fn a_child_reads_the_result_of_a_finished_future_that_wraps_its_borrowed_receiver() {
    // #1314 (Fable: a result that wraps a borrowed value): `pending`'s result is a Shade of its receiver `lamp`.
    finished_lent_exactly("shade", "let lamp = Lamp(name: \"lent\");\n        let pending = lamp.shade();\n        \
        await pending;\n        group.start(ShadeReader().later(pending, gate, done));", SHADE_READ, 1);
}

#[test]
fn a_spawned_task_reads_the_result_of_a_finished_future_that_wraps_its_borrowed_receiver() {
    // #1314: the same for a task detached to the root.
    finished_lent_exactly("shade-spawn", "let lamp = Lamp(name: \"lent\");\n        let pending = lamp.shade();\n        \
        await pending;\n        let t = spawn ShadeReader().later(pending, gate, done);", SHADE_READ, 1);
}

#[test]
fn a_child_reads_a_result_a_finished_future_borrows_from_the_cache_of_its_input() {
    // #1314 (Fable: a result that borrows an input Future's cache): `pending` returns the Shade `inner` keeps; the
    // child reads it after the block that owns both closed.
    finished_lent_exactly("rewrap", "let lamp = Lamp(name: \"lent\");\n        { let inner = lamp.shade(); await inner; \
        let pending = Rewrap().again(inner); await pending; group.start(ShadeReader().later(pending, gate, done)); }",
        SHADE_READ, 1);
}

#[test]
fn a_child_reads_the_winner_of_a_finished_race_of_futures_borrowing_a_lamp() {
    // #1314 (Fable: `Raced` with fresh origins): the winner's Shade belongs to an origin the race's own inputs hold;
    // the loser's Shade stays in its origin, which the race keeps until it closes.
    finished_lent_exactly("raced", "let lamp = Lamp(name: \"lent\");\n        \
        let pending = Raced(origins: [lamp.shade(), lamp.shade()]).winner();\n        await pending;\n        \
        group.start(ShadeReader().later(pending, gate, done));",
        "lend ends\nreads shade of lent\nmain ends\nshade ends\nshade ends\noff: lent\n", 1);
}

/// #1346: a group child finishes with a `Session` that borrows `pool`, before the block that started it closes; the
/// group takes the finished child (with its cached Session) at that close. The owner's rule (2026-12-06): what a
/// result borrows lives as long as the result needs it, through the end of the result's own destroy. `MAIN` is
/// `main`'s body; every case runs on the JIT, under collector stress and on the interpreter.
const RESULT_BORROWS: &str = r#"module app v1.0.0;
import "async/scope" take FutureGroup;
import "io/stdout" take Stdout;
object Pool {
    has name is string;
    Pool(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("pool closed: " + name); }
}
object Session {
    has pool is Pool;
    Session(pool is Pool) { self.pool = pool; }
    destroy { Stdout().writeln("session returns to " + pool.label()); }
}
object Client {
    has pool is Pool;
    Client(pool is Pool) { self.pool = pool; }
    async open() is Session { Session(pool); }
    async count() is int { 1; }
}
async main() is int {
    MAIN
    Stdout().writeln("main ends");
    0;
}
"#;

/// Runs `RESULT_BORROWS` with `main` on the three engines: exit 0, exactly `expected`, every identity destroyed once;
/// the devtrace summary of the plain run.
fn result_borrows(name: &str, main: &str, expected: &str) -> String {
    let (status, stdout, stderr, destroyed, summary) =
        three_engines(&format!("result-borrows-{name}"), &RESULT_BORROWS.replace("MAIN", main));
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, expected, "{stderr}");
    let mut identities = destroyed.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "an identity destroyed twice: {destroyed:?}");
    summary
}

#[test]
fn a_finished_group_childs_session_keeps_the_pool_of_an_outer_block_through_its_destroy() {
    // #1346: the block that owns `pool` closes before the group; the Session the group keeps still reads `pool` in its
    // destroy, so `pool` goes to the group and closes after the Session.
    let summary = result_borrows("outer-owner",
        "let group is FutureGroup<Session> = FutureGroup();\n    {\n        let pool = Pool(\"outer\");\n        \
         { let client = Client(pool); group.start(client.open()); }\n        Stdout().writeln(\"inner ends\");\n    }\n    \
         Stdout().writeln(\"block ends\");\n    await group.wait();",
        "inner ends\nblock ends\nmain ends\nsession returns to outer\npool closed: outer\n");
    assert_eq!(devtrace_count(&summary, "finished child: result borrows pinned"), 1, "{summary}");
}

#[test]
fn a_finished_group_childs_session_closes_before_the_pool_when_the_group_closes_first() {
    // #1346: the group closes before the block that owns `pool` (it was made after it): the Session ends with the
    // group, and `pool` with its block, after the Session's destroy.
    result_borrows("group-first",
        "{\n        let pool = Pool(\"outer\");\n        let group is FutureGroup<Session> = FutureGroup();\n        \
         { let client = Client(pool); group.start(client.open()); }\n        Stdout().writeln(\"block ends\");\n    }",
        "block ends\nsession returns to outer\npool closed: outer\nmain ends\n");
}

#[test]
fn a_finished_group_child_whose_result_borrows_nothing_pins_nothing() {
    // #1346: an int result has no cache: nothing to keep, and the pool closes with its block.
    let summary = result_borrows("plain",
        "let group is FutureGroup<int> = FutureGroup();\n    {\n        let pool = Pool(\"outer\");\n        \
         { let client = Client(pool); group.start(client.count()); }\n        Stdout().writeln(\"inner ends\");\n    }\n    \
         await group.wait();",
        "inner ends\npool closed: outer\nmain ends\n");
    assert_eq!(devtrace_count(&summary, "finished child: result borrows pinned"), 0, "{summary}");
}

/// #1346: the Session's destroy is async and waits on `gate` before it reads `pool`; while it waits, the task that owns
/// `pool` (`Owner.run`, which started the child in the group) ends, and only then does `gate` open. By the owner's rule
/// `pool` lives through the end of the Session's destroy: it is destroyed once, after it.
const RESULT_BORROWS_ASYNC: &str = r#"module app v1.0.0;
import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;
object Pool {
    has name is string;
    Pool(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("pool closed: " + name); }
}
object Session {
    has pool is Pool;
    has gate is Event;
    Session(pool is Pool, gate is Event) { self.pool = pool; self.gate = gate; }
    async destroy {
        Stdout().writeln("session returning");
        await gate.wait();
        Stdout().writeln("session returns to " + pool.label());
    }
}
object Client {
    has pool is Pool;
    Client(pool is Pool) { self.pool = pool; }
    async open(gate is Event) is Session { Session(pool, gate); }
}
object Owner {
    Owner();
    async run(group is FutureGroup<Session>, gate is Event, started is Event, release is Event) is int {
        let pool = Pool("outer");
        { let client = Client(pool); group.start(client.open(gate)); }
        started.set();
        await release.wait();
        Stdout().writeln("owner ends");
        1;
    }
}
object Releaser {
    Releaser();
    async run(owner is Future<int>, release is Event, gate is Event) is int {
        release.set();
        await owner;
        Stdout().writeln("owner settled");
        gate.set();
        1;
    }
}
async main() is int {
    let gate = Event();
    let started = Event();
    let release = Event();
    {
        let group is FutureGroup<Session> = FutureGroup();
        let owner = spawn Owner().run(group, gate, started, release);
        await started.wait();
        let releaser = spawn Releaser().run(owner, release, gate);
        Stdout().writeln("block ends");
    }
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1356/#1360 (owner's decision, 2026-12-10): the spawned `owner` borrows the block's group, so the group goes with it
/// when the block closes, and the program's end awaits the session's async destroy (#1367). That destroy waits for the
/// `gate` only `releaser` sets, and the end has cancelled `releaser` first (Bible 20.13): it cannot complete, the run
/// reports it (exit 1), and the pool is destroyed once, after the destroy was given up. Before, the group closed with
/// the block, under `owner`.
#[test]
fn a_group_a_running_task_borrows_goes_with_it_and_its_session_destroy_is_awaited_at_the_end() {
    let (status, stdout, stderr, destroyed, _) = three_engines("result-borrows-async", RESULT_BORROWS_ASYNC);
    assert_eq!(status, 1, "{stderr}");
    assert!(stderr.contains("the end of the program cannot complete: no task can make progress"), "{stderr}");
    assert!(!stderr.contains("released in a synchronous scope"), "{stderr}");
    assert_eq!(stdout, "block ends\nmain ends\nsession returning\npool closed: outer\n", "{stderr}");
    let mut identities = destroyed.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "an identity destroyed twice: {destroyed:?}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Pool ")).count(), 1, "{destroyed:?}");
}

/// #1346 with #1311 (Fable's joint review §5, §9): one shape of a program in `tests/result_borrows`, its `SHAPE`
/// written in, on the JIT, under collector stress and on the interpreter: the exit status, exactly `expected` on stdout,
/// every traced identity destroyed once and nothing left owned at shutdown.
fn result_borrows_shape(file: &str, shape: &str, status: i32, expected: &str) {
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/result_borrows").join(file))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""));
    let (code, stdout, stderr, destroyed, summary) =
        three_engines(&format!("result-borrows-{}-{shape}", file.trim_end_matches(".ok")), &program);
    assert_eq!(code, status, "{stderr}");
    assert_eq!(stdout, expected, "{stderr}");
    let mut identities = destroyed.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "an identity destroyed twice: {destroyed:?}");
    assert!(!summary.contains("left owned at shutdown"), "{summary}");
}

/// #1358 (owner's decision, 2026-12-10, variant C; Bible 11.5): a scope receives an object whose own child runs in the
/// object's own group, waits for the child and returns only the group (`finished`): the scope destroys the object when
/// it closes, the child having finished, as its twin that binds the object where it is made (`twin_finished`) and one
/// that keeps the whole object (`whole`). Before, the object went with the group, after `inner ends`. With the child
/// still running (`running`, `twin_running`), the object goes with the group, at the end.
#[test]
fn a_received_object_whose_finished_child_used_its_group_is_destroyed_when_the_scope_closes() {
    let at_close = "pump reads running\nreceiver ends\ndestroy of Op running\ndestroyed running\ninner ends\nblock ends\nmain ends\n";
    for shape in ["finished", "twin_finished", "whole"] {
        result_borrows_shape("k18.ok", shape, 0, at_close);
    }
    for shape in ["running", "twin_running"] {
        result_borrows_shape("k18.ok", shape, 0, "receiver ends\ninner ends\nblock ends\nmain ends\ndestroy of Op running\ndestroyed running\n");
    }
}

/// #1359 (owner's decision, 2026-12-10): an action returns an unfinished Future whose fresh receiver holds a value of
/// the action (`Client(pool).count()`): the value lives until the task finishes (its body is done with it), once, and
/// not before the body reads it; dropped unawaited, it goes with the Future. Its twin with the value as an argument
/// keeps it with the caller's scope, as before. Before, the value closed with the action, before the body read it.
#[test]
fn an_unfinished_future_returned_by_an_action_keeps_what_its_receiver_holds_until_the_task_finishes() {
    result_borrows_shape("k10.ok", "cold_receiver", 0,
        "maker returned\ncounts in local\npool closed: local\ngot 7\nblock ends\nmain ends\n");
    result_borrows_shape("k10.ok", "cold_receiver_dropped", 0, "maker returned\nblock ends\npool closed: local\nmain ends\n");
    result_borrows_shape("k10.ok", "cold_argument", 0,
        "maker returned\ncounts in local\ngot 7\nblock ends\npool closed: local\nmain ends\n");
}

#[test]
fn a_group_child_finishing_after_its_block_keeps_what_its_result_borrows_through_its_destroy() {
    // Fix B: the child still runs when the inner block closes and finishes before the block owning the lamp closes;
    // its result (a shade of the lamp) lives in the group to the end, so the lamp goes there too, after the shade.
    result_borrows_shape("j2.ok", "late_group", 0, "inner ends\nblock ends\nmain ends\nshade ends: outer\noff: outer\n");
}

#[test]
fn a_spawned_task_finishing_after_its_block_keeps_what_its_result_borrows_through_its_destroy() {
    // Fix B: the same for a task detached to the root.
    result_borrows_shape("j2.ok", "late_root", 0, "inner ends\nblock ends\nmain ends\nshade ends: outer\noff: outer\n");
}

#[test]
fn a_finished_future_a_group_child_read_keeps_what_its_result_borrows_after_the_child_ends() {
    // Fix B: the finished Future went to the group with the child; the child ends, the lamp's block closes, and the
    // Future's shade, kept by the group to the end, still reads the lamp in its destroy.
    result_borrows_shape("j3.ok", "lent_outer_group", 0,
        "lend ends\nreads shade of outer\nblock ends\nmain ends\nshade ends: outer\noff: outer\n");
}

#[test]
fn a_finished_future_a_spawned_task_read_keeps_what_its_result_borrows_after_the_task_ends() {
    // Fix B: the same with the root as the keeper.
    result_borrows_shape("j3.ok", "lent_outer_root", 0,
        "lend ends\nreads shade of outer\nblock ends\nmain ends\nshade ends: outer\noff: outer\n");
}

#[test]
fn a_finished_childs_result_holding_its_own_group_closes_with_that_group() {
    // Result pins with #1311 G3: the Holder borrows its child's own group; no cycle, it ends when the group closes.
    result_borrows_shape("j5.ok", "own_group", 0, "inner ends\nholder ends mark\nmain ends\ndestroyed mark\n");
}

#[test]
fn finished_children_whose_results_hold_each_others_group_close_with_their_block() {
    // Result pins with G3: two groups, each child's Holder borrows the other group; both end at the block's close.
    result_borrows_shape("j5.ok", "mutual_groups", 0,
        "inner ends\nholder ends mark\nholder ends mark\nmain ends\ndestroyed mark\n");
}

#[test]
fn a_dropped_pool_a_finished_childs_session_borrows_stays_whole_through_the_sessions_destroy() {
    // Result pins with #1345 G4 and #1353 (fix A): the pool returned beside the finished child is dropped by the
    // caller; the Session (kept by the group to the end) borrows it, so it goes to the group whole, after the Session:
    // the pool, then its parts.
    result_borrows_shape("j8.ok", "discarded", 0, "block ends\nmain ends\nsession returns to made left, made right\n\
        pool closed: made left\ndestroyed made right\ndestroyed made left\n");
}

#[test]
fn a_pool_a_finished_childs_session_borrows_is_not_taken_over_by_an_action_it_is_passed_to() {
    // Fix A with result pins: the dropped pool passed straight to an action belongs to the caller's scope, not to the
    // action; the Session still reads it in its destroy.
    result_borrows_shape("j8.ok", "argument", 0, "block ends\nmain ends\nsession returns to made left, made right\n\
        pool closed: made left\ndestroyed made right\ndestroyed made left\n");
}

#[test]
fn a_finished_childs_result_holding_an_older_sibling_group_closes_once_with_it() {
    // Result pins with #1311's rehoming (§4.1): the Holder borrows the sibling group that keeps a finished Res; one
    // close ends both groups, the Holder first, and nothing is destroyed twice or lost.
    result_borrows_shape("j10.ok", "sibling_older", 0, "block ends\nholder ends\ndestroyed kept by other\nmain ends\n");
}

#[test]
fn a_dropped_op_whose_finished_session_borrows_it_closes_as_its_bound_twin() {
    // G2 with the deferred result pins: the dropped Op closes as when bound (`twin_own_result`), its Session first.
    result_borrows_shape("j4.ok", "own_result_discarded", 0,
        "session returns to own\ndestroy of Op own\ndestroyed own\nblock ends\nmain ends\n");
}

#[test]
fn a_pool_a_finished_childs_session_borrows_outlives_the_session_when_main_fails() {
    // Result pins on a failing exit (#1315): the root still closes, the Session before the pool.
    result_borrows_shape("j6.ok", "main_fails", 1, "block ends\nsession returns to outer\npool closed: outer\n");
}

#[test]
fn a_pool_a_finished_childs_result_borrows_outlives_its_failing_destroy() {
    // Result pins when the result's destroy fails after reading the pool: the pool is destroyed after it, once.
    result_borrows_shape("j6.ok", "sour_destroy", 1, "block ends\nmain ends\nsour returns to outer\npool closed: outer\n");
}

/// Fable's probe k3 (second joint review): an action returns a Future a running child still awaits through a pin.
const PINNED_FUTURE: &str = r#"module app v1.0.0;

import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;

object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}

object Helper {
    Helper();
    touch(made is Future<Res>) is int { 1; }
}

object Reader {
    Reader();
    async touching(made is Future<Res>, gate is Event) is int {
        await gate.wait();
        Helper().touch(made);
        let res = await made;
        Stdout().writeln("reads " + res.label());
        Stdout().writeln("reads again " + res.label());
        1;
    }
    async plain(made is Future<Res>, gate is Event) is int {
        await gate.wait();
        let res = await made;
        Stdout().writeln("reads " + res.label());
        Stdout().writeln("reads again " + res.label());
        1;
    }
}

object Maker {
    Maker();
    async res(name is string) is Res { Res(name); }
    async slow(name is string, tick is Event) is Res { await tick.wait(); Res(name); }
    launch(group is FutureGroup<int>, made is Future<Res>, gate is Event, touch is bool) is void {
        if touch { group.start(Reader().touching(made, gate)); } else { group.start(Reader().plain(made, gate)); }
    }
    async finished(group is FutureGroup<int>, gate is Event, touch is bool) is Future<Res> {
        let made = Maker().res("made");
        await made;
        self.launch(group, made, gate, touch);
        made;
    }
    async running(group is FutureGroup<int>, gate is Event, tick is Event, touch is bool) is Future<Res> {
        let made = Maker().slow("slow", tick);
        self.launch(group, made, gate, touch);
        made;
    }
}

async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    let tick = Event();
    let group is FutureGroup<int> = FutureGroup();
    {
        if shape == "discarded_touch" { await Maker().finished(group, gate, true); gate.set(); await group.wait(); }
        if shape == "bound_touch" { let made = await Maker().finished(group, gate, true); gate.set(); await group.wait(); }
        if shape == "discarded_plain" { await Maker().finished(group, gate, false); gate.set(); await group.wait(); }
        if shape == "bound_plain" { let made = await Maker().finished(group, gate, false); gate.set(); await group.wait(); }
        if shape == "discarded_touch_after" { await Maker().finished(group, gate, true); }
        if shape == "bound_touch_after" { let made = await Maker().finished(group, gate, true); }
        if shape == "discarded_running_touch" { await Maker().running(group, gate, tick, true); tick.set(); gate.set(); await group.wait(); }
        if shape == "bound_running_touch" { let made = await Maker().running(group, gate, tick, true); tick.set(); gate.set(); await group.wait(); }
        if shape == "discarded_running_after" { await Maker().running(group, gate, tick, true); }
        if shape == "bound_running_after" { let made = await Maker().running(group, gate, tick, true); }
        Stdout().writeln("block ends");
    }
    tick.set();
    gate.set();
    await group.wait();
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1353 for a Future: the caller drops the returned Future and the child passes it to an action before awaiting it.
/// As when the Future is bound: its result is read twice and destroyed with the block, once; when it had not started
/// at the return, too (before, the action took it over: its result died before the reads, or was never destroyed).
#[test]
fn a_dropped_future_a_child_awaits_through_a_pin_is_the_receiving_scopes() {
    for (shape, twin) in [("discarded_touch", "bound_touch"), ("discarded_running_touch", "bound_running_touch"),
        ("discarded_touch_after", "bound_touch_after"), ("discarded_running_after", "bound_running_after")]
    {
        let (_, expected, _, twin_types) = verified_shape("pinned-future", PINNED_FUTURE, twin);
        let (status, stdout, stderr, types) = verified_shape("pinned-future", PINNED_FUTURE, shape);
        assert_eq!((status, &stdout, &types), (0, &expected, &twin_types), "{shape}: {stderr}");
    }
    let (_, expected, _, _) = cycle_shape("pinned-future", PINNED_FUTURE, "bound_touch");
    assert_eq!(expected, "reads made\nreads again made\ndestroyed made\nblock ends\nmain ends\n");
}

/// Fable's probe k1 (second joint review): a running child borrows a group of its block; it is listed in one or two
/// groups of that block.
const LENT_KEEPERS: &str = r#"module app v1.0.0;

import "async/scope" take FutureGroup;
import "async/event" take Event;
import "io/stdout" take Stdout;

object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}

object Maker {
    Maker();
    async res(name is string) is Res { Res(name); }
}

object Watcher {
    Watcher();
    async watch(group is FutureGroup<Res>, gate is Event) is int {
        await gate.wait();
        Stdout().writeln("watched, active " + group.active().string());
        1;
    }
    async plain(gate is Event) is int { await gate.wait(); Stdout().writeln("watched"); 1; }
    async reads(made is Future<Res>, gate is Event) is int {
        await gate.wait();
        let res = await made;
        Stdout().writeln("watcher reads " + res.label());
        1;
    }
}

async main() is int {
    let shape = "SHAPE";
    let gate = Event();
    if shape == "older_lent" || shape == "older_twin" {
        {
            let other is FutureGroup<Res> = FutureGroup();
            let holders is FutureGroup<int> = FutureGroup();
            { let r = Maker().res("kept by other"); other.start(r); await r; }
            if shape == "older_lent" { { holders.start(Watcher().watch(other, gate)); } }
            if shape == "older_twin" { { holders.start(Watcher().plain(gate)); } }
            Stdout().writeln("block ends");
        }
    }
    if shape == "newer_lent" || shape == "newer_twin" {
        {
            let holders is FutureGroup<int> = FutureGroup();
            let other is FutureGroup<Res> = FutureGroup();
            { let r = Maker().res("kept by other"); other.start(r); await r; }
            if shape == "newer_lent" { { holders.start(Watcher().watch(other, gate)); } }
            if shape == "newer_twin" { { holders.start(Watcher().plain(gate)); } }
            Stdout().writeln("block ends");
        }
    }
    if shape == "two_groups" || shape == "two_groups_twin" {
        {
            let other is FutureGroup<Res> = FutureGroup();
            let second is FutureGroup<int> = FutureGroup();
            let first is FutureGroup<int> = FutureGroup();
            { let r = Maker().res("kept by other"); other.start(r); await r; }
            if shape == "two_groups" { { let w = Watcher().watch(other, gate); first.start(w); second.start(w); } }
            if shape == "two_groups_twin" { { let w = Watcher().plain(gate); first.start(w); second.start(w); } }
            Stdout().writeln("block ends");
        }
    }
    if shape == "two_groups_reversed" {
        {
            let other is FutureGroup<Res> = FutureGroup();
            let first is FutureGroup<int> = FutureGroup();
            let second is FutureGroup<int> = FutureGroup();
            { let r = Maker().res("kept by other"); other.start(r); await r; }
            { let w = Watcher().watch(other, gate); first.start(w); second.start(w); }
            Stdout().writeln("block ends");
        }
    }
    if shape == "two_groups_outer" {
        let second is FutureGroup<int> = FutureGroup();
        {
            let other is FutureGroup<Res> = FutureGroup();
            let first is FutureGroup<int> = FutureGroup();
            { let r = Maker().res("kept by other"); other.start(r); await r; }
            { let w = Watcher().watch(other, gate); first.start(w); second.start(w); }
            Stdout().writeln("block ends");
        }
        gate.set();
        await second.wait();
        Stdout().writeln("second waited");
    }
    if shape == "future_lent" || shape == "future_older" {
        {
            if shape == "future_older" {
                let made = Maker().res("made");
                await made;
                let holders is FutureGroup<int> = FutureGroup();
                { holders.start(Watcher().reads(made, gate)); }
            } else {
                let holders is FutureGroup<int> = FutureGroup();
                let made = Maker().res("made");
                await made;
                { holders.start(Watcher().reads(made, gate)); }
            }
            Stdout().writeln("block ends");
        }
    }
    if shape == "finished_lent" {
        {
            let other is FutureGroup<Res> = FutureGroup();
            let holders is FutureGroup<int> = FutureGroup();
            { let r = Maker().res("kept by other"); other.start(r); await r; }
            { holders.start(Watcher().watch(other, gate)); }
            gate.set();
            await holders.wait();
            Stdout().writeln("block ends");
        }
    }
    gate.set();
    Stdout().writeln("main ends");
    0;
}
"#;

/// #1311: the child is listed in two groups of the block and borrows a third, older one. When the first group drains,
/// the second group's packet becomes its keeper; when the second drains too, the keeper is the root (the child still
/// runs), so the borrowed group goes with the child and is destroyed after `main ends`, once, as with the groups made
/// in the other order. Before, the keeper kept naming the drained packet and the group was never closed.
#[test]
fn a_child_in_two_groups_keeps_its_borrowed_group_with_it() {
    let (_, expected, _, _) = verified_shape("lent-keepers", LENT_KEEPERS, "two_groups_reversed");
    assert_eq!(expected, "block ends\nmain ends\ndestroyed kept by other\n");
    let (status, stdout, stderr, types) = verified_shape("lent-keepers", LENT_KEEPERS, "two_groups");
    assert_eq!((status, stdout), (0, expected), "{stderr}");
    assert_eq!(types, ["Res"]);
}

#[test]
fn a_late_finishing_childs_session_goes_with_the_task_that_borrows_its_group() {
    // #1356/#1360 (owner, 2026-12-10): the group goes with the spawned task that borrows it; at the end its session's
    // async destroy waits for a task the end cancelled: reported (exit 1), the pool destroyed once (as
    // `a_group_a_running_task_borrows_goes_with_it_and_its_session_destroy_is_awaited_at_the_end`).
    result_borrows_shape("k6.ok", "late", 1, "block ends\nmain ends\nsession returning\npool closed: outer\n");
}

#[test]
fn a_finished_futures_session_a_keeper_took_goes_with_the_task_that_borrows_its_group() {
    // The same with the finished Future taken to the readers' group with its reader (fix B in `lend`).
    result_borrows_shape("k6.ok", "lent", 1, "reads session of outer\nblock ends\nmain ends\nsession returning\n\
        pool closed: outer\n");
}

// ---- #1354: Futures a keeper takes with a child (Fable's design 2, owner's rule 2026-12-06) -----------------------

/// `result_borrows_shape` of one shape of `tests/result_borrows/FILE`, then the same program once more with
/// `OKKAMA_VERIFY_OWNERSHIP=1`: the same stdout, nothing left owned at shutdown.
fn keeper_shape(file: &str, shape: &str, status: i32, expected: &str) {
    result_borrows_shape(file, shape, status, expected);
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/result_borrows").join(file))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""));
    let (stdout, _, summary) = run_with(&format!("verify-keeper-{}-{shape}", file.trim_end_matches(".ok")), &program,
        &[("OKKAMA_VERIFY_OWNERSHIP", "1")]);
    assert_eq!(stdout, expected, "{shape} under OKKAMA_VERIFY_OWNERSHIP=1");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
}

/// The session's destroy reads the pool, so the pool closes after it: the output of every shape below whose reader
/// reads the session the keeper took (the twin `k5 taken_finished`: the Future had finished before it was taken).
const READ_SESSION_KEPT: &str = "inner ends\nreads session of outer\nblock ends\nmain ends\nsession returns to outer\n\
    pool closed: outer\n";

#[test]
fn a_future_a_keeper_takes_before_it_runs_keeps_the_pool_its_session_borrows() {
    // #1354: the inner block gives a child of `readers` a Future that has not run yet (made through a receiver that
    // holds the pool, or with the pool as its argument); the child runs it after the block closed. Its session lives
    // in the group to the end and reads the pool in its destroy: the pool closes after it, as in the twin.
    keeper_shape("k5.ok", "taken_finished", 0, READ_SESSION_KEPT);
    keeper_shape("k5.ok", "taken_running_receiver", 0, READ_SESSION_KEPT);
    keeper_shape("k5.ok", "taken_running_argument", 0, READ_SESSION_KEPT);
}

#[test]
fn a_future_two_readers_take_keeps_the_pool_its_session_borrows() {
    // #1354: two children of one group take the Future; the one that ends first never reads it, the second runs it.
    keeper_shape("k14.ok", "two_readers", 0, "inner ends\nreader ends\nreads session of outer\nblock ends\nmain ends\n\
        session returns to outer\npool closed: outer\n");
}

#[test]
fn a_future_a_finished_group_child_takes_along_keeps_the_pool_its_session_borrows() {
    // #1354: a finished child of `readers` was given the Future; its group takes the Future with it at the inner
    // block's close, finished already or run later by another reader.
    keeper_shape("k14.ok", "with_finished_child", 0, "inner ends\nblock ends\nmain ends\nsession returns to outer\n\
        pool closed: outer\n");
    keeper_shape("k14.ok", "with_finished_child_later", 0, READ_SESSION_KEPT);
}

#[test]
fn a_taken_future_that_never_runs_or_fails_leaves_the_pool_to_its_block() {
    // #1354, the other side: no session ever exists, so nothing holds the pool past its block.
    keeper_shape("k14.ok", "never_run", 0, "inner ends\nreader ends\nblock ends\npool closed: outer\nmain ends\n");
    keeper_shape("k14.ok", "fails", 0, "inner ends\nreads nothing\nblock ends\npool closed: outer\nmain ends\n");
}

#[test]
fn a_future_a_keeper_took_before_it_ran_goes_with_the_task_that_borrows_its_group() {
    // #1354 with fix B's async case, as its twin `lent` (the Future had finished): since #1356/#1360 the group goes
    // with the task that borrows it, and the end reports the session's destroy that waits for a cancelled task.
    keeper_shape("k6.ok", "taken_running", 1, "reads session of outer\nblock ends\nmain ends\nsession returning\n\
        pool closed: outer\n");
}

// ---- #1356, #1360: a group a running task borrows goes with the task (owner, 2026-12-10) ----------------------------

/// #1356/#1360 (owner's decision, 2026-12-10): a sibling group a running child borrows goes with the child, in every
/// declaration order (older, newer, inner) and when the child was started directly in the block (`flat_*`): it lives
/// until the child finishes, then closes once, after `main ends` here (the child runs to the end). With an async
/// destroy the end awaits it (#1367): no "released in a synchronous scope". A block that fails delivers its failure,
/// the group still going with the child. The twins whose group was awaited close it with their block, as before.
#[test]
fn a_group_a_running_child_borrows_goes_with_the_child_in_every_form() {
    let at_end = "block ends\nmain ends\ndestroyed kept by other\n";
    for shape in ["flat_older", "flat_newer", "inner_group"] {
        result_borrows_shape("k9.ok", shape, 0, at_end);
    }
    result_borrows_shape("k9.ok", "flat_outer", 0, "block ends\nwatched, active 0\nouter waited\nmain ends\ndestroyed kept by other\n");
    for shape in ["block_fails", "block_fails_inner"] {
        result_borrows_shape("k16.ok", shape, 0, "block fails\ncaught\nmain ends\ndestroyed kept by other\n");
    }
    result_borrows_shape("k16.ok", "with_async_destroy", 0, "block ends\nslow closing\nslow closed\nmain ends\ndestroyed kept by other\n");
    for shape in ["older", "newer"] {
        result_borrows_shape("k17.ok", shape, 0, "block ends\nmain ends\nlease returned: kept by other\n");
    }
    for shape in ["older_twin", "newer_twin"] {
        result_borrows_shape("k17.ok", shape, 0, "block ends\nlease returned: kept by other\nmain ends\n");
    }
}

// ---- #1356: a child leaving at its group's drain carries Futures (owner, 2026-12-06), and groups (2026-12-10) -----

#[test]
fn a_future_whose_keeper_drains_while_its_reader_runs_goes_with_the_reader() {
    // #1356 with #1354: the group that took the Future and its reader drains (with the inner block, or a block later)
    // while the reader still runs: the Future goes to the root with the reader instead of closing with the block, so
    // it runs once and its session's destroy runs, after `main ends` and before the pool. The twin had finished first
    // and kept its result's pins (`twin_root`): its holder follows it to the root.
    keeper_shape("k14.ok", "root_keeper", 0, READ_SESSION_KEPT);
    let drained = "innermost ends\ninner ends\nreads session of outer\nblock ends\nmain ends\nsession returns to outer\n\
        pool closed: outer\n";
    keeper_shape("k14.ok", "then_drained", 0, drained);
    keeper_shape("k14.ok", "twin_root", 0, drained);
}

/// One shape of `tests/result_borrows/FILE` on the three engines and with `OKKAMA_VERIFY_OWNERSHIP=1`: exit 0 with no
/// report, every traced identity destroyed once, nothing left owned at shutdown, the same stdout in every run.
fn ends_cleanly_once(file: &str, shape: &str) {
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/result_borrows").join(file))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""));
    let name = format!("clean-{}-{shape}", file.trim_end_matches(".ok"));
    let (status, stdout, report, destroyed, summary) = three_engines(&name, &program);
    assert_eq!((status, report.trim()), (0, ""), "{shape}: {stdout}");
    let mut once = destroyed.clone();
    once.sort();
    once.dedup();
    assert_eq!(once.len(), destroyed.len(), "{shape}: an identity destroyed twice: {destroyed:?}");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
    let (verified, _, summary) = run_with(&format!("verify-{name}"), &program, &[("OKKAMA_VERIFY_OWNERSHIP", "1")]);
    assert_eq!(verified, stdout, "{shape} under OKKAMA_VERIFY_OWNERSHIP=1");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
}

#[test]
fn a_sibling_group_a_child_leaving_at_a_drain_borrows_closes_once_and_the_program_ends_cleanly() {
    // #1356, owner's rule (2026-12-06): the child that leaves at its group's drain takes no group along, so the
    // program's end never has to close a group whose result has an async destroy (k17 `newer`), and every group is
    // destroyed exactly once, nothing left owned: a newer sibling group, one in an inner block, a failing block.
    ends_cleanly_once("k17.ok", "newer");
    ends_cleanly_once("k9.ok", "inner_group");
    ends_cleanly_once("k16.ok", "block_fails_inner");
    let (status, _, stderr, types) = verified_shape("lent-keepers", LENT_KEEPERS, "newer_lent");
    assert_eq!((status, stderr.trim()), (0, ""));
    assert_eq!(types, ["Res"]);
}

#[test]
fn a_child_in_two_groups_borrowing_the_second_leaves_that_group_with_its_block() {
    // #1356: the child is listed by both groups of the block and borrows the second, whose packet may be its keeper:
    // the group is never handed to its own packet, and closes once with the block after the child ended.
    for shape in ["two_groups_own", "two_groups_own_reversed"] {
        keeper_shape("k16.ok", shape, 0, "block ends\ndestroyed of the block\nmain ends\n");
    }
}

#[test]
fn a_running_future_in_an_unread_message_keeps_the_group_or_channel_its_close_returns() {
    // #1356 (Fable's review R1): a running Future inside an unread message of a channel that dies in the close reads
    // a group (or a channel) that the close returns. It leaves for the program's end only after the close's groups,
    // so it still takes the returned group along, which is destroyed after `main ends` as in the twin without the
    // message, not by the receiving block under the task.
    let kept = "open ends\nblock ends\nafter block\nwatched, active 0\nmain ends\ndestroyed kept by other\n";
    keeper_shape("q2.ok", "kept_twin", 0, kept);
    keeper_shape("q2.ok", "kept", 0, kept);
    let pipe = "open ends\nblock ends\nafter block\nfed\nmain ends\ndestroyed late message\ndestroyed early message\n";
    keeper_shape("q2.ok", "kept_pipe_twin", 0, pipe);
    keeper_shape("q2.ok", "kept_pipe", 0, pipe);
}

#[test]
fn a_future_leaving_at_a_drain_does_not_pin_a_group_another_packet_of_the_close_holds() {
    // #1356 (Fable's review R2), owner's rule (2026-12-06): a Future out of an unread message reads a group that a
    // sibling group's packet of the same close still holds. It leaves only after the close's groups have closed, so it
    // pins nothing that would send the group to the program's end: the program ends cleanly, each value once, in either
    // order of declaration and in the twin without the message.
    ends_cleanly_once("q4.ok", "message_first");
    ends_cleanly_once("q4.ok", "group_first");
    ends_cleanly_once("q4.ok", "twin");
}

// ---- #1357: a finished Future returned by the action that owns what its result borrows (owner, 2026-12-06) --------
//
// Owner's rule: a value a result borrows lives as long as the result needs it, through the end of the result's own
// destroy. Every expectation is the twin's: the same program returning the session itself (`k10 session`, `k15
// twin_*`), or giving the pool as the Future's argument and passing the Future straight on (`passed_argument`).

/// The session's destroy reads the pool, so the pool closes after it: `k10 session`, the twin that returns the session.
const RETURNED_SESSION: &str = "got session of local\nblock ends\nsession returns to local\npool closed: local\nmain ends\n";

/// The same with `k15`'s pool, which has two parts of its own.
const RETURNED_SESSION_PARTS: &str = "got session of local\nblock ends\nsession returns to local\npool closed: local\n\
    part closed: local right\npart closed: local left\nmain ends\n";

#[test]
fn a_finished_future_returned_by_the_owner_of_its_results_borrow_keeps_it_through_the_results_destroy() {
    // #1357: the action returns a finished Future whose session borrows the action's pool: through the Future's fresh
    // receiver (released when it finished), through its argument, from a block of the action, inside an object, two
    // actions up, as the winner of a race. The pool goes with the Future and closes after the session.
    keeper_shape("k10.ok", "session", 0, RETURNED_SESSION);
    keeper_shape("k5.ok", "returned_through_receiver", 0, RETURNED_SESSION);
    for shape in ["through_receiver", "through_argument", "wrapped", "raced"] {
        keeper_shape("k10.ok", shape, 0, RETURNED_SESSION);
    }
    keeper_shape("k10.ok", "through_block", 0, &format!("block of the maker ends\n{RETURNED_SESSION}"));
    keeper_shape("k10.ok", "twice", 0, &format!("first level ends\n{RETURNED_SESSION}"));
    keeper_shape("k15.ok", "twin_bound", 0, RETURNED_SESSION_PARTS);
    keeper_shape("k15.ok", "bound", 0, RETURNED_SESSION_PARTS);
}

#[test]
fn a_returned_finished_future_taken_or_dropped_by_its_caller_keeps_the_pool_through_the_sessions_destroy() {
    // #1357: the caller takes the result out of the returned Future (the pool goes with it), or drops the Future (the
    // pool closes with it, after the session), whether the pool reached the session through the receiver or as the
    // Future's argument (before the fix the argument's pool was destroyed before the read, or inside the session's
    // destroy, by a call that took it as a fresh argument).
    for shape in ["taken", "taken_argument"] {
        keeper_shape("k10.ok", shape, 0, RETURNED_SESSION);
    }
    for shape in ["dropped", "dropped_argument"] {
        keeper_shape("k10.ok", shape, 0, "block ends\nsession returns to local\npool closed: local\nmain ends\n");
    }
}

#[test]
fn a_returned_finished_future_passed_on_or_lent_keeps_the_pool_through_the_sessions_destroy() {
    // #1357: the Future goes straight to an action (as the twin whose pool is the Future's argument), or to a child of
    // an outer group that reads it after the block: the pool goes with it and closes after the session.
    let passed = "consumer got session of local\nsession returns to local\npool closed: local\npart closed: local right\n\
        part closed: local left\nconsumer returned\nblock ends\nmain ends\n";
    keeper_shape("k15.ok", "passed_argument", 0, passed);
    keeper_shape("k15.ok", "passed", 0, passed);
    keeper_shape("k15.ok", "lent_to_child", 0, "block ends\nreads session of local\nmain ends\nsession returns to local\n\
        pool closed: local\npart closed: local right\npart closed: local left\n");
}

#[test]
fn a_returned_finished_futures_session_with_a_failing_or_async_destroy_reads_the_pool_in_it() {
    // #1357: a session whose destroy fails (the failure is reported, the pool still closes after it), a session whose
    // async destroy waits, `main` failing with the Future bound, and the maker's own close resuming after an async
    // destroy of its own (the walk runs again and finds the pool in the Future): as the twins.
    let sour = "got sour of local\nblock ends\nsour returns to local\npool closed: local\npart closed: local right\n\
        part closed: local left\n";
    keeper_shape("k15.ok", "twin_sour", 1, sour);
    keeper_shape("k15.ok", "sour", 1, sour);
    let slow = "got slow of local\nblock ends\nslow returning\nslow returns to local\npool closed: local\n\
        part closed: local right\npart closed: local left\nmain ends\n";
    keeper_shape("k15.ok", "twin_slow", 0, slow);
    keeper_shape("k15.ok", "slow", 0, slow);
    keeper_shape("k15.ok", "main_fails", 1, "got session of local\nsession returns to local\npool closed: local\n\
        part closed: local right\npart closed: local left\n");
    let lit = format!("lamp off\n{RETURNED_SESSION_PARTS}");
    keeper_shape("k15.ok", "twin_lit", 0, &lit);
    keeper_shape("k15.ok", "lit", 0, &lit);
}

#[test]
fn a_pool_a_finished_child_read_closes_with_the_callers_scope_as_in_the_twins() {
    // #1357: a child of the caller's group read the pool and finished before the block closed: the pool goes with the
    // returned Future and closes with the caller's block, after the session, as in both twins (the session returned
    // itself; the pool as the Future's argument). Before, the child's pin sent it to the group, after `main ends`.
    let waited = "maker ends\ngot session of local\nchild reads local\nblock ends\nsession returns to local\n\
        pool closed: local\npart closed: local right\npart closed: local left\nmain ends\n";
    keeper_shape("k15.ok", "twin_read_by_child_waited", 0, waited);
    keeper_shape("k15.ok", "argument_read_by_child_waited", 0, waited);
    keeper_shape("k15.ok", "read_by_child_waited", 0, waited);
}

#[test]
fn what_a_returned_finished_future_does_not_borrow_of_its_maker_keeps_its_owner() {
    // #1357, the other side: the pool is the caller's (`of_callers`), returned beside the Future (`pair`, and
    // `pair_split`, where the Future closes in the receiver of the pair and the pool goes on), the Future failed
    // (`refused`), or a child still reads the pool when the caller's block ends (`read_by_child`: its group keeps it).
    keeper_shape("k10.ok", "of_callers", 0, "got session of outer\nblock ends\nsession returns to outer\n\
        pool closed: outer\nmain ends\n");
    keeper_shape("k15.ok", "pair", 0, "got session of local, pool local\nblock ends\nsession returns to local\n\
        pool closed: local\npart closed: local right\npart closed: local left\nmain ends\n");
    keeper_shape("k15.ok", "pair_split", 0, "got session of local\nsession returns to local\npool still local\n\
        block ends\npool closed: local\npart closed: local right\npart closed: local left\nmain ends\n");
    keeper_shape("k15.ok", "refused", 0, "refused\npool closed: local\npart closed: local right\npart closed: local left\n\
        refused again\nblock ends\nmain ends\n");
    let read = "maker ends\ngot session of local\nblock ends\nsession returns to local\nchild reads local\nmain ends\n\
        pool closed: local\npart closed: local right\npart closed: local left\n";
    keeper_shape("k15.ok", "twin_read_by_child", 0, read);
    keeper_shape("k15.ok", "read_by_child", 0, read);
}

// ---- #1347: channels whose unread messages hold each other's capabilities ------------------------------------------
//
// A set of channels whose unread messages hold only each other's capabilities closes with the last capability outside
// it, as #1312's own channel does: each message is destroyed once, where its twin (the same program, the same messages
// read in the same scope) destroys it. A capability outside the set (a receiving end the caller keeps) keeps it open.

const CHANNEL_CYCLES: &str = r#"module app v1.0.0;
import "async/channel" take Channel, Sending, Receiving;
import "io/stdout" take Stdout;
object Res {
    has name is string;
    Res(name is string) { self.name = name; }
    label() is string { name; }
    destroy { Stdout().writeln("destroyed " + name); }
}
object Ping {
    has mark is Res;
    has back is Sending<Pong>;
    Ping(mark is Res, back is Sending<Pong>) { self.mark = mark; self.back = back; }
    label() is string { mark.label(); }
}
object Pong {
    has mark is Res;
    has back is Sending<Ping>;
    Pong(mark is Res, back is Sending<Ping>) { self.mark = mark; self.back = back; }
    label() is string { mark.label(); }
}
object First {
    has mark is Res;
    has onward is Sending<Second>;
    First(mark is Res, onward is Sending<Second>) { self.mark = mark; self.onward = onward; }
    label() is string { mark.label(); }
}
object Second {
    has mark is Res;
    has onward is Sending<Third>;
    Second(mark is Res, onward is Sending<Third>) { self.mark = mark; self.onward = onward; }
    label() is string { mark.label(); }
}
object Third {
    has mark is Res;
    has onward is Sending<First>;
    Third(mark is Res, onward is Sending<First>) { self.mark = mark; self.onward = onward; }
    label() is string { mark.label(); }
}
object Left {
    has mark is Res;
    has right is Sending<Right>;
    has left is Sending<Left>;
    Left(mark is Res, right is Sending<Right>, left is Sending<Left>) { self.mark = mark; self.right = right; self.left = left; }
    label() is string { mark.label(); }
}
object Right {
    has mark is Res;
    has left is Sending<Left>;
    Right(mark is Res, left is Sending<Left>) { self.mark = mark; self.left = left; }
    label() is string { mark.label(); }
}
object Backs {
    has to_pongs is Sending<Pong>;
    has to_pings is Sending<Ping>;
    Backs(to_pongs is Sending<Pong>, to_pings is Sending<Ping>) { self.to_pongs = to_pongs; self.to_pings = to_pings; }
    to_pongs() is Sending<Pong> { to_pongs; }
    to_pings() is Sending<Ping> { to_pings; }
}
object Ends {
    has backs is Backs;
    has from_pings is Receiving<Ping>;
    has from_pongs is Receiving<Pong>;
    Ends(backs is Backs, from_pings is Receiving<Ping>, from_pongs is Receiving<Pong>) {
        self.backs = backs; self.from_pings = from_pings; self.from_pongs = from_pongs;
    }
    backs() is Backs { backs; }
    from_pings() is Receiving<Ping> { from_pings; }
    from_pongs() is Receiving<Pong> { from_pongs; }
}
object Maker {
    Maker();
    // The cycle of two channels; the caller keeps the receiving end of the second.
    async kept(read is bool) is Receiving<Pong> {
        let pings is Channel<Ping> = Channel(capacity: 1);
        let pongs is Channel<Pong> = Channel(capacity: 1);
        await pings.sending().send(Ping(Res("ping"), pongs.sending()));
        await pongs.sending().send(Pong(Res("pong"), pings.sending()));
        if read {
            let ping = await pings.receiving().item();
            Stdout().writeln("read " + ping.label());
        }
        pongs.receiving();
    }
    // The messages borrow the capabilities the returned Backs holds: they go into the packets when it closes.
    async wired() is Backs {
        let pings is Channel<Ping> = Channel(capacity: 1);
        let pongs is Channel<Pong> = Channel(capacity: 1);
        let backs = Backs(pongs.sending(), pings.sending());
        await pings.sending().send(Ping(Res("ping"), backs.to_pongs()));
        await pongs.sending().send(Pong(Res("pong"), backs.to_pings()));
        backs;
    }
    // The twin: the same, and the caller gets both receiving ends too, to read the messages.
    async wired_read() is Ends {
        let pings is Channel<Ping> = Channel(capacity: 1);
        let pongs is Channel<Pong> = Channel(capacity: 1);
        let ends = Ends(Backs(pongs.sending(), pings.sending()), pings.receiving(), pongs.receiving());
        await pings.sending().send(Ping(Res("ping"), ends.backs().to_pongs()));
        await pongs.sending().send(Pong(Res("pong"), ends.backs().to_pings()));
        ends;
    }
}
async main() is int {
    let shape = "SHAPE";
    if shape == "kept" || shape == "twin_kept" {
        let pongs = await Maker().kept(shape == "twin_kept");
        Stdout().writeln("made");
        let pong = await pongs.item();
        Stdout().writeln("kept " + pong.label());
    }
    if shape == "kept_unread" || shape == "twin_kept_unread" {
        let pongs = await Maker().kept(false);
        Stdout().writeln("made");
        if shape == "twin_kept_unread" { let pong = await pongs.item(); }
    }
    if shape == "backs" {
        let backs = await Maker().wired();
        Stdout().writeln("wired");
    }
    if shape == "twin_backs" {
        let ends = await Maker().wired_read();
        Stdout().writeln("wired");
        let ping = await ends.from_pings().item();
        let pong = await ends.from_pongs().item();
        Stdout().writeln("read " + ping.label() + ", " + pong.label());
    }
    {
        if shape == "two" || shape == "twin_two" {
            let pings is Channel<Ping> = Channel(capacity: 1);
            let pongs is Channel<Pong> = Channel(capacity: 1);
            await pings.sending().send(Ping(Res("ping"), pongs.sending()));
            await pongs.sending().send(Pong(Res("pong"), pings.sending()));
            if shape == "twin_two" {
                let ping = await pings.receiving().item();
                let pong = await pongs.receiving().item();
                Stdout().writeln("read " + ping.label() + ", " + pong.label());
            }
        }
        if shape == "bound" || shape == "twin_bound" {
            let pings is Channel<Ping> = Channel(capacity: 1);
            let pongs is Channel<Pong> = Channel(capacity: 1);
            let back_pongs = pongs.sending();
            let back_pings = pings.sending();
            await pings.sending().send(Ping(Res("ping"), back_pongs));
            await pongs.sending().send(Pong(Res("pong"), back_pings));
            if shape == "twin_bound" {
                let ping = await pings.receiving().item();
                let pong = await pongs.receiving().item();
                Stdout().writeln("read " + ping.label() + ", " + pong.label());
            }
        }
        if shape == "closed" || shape == "twin_closed" {
            let pings is Channel<Ping> = Channel(capacity: 1);
            let pongs is Channel<Pong> = Channel(capacity: 1);
            await pings.sending().send(Ping(Res("ping"), pongs.sending()));
            await pongs.sending().send(Pong(Res("pong"), pings.sending()));
            pings.sending().close();
            if shape == "twin_closed" {
                let ping = await pings.receiving().item();
                let pong = await pongs.receiving().item();
                Stdout().writeln("read " + ping.label() + ", " + pong.label());
            }
        }
        if shape == "broken" || shape == "twin_broken" {
            let pings is Channel<Ping> = Channel(capacity: 1);
            let pongs is Channel<Pong> = Channel(capacity: 1);
            await pings.sending().send(Ping(Res("ping"), pongs.sending()));
            await pongs.sending().send(Pong(Res("pong"), pings.sending()));
            let pong = await pongs.receiving().item();
            Stdout().writeln("read " + pong.label());
            if shape == "twin_broken" {
                let ping = await pings.receiving().item();
                Stdout().writeln("read " + ping.label());
            }
        }
        if shape == "mixed" || shape == "twin_mixed" {
            let lefts is Channel<Left> = Channel(capacity: 1);
            let rights is Channel<Right> = Channel(capacity: 1);
            await lefts.sending().send(Left(Res("left"), rights.sending(), lefts.sending()));
            await rights.sending().send(Right(Res("right"), lefts.sending()));
            if shape == "twin_mixed" {
                let left = await lefts.receiving().item();
                let right = await rights.receiving().item();
                Stdout().writeln("read " + left.label() + ", " + right.label());
            }
        }
        if shape == "three" || shape == "twin_three" {
            let firsts is Channel<First> = Channel(capacity: 1);
            let seconds is Channel<Second> = Channel(capacity: 1);
            let thirds is Channel<Third> = Channel(capacity: 1);
            await firsts.sending().send(First(Res("first"), seconds.sending()));
            await seconds.sending().send(Second(Res("second"), thirds.sending()));
            await thirds.sending().send(Third(Res("third"), firsts.sending()));
            if shape == "twin_three" {
                let first = await firsts.receiving().item();
                let second = await seconds.receiving().item();
                let third = await thirds.receiving().item();
                Stdout().writeln("read " + first.label() + ", " + second.label() + ", " + third.label());
            }
        }
        Stdout().writeln("block ends");
    }
    if shape == "root" || shape == "twin_root" {
        let pings is Channel<Ping> = Channel(capacity: 1);
        let pongs is Channel<Pong> = Channel(capacity: 1);
        await pings.sending().send(Ping(Res("ping"), pongs.sending()));
        await pongs.sending().send(Pong(Res("pong"), pings.sending()));
        if shape == "twin_root" {
            let ping = await pings.receiving().item();
            let pong = await pongs.receiving().item();
            Stdout().writeln("read " + ping.label() + ", " + pong.label());
        }
    }
    Stdout().writeln("main ends");
    0;
}
"#;

/// `shape` of `CHANNEL_CYCLES` on the three engines and under `OKKAMA_VERIFY_OWNERSHIP=1`, with the census: exits 0,
/// prints `expected` and destroys one Res per message.
fn channel_cycle(shape: &str, expected: &str, messages: usize) {
    let (status, stdout, stderr, types) = verified_shape("channels", CHANNEL_CYCLES, shape);
    assert_eq!((status, stdout.as_str()), (0, expected), "{shape}: {stderr}");
    assert_eq!(types.iter().filter(|name| *name == "Res").count(), messages, "{shape}: {types:?}");
}

/// #1347: two channels, each with an unread message holding a capability of the other (fresh, bound, one channel closed
/// explicitly, one message also holding its own channel's capability, or in main's own scope): both messages are
/// destroyed when the channels' scope closes, newest first, as in the twin that reads both (its `read` line aside).
#[test]
fn two_channels_whose_unread_messages_hold_each_other_close_with_their_scope() {
    let block = "destroyed pong\ndestroyed ping\nblock ends\nmain ends\n";
    for (shape, twin, expected) in [("two", "twin_two", block), ("bound", "twin_bound", block),
        ("closed", "twin_closed", block),
        ("mixed", "twin_mixed", "destroyed right\ndestroyed left\nblock ends\nmain ends\n"),
        ("root", "twin_root", "block ends\ndestroyed pong\ndestroyed ping\nmain ends\n")]
    {
        channel_cycle(shape, expected, 2);
        let read = expected.find("destroyed").unwrap();
        let words: Vec<&str> = expected.lines().filter_map(|line| line.strip_prefix("destroyed ")).collect();
        let twin_expected = format!("{}read {}, {}\n{}", &expected[..read], words[1], words[0], &expected[read..]);
        channel_cycle(twin, &twin_expected, 2);
    }
}

/// #1347: the capabilities the unread messages hold are borrowed from an object the action returns; when the caller's
/// scope closes it, its pins hand them into the packets, and the pair closes there, as in the twin, whose caller also
/// gets both receiving ends and reads the messages.
#[test]
fn two_channels_whose_messages_borrowed_each_others_capabilities_close_when_the_lender_does() {
    let rest = "destroyed pong\ndestroyed ping\nblock ends\nmain ends\n";
    channel_cycle("backs", &format!("wired\n{rest}"), 2);
    channel_cycle("twin_backs", &format!("wired\nread ping, pong\n{rest}"), 2);
}

/// #1347: three channels in a ring, each unread message holding a capability of the next: all three close with their
/// scope, newest first, as in the twin that reads all three.
#[test]
fn three_channels_in_a_ring_close_with_their_scope() {
    let closes = "destroyed third\ndestroyed second\ndestroyed first\nblock ends\nmain ends\n";
    channel_cycle("three", closes, 3);
    channel_cycle("twin_three", &format!("read first, second, third\n{closes}"), 3);
}

/// #1347: a cycle one read breaks (the reader holds the capability it received) closes as without the fix: the read
/// message with the reader's binding, the other with the channel's last capability, the reader's.
#[test]
fn a_channel_cycle_one_read_breaks_closes_through_the_reader() {
    channel_cycle("broken", "read pong\ndestroyed pong\ndestroyed ping\nblock ends\nmain ends\n", 2);
}

/// #1347: an action makes the cycle and returns the receiving end of one channel. While the caller keeps it, nothing
/// closes: the caller reads that channel's message (`kept`, as without the fix), or the cycle closes when the
/// receiving end does (`kept_unread`), as in its twin, which reads the message there.
#[test]
fn a_channel_cycle_a_capability_outside_holds_stays_open_until_it_closes() {
    let rest = "destroyed pong\ndestroyed ping\nblock ends\nmain ends\n";
    channel_cycle("kept", &format!("made\nkept pong\n{rest}"), 2);
    channel_cycle("kept_unread", &format!("made\n{rest}"), 2);
    channel_cycle("twin_kept_unread", &format!("made\n{rest}"), 2);
}

// ---- #1347 after Fable's review (2026-12-06): pins from outside, tasks, depth, failures, structures, Futures ---------
//
// Programs in `tests/channel_cycles` (the review's probes). A cycle closes only when nothing outside it can read any of
// its channels: a holder outside that pins a capability inside its packets (F1), a child, or a capability hidden in a
// Future of a message keeps it. Expectations: the same program reading the messages (twins), the forms whose order
// the first holder decides (`outside_then_*`, unchanged since 0.7.4), and Bible 20.9 for children and the root.

/// One shape of a program in `tests/channel_cycles` (`SHAPE` written in, its twin switch `TWIN` off) on the three
/// engines and under `OKKAMA_VERIFY_OWNERSHIP=1`: exit 0, exactly `expected` on stdout, every traced identity
/// destroyed once and nothing left owned at shutdown.
fn channel_cycle_file(file: &str, shape: &str, expected: &str) {
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/channel_cycles").join(file))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""))
        .replace("Environment().text(\"TWIN\")", "\"0\"");
    let name = format!("channel-cycles-{}-{shape}", file.trim_end_matches(".ok"));
    let (code, stdout, stderr, destroyed, summary) = three_engines(&name, &program);
    assert_eq!((code, stdout.as_str()), (0, expected), "{file} {shape}: {stderr}");
    let mut identities = destroyed.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "{shape}: an identity destroyed twice: {destroyed:?}");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
    let (verified, _, summary) = run_with(&format!("{name}-verify"), &program, &[("OKKAMA_VERIFY_OWNERSHIP", "1")]);
    assert_eq!(verified, expected, "{shape} under OKKAMA_VERIFY_OWNERSHIP=1");
    assert_eq!(left_owned_at_shutdown(&summary), 0, "{shape}: {summary}");
}

/// #1347 (F1): a channel of the pair (or #1312's channel in its own message) is also in an unread message of a channel
/// main keeps and reads after the block. Whoever reads that message reads the channel, so nothing closes with the
/// block: main reads the message, as when the outside message is sent first.
#[test]
fn a_channel_another_channels_unread_message_also_holds_stays_readable() {
    for shape in ["pair_then_outside", "outside_then_pair"] {
        channel_cycle_file("pins.ok", shape, "block ends\nblock closed\nread ping\ndestroyed pong\ndestroyed ping\nmain ends\n");
    }
    for shape in ["own_then_outside", "outside_then_own"] {
        channel_cycle_file("pins.ok", shape, "block ends\nblock closed\nread msg\ndestroyed msg\nmain ends\n");
    }
}

/// #1364: as above, but nobody reads the channel through the outside holder: its message stays unread, main takes it
/// and never reads the channel inside, or the child it is lent to ends without reading it (in a block of its own or
/// in the channels' block). Once that last outside holder goes, nothing can read the channel: it closes with that
/// holder, before the end of the program, each message once (`outside_then_*`: the outside message sent first).
#[test]
fn a_channel_whose_last_outside_holder_goes_closes_with_it() {
    for shape in ["pair_unread", "outside_then_pair_unread"] {
        channel_cycle_file("unpinned.ok", shape, "block ends\nblock closed\ndestroyed pong\ndestroyed ping\nmain ends\n");
    }
    channel_cycle_file("unpinned.ok", "pair_taken", "block ends\nblock closed\ntaken\ndestroyed pong\ndestroyed ping\nmain ends\n");
    for shape in ["own_unread", "outside_then_own_unread"] {
        channel_cycle_file("unpinned.ok", shape, "block ends\nblock closed\ndestroyed msg\nmain ends\n");
    }
    channel_cycle_file("unpinned.ok", "own_taken", "block ends\nblock closed\ntaken\ndestroyed msg\nmain ends\n");
    for shape in ["pair_lent", "pair_lent_direct"] {
        channel_cycle_file("unpinned.ok", shape,
            "block ends\nblock closed\ntask done\ngroup waited\ndestroyed pong\ndestroyed ping\nmain ends\n");
    }
    for shape in ["own_lent", "own_lent_direct"] {
        channel_cycle_file("unpinned.ok", shape, "block ends\nblock closed\ntask done\ngroup waited\ndestroyed msg\nmain ends\n");
    }
}

/// #1347 (F1): the channel is also lent to a child of an outer group that reads it after the block: the child reads
/// the message, which is destroyed after it, when its last holder closes.
#[test]
fn a_channel_a_running_child_also_borrows_stays_readable() {
    channel_cycle_file("lent.ok", "pair_lent", "block ends\nblock closed\ntask read ping\ndestroyed pong\ndestroyed ping\nmain ends\n");
    channel_cycle_file("lent.ok", "own_lent", "block ends\nblock closed\ntask read msg\ndestroyed msg\nmain ends\n");
}

/// #1347: a task holds a capability of the pair (a fresh receiving end, the channel itself, an object holding it): a
/// child of an outer group reads before the pair closes with the group's wait; a spawned task keeps the pair until the
/// program's end (Bible 20.9).
#[test]
fn a_channel_cycle_a_task_holds_closes_after_the_task() {
    for shape in ["group_fresh", "group_chan", "group_hub", "group_hub_fresh"] {
        channel_cycle_file("tasks.ok", shape, "block ends\nblock closed\ntask read ping\ndestroyed pong\ndestroyed ping\nmain ends\n");
    }
    for shape in ["spawn_fresh", "spawn_chan", "spawn_hub"] {
        channel_cycle_file("tasks.ok", shape, "block ends\nblock closed\nmain ends\ndestroyed pong\ndestroyed ping\n");
    }
}

/// #1362: a bound receiving end that a child outliving the block borrows (`let rx = ch.receiving()`) closes after the
/// child has taken it, as its fresh twin does: a group child reads the message, which is destroyed after the read; a
/// spawned task takes the end to the program's end. Before, the end closed with the block (the region's close handled
/// channels' capabilities with the groups, before the Futures), and the message was destroyed under the child. One
/// channel, the #1347 pair, and a message part with an `async destroy` that the end of the program awaits (#1367).
#[test]
fn a_bound_receiving_end_a_surviving_child_borrows_closes_after_the_child_takes_it() {
    for shape in ["group_bound", "group_fresh"] {
        channel_cycle_file("one_channel.ok", shape, "block ends\nblock closed\ntask read job\ndestroyed job\nmain ends\n");
        channel_cycle_file("tasks.ok", shape, "block ends\nblock closed\ntask read ping\ndestroyed pong\ndestroyed ping\nmain ends\n");
    }
    for shape in ["spawn_bound", "spawn_fresh"] {
        channel_cycle_file("one_channel.ok", shape, "block ends\nblock closed\nmain ends\ndestroyed job\n");
        channel_cycle_file("tasks.ok", shape, "block ends\nblock closed\nmain ends\ndestroyed pong\ndestroyed ping\n");
    }
    for shape in ["spawn_bound", "spawn_bound_unread", "spawn_fresh", "spawn_fresh_unread"] {
        channel_cycle_file("async_destroy.ok", shape, "block ends\nblock closed\nmain ends\ndestroyed job\n");
    }
}

/// #1347: the cycle is never closed under a reader that reaches the channel through a capability hidden in the inputs
/// of a Future inside an unread message: main reads through a receiving end and awaits the Future (`future_read`), or a
/// worker reads through the Future it found in a message.
#[test]
fn a_capability_hidden_in_a_future_of_a_message_does_not_close_the_cycle_under_its_reader() {
    channel_cycle_file("depth.ok", "future_read",
        "block ends\nblock closed\nread ping\ndestroyed pong\nawaited\ndestroyed ping\nmain ends\n");
    channel_cycle_file("depth.ok", "hidden_reader",
        "block ends\nblock closed\nread pung\nworker read pang\ndestroyed pang\nawaited\ndestroyed pung\nmain ends\n");
}

/// #1363: a capability hidden in a Future inside an unread message (its inputs own it, or those of a Future it owns; a
/// Future that does not run and nobody pins) counts as inside the set: nobody but the message's reader can await the
/// Future. The cycle closes as one whose messages hold the capabilities themselves: with the receiving end main keeps
/// (`future_unread`, `future_none`), or with the block when nothing outside holds a capability (`future_cycle`,
/// `both_hidden`, and a channel hidden in its own message, `own`, `nested`), each message once. Its twins read the
/// message and await the Future (`*_read`), and a Future that already runs reads the channel itself (`started`): nothing
/// closes under them.
#[test]
fn a_capability_hidden_in_a_future_of_a_message_counts_inside_the_cycle() {
    for shape in ["future_unread", "future_none"] {
        channel_cycle_file("depth.ok", shape, "block ends\nblock closed\ndestroyed pong\ndestroyed ping\nmain ends\n");
    }
    channel_cycle_file("depth.ok", "future_cycle", "block ends\ndestroyed pong\ndestroyed ping\nblock closed\nmain ends\n");
    channel_cycle_file("depth.ok", "both_hidden", "block ends\ndestroyed pung\ndestroyed pang\nblock closed\nmain ends\n");
    for shape in ["own", "nested"] {
        channel_cycle_file("hidden.ok", shape, "block ends\ndestroyed note\nblock closed\nmain ends\n");
    }
    channel_cycle_file("hidden.ok", "own_read", "block ends\nblock closed\nread note\nheld\nawaited\ndestroyed note\nmain ends\n");
    channel_cycle_file("hidden.ok", "nested_read",
        "block ends\nblock closed\nread note\nheld\nouter\nawaited\ndestroyed note\nmain ends\n");
    channel_cycle_file("hidden.ok", "started",
        "block ends\nblock closed\nworker read note\ndestroyed note\ngroup waited\nmain ends\n");
}

/// #1347: the cycle in an action's scope on the failure paths. A failing message destroy is delivered to the caller;
/// on an unwind the action's own failure stays the primary one; an async destroy is awaited; a cancelled task and a
/// group child destroy the messages once, when their scope closes.
#[test]
fn a_channel_cycle_closes_on_the_failure_paths() {
    for (shape, expected) in [
        ("plain", "action ends\ndestroyed pong\ndestroyed ping\ngot 1\nmain ends\n"),
        ("destroy_fails", "action ends\ndestroyed pong\ndestroyed ping\ncaught 5\nmain ends\n"),
        ("unwind", "destroyed pong\ndestroyed ping\ncaught 7\nmain ends\n"),
        ("unwind_destroy_fails", "destroyed pong\ndestroyed ping\ncaught 7\nmain ends\n"),
        ("async_destroy", "action ends\nspawned\ndestroyed pong\ndestroyed ping\ngot 1\nmain ends\n"),
        ("cancelled", "spawned\ndestroyed pong\ndestroyed ping\ncancelled\nmain ends\n"),
        ("group_child", "started\naction ends\ndestroyed pong\ndestroyed ping\nwaited\nmain ends\n"),
    ] {
        channel_cycle_file("failures.ok", shape, expected);
    }
}

/// #1347: structures of a cycle: two messages in each channel, one bound capability in two messages (of one channel,
/// or of two members of the set), a third channel holding both, a message read and sent again or answered, a cycle
/// made in each pass of a loop, both channels closed explicitly. Each message once, newest first, as its twin.
#[test]
fn channel_cycles_of_several_messages_and_channels_close_once_newest_first() {
    for (shape, expected) in [
        ("two_each", "destroyed pong 2\ndestroyed pong 1\ndestroyed ping 2\ndestroyed ping 1\nblock ends\nmain ends\n"),
        ("bound_twice", "destroyed pong\ndestroyed ping 2\ndestroyed ping 1\nblock ends\nmain ends\n"),
        ("bound_in_two_members", "destroyed ping\ndestroyed both\ndestroyed pong\nblock ends\nmain ends\n"),
        ("third_holds_both", "destroyed both\ndestroyed pong\ndestroyed ping\nblock ends\nmain ends\n"),
        ("read_resend", "destroyed pong\ndestroyed ping\nblock ends\nmain ends\n"),
        ("read_answer", "answered ping\ndestroyed answer\ndestroyed pong\ndestroyed ping\nblock ends\nmain ends\n"),
        ("loop", "destroyed pong 0\ndestroyed ping 0\ndestroyed pong 1\ndestroyed ping 1\ndestroyed pong 2\n\
            destroyed ping 2\nblock ends\nmain ends\n"),
        ("closed_explicitly_both", "destroyed pong\ndestroyed ping\nblock ends\nmain ends\n"),
    ] {
        channel_cycle_file("shapes.ok", shape, expected);
    }
}

/// #1347: a Future in an unread message of the pair (a running child of an outer group, or cold and owned by the
/// packet): the pair closes with its block, and the child goes on; a child holding the last outside capability of
/// one channel keeps the pair until it ends.
#[test]
fn a_channel_cycle_whose_message_holds_a_future_closes_with_its_block() {
    channel_cycle_file("futures.ok", "job_group",
        "block ends\ndestroyed pong\ndestroyed ping\nblock closed\njob done\nmain ends\n");
    channel_cycle_file("futures.ok", "job_cold", "block ends\ndestroyed pong\ndestroyed ping\nblock closed\nmain ends\n");
    channel_cycle_file("futures.ok", "holder_group",
        "block ends\nblock closed\nholder done\ndestroyed pong\ndestroyed ping\nmain ends\n");
}

/// #1367 (owner, 2026-12-06): the programs in `tests/root_cleanup`, a value with an `async destroy` that the
/// program's end keeps (Bible 20.9), with `SHAPE` replaced, on the three engines: exit status, stdout, report and
/// the destroy trace. Every identity is destroyed at most once and none is left owned at shutdown.
fn root_cleanup_shape(file: &str, shape: &str) -> (i32, String, String, Vec<String>) {
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/root_cleanup").join(file))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""));
    let (code, stdout, stderr, destroyed, summary) =
        three_engines(&format!("root-cleanup-{}-{shape}", file.trim_end_matches(".ok")), &program);
    let mut identities = destroyed.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), destroyed.len(), "an identity destroyed twice: {destroyed:?}");
    assert!(!summary.contains("left owned at shutdown"), "{summary}");
    (code, stdout, stderr, destroyed)
}

/// The lent `Slow`'s async destroy ran to its end exactly once: one trace line (never refused) and its last line.
fn assert_slow_destroyed_once(destroyed: &[String], stdout: &str) {
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{destroyed:?}");
    assert!(!destroyed.iter().any(|line| line.starts_with("destroy refused")), "{destroyed:?}");
    assert_eq!(stdout.lines().filter(|line| *line == "off: lent").count(), 1, "the destroy ran to its end: {stdout}");
}

/// #1367: the program's end awaits the async destroy of a value it keeps (lent to a spawned child that outlived its
/// lender): the destroy suspends on a timer and completes, once, after `main ends`; the run exits 0. Before, the
/// root closed synchronously and refused it ("released in a synchronous scope", exit 1).
#[test]
fn the_end_of_the_program_awaits_a_suspended_async_destroy_once() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "suspends");
    assert_eq!((status, stdout.as_str()), (0, "lend ends\nmain ends\nclosing lent\noff: lent\n"), "{stderr}");
    assert!(stderr.is_empty(), "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367: while the end awaits the destroy, the tasks the destroy starts make progress (two group members, each after
/// a timer), and the destroy finishes after them.
#[test]
fn tasks_an_async_destroy_starts_at_the_end_of_the_program_make_progress() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "helper");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "lend ends\nmain ends\nclosing lent\nhelper a runs\nhelper b runs\noff: lent\n", "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367: a task the destroy spawns and leaves running ends as `main`'s spawned tasks do: cancelled after the
/// destroy, its cleanup runs, and the run exits 0 (§20.13: a plain cancellation is not a failure).
#[test]
fn a_task_an_async_destroy_spawns_at_the_end_is_cancelled_as_mains_are() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "spawns");
    assert_eq!((status, stdout.as_str()), (0, "lend ends\nmain ends\nclosing lent\noff: lent\nhelper cancelled\n"),
        "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367 with #1315: when `main` fails, the end still awaits the destroy; the report and the exit status are
/// `main`'s alone (before, the refusal followed as a secondary).
#[test]
fn the_end_awaits_an_async_destroy_when_main_fails_and_keeps_mains_report() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "main_fails");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\nclosing lent\noff: lent\n"), "{stderr}");
    assert!(stderr.starts_with("Refused: Refused.because(\"main gives up\")\n"), "{stderr}");
    assert!(!stderr.contains("Secondary cleanup failure"), "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367 with #1315: the same when a spawned child's failure ends the run (§20.13): the child's report, exit 1.
#[test]
fn the_end_awaits_an_async_destroy_when_a_tasks_failure_ends_the_run() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "child_fails");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\nfails reading lent\nclosing lent\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with("Refused: Refused.because(\"cancelled reading lent\")\n"), "{stderr}");
    assert!(!stderr.contains("Secondary cleanup failure"), "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367 with #1315: an async destroy that fails at the end, with no other failure, fails the run as a synchronous
/// one does there.
#[test]
fn an_async_destroy_failing_at_the_end_fails_the_run() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "destroy_fails");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\nclosing lent\noff: lent\n"), "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.cleanup\n"), "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367 with #1315 and #1318: a task's failure, `main`'s failure and a failing async destroy at the end: the task's
/// report first, `main`'s as its secondary, then the destroy's, each once; the destroy's failure replaces nothing.
#[test]
fn an_async_destroy_failing_at_the_end_follows_the_runs_failures_in_order() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "both_fail");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\nfails reading lent\nclosing lent\noff: lent\n", "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"cancelled reading lent\")\n",
        "Secondary cleanup failure:\n  Refused: Refused.because(\"main gives up\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.cleanup\n",
    )), "{stderr}");
    assert_eq!(stderr.matches("Broken.cleanup").count(), 1, "{stderr}");
    assert_eq!(stderr.matches("main gives up").count(), 1, "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367: a destroy that waits for an event nobody can set any more cannot complete; the end reports it as `async
/// main` reports a stall (Bible 20.13, "When nothing can run"), with no timeout. The destroy ran once (it began).
#[test]
fn an_async_destroy_that_cannot_complete_at_the_end_is_reported() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "stall");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\nclosing lent\n"), "{stderr}");
    assert!(stderr.starts_with(
        "RuntimeError: the end of the program cannot complete: no task can make progress"
    ), "{stderr}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{destroyed:?}");
}

/// #1367 with #1317: a let-go member's failing result destroy and a failing async destroy of the root: the let-go
/// failure first, the root's after it, each once; with `main` failing, `main`'s report leads (#1318's order).
#[test]
fn a_let_go_failure_and_a_failing_async_destroy_at_the_end_keep_their_order() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("let_go.ok", "quiet");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\noutcome destroyed\noff: lent\n"), "{stderr}");
    assert!(stderr.starts_with("Broken: Broken.outcome\nSecondary cleanup failure:\n  Broken: Broken.slow\n"), "{stderr}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{destroyed:?}");
    let (status, stdout, stderr, _) = root_cleanup_shape("let_go.ok", "main_fails");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\noutcome destroyed\noff: lent\n"), "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"main gives up\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.outcome\n",
        "Secondary cleanup failure:\n  Broken: Broken.slow\n",
    )), "{stderr}");
    assert_eq!(stderr.matches("Broken.slow").count(), 1, "{stderr}");
}

/// #1367: a child the destroy leaves running when its inner block closes goes to the end with the lamp it borrows,
/// as any running child does (Bible 20.9): it reads the lamp, the destroy ends, and the lamp is destroyed after it,
/// once (the end closes the root it made). The root is closing only while its own close runs.
#[test]
fn a_child_an_async_destroy_leaves_running_at_the_end_keeps_what_it_borrows() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "leaves");
    assert_eq!(status, 0, "{stderr}");
    assert_eq!(stdout, "lend ends\nmain ends\nclosing lent\nhelper reads inner\noff: lent\noff: inner\n", "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Lamp ")).count(), 1, "{destroyed:?}");
}

/// #1367: a task the destroy spawns and that cannot settle when the end cancels it stalls the end; the stall follows
/// `main`'s failure as a secondary, which stays the report and keeps the exit status.
#[test]
fn a_task_of_the_end_that_cannot_settle_follows_mains_failure() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("end.ok", "stuck_task");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\nclosing lent\noff: lent\nhelper stuck\n"), "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"main gives up\")\n",
        "Secondary cleanup failure:\n  RuntimeError: the end of the program cannot complete: no task can make progress\n",
    )), "{stderr}");
    assert_slow_destroyed_once(&destroyed, &stdout);
}

/// #1367 (Fable's review, F1): a plain destroy of the root spawns a task (or starts a group member) that borrows a
/// local of its body; the root's synchronous close closes that task while it runs and destroys the local. While the
/// end then awaits an async destroy, that task is never resumed: it would read the destroyed lamp ("helper reads
/// inner" after "off: inner"). The end gives up what the root's own close spawned.
#[test]
fn a_task_the_roots_synchronous_close_spawned_is_never_resumed_by_the_end() {
    for shape in ["sync_spawns", "sync_group"] {
        let (status, stdout, stderr, destroyed) = root_cleanup_shape("closed_by_root.ok", shape);
        assert_eq!(status, 0, "{shape}: {stderr}");
        assert_eq!(stdout, "lend ends\nmain ends\nclosing quick\noff: inner\noff: quick\nclosing slow\noff: slow\n",
            "{shape}: {stderr}");
        assert_eq!(destroyed.len(), 3, "{shape}: {destroyed:?}");
    }
}

/// #1367 (Fable's review, F2): a destroy the end reported as stalled is given up: a later destroy of the root that
/// sets what it waited for does not make it run on and read the pool destroyed meanwhile. The stall is the run's
/// failure, once; every value is still destroyed once, in reverse order.
#[test]
fn a_stalled_destroy_of_the_end_never_runs_on_after_what_it_reads_was_destroyed() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("stalled_destroy.ok", "");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, "lend ends\nmain ends\nclosing waiter\nsetter rings\npool closed: outer\nclosing tail\noff: tail\n",
        "{stderr}");
    assert!(stderr.starts_with("RuntimeError: the end of the program cannot complete: no task can make progress\n"),
        "{stderr}");
    assert_eq!(stderr.matches("cannot complete").count(), 1, "{stderr}");
    assert_eq!(destroyed, ["Waiter 6", "Setter 5", "Pool 4", "Tail 3"], "{stdout}");
}

/// #1367 (Fable's review, F3): a task a destroy of the end leaves that cannot settle when the end cancels it is one
/// stall, reported once, not once per round of the end; the values the end still holds are destroyed after it.
#[test]
fn a_task_of_the_end_that_cannot_settle_is_reported_once() {
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("several.ok", "stuck_rounds");
    assert_eq!(status, 1, "{stdout}");
    assert_eq!(stdout, concat!("lend ends\nmain ends\nclosing c of outer\noff: c\noff: b\nclosing a of outer\noff: a\n",
        "helper stuck with inner\nclosing inner of outer\noff: inner\npool closed: outer\n"), "{stderr}");
    assert!(stderr.starts_with("RuntimeError: the end of the program cannot complete: no task can make progress\n"),
        "{stderr}");
    assert_eq!(stderr.matches("cannot complete").count(), 1, "{stderr}");
    assert_eq!(destroyed.len(), 5, "{destroyed:?}");
}

/// #1367 (Fable's review): several values the end keeps, plain and async destroys, are destroyed newest first, one
/// at a time; with `main` failing, its report leads and each failing destroy follows once.
#[test]
fn several_values_the_end_keeps_close_newest_first_and_report_in_order() {
    let (status, stdout, _, _) = root_cleanup_shape("several.ok", "none");
    assert_eq!(status, 0);
    assert_eq!(stdout, concat!("lend ends\nmain ends\nclosing c of outer\noff: c\noff: b\nclosing a of outer\noff: a\n",
        "pool closed: outer\n"));
    let (status, _, stderr, destroyed) = root_cleanup_shape("several.ok", "fail_all");
    assert_eq!(status, 1);
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"main gives up\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.cleanup(\"c\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.cleanup(\"b\")\n",
        "Secondary cleanup failure:\n  Broken: Broken.cleanup(\"a\")\n",
    )), "{stderr}");
    assert_eq!(destroyed.len(), 4, "{destroyed:?}");
}

/// #1367 (Fable's review, F5): a Future made before the end and never started, which a destroy of the end starts and
/// awaits (a flush made early and run late), runs to its end as it does in an ordinary scope (`immediate` is that
/// twin): the destroy completes, once, and the run exits 0. The same when the destroy starts it in a group, waits
/// for the group, or leaves it to the end, which cancels it as it cancels main's tasks.
#[test]
fn a_cold_future_from_before_the_end_that_a_destroy_starts_runs() {
    for shape in ["kept", "immediate"] {
        let (status, stdout, stderr, destroyed) = root_cleanup_shape("cold_future.ok", shape);
        assert_eq!((status, stdout.as_str()), (0, "lend ends\nmain ends\nclosing lent\nflushed lent\noff: lent\n"),
            "{shape}: {stderr}");
        assert_eq!(destroyed.len(), 1, "{shape}: {destroyed:?}");
    }
    for (shape, expected) in [
        ("grouped", "lend ends\nmain ends\nclosing lent\nflushed lent\noff: lent\n"),
        ("grouped_left_waits", "lend ends\nmain ends\nclosing lent\nflushed lent\noff: lent\n"),
        ("grouped_left", "lend ends\nmain ends\nclosing lent\noff: lent\nflush of lent cancelled\n"),
    ] {
        let (status, stdout, stderr, _) = root_cleanup_shape("cold_future_started.ok", shape);
        assert_eq!((status, stdout.as_str()), (0, expected), "{shape}: {stderr}");
    }
}

/// #1367 A2, owner's ruling (2026-12-06): an unfinished cleanup is an error. The end cancels the program's tasks before
/// it destroys what they borrowed, so a destroy at the end that needs such a task cannot finish: waiting for its
/// answer stalls, awaiting its Future gives `Cancelled`. Without an earlier failure that is the run's failure (exit 1),
/// once; with `main` failing, `main`'s report and code stay, the cleanup's failure follows once. The twin in a scope
/// (`*_scope`), where the manager still runs, completes the destroy and exits 0.
#[test]
fn a_destroy_at_the_end_that_needs_a_cancelled_task_is_a_cleanup_failure() {
    let started = "main ends\nsession asks to return to outer\npool closed: outer\n";
    for (shape, report) in [
        ("asks", "RuntimeError: the end of the program cannot complete: no task can make progress\n"),
        ("awaits", "Cancelled: Operation was cancelled\n"),
    ] {
        let (status, stdout, stderr, destroyed) = root_cleanup_shape("cancelled_dependency.ok", shape);
        assert_eq!((status, stdout.as_str()), (1, started), "{shape}: {stderr}");
        assert!(stderr.starts_with(report), "{shape}: {stderr}");
        assert!(!stderr.contains("Secondary cleanup failure"), "{shape}: {stderr}");
        assert_eq!(destroyed, ["Session 5", "Pool 4"], "{shape}");
        let (status, stdout, stderr, _) = root_cleanup_shape("cancelled_dependency.ok", &format!("{shape}_main_fails"));
        assert_eq!((status, stdout.as_str()), (1, started), "{shape}: {stderr}");
        assert!(stderr.starts_with(&format!(
            "Refused: Refused.because(\"main gives up\")\nSecondary cleanup failure:\n  {report}"
        )), "{shape}: {stderr}");
        assert_eq!(stderr.matches("Secondary cleanup failure").count(), 1, "{shape}: {stderr}");
        let (status, stdout, stderr, _) = root_cleanup_shape("cancelled_dependency.ok", &format!("{shape}_scope"));
        assert_eq!((status, stdout.as_str()), (0, concat!("session asks to return to outer\nmanager answers\n",
            "session returned to outer\npool closed: outer\nmain ends\n")), "{shape}: {stderr}");
    }
}

/// #1391 (N1 of Fable's review of #1367): `tests/root_cleanup/given_up_waits.ok` in `shape` on the three engines, each
/// run under a watchdog. The program's given-up task sleeps for a day or watches a quiet directory, so a run that
/// waited for it would not end: the watchdog (far shorter than that day, far longer than any of these runs) kills
/// it and fails the test instead of hanging it. Exit status, stdout, report, destroy trace; every identity destroyed
/// at most once, none left owned at shutdown, the engines agreeing.
fn given_up_waits(shape: &str) -> (i32, String, String, Vec<String>) {
    const WATCHDOG: std::time::Duration = std::time::Duration::from_secs(120);
    let source = std::fs::read_to_string(
        tree::root().join("okkama-rs/crates/okkama-cli/tests/root_cleanup/given_up_waits.ok")).unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""));
    let dir = run_dir(&format!("given-up-waits-{shape}"));
    let quiet = run_dir(&format!("given-up-waits-{shape}-quiet"));
    std::fs::create_dir_all(&quiet).unwrap();
    let mut runs = Vec::new();
    for variables in [[("SPARROW_CORE_GC_STRESS", "0"), ("SPARROW_CORE_INTERPRET", "0")],
        [("SPARROW_CORE_GC_STRESS", "1"), ("SPARROW_CORE_INTERPRET", "0")],
        [("SPARROW_CORE_GC_STRESS", "0"), ("SPARROW_CORE_INTERPRET", "1")]]
    {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("main.ok");
        std::fs::write(&file, &program).unwrap();
        let trace = dir.join("destroys.txt");
        let mut child = tree::okkama()
            .args(["run", file.to_str().unwrap()])
            .env("WATCHED", &quiet)
            .env("SPARROW_CORE_CHECK_END", "1")
            .env("SPARROW_TRACE_DESTROY", &trace)
            .env("OKKAMA_DEV", "runtime")
            .env("OKKAMA_DEV_OUT", dir.join("dev"))
            .envs(variables)
            .stdout(std::fs::File::create(dir.join("stdout.txt")).unwrap())
            .stderr(std::fs::File::create(dir.join("stderr.txt")).unwrap())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break status;
            }
            if started.elapsed() > WATCHDOG {
                let _ = child.kill();
                let _ = child.wait();
                let _ = std::fs::remove_dir_all(&quiet);
                panic!("{shape} {variables:?}: the run waited for a task the end gave up (killed after {WATCHDOG:?})");
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let destroyed: Vec<String> = read("destroys.txt").lines().map(str::to_string).collect();
        let summary = read("dev/summary.txt");
        let stderr = read("stderr.txt");
        let report = stderr.split("okkama-dev:").next().unwrap_or_default().to_string();
        runs.push((status.code().unwrap_or(-1), read("stdout.txt"), report, destroyed, summary));
        let _ = std::fs::remove_dir_all(&dir);
    }
    let _ = std::fs::remove_dir_all(&quiet);
    let plain = runs.remove(0);
    for (config, run) in ["gc-stress", "interp"].into_iter().zip(&runs) {
        assert_eq!((run.0, &run.1, &run.2, &run.3), (plain.0, &plain.1, &plain.2, &plain.3), "{shape} {config}: {}", run.4);
    }
    let mut identities = plain.3.clone();
    identities.sort();
    identities.dedup();
    assert_eq!(identities.len(), plain.3.len(), "{shape}: an identity destroyed twice: {:?}", plain.3);
    assert!(!plain.4.contains("left owned at shutdown"), "{shape}: {}", plain.4);
    (plain.0, plain.1, plain.2, plain.3)
}

/// #1391: the shapes' common start: the reader that held both values was cancelled, the root closed `quick` (whose
/// plain destroy started the task the end gives up), then began `slow`'s async destroy.
const GIVEN_UP_START: &str = "lend ends\nmain ends\nclosing quick\nclosing slow\n";

/// #1391 (N1): an async destroy of the end stalls while a task the end gave up sleeps for a day (the `u5` probe of the
/// review, its sleep made a day long). The stall is reported at once, before that task's timer: the run ends with the
/// report (exit 1), each value destroyed once; the given-up task never wakes. Before, the report waited for the timer
/// (3.5 s instead of 0.5 s in the probe; here a day).
#[test]
fn a_stall_of_the_end_is_reported_without_waiting_for_a_given_up_tasks_timer() {
    let (status, stdout, stderr, destroyed) = given_up_waits("stall");
    assert_eq!((status, stdout.as_str()), (1, GIVEN_UP_START), "{stderr}");
    assert!(stderr.starts_with("RuntimeError: the end of the program cannot complete: no task can make progress\n"),
        "{stderr}");
    assert_eq!(stderr.matches("cannot complete").count(), 1, "{stderr}");
    assert_eq!(destroyed.len(), 2, "{destroyed:?}");
}

/// #1391 (N1): the same when the given-up task waits for I/O that never comes (a watch of a quiet directory). Before,
/// the run hung instead of reporting.
#[test]
fn a_stall_of_the_end_is_reported_while_a_given_up_task_waits_for_io_forever() {
    let (status, stdout, stderr, destroyed) = given_up_waits("watch_stall");
    assert_eq!((status, stdout.as_str()), (1, GIVEN_UP_START), "{stderr}");
    assert!(stderr.starts_with("RuntimeError: the end of the program cannot complete: no task can make progress\n"),
        "{stderr}");
    assert_eq!(stderr.matches("cannot complete").count(), 1, "{stderr}");
    assert_eq!(destroyed.len(), 2, "{destroyed:?}");
}

/// #1391 with #1315/#1318 and A2: when `main` fails, its report and exit status stay; the stall follows once as a
/// secondary, still without waiting for the given-up task's timer.
#[test]
fn a_stall_of_the_end_beside_a_given_up_tasks_timer_follows_mains_failure_once() {
    let (status, stdout, stderr, destroyed) = given_up_waits("stall_main_fails");
    assert_eq!((status, stdout.as_str()), (1, GIVEN_UP_START), "{stderr}");
    assert!(stderr.starts_with(concat!(
        "Refused: Refused.because(\"main gives up\")\n",
        "Secondary cleanup failure:\n  RuntimeError: the end of the program cannot complete: no task can make progress\n",
    )), "{stderr}");
    assert_eq!(stderr.matches("cannot complete").count(), 1, "{stderr}");
    // The report names main's failure once (its source line, quoted below the report, is not a report).
    assert_eq!(stderr.matches("Refused.because(\"main gives up\")\n").count(), 1, "{stderr}");
    assert_eq!(destroyed.len(), 2, "{destroyed:?}");
}

/// #1391, the control (F5 of the #1367 review): the end still waits for the timers of its own work while a given-up
/// task sleeps for a day. A task the destroy starts and awaits (`helper`) and a Future made before the end that the
/// destroy starts and awaits (`flush`) run after their timers; the destroy completes, once, and the run exits 0
/// without waiting for the given-up task.
#[test]
fn the_end_still_waits_for_the_timers_of_its_own_work_beside_a_given_up_task() {
    for (shape, ran) in [("helper", "helper runs\n"), ("flush", "flush runs\n")] {
        let (status, stdout, stderr, destroyed) = given_up_waits(shape);
        assert_eq!(status, 0, "{shape}: {stderr}");
        assert_eq!(stdout, format!("{GIVEN_UP_START}{ran}off: slow\n"), "{shape}: {stderr}");
        assert!(stderr.is_empty(), "{shape}: {stderr}");
        assert_eq!(destroyed.len(), 2, "{shape}: {destroyed:?}");
    }
}

/// #1411: a plain destroy at the end starts a task the end gives up, which awaits a shared Future and so starts it (a
/// timer); an older value's async destroy awaits the same Future before its timer fires (`early_end`) or after
/// (`late_end`). Either way the Future completes for the destroy and the run exits 0, as its twins in a scope of
/// `main` do; the given-up task is never resumed. Before, the end consumed the timer's wake of a frame that was not
/// its own then and dropped it: `late_end` was a false "the end of the program cannot complete", exit 1.
#[test]
fn the_end_keeps_the_wake_of_a_future_that_becomes_its_own() {
    for shape in ["early_end", "late_end"] {
        let (status, stdout, stderr, destroyed) = root_cleanup_shape("shared_wake.ok", shape);
        assert_eq!((status, stdout.as_str()), (0,
            "lend ends\nmain ends\nclosing quick\nclosing slow\nshared work done\nasync destroy joined 7\noff: slow 7\nhub off\n"),
            "{shape}: {stderr}");
        assert!(stderr.is_empty(), "{shape}: {stderr}");
        assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{shape}: {destroyed:?}");
    }
    for shape in ["early_scope", "late_scope"] {
        let (status, stdout, stderr, _) = root_cleanup_shape("shared_wake.ok", shape);
        assert_eq!((status, stdout.as_str()), (0, "lend ends\nclosing quick\nclosing slow\nshared work done\n\
            task of the plain destroy joined 7\nasync destroy joined 7\noff: slow 7\nhub off\nmain ends\n"), "{shape}: {stderr}");
    }
}

/// #1394: an async destroy at the end of the program awaits a recursion of async calls 200 deep with a timer at the
/// bottom, as `main` may: it completes, once, and the run exits 0 (before, a chain deeper than 61 calls was not the
/// end's work: a false "the end of the program cannot complete", exit 1). With `main` failing, `main`'s report and
/// exit status stay and the destroy still completes (#1315).
#[test]
fn an_async_destroy_at_the_end_awaits_a_deep_chain_of_calls() {
    for (shape, depth) in [("shallow", 3), ("deep", 200)] {
        let (status, stdout, stderr, destroyed) = root_cleanup_shape("deep_chain.ok", shape);
        assert_eq!((status, stdout.as_str()), (0, format!("lend ends\nmain ends\nclosing slow\noff: slow {depth}\n").as_str()),
            "{shape}: {stderr}");
        assert!(stderr.is_empty(), "{shape}: {stderr}");
        assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{shape}: {destroyed:?}");
    }
    let (status, stdout, stderr, destroyed) = root_cleanup_shape("deep_chain.ok", "deep_main_fails");
    assert_eq!((status, stdout.as_str()), (1, "lend ends\nmain ends\nclosing slow\noff: slow 200\n"), "{stderr}");
    assert!(stderr.starts_with("Refused: Refused.because(\"main gives up\")\n"), "{stderr}");
    assert!(!stderr.contains("cannot complete") && !stderr.contains("Secondary cleanup failure"), "{stderr}");
    assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{destroyed:?}");
}

/// #1396: `tests/root_cleanup/{file}` in `shape`, run once with `variables` and `SPARROW_CORE_STATS`: exit status, stdout,
/// the report (without the stats), and the frames the end's walks examined (`end walk steps`, 0 when it asked none).
fn end_walk_run(file: &str, shape: &str, variables: &[(&str, &str)]) -> (i32, String, String, u64) {
    let source = std::fs::read_to_string(tree::root().join("okkama-rs/crates/okkama-cli/tests/root_cleanup").join(file))
        .unwrap();
    let program = source.replace("Environment().text(\"SHAPE\")", &format!("\"{shape}\""));
    let dir = run_dir(&format!("end-walk-{}-{shape}", file.trim_end_matches(".ok")));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("main.ok");
    std::fs::write(&path, &program).unwrap();
    let output = tree::okkama()
        .args(["run", path.to_str().unwrap()])
        .env("SPARROW_CORE_STATS", "1")
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let steps = stderr
        .lines()
        .find_map(|line| line.trim().strip_suffix(sparrow_core::tasks::END_WALK_STEPS_STAT))
        .map_or(0, |count| count.trim().parse().unwrap());
    // The stats lines are counts right-aligned in 12 columns, then a name; the report is the other lines.
    let stat = |line: &str| line.get(..12).is_some_and(|count| count.trim().parse::<u64>().is_ok());
    let report = stderr.lines().filter(|line| !stat(line)).map(|line| format!("{line}\n")).collect();
    (output.status.code().unwrap_or(-1), String::from_utf8_lossy(&output.stdout).into_owned(), report, steps)
}

/// #1396: an async destroy at the end of the program unwinds a recursion 200, 4 000 and 16 000 calls deep (a timer at
/// the bottom), on both engines. The end asks for every frame it resumes; the frames its walks examine grow linearly
/// with the depth (the first frame walks the chain, each one above is found proven: about two per call), where they
/// grew as its square (16 000 deep: about 128 million, 1.8 s against 0.8 s in `main`). The same recursion in `main`
/// costs the end nothing. With the memo off (`SPARROW_CORE_END_MEMO=0`, the walk of #1394) the count is quadratic.
#[test]
fn unwinding_a_deep_chain_at_the_end_walks_a_linear_number_of_frames() {
    for engine in ["0", "1"] {
        let mut steps = Vec::new();
        for (shape, depth) in [("deep", 200u64), ("deep_4000", 4_000), ("deep_16000", 16_000)] {
            // The cross-check walks the rest of the chain at each memo hit (quadratic, not counted): up to 4 000 deep.
            let check = if depth <= 4_000 { "1" } else { "0" };
            let (status, stdout, report, walked) = end_walk_run("deep_chain.ok", shape,
                &[("SPARROW_CORE_INTERPRET", engine), ("SPARROW_CORE_CHECK_END", check)]);
            assert_eq!((status, stdout.as_str()), (0, format!("lend ends\nmain ends\nclosing slow\noff: slow {depth}\n").as_str()),
                "{shape}, interpreter {engine}: {report}");
            assert!(report.is_empty(), "{shape}, interpreter {engine}: {report}");
            assert!(walked >= depth && walked <= 3 * depth + 1_000, "{shape}, interpreter {engine}: {walked} steps");
            steps.push(walked);
        }
        // Four times as deep, at most 4.4 times the steps (it was 16 times).
        assert!(steps[2] * 10 <= steps[1] * 44, "interpreter {engine}: {steps:?}");
        for (shape, depth) in [("main_200", 200), ("main_4000", 4_000), ("main_16000", 16_000)] {
            let (status, stdout, report, walked) = end_walk_run("deep_chain.ok", shape, &[("SPARROW_CORE_INTERPRET", engine)]);
            assert_eq!((status, stdout.as_str()),
                (0, format!("main dove {depth}\nlend ends\nmain ends\nclosing slow\noff: slow 3\n").as_str()),
                "{shape}, interpreter {engine}: {report}");
            assert!(walked < 100, "{shape}, interpreter {engine}: the end walked {walked} frames");
        }
    }
    let (status, _, report, walked) = end_walk_run("deep_chain.ok", "deep_4000", &[("SPARROW_CORE_END_MEMO", "0")]);
    assert_eq!(status, 0, "{report}");
    assert!(walked >= 4_000 * 4_000 / 2, "without the memo: {walked} steps");
}

/// #1396: an async destroy unwinds a recursion 300 deep; halfway up, a waiter leaves a child that runs on (a cancelled
/// task, a `Within` whose deadline wins, a race a timer wins), while the levels above still wait; the destroy awaits
/// the child's other waiter at the end. At the end of the program (three engines, each memo hit checked by the full
/// walk) as in a scope of `main`: nothing stalls, the child completes once, and the memo of the end changes nothing
/// (the same run with it off).
#[test]
fn the_end_unwinds_a_deep_chain_while_a_waiter_leaves_a_running_child() {
    for (kind, left) in [("cancel", "waiter cancelled"), ("within", "within timed out"), ("race", "the timer won 5")] {
        let shape = format!("{kind}_end");
        let (status, stdout, stderr, destroyed) = root_cleanup_shape("leave_child.ok", &shape);
        let expected = format!("lend ends\nmain ends\nclosing slow\nat 150: {left}\nunwound 300\noff: slow 1200\n");
        assert_eq!((status, stdout.as_str()), (0, expected.as_str()), "{shape}: {stderr}");
        assert!(stderr.is_empty(), "{shape}: {stderr}");
        assert_eq!(destroyed.iter().filter(|line| line.starts_with("Slow ")).count(), 1, "{shape}: {destroyed:?}");
        let (status, off, report, _) = end_walk_run("leave_child.ok", &shape, &[("SPARROW_CORE_END_MEMO", "0")]);
        assert_eq!((status, off.as_str()), (0, expected.as_str()), "{shape} without the memo: {report}");
        let shape = format!("{kind}_scope");
        let (status, stdout, stderr, _) = root_cleanup_shape("leave_child.ok", &shape);
        assert_eq!((status, stdout.as_str()), (0,
            format!("lend ends\nclosing slow\nat 150: {left}\nunwound 300\noff: slow 1200\nmain ends\n").as_str()),
            "{shape}: {stderr}");
    }
}
