//! #1222: a literal of the loaded program is one heap value per runtime, named by the instruction it comes from
//! (`Literals`). However many inline sites, closure entries and re-emitted units compile a string or big-integer
//! literal, the heap allocates it once and `constants` roots it once; the run gives the interpreter's output and
//! counts on the JIT (with and without inlining, also under GC stress).
use super::*;
use crate::program::Loaded;

const SITES: usize = 12;
const LABEL: &str = "a shared literal;";
const OTHER: &str = "another literal;";
const BIG: u128 = 123_456_789_012_345_678_901_234_567_890;

/// The functions from f0 on: `label` and `other` (a string literal each, both at pc 0), `big` (a big-integer literal),
/// and callers `sites_a` (f3) and, with `more`, `sites_b` (f4), each with `SITES` static calls of the three, small
/// enough to inline; with `more` also f5, `label` called through a closure (its closure entry).
fn functions(more: bool) -> String {
    let caller = |index: usize, name: &str| {
        let mut code = vec!["call r0, f0, []".to_string(), "call r2, f2, []".to_string()];
        for _ in 1..SITES {
            code.push("call r1, f0, []".into());
            code.push("str.concat r0, r0, r1".into());
            code.push("call r3, f2, []".into());
            code.push("int.add r2, r2, r3".into());
        }
        for _ in 0..SITES {
            code.push("call r1, f1, []".into());
            code.push("str.concat r0, r0, r1".into());
        }
        code.push("cvt r1, r2".into());
        code.push("str.concat r0, r0, r1".into());
        code.push("ret r0".into());
        let body: String = code.iter().enumerate().map(|(pc, line)| format!(" {pc}: {line}\n")).collect();
        format!("function f{index} \"{name}\" {{\n registers [t1, t1, t0, t0]\n params []\n result t1\n{body}}}\n")
    };
    let mut text = format!(
        r#"function f0 "label" {{
 registers [t1]
 params []
 result t1
 0: const r0, str "{LABEL}"
 1: ret r0
}}
function f1 "other" {{
 registers [t1]
 params []
 result t1
 0: const r0, str "{OTHER}"
 1: ret r0
}}
function f2 "big" {{
 registers [t0, t0]
 params []
 result t0
 0: const r1, int 1
 1: const r0, int {BIG}
 2: ret r0
}}
"#
    );
    text.push_str(&caller(3, "sites_a"));
    if more {
        text.push_str(&caller(4, "sites_b"));
        text.push_str(
            "function f5 \"through a closure\" {\n registers [t4, t1]\n params []\n result t1\n \
             0: fn.closure r0, f0, []\n 1: call.fn r1, r0, []\n 2: ret r1\n}\n",
        );
    }
    text
}

const PRELUDE: &str = "sparrow 21\nmodule \"sharing\" \"1.0.0\"\ntype t0 int\ntype t1 str\ntype t2 byte\n\
                       type t3 array t2\ntype t4 fn [] -> t1\n";

/// The whole program: `main` (f7) prints what `sites_a`, `sites_b` and the closure call return.
fn program() -> String {
    format!(
        "{PRELUDE}{}function f6 \"write\" native \"runtime/stdio@1::stdout_write/1\" {{\n registers [t3]\n params [r0]\n \
         result t0\n}}\nfunction f7 \"main\" {{\n registers [t1, t1, t3, t0]\n params []\n result t0\n \
         0: call r0, f3, []\n 1: call r1, f4, []\n 2: str.concat r0, r0, r1\n 3: call r1, f5, []\n \
         4: str.concat r0, r0, r1\n 5: str.utf8 r2, r0\n 6: call _, f6, [r2]\n 7: const r3, int 0\n 8: ret r3\n}}\n\
         entry f7\n",
        functions(true)
    )
}

/// What one caller returns.
fn expected_caller() -> String {
    format!("{}{}{}", LABEL.repeat(SITES), OTHER.repeat(SITES), BIG * SITES as u128)
}

fn runtime(source: &str) -> Box<Runtime> {
    let program = okkama_sparrow::assemble(source).unwrap_or_else(|error| panic!("{error}\n{source}"));
    let mut runtime = Box::new(Runtime::new(Loaded::verified(program).unwrap()).unwrap());
    runtime.heap.allocations = Some(Box::default());
    runtime
}

/// The ledger's count of `kind` (`string`, `bigint`); string literals are `constants` of `Repr::Ref`, big ones of
/// `Repr::Int`.
fn allocated(runtime: &Runtime, kind: &'static str) -> u64 {
    runtime.heap.allocations.as_ref().unwrap().kinds.get(&(kind, 0)).map_or(0, |&(count, _)| count)
}

fn texts(runtime: &Runtime) -> Vec<String> {
    let mut texts: Vec<String> = runtime
        .constants
        .iter()
        .filter(|&&(_, repr)| repr == Repr::Ref)
        .map(|&(word, _)| runtime.heap.text(word).to_owned())
        .collect();
    texts.sort();
    texts
}

#[test]
fn inline_sites_closure_entries_and_reemitted_units_share_one_word_per_literal() {
    let mut runtime = runtime(&program());
    // A unit emitted and dropped (a stale speculation), then both callers: 2 × SITES inline sites of each literal.
    assert!(matches!(emit_unit(&mut runtime, 3, Entry::Body, Version::Ordinary), Ok(Emitted::Unit(_))));
    compile(&mut runtime, 3).unwrap();
    compile(&mut runtime, 4).unwrap();
    // The callers' bodies again as closure entries, `label` as its own, and the callees themselves.
    compile_entry(&mut runtime, 4, Entry::Closure(0), Version::Ordinary).unwrap();
    compile_entry(&mut runtime, 0, Entry::Closure(0), Version::Ordinary).unwrap();
    for function in [0, 1, 2, 5] {
        compile(&mut runtime, function).unwrap();
    }
    assert_eq!(allocated(&runtime, "string"), 2, "one string per string literal");
    assert_eq!(allocated(&runtime, "bigint"), 1, "one big integer per big-integer literal");
    assert_eq!(runtime.constants.len(), 3, "each literal is rooted once");
    // Two literals at the same pc of different functions keep their own texts.
    assert_eq!(texts(&runtime), [LABEL, OTHER]);
    for function in [3, 4] {
        let word = runtime.run_function_with(function, &[], crate::STACK_BYTES).unwrap();
        assert_eq!(runtime.heap.text(word), expected_caller());
    }
    assert_eq!(runtime.constants.len(), 3, "running adds no literal");
}

/// What a run shows: the result, standard output, the strings and big integers the heap allocated, and the roots
/// `constants` holds.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    result: Result<i64, String>,
    output: String,
    strings: u64,
    bigints: u64,
    constants: usize,
}

fn run(source: &str, engine: crate::Engine, inline: bool, stress: bool) -> Outcome {
    let source = source.to_owned();
    std::thread::Builder::new()
        .stack_size(128 << 20)
        .spawn(move || {
            let mut runtime = runtime(&source);
            runtime.use_engine(engine);
            runtime.jit.no_inline = Chosen { all: !inline, ..Chosen::default() };
            runtime.heap.set_stress(stress);
            let (result, output) = okkama_runtime_core::stdout::capture(|| runtime.run_entry(64 << 20));
            Outcome {
                result: result.map_err(|error| error.0),
                output: String::from_utf8(output).unwrap(),
                strings: allocated(&runtime, "string"),
                bigints: allocated(&runtime, "bigint"),
                constants: runtime.constants.len(),
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

/// GC stress collects at every safepoint: a shared word that were not rooted would be reused under the sites that
/// still embed it.
#[test]
fn every_engine_gives_the_same_output_allocations_and_roots() {
    let source = program();
    let interpreted = run(&source, crate::Engine::Interpreter, false, false);
    assert_eq!(interpreted.result, Ok(0));
    assert_eq!(interpreted.output, format!("{0}{0}{LABEL}", expected_caller()));
    assert_eq!(interpreted.constants, 3);
    for inline in [true, false] {
        for stress in [false, true] {
            let jit = run(&source, crate::Engine::Jit, inline, stress);
            assert_eq!(jit, interpreted, "the JIT (inlining: {inline}, GC stress: {stress}) differs from the interpreter");
        }
    }
}

/// Each runtime has its own table: a dropped runtime's words are never seen by another.
#[test]
fn two_runtimes_of_one_program_keep_their_own_literals() {
    let source = program();
    let mut first = runtime(&source);
    compile(&mut first, 3).unwrap();
    drop(first);
    let mut second = runtime(&source);
    second.heap.set_stress(true);
    let word = second.run_function_with(3, &[], crate::STACK_BYTES).unwrap();
    assert_eq!(second.heap.text(word), expected_caller());
    assert_eq!(second.constants.len(), 3);
}

/// A session extension only appends functions (`Runtime::extend`), so a key keeps naming the same instruction: the
/// new caller's inline sites take the words the old one made.
#[test]
fn a_session_extension_reuses_the_published_literals() {
    let assemble = |more: bool| okkama_sparrow::assemble(&format!("{PRELUDE}{}", functions(more))).unwrap();
    let capacities = crate::runtime::Capacities { functions: 16, objects: 4 };
    let mut runtime = Box::new(Runtime::session(Loaded::new(assemble(false)), capacities).unwrap());
    runtime.heap.allocations = Some(Box::default());
    runtime.heap.set_stress(true);
    let word = runtime.run_function_with(3, &[], crate::STACK_BYTES).unwrap();
    assert_eq!(runtime.heap.text(word), expected_caller());
    let made = (allocated(&runtime, "bigint"), runtime.constants.len());
    assert_eq!(made, (SITES as u64, 3), "one big integer literal and the sum's partial results; three roots");
    runtime.extend(assemble(true)).unwrap();
    compile(&mut runtime, 4).unwrap();
    compile(&mut runtime, 5).unwrap();
    assert_eq!((allocated(&runtime, "bigint"), runtime.constants.len()), made, "the extension made no literal");
    for function in [4, 3] {
        let word = runtime.run_function_with(function, &[], crate::STACK_BYTES).unwrap();
        assert_eq!(runtime.heap.text(word), expected_caller());
    }
    let word = runtime.run_function_with(5, &[], crate::STACK_BYTES).unwrap();
    assert_eq!(runtime.heap.text(word), LABEL);
}

/// The engine's own failure texts are shared by content: four `unreachable` sites in two functions root one string,
/// and a site reached still fails with that text.
#[test]
fn every_site_of_an_engine_text_roots_one_string() {
    let function = |index: usize| {
        format!(
            "function f{index} \"guarded {index}\" {{\n registers [t1, t0]\n params [r0]\n result t0\n \
             0: br r0, @1, @2\n 1: unreachable\n 2: br r0, @3, @4\n 3: unreachable\n 4: const r1, int {index}\n \
             5: ret r1\n}}\n"
        )
    };
    let source = format!("sparrow 21\nmodule \"texts\" \"1.0.0\"\ntype t0 int\ntype t1 bool\n{}{}", function(0), function(1));
    let mut runtime = runtime(&source);
    compile(&mut runtime, 0).unwrap();
    compile(&mut runtime, 1).unwrap();
    assert_eq!(allocated(&runtime, "string"), 1, "one string for every site of the text");
    assert_eq!(texts(&runtime), [UNREACHABLE]);
    runtime.heap.set_stress(true);
    let error = runtime.run_function_with(1, &[Word::from(true)], crate::STACK_BYTES).expect_err("reached");
    assert!(error.0.contains(UNREACHABLE), "{}", error.0);
}
