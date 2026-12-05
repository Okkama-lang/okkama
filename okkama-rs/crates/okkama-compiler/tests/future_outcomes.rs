//! #581 regression: unique temporary takes and shared cache borrows on Sparrow.
use okkama_compiler::{SourceFile, ir, lowering, syntax};
use std::path::PathBuf;

struct Stdlib(PathBuf);
impl lowering::ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<lowering::LoadedModule>, String> {
        let file = [self.0.join(format!("{path}.ok")), self.0.join("../t/support").join(format!("{path}.ok")),
            self.0.join("../conformance/harness/okkama").join(format!("{path}.ok"))]
            .into_iter().find(|file| file.is_file());
        let Some(file) = file else { return Ok(None); };
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let id = file.to_string_lossy().into_owned();
        let source = SourceFile::new(id.clone(), text).unwrap();
        let program = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
        Ok(Some(lowering::LoadedModule { id, source, program: syntax::prune::strip_test_items(program) }))
    }
}

fn compile(body: &str) -> okkama_sparrow::Program {
    let text = format!(r#"
        module app v1.0.0;
        import "async/atomic" take Atomic;
        import "async/event" take Event;
        import "async/channel" take Channel;
        import "async/collect" take AllFutures, FutureCompletions;
        import "async/scope" take FutureGroup, FutureScope, Supervising, FinishedFutureGroup;
        import "async/internal/discarding" take DiscardingFutureGroup;
        import "db/sqlite" take SqliteMemory;
        import "db/pool" take DbPreparedPool, PoolOptions;
        import "db/acquisition" take DbAcquiring, DbAcquisition;
        import "time/clock" take SystemClock;
        import "time/duration" take Duration;
        import "db/prepared" take Prepared;
        import "db/query" take Query;
        import "db/transaction" take TransactionOptions;
        object MemoryAcquiring does DbAcquiring {{
            MemoryAcquiring();
            async acquisition() is DbAcquisition {{
                let db = await SqliteMemory().connection();
                DbAcquisition(connection: db, preparation: db, transactions: db);
            }}
        }}
        object Res {{
            has name is string;
            has log is Atomic<string>;
            Res(:name, :log);
            label() is string {{ confirm log.value() == ""; name; }}
            destroy {{ log.replace(log.value() + name); }}
        }}
        enum Stop is Error = (now);
        object AsyncRes {{
            has name is string;
            has log is Atomic<string>;
            AsyncRes(:name, :log);
            async destroy {{ await Event(ready: true).wait(); log.replace(log.value() + name); }}
        }}
        object Bad {{
            has name is string;
            has log is Atomic<string>;
            Bad(:name, :log);
            destroy {{ log.replace(log.value() + name); throw Stop.now; }}
        }}
        object Holder {{
            has resource is Res;
            Holder(:resource);
            label() is string {{ resource.label(); }}
        }}
        // HttpServerPeer.run's acquisition/group/dispatch lifetime, without a
        // listener, sockets, native handles or an external server process.
        object Peer {{
            has waiting is Future<Res>;
            has group is FutureGroup<bool>;
            has ready, dispatch, done is Event;
            Peer(:waiting, :ready, :dispatch, :done) {{ group = FutureGroup(); }}
            start() is void {{ group.start(self.run()); }}
            async run() is bool {{
                defer done.set();
                let connections is FutureGroup<Res> = FutureGroup();
                connections.start(waiting);
                let available = [await waiting];
                ready.set();
                await dispatch.wait();
                confirm available[0].label() == "A";
                true;
            }}
        }}
        object Scoped {{
            has log is Atomic<string>;
            has gate, ready is Event;
            Scoped(:log, :gate, :ready);
            async run(group is Supervising<Res>) is int {{
                group.start(Work().delayed(Res(name: "A", log: log), gate));
                ready.set();
                7;
            }}
            async result(group is Supervising<Res>) is Res {{ Res(name: "A", log: log); }}
            async flushing(group is Supervising<AsyncRes>) is int {{
                group.start(Work().asynchronous("A", log));
                7;
            }}
            async flawed(group is Supervising<Bad>) is int {{
                group.start(Work().bad("A", log));
                7;
            }}
        }}
        // #1291: a DiscardingFutureGroup's children, started from a scope that ends while they run.
        enum Halt is Error = (first, second);
        object Lender {{
            Lender();
            start(group is DiscardingFutureGroup<Res>, name is string, log is Atomic<string>, gate is Event) is void {{
                group.start(Work().waiting(name, log, gate));
            }}
            halting(group is DiscardingFutureGroup<Res>, halt is Halt, gate is Event) is void {{
                group.start(self.halt(halt, gate));
            }}
            reading(group is DiscardingFutureGroup<Res>, lamp is Res, log is Atomic<string>, gate is Event) is void {{
                group.start(self.read(lamp, log, gate));
            }}
            async halt(halt is Halt, gate is Event) is Res {{ await gate.wait(); throw halt; }}
            async read(lamp is Res, log is Atomic<string>, gate is Event) is Res {{
                await gate.wait(); lamp.label(); Res(name: "C", log: log);
            }}
            async step(gate is Event, done is Event, log is Atomic<string>) is Res {{
                await gate.wait(); done.set(); Res(name: "", log: log);
            }}
            async pause() is void {{ await SystemClock().wait(Duration(seconds: rat(1, 1000))); }}
            async quick(lamp is Res, log is Atomic<string>) is Res {{ lamp.label(); Res(name: "C", log: log); }}
            async waits(group is DiscardingFutureGroup<Res>, done is Event) is void {{ await group.wait(); done.set(); }}
        }}
        // HttpServerPeer's shape (#1291): its work in a group of its own and in its server's discarding group.
        object Shared {{
            has group is FutureGroup<bool>;
            has gate is Event;
            Shared(:gate) {{ group = FutureGroup(); }}
            start(all is DiscardingFutureGroup<bool>) is void {{ let work = self.run(); group.start(work); all.start(work); }}
            async run() is bool {{ await gate.wait(); true; }}
            async settled() is bool {{ await group.wait(); true; }}
        }}
        object Orphaned {{
            has group is FutureGroup<Res>;
            has gate is Event;
            has log is Atomic<string>;
            Orphaned(:gate, :log) {{ group = FutureGroup(); }}
            start(all is DiscardingFutureGroup<Res>) is void {{ let work = self.run(); all.start(work); group.start(work); }}
            async run() is Res {{ await gate.wait(); Res(name: "W", log: log); }}
        }}
        object Work {{
            Work();
            observe(value is Res) is void {{ value.label(); }}
            count(values is @int) is void {{ confirm values.size() == 137; }}
            async opening(gate is Event, ready is Event) is void {{ await ready.wait(); gate.set(); }}
            async server(log is Atomic<string>) is Holder {{
                let listener = await self.make("A", log);
                Holder(resource: listener);
            }}
            async serve(server is Holder) is void {{ server.label(); }}
            start(group is FutureGroup<Res>, log is Atomic<string>) is void {{
                group.start(self.make("A", log));
            }}
            group(log is Atomic<string>) is FutureGroup<Res> {{
                let group is FutureGroup<Res> = FutureGroup();
                self.start(group, log);
                group;
            }}
            async delayed(value is Res, gate is Event) is Res {{ await gate.wait(); value.label(); value; }}
            async listen(log is Atomic<string>) is void {{ await self.serve(await self.server(log)); }}
            future(log is Atomic<string>) is Future<Res> {{ self.make("A", log); }}
            async make(name is string, log is Atomic<string>) is Res {{ Res(name: name, log: log); }}
            async borrow(value is Res) is Res {{ value; }}
            async waiting(name is string, log is Atomic<string>, gate is Event) is Res {{
                await gate.wait(); Res(name: name, log: log);
            }}
            async nested(log is Atomic<string>) is Future<Res> {{ self.make("N", log); }}
            async shared(log is Atomic<string>) is Res {{
                let future = self.make("A", log);
                let aliases = [future, future];
                await aliases.item(0); await aliases.item(1);
            }}
            async asynchronous(name is string, log is Atomic<string>) is AsyncRes {{ AsyncRes(name: name, log: log); }}
            async bad(name is string, log is Atomic<string>) is Bad {{ Bad(name: name, log: log); }}
            async failed() is Res {{ throw Stop.now; }}
            async receive(channel is Channel<Res>) is Res {{ await channel.receiving().item(); }}
        }}
        async main() is int {{
            let log = Atomic("");
            {body}
            0;
        }}
    "#);
    let source = SourceFile::new("future-outcomes.ok", text).unwrap();
    compile_source(&source)
}

fn compile_source(source: &SourceFile) -> okkama_sparrow::Program {
    let program = syntax::parse(source, &syntax::ParseOptions::default()).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../std");
    let module = lowering::lower_linked(&program, source.name(), &mut Stdlib(root)).unwrap();
    ir::verify(&module).unwrap();
    okkama_compiler::codegen::sparrow::generate(&module).unwrap()
}

fn run(program: &okkama_sparrow::Program) -> Result<i64, sparrow_core::Error> {
    sparrow_core::run(okkama_sparrow::encode(program).unwrap())
}

fn check(body: &str) {
    let program = compile(body);
    match sparrow_core::run_reported(okkama_sparrow::encode(&program).unwrap(), Vec::new(), Vec::new()).unwrap() {
        Ok(value) => assert_eq!(value, 0),
        Err((error, uncaught)) => panic!("{error}; {uncaught:?}"),
    }
}

#[test]
fn future_outcome_nested_awaiters_borrow() {
    check(r#"
        {
            let future = Work().make("A", log);
            { let value = await future; confirm value.label() == "A"; }
            confirm log.value() == "";
            { (await future).label(); }
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_discarded_temporary_and_same_scope_track() {
    check(r#"
        { await Work().make("A", log); confirm log.value() == ""; }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_unique_bound_result_escapes_binding_scope() {
    check(r#"
        {
            let value = if true {
                let future = Work().make("A", log);
                await future;
            } else { Res(name: "wrong", log: log); };
            confirm value.label() == "A";
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_shared_local_cache_rehomes_only_at_escape() {
    check(r#"
        {
            let value = if true {
                let future = Work().make("A", log);
                let aliases = [future, future];
                { (await aliases.item(0)).label(); }
                confirm log.value() == "";
                await aliases.item(1);
            } else { Res(name: "wrong", log: log); };
            confirm value.label() == "A";
        }
        confirm log.value() == "A";
        log.replace("");
        {
            let inner = if true {
                let outer = Work().nested(log);
                let aliases = [outer, outer];
                await aliases.item(0);
            } else { Work().make("wrong", log); };
            { (await inner).label(); }
            { (await inner).label(); }
            confirm log.value() == "";
        }
        confirm log.value() == "N";
    "#);
}

#[test]
fn future_outcome_rehomed_shared_cache_has_no_fresh_call_admission() {
    check(r#"
        {
            Work().observe(await Work().shared(log));
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_escaping_future_keeps_cache() {
    check(r#"
        {
            let future = if true {
                let inner = Work().make("A", log);
                { (await inner).label(); }
                inner;
            } else { Work().make("wrong", log); };
            confirm log.value() == "";
            (await future).label();
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_global_creation_order() {
    check(r#"
        {
            let b = Work().make("B", log);
            let a = Work().make("A", log);
            await a;
            let c = Res(name: "C", log: log);
            await b;
            confirm log.value() == "";
        }
        confirm log.value() == "BCA";
    "#);
}

#[test]
fn future_outcome_borrowed_input_keeps_original_owner() {
    check(r#"
        {
            let resource = Res(name: "A", log: log);
            {
                let a = Work().borrow(resource);
                let b = Work().borrow(resource);
                await a; await b;
            }
            confirm log.value() == "";
            resource.label();
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_nested_future_owned_transitively() {
    check(r#"
        {
            let outer = Work().nested(log);
            { let inner = await outer; (await inner).label(); }
            confirm log.value() == "";
        }
        confirm log.value() == "N";
    "#);
}

#[test]
fn future_outcome_suspended_await_and_cached_failure() {
    check(r#"
        {
            let gate = Event();
            let future = spawn Work().waiting("A", log, gate);
            gate.set();
            { (await future).label(); }
            { (await future).label(); }
            let failed = Work().failed();
            try { await failed; } catch e is Stop { e.text(); }
            try { await failed; } catch e is Stop { e.text(); }
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_all_futures_duplicates_and_nested_consumers() {
    check(r#"
        {
            let collector is AllFutures<Res> = AllFutures(origins: [Work().make("A", log), Work().make("B", log)]);
            { let results = await collector.results(); results.item(0).label(); }
            confirm log.value() == "";
            { let results = await collector.results(); results.item(1).label(); }
            confirm log.value() == "";
        }
        confirm log.value() == "BA";
        log.replace("");
        {
            let a = Work().make("A", log);
            let b = Work().make("B", log);
            {
                let collector is AllFutures<Res> = AllFutures(origins: [a, b, a]);
                let results = await collector.results();
                results.item(0).label(); results.item(2).label();
            }
            confirm log.value() == "";
        }
        confirm log.value() == "BA";
    "#);
}

#[test]
fn future_outcome_completions_duplicates_preserve_identity() {
    check(r#"
        {
            let first_gate = Event();
            let second_gate = Event();
            let a = Work().waiting("A", log, first_gate);
            let b = Work().waiting("B", log, second_gate);
            let stream is FutureCompletions<Res> = FutureCompletions(origins: [a, b, a]);
            first_gate.set();
            { let first = await stream.completion(); (await first).label(); }
            confirm log.value() == "";
            { let duplicate = await stream.completion(); (await duplicate).label(); }
            confirm log.value() == "";
            second_gate.set();
            { let second = await stream.completion(); (await second).label(); }
            confirm log.value() == "";
        }
        confirm log.value() == "BA";
    "#);
}

#[test]
fn future_outcome_async_destroy_order() {
    check(r#"
        {
            let a = Work().asynchronous("A", log);
            let b = Work().asynchronous("B", log);
            { await a; await b; }
            confirm log.value() == "";
        }
        confirm log.value() == "BA";
    "#);
}

#[test]
fn future_outcome_cleanup_failure_does_not_repeat_or_skip() {
    check(r#"
        try {
            let a = Work().bad("A", log);
            let b = Work().bad("B", log);
            { await a; await b; }
            confirm log.value() == "";
        } catch e is Stop { e.text(); }
        confirm log.value() == "BA";
    "#);
}

#[test]
fn future_outcome_temporary_collector_owns_inputs() {
    check(r#"
        {
            let results = await AllFutures(origins: [Work().make("A", log), Work().make("B", log)]).results();
            results.item(0).label(); results.item(1).label();
            confirm log.value() == "";
        }
        confirm log.value() == "BA";
    "#);
}

#[test]
fn future_outcome_returned_channel_take_escapes_helper() {
    check(r#"
        {
            let channel is Channel<Res> = Channel(capacity: 1);
            await channel.sending().send(Res(name: "R", log: log));
            { let value = await Work().receive(channel); confirm value.label() == "R"; }
            confirm log.value() == "R";
            channel.sending().close();
        }
        confirm log.value() == "R";
    "#);
}

#[test]
fn future_outcome_escaping_collector_future_retains_fresh_receiver() {
    check(r#"
        {
            let future = if true {
                let collector is AllFutures<Res> = AllFutures(origins: [Work().make("A", log), Work().make("B", log)]);
                collector.results();
            } else { AllFutures(origins: [Work().make("wrong", log)]).results(); };
            let results = await future;
            results.item(0).label(); results.item(1).label();
        }
        confirm log.value() == "BA";
        log.replace("");
        {
            let future = if true {
                let collector is AllFutures<Res> = AllFutures(origins: [Work().make("A", log), Work().make("B", log)]);
                let result = collector.results();
                await result;
                result;
            } else { AllFutures(origins: [Work().make("wrong", log)]).results(); };
            confirm log.value() == "";
            let results = await future;
            results.item(0).label(); results.item(1).label();
        }
        confirm log.value() == "BA";
    "#);
}

#[test]
fn future_outcome_temporary_take_escapes_producer_and_binding_scope() {
    check(r#"
        {
            let value = if true { await Work().make("A", log); }
                else { await Work().make("wrong", log); };
            confirm value.label() == "A";
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_bound_once_stays_at_original_boundary() {
    check(r#"
        {
            let future = Work().make("A", log);
            { let value = await future; confirm value.label() == "A"; }
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_spawned_binding_keeps_original_boundary() {
    check(r#"
        {
            let future = spawn Work().make("A", log);
            { Work().observe(await future); }
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_binding_moved_out_of_closed_block_uses_live_home() {
    check(r#"
        {
            let future = if true { let inner = Work().make("A", log); inner; }
                else { panic "unreachable"; };
            { Work().observe(await future); }
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_temporary_take_borrowed_input_keeps_owner() {
    check(r#"
        {
            let resource = Res(name: "A", log: log);
            { let value = await Work().borrow(resource); confirm value.label() == "A"; }
            confirm resource.label() == "A";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_taken_argument_has_fresh_call_cleanup() {
    check(r#"
        Work().observe(await Work().make("A", log));
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_suspended_temporary_take() {
    check(r#"
        {
            let gate = Event();
            let ready = Event();
            spawn Work().opening(gate, ready);
            ready.set();
            let value = if true { await Work().waiting("A", log, gate); }
                else { await Work().make("wrong", log); };
            confirm value.label() == "A";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_suspension_does_not_publish_dead_registers() {
    check(r#"
        let gate = Event(); let ready = Event();
        spawn Work().opening(gate, ready);
        Work().count((0..137).map()->index { index; });
        // Event.set's safepoint can reclaim the now-dead large array before
        // await saves the continuation. Its old register must not be saved.
        ready.set();
        await gate.wait();
    "#);
}

#[test]
fn future_outcome_temporary_async_destroy_and_failure_cleanup() {
    check(r#"
        { await Work().asynchronous("A", log); confirm log.value() == ""; }
        confirm log.value() == "A";
        log.replace("");
        try { await Work().bad("B", log); confirm log.value() == ""; }
            catch e is Stop { e.text(); }
        confirm log.value() == "B";
        try { await Work().failed(); } catch e is Stop { e.text(); }
        confirm log.value() == "B";
    "#);
}

#[test]
fn future_outcome_sqlite_temporary_connection_survives_helper() {
    check(r#"
        let db = await SqliteMemory().connection();
        defer await db.settled();
        defer db.close();
        await db.execution("CREATE TABLE t(n INTEGER)");
        await db.execution("INSERT INTO t VALUES (42)");
        let row = await db.query("SELECT n FROM t").one();
        confirm row.int("n") == 42;
    "#);
}

#[test]
fn future_outcome_group_and_collection_aliases_borrow() {
    check(r#"
        {
            let future = Work().make("A", log);
            let group is FutureGroup<Res> = FutureGroup();
            group.start(future);
            group.start(future);
            let futures = [future, future];
            { (await futures.item(0)).label(); }
            { (await future).label(); }
            await group.wait();
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_group_keeps_registered_future_after_start_returns() {
    check(r#"
        {
            let group is FutureGroup<Res> = FutureGroup();
            Work().start(group, log);
            confirm log.value() == "";
            await group.wait();
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_group_keeps_bound_future_after_lexical_owner_exits() {
    check(r#"
        {
            let group is FutureGroup<Res> = FutureGroup();
            {
                let future = Work().make("A", log);
                group.start(future);
                group.start(future);
            }
            confirm log.value() == "";
            await group.wait();
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_bound_future_outlives_inner_group() {
    check(r#"
        {
            let future = Work().make("A", log);
            {
                let group is FutureGroup<Res> = FutureGroup();
                group.start(future);
                await group.wait();
            }
            confirm (await future).label() == "A";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_multiple_groups_keep_one_cache_until_last_owner() {
    check(r#"
        {
            let remaining is FutureGroup<Res> = FutureGroup();
            {
                let first is FutureGroup<Res> = FutureGroup();
                { let future = Work().make("A", log); first.start(future); remaining.start(future); }
                await first.wait();
                confirm log.value() == "";
            }
            confirm log.value() == "";
            await remaining.wait();
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_returned_group_keeps_hidden_registrations() {
    check(r#"
        {
            let group = Work().group(log);
            confirm log.value() == "";
            await group.wait();
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_group_final_owner_awaits_async_outcome_cleanup() {
    check(r#"
        {
            let group is FutureGroup<AsyncRes> = FutureGroup();
            group.start(Work().asynchronous("A", log));
            await group.wait();
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_group_transfers_retained_inputs_with_running_future() {
    check(r#"
        {
            let group is FutureGroup<Res> = FutureGroup();
            let gate = Event();
            {
                let future = Work().delayed(Res(name: "A", log: log), gate);
                group.start(future);
            }
            confirm log.value() == "";
            gate.set();
            await group.wait();
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_scope_owns_group_until_children_settle() {
    check(r#"
        let gate = Event(); let ready = Event();
        spawn Work().opening(gate, ready);
        let scope is FutureScope<Res, int> = FutureScope(action: Scoped(log: log, gate: gate, ready: ready).run);
        confirm await scope.outcome() == 7;
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_scope_publishes_body_result_and_awaits_child_cleanup() {
    check(r#"
        {
            let action = Scoped(log: log, gate: Event(), ready: Event());
            let scope is FutureScope<Res, Res> = FutureScope(action: action.result);
            let value = await scope.outcome();
            confirm value.label() == "A";
        }
        confirm log.value() == "A" else panic "body scope log: " + log.value();
        log.replace("");
        let action = Scoped(log: log, gate: Event(), ready: Event());
        let scope is FutureScope<AsyncRes, int> = FutureScope(action: action.flushing);
        confirm await scope.outcome() == 7;
        confirm log.value() == "A" else panic "async scope log: " + log.value();
    "#);
}

#[test]
fn future_outcome_scope_cancellation_and_cleanup_failure_release_once() {
    check(r#"
        {
            let ready = Event();
            let action = Scoped(log: log, gate: Event(), ready: ready);
            let scope is FutureScope<Res, int> = FutureScope(action: action.run);
            let start is async () is int = scope.outcome;
            let pending = spawn start();
            await ready.wait();
            pending.cancel();
            try { await pending; } catch e is Cancelled { e.text(); }
            confirm log.value() == "A";
        }
        log.replace("");
        let action = Scoped(log: log, gate: Event(), ready: Event());
        let scope is FutureScope<Bad, int> = FutureScope(action: action.flawed);
        let pending = scope.outcome();
        try { await pending; } catch e is Stop { e.text(); }
        try { await pending; } catch e is Stop { e.text(); }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_accepted_connection_survives_peer_start_and_dispatch() {
    check(r#"
        let ready = Event(); let dispatch = Event(); let done = Event();
        {
            let peer = Peer(waiting: Work().make("A", log), ready: ready, dispatch: dispatch, done: done);
            peer.start();
            await ready.wait();
        }
        confirm log.value() == "";
        dispatch.set();
        await done.wait();
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_sqlite_throughput_lifetime_in_process() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../conformance/cases/L11-protocols-and-persistence/sqlite.throughput-lifetime/main.ok");
    let source = SourceFile::new(path.to_string_lossy(), std::fs::read_to_string(&path).unwrap()).unwrap();
    let program = compile_source(&source);
    let bytes = okkama_sparrow::encode(&program).unwrap();
    let limits = sparrow_core::budget::Limits { steps: Some(10_000_000), ..Default::default() };
    assert_eq!(sparrow_core::run_limited(bytes, Vec::new(), false, Vec::new(), limits).unwrap(), 0);
}

#[test]
fn future_outcome_web_server_listener_model() {
    check(r#"
        {
            let server = await Work().server(log);
            confirm server.label() == "A";
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_server_as_awaited_argument() {
    check("await Work().listen(log); confirm log.value() == \"A\";");
}

#[test]
fn future_outcome_plain_helper_returns_unique_future() {
    check(r#"
        { let value = if true { await Work().future(log); } else { await Work().make("wrong", log); };
          confirm value.label() == "A"; }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_async_helper_returns_unique_future() {
    check(r#"
        {
            let value = if true { await (await Work().nested(log)); }
                else { await Work().make("wrong", log); };
            confirm value.label() == "N";
        }
        confirm log.value() == "N";
    "#);
}

#[test]
fn future_outcome_prepared_pool_lease_survives_factory() {
    check(r#"
        let pool = DbPreparedPool(origin: MemoryAcquiring(),
            options: PoolOptions(minimum: 0, maximum: 1, idle_timeout: Duration(seconds: 30.rat()),
                lifetime: Duration(seconds: 60.rat()), acquisition_timeout: Duration(seconds: 5.rat())),
            clock: SystemClock());
        defer await pool.settled(); defer pool.close();
        let lease = await pool.connection();
        await lease.execution("CREATE TABLE t(n INTEGER)");
        await lease.execution("INSERT INTO t VALUES (42)");
        confirm (await lease.query("SELECT n FROM t").one()).int("n") == 42;
        let lookup = await Prepared(origin: lease, text: "SELECT n FROM t").statement();
        confirm (await Query(lookup, []).one()).int("n") == 42;
        confirm (await Query(lookup, []).one()).int("n") == 42;
        lookup.close();
        let transaction = await lease.transaction(TransactionOptions());
        await transaction.execution("INSERT INTO t VALUES (99)");
        lease.close(); await pool.settled();
        let reused = await pool.connection();
        confirm (await reused.query("SELECT count(*) AS n FROM t").one()).int("n") == 1;
        reused.close(); await pool.settled();
    "#);
}

/// These two failing gate modules use files and in-memory HTTP messages only:
/// no sockets, servers, subprocesses or conformance harness are started.
#[test]
fn future_outcome_std_static_and_compression_in_process() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../std");
    for name in ["http/static", "web/around"] {
        let path = root.join(format!("{name}.ok"));
        let source = SourceFile::new(path.to_string_lossy(), std::fs::read_to_string(&path).unwrap()).unwrap();
        let parsed = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
        let program = syntax::prune::desugar_test_items(parsed);
        let (module, _) = lowering::lower_linked_tests(
            &[lowering::RootFile { program: &program, source: &source }], &mut Stdlib(root.clone()),
        ).unwrap();
        ir::verify(&module).unwrap();
        let bytes = okkama_sparrow::encode(&okkama_compiler::codegen::sparrow::generate(&module).unwrap()).unwrap();
        assert!(sparrow_core::run_tests(bytes, Box::new(std::io::stdout())).unwrap(), "{name}");
    }
}

#[test]
fn future_outcome_action_value_temporary_take() {
    check(r#"
        {
            let action is async (string, Atomic<string>) is Res = Work().make;
            let value = if true { await action("A", log); }
                else { await Work().make("wrong", log); };
            confirm value.label() == "A";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_bound_argument_borrows_at_call_boundary() {
    check(r#"
        {
            let future = Work().make("A", log);
            { Work().observe(await future); }
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

#[test]
fn future_outcome_modified_corpus_expectations() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../tests/ownership-corpus");
    for name in ["async-results", "channel-transfer"] {
        let path = root.join(format!("{name}.ok"));
        let source = SourceFile::new(path.to_string_lossy(), std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(run(&compile_source(&source)).unwrap(), 0, "{name}");
    }
}

/// A bound `await` adopts its result once (#999): the binding's own adopt is not repeated by the
/// take-extraction pass, and an awaited temporary's result is not tracked right before the binding adopts it
/// (#1044). Counted with the IR passes off, where nothing else removes a repeat, and on.
#[test]
fn a_bound_await_result_is_adopted_once() {
    let text = r#"
        module awaits v1.0.0;
        object Res { has n is int; Res(:n); read() is int { n; } destroy { } }
        object Maker {
            Maker();
            async make(n is int) is Res { Res(n: n); }
            later(n is int) is Future<Res> { self.make(n); }
            async twice() is int {
                let a = await self.make(1);
                let f = self.make(2);
                let b = await f;
                let c = await self.later(3);
                a.read() + b.read() + c.read();
            }
        }
        async main() is int { await Maker().twice(); }
    "#;
    let source = SourceFile::new("awaits.ok", text).unwrap();
    let program = syntax::parse(&source, &syntax::ParseOptions::default()).unwrap();
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../std");
    for passes in ["none", "all"] {
        let module = lowering::with_passes(passes, || lowering::lower_linked(&program, source.name(), &mut Stdlib(root.clone())).unwrap());
        ir::verify(&module).unwrap();
        let twice = module.functions.iter().find(|function| function.symbol.contains("twice")).expect("Maker.twice");
        let text = ir::print::function_text(&module, twice);
        let taken: Vec<_> = twice.blocks.iter().flat_map(|block| &block.insts)
            .filter(|inst| matches!(inst.kind, ir::InstKind::AwaitTake(_))).filter_map(|inst| inst.result).collect();
        for block in &twice.blocks {
            for pair in block.insts.windows(2) {
                let same = matches!((&pair[0].kind, &pair[1].kind),
                    (ir::InstKind::RegionAdopt { region: r1, value: v1 }, ir::InstKind::RegionAdopt { region: r2, value: v2 })
                        if r1 == r2 && v1 == v2);
                assert!(!same, "{passes}: a repeated region.adopt in {text}");
                let retracked = matches!((&pair[0].kind, &pair[1].kind),
                    (ir::InstKind::RegionTrack { region: r1, value: v1 }, ir::InstKind::RegionAdopt { region: r2, value: v2 })
                        if r1 == r2 && v1 == v2 && taken.contains(v1));
                assert!(!retracked, "{passes}: an awaited result tracked, then adopted in {text}");
            }
        }
        if passes == "none" {
            // Every result is adopted once and never tracked: an async call's (`a`), a bound Future's (`b`) and a
            // fresh Future's from a plain factory (`c`), which the take-extraction pass turns into `await.take`.
            assert_eq!(taken.len(), 3, "{text}");
            for value in taken {
                let ops: Vec<_> = twice.blocks.iter().flat_map(|block| &block.insts).filter_map(|inst| match inst.kind {
                    ir::InstKind::RegionAdopt { value: v, .. } if v == value => Some("adopt"),
                    ir::InstKind::RegionTrack { value: v, .. } if v == value => Some("track"),
                    _ => None,
                }).collect();
                assert_eq!(ops, ["adopt"], "{value}: {text}");
            }
        }
    }
}

/// #1291: a DiscardingFutureGroup closes a child that finishes with no waiter between turns: its result is destroyed
/// then, while the group is still open, not when the group closes (a FutureGroup keeps it to its close).
#[test]
fn discarding_group_destroys_a_result_when_the_child_finishes() {
    check(r#"
        {
            let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
            let gate = Event();
            Lender().start(group, "A", log, gate);
            confirm log.value() == "";
            gate.set();
            await Lender().pause();
            confirm log.value() == "A";
            confirm group.active() == 0;
            await group.wait();
        }
        confirm log.value() == "A";
    "#);
}

/// #1291: failures stay listed and `wait()` throws the first in registration order, as a FutureGroup's; a failing
/// child does not cancel its siblings, and the successful ones are let go meanwhile.
#[test]
fn discarding_group_reports_failures_in_registration_order_without_cancelling_siblings() {
    check(r#"
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        let one = Event();
        let two = Event();
        let three = Event();
        Lender().halting(group, Halt.first, one);
        Lender().start(group, "B", log, three);
        Lender().halting(group, Halt.second, two);
        two.set();
        await Lender().pause();
        one.set();
        await Lender().pause();
        confirm group.active() == 1;
        three.set();
        await Lender().pause();
        confirm log.value() == "B";
        let caught = try { await group.wait(); "none"; } catch e is Halt { if e == Halt.first { "first"; } else { "second"; } };
        confirm caught == "first";
    "#);
}

/// #1291: `cancel()` then `wait()`: the children the group cancelled are let go like finished ones, nothing is
/// thrown, and a start after it throws FinishedFutureGroup.
#[test]
fn discarding_group_cancel_then_wait() {
    check(r#"
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        let never = Event();
        Lender().start(group, "A", log, never);
        Lender().start(group, "B", log, never);
        confirm group.active() == 2;
        group.cancel();
        await group.wait();
        confirm group.active() == 0;
        let late = try { group.start(Work().make("C", log)); "started"; } catch e is FinishedFutureGroup { "finished"; };
        confirm late == "finished";
    "#);
}

/// #1291: after `wait()` the group is sealed: a start throws FinishedFutureGroup, also for a child it let go.
#[test]
fn discarding_group_start_after_wait_throws() {
    check(r#"
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        let gate = Event();
        let child = Work().waiting("A", log, gate);
        group.start(child);
        gate.set();
        await Lender().pause();
        await group.wait();
        let again = try { group.start(child); "started"; } catch e is FinishedFutureGroup { "finished"; };
        confirm again == "finished";
    "#);
}

/// #1291: a child someone awaits when it finishes is delivered to that awaiter, its result intact; a child its
/// lexical owner still holds is only unlisted, and that owner destroys its result once, at its close.
#[test]
fn discarding_group_delivers_an_awaited_child() {
    check(r#"
        {
            let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
            let gate = Event();
            let child = Work().waiting("A", log, gate);
            group.start(child);
            gate.set();
            let value = await child;
            confirm value.label() == "A";
            await Lender().pause();
            confirm log.value() == "";
            confirm (await child).label() == "A";
            await group.wait();
            confirm log.value() == "";
        }
        confirm log.value() == "A";
    "#);
}

/// #1291 with #1252: a value a running child borrows from an outer block is pinned while the child runs; once the
/// child has finished, the block destroys it at its own close. The child's result goes first (let go when the child
/// finishes), the lamp at its block's close, both before the group closes ("CL"; a FutureGroup gives "LC").
#[test]
fn discarding_group_child_leaves_a_lent_value_to_its_owner() {
    check(r#"
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        let gate = Event();
        {
            let lamp = Res(name: "L", log: log);
            Lender().reading(group, lamp, log, gate);
            gate.set();
            await Lender().pause();
            confirm log.value() == "C";
        }
        confirm log.value() == "CL";
        await group.wait();
        confirm log.value() == "CL";
    "#);
}

/// #1291: a child the group lets go while `wait()` is waiting for an earlier one is settled for that wait (it no
/// longer waits for a closed child).
#[test]
fn discarding_group_wait_treats_a_child_let_go_as_settled() {
    check(r#"
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        let first = Event();
        let second = Event();
        let done = Event();
        Lender().start(group, "A", log, first);
        Lender().start(group, "B", log, second);
        spawn Lender().waits(group, done);
        second.set();
        await Lender().pause();
        confirm log.value() == "B";
        first.set();
        await done.wait();
        confirm group.active() == 0;
    "#);
}

/// #1291: a child that finished with no waiter while the scope that made it holds it is closed by that scope when it
/// ends, with what it reaches of the scope: it is not handed to the group, which would keep that until it closes.
#[test]
fn discarding_group_child_finished_in_its_scope_closes_with_it() {
    check(r#"
        let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        {
            let lamp = Res(name: "L", log: log);
            group.start(Lender().quick(lamp, log));
            confirm log.value() == "";
        }
        confirm log.value() == "CL";
        await group.wait();
        confirm log.value() == "CL";
    "#);
}

/// #1291: a finished child its lexical owner still holds is only unlisted: the owner can still await it, and destroys
/// its result once, when it closes.
#[test]
fn discarding_group_leaves_a_held_child_to_its_owner() {
    check(r#"
        {
            let group is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
            let gate = Event();
            let child = Work().waiting("A", log, gate);
            group.start(child);
            gate.set();
            await Lender().pause();
            confirm log.value() == "";
            confirm (await child).label() == "A";
            await group.wait();
        }
        confirm log.value() == "A";
    "#);
}

/// #1291: a child also listed in a FutureGroup whose owner has closed (the server's peer, kept on a list) is let go
/// and closed by its discarding group; that FutureGroup's wait still finishes, counting it as settled.
#[test]
fn discarding_group_child_also_in_a_closed_future_group() {
    check(r#"
        let all is DiscardingFutureGroup<bool> = DiscardingFutureGroup();
        let gate = Event();
        let nothing is @Shared = [];
        let kept = Atomic(nothing);
        {
            let shared = Shared(gate: gate);
            shared.start(all);
            kept.replace([shared]);
        }
        gate.set();
        await Lender().pause();
        confirm await kept.value()[0].settled();
        await all.wait();
    "#);
}

/// #1291: a child a live discarding group holds is not detached to the root when it is also started in a group whose
/// owner has closed (#817's orphan start): the discarding group keeps it and lets it go when it finishes.
#[test]
fn discarding_group_keeps_a_child_a_closed_group_would_orphan() {
    check(r#"
        let all is DiscardingFutureGroup<Res> = DiscardingFutureGroup();
        let gate = Event();
        let nothing is @Orphaned = [];
        let kept = Atomic(nothing);
        {
            let orphaned = Orphaned(gate: gate, log: log);
            kept.replace([orphaned]);
        }
        kept.value()[0].start(all);
        gate.set();
        await Lender().pause();
        confirm log.value() == "W";
        await all.wait();
    "#);
}
