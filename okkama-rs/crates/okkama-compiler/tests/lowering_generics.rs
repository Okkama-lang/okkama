//! Generics (§6.5, OIR-1 §10): мономорфизация шаблонов в экземпляры,
//! вывод аргументов типа и диагностика в формате Perl-интерпретатора.

use okkama_compiler::SourceFile;
use okkama_compiler::ir;
use okkama_compiler::lowering::{LoweringError, lower_program};
use okkama_compiler::syntax::{self, ParseOptions, prune};

fn lower(text: &str) -> Result<ir::Module, LoweringError> {
    let source = SourceFile::new("test.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    lower_program(&prune::strip_test_items(program))
}

const BOX: &str = "module app v1.0.0; \
    object Box<T> { has value is T; Box(:value); get() is T { value; } }";

#[test]
fn each_specialization_is_one_object_with_its_own_functions() {
    let module = lower(&format!(
        "{BOX} main() is int {{ let a = Box(value: 7); let b is Box<@int> = Box(value: []); \
         let c = Box(value: 8); a.get() + b.get().size() + c.get(); }}"
    ))
    .expect("lowering succeeds");
    ir::verify(&module).expect("valid IR");
    let names: Vec<&str> = module
        .objects
        .iter()
        .map(|object| object.name.as_str())
        .collect();
    // `Box(value: 8)` — тот же экземпляр `Box<int>`, что и `a`.
    assert_eq!(names, ["Box<int>", "Box<@int>"]);
    let text = module.to_string();
    for expected in [
        "func @Box<int>.get(%0: Box<int>) -> int [method Box<int>]",
        "func @Box<@int>.new#0(%0: array<int>) -> Box<@int> [ctor Box<@int>]",
        // `[]` получает тип параметра конструктора сразу (§6.5).
        "array<int> = array.new []",
    ] {
        assert!(text.contains(expected), "{expected} in\n{text}");
    }
}

#[test]
fn generic_rule_violations_use_the_interpreter_texts() {
    for (text, expected) in [
        (
            format!("{BOX} main() is int {{ let p = Box(value: []); 0; }}"),
            "Cannot infer generic parameter \"T\" for object \"Box\"",
        ),
        (
            format!("{BOX} main() is int {{ let x is Box<int, int> = Box(value: 1); 0; }}"),
            "Generic type \"Box\" expects 1 type argument(s), got 2",
        ),
        (
            format!("{BOX} object Coin {{ Coin(); }} main() is int {{ let c is Coin<int> = Coin(); 0; }}"),
            "Type \"Coin\" is not generic and cannot accept type arguments",
        ),
        (
            "module app v1.0.0; object Same<T> { has a is T; has b is T; Same(:a, :b); } \
             main() is int { let p = Same(a: 1, b: \"x\"); 0; }"
                .to_string(),
            "Generic parameter \"T\" for object \"Same\" cannot be both int and string",
        ),
        (
            "module app v1.0.0; role Ranked<T> { beats(other is T) is bool; } \
             object Best<T: Ranked<T>> { has first is T; Best(:first); } \
             main() is int { let b = Best(first: 1); 0; }"
                .to_string(),
            "Generic parameter \"T\" for object \"Best\" has type int, which does not satisfy Ranked<int>",
        ),
        (
            "module app v1.0.0; role Echo<T> { echo(value is T) is T; } \
             object EchoBox<T> does Echo<T> { has seed is T; EchoBox(:seed); echo(value is T) is T { value; } } \
             main() is int { let e is Echo<string> = EchoBox(seed: 1); 0; }"
                .to_string(),
            "Generic parameter \"T\" for object \"EchoBox\" cannot be both string and int",
        ),
    ] {
        let error = lower(&text).unwrap_err();
        assert!(matches!(error, LoweringError::Invalid { .. }), "{text}: {error:?}");
        assert_eq!(error.message(), expected, "{text}");
    }
}

const ROLES: &str = "module app v1.0.0; role Named { name() is string; } \
    role Counted { name() is string; count() is int; } \
    object C does Counted, Named { C(); name() is string { \"c\"; } count() is int { 3; } } \
    object D does Counted { D(); name() is string { \"d\"; } count() is int { 4; } } \
    object Tagged<T: Named> { has v is T; Tagged(:v); named() is Named { v; } }";

/// A role type meets a role bound only by being that role (#1456). That `C` does both `Counted` and `Named`
/// says nothing about the object behind a `Counted` value (here a `D`, which is not `Named`), so neither an
/// inferred nor a written `Tagged<Counted>` is accepted; before, both compiled and failed at run time.
#[test]
fn a_role_argument_meets_a_bound_only_by_being_it() {
    let refusal = "Generic parameter \"T\" for object \"Tagged\" has type Counted, which does not satisfy Named: \
        role Counted is not Named; that some object does both roles does not make every Counted a Named";
    for main in [
        "main() is int { let c is Counted = D(); let t = Tagged(v: c); t.named().name().length(); }",
        "object Shower { Shower(); show(t is Tagged<Counted>) is int { t.named().name().length(); } } main() is int { 0; }",
        "main() is int { let c is Counted = C(); let t is Tagged<Counted> = Tagged(v: c); 0; }",
    ] {
        let text = format!("{ROLES} {main}");
        let error = lower(&text).unwrap_err();
        assert!(matches!(error, LoweringError::Invalid { .. }), "{text}: {error:?}");
        assert_eq!(error.message(), refusal, "{text}");
    }
    for main in [
        // The bound role itself, after an explicit (run-time checked) narrowing of the value.
        "main() is int { let c is Counted = C(); let n is Named = c; Tagged(v: n).named().name().length(); }",
        // A concrete object that does the bound, and a parameter bounded by the bound.
        "main() is int { Tagged(v: C()).named().name().length(); }",
        "object Wrap<U: Named> { has t is Tagged<U>; Wrap(v is U) { t = Tagged(v: v); } name() is string { t.named().name(); } } \
         main() is int { Wrap(v: C()).name().length(); }",
    ] {
        let text = format!("{ROLES} {main}");
        let module = lower(&text).unwrap_or_else(|error| panic!("{text}: {error:?}"));
        ir::verify(&module).expect("valid IR");
    }
}

/// A default value naming the declaring object's type parameters (#1294) lowers at each call with that call's type
/// arguments: `Maybe<T>.none` and a user enum's `Bound<T>.unbounded`, for actions and constructors, in two
/// specializations and from generic code; before, the default reached lowering with an error type.
#[test]
fn defaults_naming_type_parameters_lower_per_specialization() {
    let module = lower(
        "module app v1.0.0; enum Bound<T> = (unbounded, included(key is T)); \
         object Show<T> { has b is Bound<T>; Show(b is Bound<T> = Bound<T>.unbounded) { self.b = b; } \
         pick(c is Maybe<T> = Maybe<T>.none) is bool { c == Maybe<T>.none; } } \
         object Outer<U> { has inner is Show<Maybe<U>>; Outer() { inner = Show(); } nested() is bool { inner.pick(); } } \
         main() is int { let s is Show<string> = Show(); let n is Show<int> = Show(b: Bound.included(1)); \
         let o is Outer<int> = Outer(); \
         if s.pick() && n.pick(c: Maybe.some(2)) && o.nested() { 1; } else { 0; } }",
    )
    .expect("lowering succeeds");
    ir::verify(&module).expect("valid IR");
    let names: Vec<&str> = module.objects.iter().map(|object| object.name.as_str()).collect();
    for expected in ["Show<string>", "Show<int>", "Outer<int>", "Show<Maybe<int>>"] {
        assert!(names.contains(&expected), "{expected} in {names:?}");
    }
    let text = module.to_string();
    for expected in ["func @Show<string>.pick(", "func @Show<int>.pick(", "func @Show<Maybe<int>>.pick("] {
        assert!(text.contains(expected), "{expected} in\n{text}");
    }
}

/// Modules from memory by import path.
struct Modules(Vec<(&'static str, &'static str)>);

impl okkama_compiler::lowering::ModuleLoader for Modules {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<okkama_compiler::lowering::LoadedModule>, String> {
        let Some((_, text)) = self.0.iter().find(|(name, _)| *name == path) else {
            return Ok(None);
        };
        let source = SourceFile::new(format!("/lib/{path}.ok"), text.to_string()).expect("small source");
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|error| format!("{error:?}"))?;
        Ok(Some(okkama_compiler::lowering::LoadedModule {
            id: source.name().to_string(),
            source,
            program: prune::strip_test_items(program),
        }))
    }
}

/// An anonymous action in a default names generic types of the declaring module that the caller does not import
/// (#1294): `Slot<T>.empty`, `let s is Slot<T>`, `let b is Blank<T> = Blank()`, and `Slot<int>`/`Blank<int>`. Its
/// body resolves them in the declaring module; before, in the caller's, ending in an unreachable expression.
#[test]
fn a_default_closure_resolves_types_in_its_declaring_module() {
    let shelf = "module shelf v1.0.0; enum Slot<T> = (empty, full(item is T)); \
        object Blank<T> { Blank() {} slot() is Slot<T> { Slot<T>.empty; } } \
        object Shelf<T> { has items is @T; Shelf(:items); \
        made(make is () is Slot<T> = () is Slot<T> { Slot<T>.empty; }) is Slot<T> { make(); } \
        declared(make is () is Slot<T> = () is Slot<T> { let s is Slot<T> = Slot<T>.empty; s; }) is Slot<T> { make(); } \
        built(make is () is Slot<T> = () is Slot<T> { let b is Blank<T> = Blank(); b.slot(); }) is Slot<T> { make(); } \
        concrete(make is () is int = () is int { let b is Blank<int> = Blank(); let s is Slot<int> = Slot<int>.empty; \
        if b.slot() == s { 1; } else { 0; } }) is int { make(); } }";
    let text = "module app v1.0.0; import \"shelf\" take Shelf; \
        main() is int { let words is Shelf<string> = Shelf(items: [\"a\"]); let numbers is Shelf<int> = Shelf(items: [1]); \
        let a = words.made(); let b = numbers.declared(); let c = words.built(); numbers.concrete(); }";
    let source = SourceFile::new("main.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    let module = okkama_compiler::lowering::lower_linked(
        &prune::strip_test_items(program),
        source.name(),
        &mut Modules(vec![("shelf", shelf)]),
    )
    .unwrap_or_else(|error| panic!("{error:?}"));
    ir::verify(&module).expect("valid IR");
    let text = module.to_string();
    for expected in [
        "func @shelf::Shelf<string>.made(",
        "func @shelf::Shelf<int>.declared(",
        "func @shelf::Shelf<string>.built(",
        "func @shelf::Shelf<int>.concrete(",
    ] {
        assert!(text.contains(expected), "{expected} in\n{text}");
    }
}

/// #1295: a parameter used only as a result is inferred as void from a void future or action, and each
/// specialization lowers on its own: `Future<T>` becomes `Future<void>`, a result `is T` none, and a generic
/// caller passes void on (`Outer<void>` builds `Relay<void>`).
#[test]
fn void_results_lower_per_specialization() {
    let module = lower(
        "module app v1.0.0; object W { W() {} async run() is void {} async get() is int { 1; } } \
         object Relay<T> { has origin is Future<T>; Relay(:origin); future() is Future<T> { origin; } } \
         object Outer<U> { has relay is Relay<U>; Outer(origin is Future<U>) { self.relay = Relay(origin: origin); } \
         future() is Future<U> { relay.future(); } } \
         object Runner<T> { has work is async () is T; Runner(:work); started() is Future<T> { let work = self.work; work(); } } \
         enum Late is Error = (late); \
         object Bounded<T> { has origin is Future<T>; Bounded(:origin); async outcome() is T { throw Late.late; } } \
         async main() is int { await Relay(origin: W().run()).future(); await Outer(origin: W().run()).future(); \
         await Bounded(origin: W().run()).outcome(); let n = await Bounded(origin: W().get()).outcome(); \
         await Runner(work: W().run).started(); \
         await Relay(origin: W().get()).future() + await Outer(origin: W().get()).future() + await Runner(work: W().get).started(); }",
    )
    .unwrap_or_else(|error| panic!("{error:?}"));
    ir::verify(&module).expect("valid IR");
    let names: Vec<&str> = module.objects.iter().map(|object| object.name.as_str()).collect();
    for expected in ["Relay<void>", "Relay<int>", "Outer<void>", "Outer<int>", "Runner<void>", "Runner<int>"] {
        assert!(names.contains(&expected), "{expected} in {names:?}");
    }
    let text = module.to_string();
    for expected in [
        "func @Relay<void>.future(%0: Relay<void>) -> future<void>",
        "func @Relay<int>.future(%0: Relay<int>) -> future<int>",
        "func @Outer<void>.future(%0: Outer<void>) -> future<void>",
        "func @Runner<void>.started(%0: Runner<void>) -> future<void>",
        "func @Bounded<void>.outcome(%0: Bounded<void>) -> void [method Bounded<void>, async]",
        "func @Bounded<int>.outcome(%0: Bounded<int>) -> int [method Bounded<int>, async]",
    ] {
        assert!(text.contains(expected), "{expected} in\n{text}");
    }
}

/// #1295: a FutureGroup's children share one value type, so `start` refuses a void future and says why.
#[test]
fn a_future_group_refuses_a_void_child_and_says_why() {
    let scope = "module async/scope v1.0.0; \
        role Supervising<T> { start(origin is Future<T>) is void; } \
        object FutureGroup<T> does Supervising<T> { FutureGroup() {} start(origin is Future<T>) is void {} }";
    for body in [
        "let group is FutureGroup<int> = FutureGroup(); group.start(W().run());",
        "let group is Supervising<int> = FutureGroup(); group.start(W().run());",
    ] {
        let text = format!(
            "module app v1.0.0; import \"async/scope\" take FutureGroup, Supervising; \
             object W {{ W() {{}} async run() is void {{}} }} main() is int {{ {body} 0; }}"
        );
        let source = SourceFile::new("main.ok", text).expect("small source");
        let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
        let error = okkama_compiler::lowering::lower_linked(
            &prune::strip_test_items(program),
            source.name(),
            &mut Modules(vec![("async/scope", scope)]),
        )
        .expect_err("a void child is refused");
        let shown = format!("{error:?}");
        assert!(
            shown.contains("accepts (Future<void>)")
                && shown.contains("FutureGroup and FutureScope do not supervise void futures"),
            "{body}: {shown}"
        );
    }
}

/// The repository's std, by import path.
struct Stdlib;

impl okkama_compiler::lowering::ModuleLoader for Stdlib {
    fn load(&mut self, path: &str, _importer: &str) -> Result<Option<okkama_compiler::lowering::LoadedModule>, String> {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../std").join(format!("{path}.ok"));
        if !file.is_file() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&file).map_err(|error| error.to_string())?;
        let source = SourceFile::new(file.to_string_lossy().into_owned(), text).expect("std source");
        let program = syntax::parse(&source, &ParseOptions::default()).map_err(|error| format!("{error:?}"))?;
        Ok(Some(okkama_compiler::lowering::LoadedModule {
            id: source.name().to_string(),
            source,
            program: prune::strip_test_items(program),
        }))
    }
}

fn lower_with_std(text: &str) -> Result<ir::Module, okkama_compiler::lowering::LinkError> {
    let source = SourceFile::new("main.ok", text).expect("small source");
    let program = syntax::parse(&source, &ParseOptions::default()).expect("valid syntax");
    okkama_compiler::lowering::lower_linked(&prune::strip_test_items(program), source.name(), &mut Stdlib)
}

/// #1295's wider reach: std's `Raced`, `FirstSuccessful` and `FutureCompletions` use `T` only in
/// `Sequencing<Future<T>>`, results and `Future<T>`, so an array of void futures makes them `<void>`, with void
/// `winner()`/`outcome()` and a `Future<void>` completion; `AllFutures`, whose `results()` is `Sequencing<T>`,
/// refuses void and names that use.
#[test]
fn std_collectors_over_void_futures_lower_and_all_futures_refuses() {
    let module = lower_with_std(
        "module app v1.0.0; import \"async/collect\" take Raced, FirstSuccessful, FutureCompletions; \
         object W { W() {} async run() is void {} } \
         async main() is int { await Raced(origins: [W().run(), W().run()]).winner(); \
         await FirstSuccessful(origins: [W().run()]).outcome(); \
         let completions = FutureCompletions(origins: [W().run()]); let first = await completions.completion(); \
         await first; 0; }",
    )
    .unwrap_or_else(|error| panic!("{error:?}"));
    ir::verify(&module).expect("valid IR");
    let names: Vec<&str> = module.objects.iter().map(|object| object.name.as_str()).collect();
    for expected in ["Raced<void>", "FirstSuccessful<void>", "FutureCompletions<void>"] {
        assert!(names.iter().any(|name| name.ends_with(expected)), "{expected} in {names:?}");
    }
    let text = module.to_string();
    for expected in ["Raced<void>.winner(", "FirstSuccessful<void>.outcome(", "FutureCompletions<void>.completion("] {
        let line = text.lines().find(|line| line.starts_with("func @") && line.contains(expected));
        let line = line.unwrap_or_else(|| panic!("{expected} in\n{text}"));
        let wanted = if expected.contains("completion") { "-> future<void>" } else { "-> void" };
        assert!(line.contains(wanted), "{line}");
    }
    let error = lower_with_std(
        "module app v1.0.0; import \"async/collect\" take AllFutures; object W { W() {} async run() is void {} } \
         async main() is int { let all = AllFutures(origins: [W().run()]); 0; }",
    )
    .expect_err("AllFutures refuses void");
    let shown = format!("{error:?}");
    assert!(
        // Debug quotes the message: its quotes are escaped.
        shown.contains(r#"Generic parameter \"T\" for object \"AllFutures\" cannot be void: action \"results\" returns Sequencing<T>"#),
        "{shown}"
    );
}
