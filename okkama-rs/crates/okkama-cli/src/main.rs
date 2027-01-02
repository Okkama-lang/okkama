//! `okkama` — command-line front end for the Okkama compiler library.
//!
//! The binary owns everything the library deliberately does not do: reading
//! files and stdin, parsing command-line options, choosing output streams
//! and exit codes. Results go to stdout, diagnostics to stderr.
//!
//! Exit codes: 0 success, 1 a source/lowering/codegen error (with `run -t`, a
//! failed test), 2 invalid command line, 3 an input/output error, 4 a test run
//! that reached no verdict.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[global_allocator]
#[cfg(not(feature = "allocation-stats"))]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;


#[cfg(feature = "allocation-stats")]
use okkama_allocation_counter as allocation_stats;
use sparrow_core::test_report;
#[cfg(feature = "allocation-stats")]
#[global_allocator]
static ALLOCATOR: allocation_stats::Counting = allocation_stats::Counting;

// The one switch policy of every crate (#1095); `crate::env_switch` names it.
use okkama_devtrace::env_switch;

mod stack_map;
mod agents;
mod core;
#[cfg(unix)]
mod debug;
mod doctest;
mod ext;
mod import_paths;
mod lsp;
mod man;
mod ocs;
mod repl;
mod version;
mod workers;

use blade::manifest;
use okkama_compiler::codegen;
use okkama_compiler::commands;
use okkama_compiler::diagnostics::render_all;
use okkama_compiler::ir;
use okkama_compiler::lowering::{
    self, LinkError, LoadedModule, ModuleLoader, RootFile,
};
use okkama_compiler::source::{SourceFile, Span};
use okkama_compiler::syntax::print::{Format, PrintOptions};
use okkama_compiler::syntax::{self, ParseMode, ParseOptions, ast, lexer, prune};

const EXIT_DIAGNOSTICS: u8 = 1;
const EXIT_USAGE: u8 = 2;
const EXIT_IO: u8 = 3;
/// `run -t` could not reach a verdict: a source error, no test to run, an
/// engine error (#339). Failed tests are 1.
const EXIT_TEST_RUN: u8 = 4;







const HELP: &str = "\
okkama — Okkama language front end and IR

AI agents: start with `okkama agents` (language, workflow, idioms, style, design, layout, evaluate, std).
Before a design, a substantive change or a review, read `okkama agents idioms` in full.

USAGE:
    okkama agents [language|style|workflow|std|design|layout|idioms|evaluate] | okkama agents init [DIR]
    okkama tokens <FILE|-> [--format text|json]
    okkama ast <FILE|-> [--format tree|json] [--spans] [--mode full|production] [--prune-tests]
    okkama check <FILE|->
    okkama fmt [-w|--check] <FILE|->...
    okkama lint <FILE>...
    okkama man [MODULE [NAME | NAME.ACTION] | -k QUERY | --all] [--format FORMAT]
    okkama lsp
    okkama debug [-t] <FILE> [FILE.ok...] [ARGS...] | okkama debug --attach [PROCESS] | okkama debug --dap
    okkama repl
    okkama env
    okkama ext declare LIB
    okkama ir <FILE|-> [--format text]
    okkama build <FILE|-> -o <FILE.spb>
    okkama exec [BUDGETS] <FILE.spb>
    okkama run [-t [--filter TEXT]... [--report FORMAT] [--seed N] [--workers N [--test-timeout SECS]]] <FILE> [FILE.ok...] [ARGS...]
    okkama <FILE.ok> [FILE.ok...]
    okkama help [COMMAND]
    okkama -v | --version

COMMANDS:
    agents    For AI agents: the language, its style guide, std, the
              workflow, the idioms, design, layout and evaluation; `init` writes AGENTS.md
    tokens    Print the token stream of a source file
    ast       Parse a source file and print its syntax tree
    check     Check a program and its imports; report every compile-time error
    fmt       Format source files (`-w` rewrites them, `--check` shows the diff)
    lint      Check programs and report errors, warnings and lint findings
    man       Show the reference page of a module, a declaration or an action,
              from its doc comments; without MODULE, the index of std
    ext       Print native declarations from an extension library
    env       Show where okkama finds std and ICU
    lsp       Run the language server (LSP over stdio) for editors
    debug     Debug a program in the terminal: breakpoints, steps, variables;
              with `--dap` for an editor (Debug Adapter Protocol over stdio)
    repl      Read-eval-print loop: statements, expressions and declarations
              in one live Sparrow session (:help inside)
    ir        Lower a source module to IR and print its functions
    build     Compile a program to Sparrow bytecode (.spb)
    exec      Execute a Sparrow bytecode file in this process
    run       Run a program on Sparrow (JIT)

Use `-` as FILE to read the source from standard input. `check`, `ir` and
`build` accept several FILE paths: the files of one module (spec §5.1) share
declarations, each keeps its own imports. With `--tests` (`-t`) they work in
test mode (spec §14): `build` produces a test runner instead of `main`.

AST OPTIONS:
    --format tree|json     Output format (default: tree)
    --spans                Include source spans (byte offsets, lines, columns)
    --mode full            Parse test and fake bodies (default)
    --mode production      Skip test/fake bodies as balanced braces (spec §14);
                           they appear as SkippedBody nodes
    --prune-tests          Remove test and fake declarations after parsing

TOKENS OPTIONS:
    --format text|json     Output format (default: text)

IR OPTIONS:
    --format text          Output format (default: text); see `okkama help ir`

BUILD OPTIONS:
    -o, --output FILE      Output artifact path (required)

RUN OPTIONS:
    -t, --tests           Run inline tests and documentation examples. Fenced
                          `okkama` examples compile by default; `okkama,ignore`
                          illustrates; `okkama,run` opts into isolated execution
                          and requires an adjacent `output` fence (exact stdout).
                          Indented and other-language examples illustrate.
                          Options go before FILE; after it come only the
                          module's other files (tests take no arguments).
    --filter TEXT         With -t: run only the tests whose name contains
                          TEXT (literally, case-sensitive); repeated, the
                          tests that contain any of the texts. TEST/CASE
                          runs a test whose name contains TEST, and of its
                          test.case sub-cases only those whose names
                          contain CASE
    --report FORMAT       With -t: human (the default: each test as it
                          runs, then PASS or FAIL), json (one JSON document)
                          or junit (JUnit XML); json and junit own stdout,
                          and what the tests print goes to stderr. Every
                          report lists the tests in declaration order
    --seed N              With -t: run the selected tests in the order the
                          seed N (0..9007199254740991) shuffles them to;
                          without it, in declaration order. The report
                          names the seed. Properties keep their own seeds
    --workers N           With -t: run each test in a process of its own,
                          at most N (1..256) at a time; each test's stdout
                          and stderr are captured (64 KiB each, more is cut
                          and marked) and reported with it. Without it the
                          tests run in this process
    --test-timeout SECS   With --workers: stop a test's process after SECS
                          seconds (monotonic, above 0, at most 86400) and
                          report it as timed out
    Native extensions:
    --ext PATH            Load a trusted native library (repeatable).
    --no-native           Disable native extensions, including every --ext.

    --max-steps N         Stop after N steps: function entries and loop
                          iterations (off by default)
    --max-memory SIZE     Stop when the run holds more than SIZE bytes
                          (K/M/G suffixes); also bounds recursion depth
    --max-output SIZE     Stop when stdout and stderr exceed SIZE bytes
    --timeout SECONDS     Interrupt the run after SECONDS of wall-clock time
                          Running out exits 1: \"Execution budget exhausted:
                          steps|memory|output\" or \"Execution interrupted\".
                          With -t the steps, memory and output budgets bound
                          each test, which fails when it runs out; --timeout
                          bounds the whole run (not with --workers: use
                          --test-timeout).
                          An uncaught failure on Sparrow also
                          prints its source line and the call stack;
                          OKKAMA_TRACE=off prints the failure alone.

EXIT STATUS:
    0  success
    1  a source, lowering or codegen error (including invalid UTF-8);
       with run -t, a test failed; with lint, an error or a warning was
       reported (notes alone exit 0); with fmt --check, a file would change
    2  invalid command line
    3  an input/output error
    4  run -t reached no verdict: a source error, no test to run, or an
       engine error
";

const TOKENS_HELP: &str = "\
okkama tokens — print the token stream of a source file

USAGE:
    okkama tokens <FILE|-> [--format text|json]

Text output prints one token per line: the position range LINE:COL-LINE:COL
(end exclusive, columns count Unicode characters), the token kind, the
quoted source spelling and, for literals, the decoded value. On lexical
errors nothing is printed to stdout, diagnostics go to stderr and the exit
status is 1.
";

const AST_HELP: &str = "\
okkama ast — parse a source file and print its syntax tree

USAGE:
    okkama ast <FILE|-> [--format tree|json] [--spans] [--mode full|production] [--prune-tests]

OPTIONS:
    --format tree|json     Output format (default: tree)
    --spans                Include source spans
    --mode full            Parse test and fake bodies (default)
    --mode production      Consume test/fake bodies as balanced braces without
                           parsing them (SkippedBody nodes); lexical errors
                           inside them still count
    --prune-tests          Remove test and fake declarations from the tree

The whole input must parse. On any error nothing is printed to stdout,
diagnostics go to stderr and the exit status is 1. Imports are printed as
syntax; the imported modules are not loaded.
";

const IR_HELP: &str = "\
okkama ir — print module and function IR

USAGE:
    okkama ir <FILE|-> [--format text] [--passes LIST | --after PASS]

OPTIONS:
    --format text     Output format (default: text)
    --passes LIST     Run only these IR passes: none, all, or a comma list of
                      statics, regions, tail-calls, caps, inline, scalars, fold, hoist,
                      dce, undef, jumps (in that order)
    --after PASS      The IR after PASS: the passes up to it in that order

Input is a complete Okkama program: one or several source files of one module
(spec §5.1). Imports are loaded (import directories, the importing file's
directory, std) and linked into one OIR-2 module: declarations, functions with
blocks ending in `ret`, `br`, `cond`, … Analysis warnings go to stderr.
Source constructs not yet supported by the IR produce a lowering error; no source
declarations or statements are silently discarded.

Use `-` as FILE to read standard input. This command prints IR without
executing the program.
On any error stdout is empty; diagnostics go to stderr. Source and lowering
errors exit with code 1, usage errors with code 2, and input read errors with 3.
";

const BUILD_HELP: &str = "\
okkama build — compile a program to Sparrow bytecode

USAGE:
    okkama build <FILE|-> -o <FILE.spb>

OPTIONS:
    -o, --output FILE      Output artifact path (required)

Use `-` as input to read Okkama source from standard input.
The pipeline is source -> AST -> module IR -> Sparrow bytecode -> output file.

Several FILE paths form one module (spec §5.1). A generation error leaves
output intact.

Sparrow writes a verified SPB file (register bytecode with the program's
type, object, role and function tables), runnable with `okkama exec FILE.spb`
or the standalone `sparrow FILE.spb`. With -t it holds the test profile, run by
`okkama exec` or `sparrow test`. `sparrow --disassemble` prints its assembly.

Beside it, FILE.spb.map holds the places of its instructions in the source
(project files relative to the current directory, std files relative to the
std directory, no source text); `okkama exec` draws the stack of a failure
from it.

Source, lowering and codegen errors exit with code 1, usage errors with code 2,
and input/output errors with code 3. Errors go to stderr; stdout stays empty.
";

const EXEC_HELP: &str = "\
okkama exec — execute Sparrow bytecode

USAGE:
    okkama exec [BUDGETS] <FILE.spb> [ARGS...]

BUDGETS (off by default): --max-steps N, --max-memory SIZE, --max-output SIZE,
--timeout SECONDS (see `okkama help run`); running out exits 1.

Native extensions: --ext PATH loads a trusted native library (repeatable);
--no-native disables native extensions, including every --ext.

Loads and verifies an SPB file, then executes it in the Rust process with
ARGS as the program's arguments; a test-profile file (`build -t`) runs its
tests. Source files are not required. main must return an integer
in 0..255, used as the process exit status; an uncaught failure is reported
on stderr with exit 1. File-format errors exit with 1, usage errors with 2,
and read errors with 3.

The failure's source line and call stack come from FILE.spb.map when
`okkama build` wrote it for this very file; without it, the stack names the
functions only. OKKAMA_TRACE=vm prints the stack in Sparrow terms (function
and instruction numbers and texts), OKKAMA_TRACE=off the failure alone.
";

/// This process runs a program: a server may run in several processes (`Prefork` of `std/web/app`), and this may be one.
fn entered() -> Result<(), Outcome> {
    #[cfg(unix)]
    sparrow_core::prefork::enter().map_err(|error| Outcome::failure(format!("okkama: {}\n", error.0), EXIT_IO))?;
    Ok(())
}

fn sparrow_exec_command(args: &[String]) -> Outcome {
    let mut limits = sparrow_core::budget::Limits::default();
    let mut args = args;
    while let [option, rest @ ..] = args {
        let takes_value = option != "--no-native";
        let value = rest.first().map(String::as_str).unwrap_or("");
        if option == "--ext" && value.is_empty() { return Outcome::usage("--ext needs a path"); }
        match limits.option(option, value) {
            Ok(true) => args = &rest[usize::from(takes_value)..],
            Ok(false) => break,
            Err(message) => return Outcome::usage(&message),
        }
    }
    let Some((path, arguments)) = args.split_first() else {
        return Outcome::usage("exec requires a bytecode file");
    };
    if matches!(path.as_str(), "--help" | "-h") {
        return Outcome::success(EXEC_HELP.to_string());
    }
    if path.starts_with('-') {
        return Outcome::usage("exec requires a file path (stdin and options are not supported)");
    }
    if let Err(outcome) = entered() {
        return outcome;
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) => {
            return Outcome::failure(format!("okkama: cannot read `{path}`: {error}\n"), EXIT_IO);
        }
    };
    // Bound allocation before decoding untrusted length/count fields.
    let mut bytes = Vec::new();
    if let Err(error) = file
        .take(okkama_sparrow::MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
    {
        return Outcome::failure(format!("okkama: cannot read `{path}`: {error}\n"), EXIT_IO);
    }
    let arguments = okkama_build_info::arguments::bytes_as_given(arguments);
    let trace = crate::env_switch::enabled_or("OKKAMA_TRACE", true);
    match sparrow_core::run_executable(
        bytes, arguments, core::worker_command(Path::new(path), &limits), limits,
        sparrow_core::ExecutionOptions {
            tests: Some(Box::new(okkama_runtime_core::stdout::Buffered)), trace,
            render: stack_map::exec_renderer(Path::new(path), stdlib_dir()), ..Default::default()
        },
    ) {
        Ok(sparrow_core::Execution::Tests(passed)) => Outcome {
            stdout: String::new(), stderr: String::new(), code: u8::from(!passed),
        },
        Ok(sparrow_core::Execution::Main(Ok(value))) => core_outcome(Ok(value)),
        Ok(sparrow_core::Execution::Main(Err((error, trace)))) => {
            let mut outcome = core_outcome(Err(error));
            outcome.stderr.push_str(&trace);
            outcome
        }
        Err(sparrow_core::ExecutionError::Load(error)) => Outcome::failure(format!("okkama: {}\n", error.0), EXIT_DIAGNOSTICS),
        Err(sparrow_core::ExecutionError::Run(error)) => core_outcome(Err(error)),
    }
}

/// A test-profile program on the core: the report goes to stdout.
/// The tests of `bytes`, run as `plan` says, reported as `format` (#339): 0 when
/// none failed, 1 when one did, 4 when the run reached no verdict.
fn core_tests(
    bytes: Vec<u8>,
    workers: Vec<std::ffi::OsString>,
    plan: test_report::TestPlan,
    format: test_report::ReportFormat,
    suite: &str,
    limits: sparrow_core::budget::Limits,
) -> Outcome {
    use test_report::ReportFormat;
    let progress: Option<Box<dyn Write + Send>> = match format {
        ReportFormat::Human => Some(Box::new(okkama_runtime_core::stdout::Buffered)),
        ReportFormat::Json | ReportFormat::Junit => None,
    };
    match sparrow_core::run_test_report_limited(bytes, plan, progress, workers, limits) {
        Ok(report) => Outcome {
            stdout: match format {
                ReportFormat::Human => String::new(),
                ReportFormat::Json => test_report::json(&report, suite),
                ReportFormat::Junit => test_report::junit(&report, suite),
            },
            stderr: String::new(),
            code: u8::from(!report.passed()),
        },
        Err(error) => Outcome::failure(format!("okkama: {}\n", error.0), EXIT_TEST_RUN),
    }
}

/// `--seed`'s value: a decimal integer in 0..=2^53-1.
fn test_seed(text: &str) -> Result<u64, String> {
    text.parse::<u64>()
        .ok()
        .filter(|seed| *seed <= sparrow_core::test_report::MAX_SEED)
        .ok_or_else(|| {
            format!(
                "--seed needs a whole number from 0 to {}, not `{text}`",
                sparrow_core::test_report::MAX_SEED
            )
        })
}

/// `core_outcome` of `run_described`, with the failure's call stack.
fn core_described(
    result: Result<Result<i64, (sparrow_core::Error, Option<sparrow_core::Uncaught>)>, sparrow_core::Error>,
) -> (Outcome, Option<sparrow_core::Uncaught>) {
    match result {
        Ok(Ok(value)) => (core_outcome(Ok(value)), None),
        Ok(Err((error, uncaught))) => (core_outcome(Err(error)), uncaught),
        // A program that does not load (#1097: a runtime that cannot be built, such as a malformed
        // `SPARROW_CORE_CODE_SHIFT`), with the prefix `okkama exec` gives it.
        Err(error) => (Outcome::failure(format!("okkama: {}", core::report(error)), EXIT_DIAGNOSTICS), None),
    }
}

/// Stop the process with the interrupt report one second after `flag` is
/// raised, if the run has not stopped by itself by then: the engines poll the
/// flag while they run code and in long natives that can look at it, not in
/// one that cannot (Argon2, a blocking read; #238).
fn watchdog(flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    let _ = std::thread::Builder::new().name("okkama-timeout".into()).spawn(move || {
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        okkama_runtime_core::stdout::try_flush();
        let _ = io::stdout().flush();
        let _ = writeln!(io::stderr(), "{}", sparrow_core::budget::Exhausted::Interrupted.message());
        std::process::exit(1);
    });
}

/// main's result on the core: the exit status, or the failure report (exit 1).
fn core_outcome(result: Result<i64, sparrow_core::Error>) -> Outcome {
    // One rule with the playground (#1125).
    let (code, stderr) = okkama_runtime_core::failure::main_outcome(result.as_ref().copied().map_err(|error| error.0.as_str()));
    Outcome { stdout: String::new(), stderr, code }
}

/// Диагностика отказа программы (код 1) и его место со стеком вызовов;
/// `OKKAMA_TRACE=off` — без них (например, для сравнения движков).
/// The trace is rendered only when it is printed: with `OKKAMA_TRACE=off`
/// a stack of millions of frames costs nothing (#241).
fn with_trace(
    mut outcome: Outcome,
    uncaught: Option<sparrow_core::Uncaught>,
    render: impl Fn(&[sparrow_core::Site]) -> String,
) -> Outcome {
    if outcome.code == 1 && crate::env_switch::enabled_or("OKKAMA_TRACE", true)
        && let Some(uncaught) = uncaught {
        outcome.stderr = uncaught.render_report(&outcome.stderr, render);
    }
    outcome
}

/// A failure that the program reports while it runs (#1943) has the stack that [`with_trace`] would give it.
fn draw_stacks(module: &std::sync::Arc<ir::Module>) {
    if crate::env_switch::enabled_or("OKKAMA_TRACE", true) {
        let (module, cwd) = (module.clone(), current_dir());
        sparrow_core::draw_stacks(move |sites| okkama_compiler::commands::trace::render_trace(&module, sites, cwd.as_deref()));
    }
}

/// A finished command: what to print and how to exit.
struct Outcome {
    stdout: String,
    stderr: String,
    code: u8,
}

impl Outcome {
    fn success(stdout: String) -> Self {
        Outcome {
            stdout,
            stderr: String::new(),
            code: 0,
        }
    }

    fn failure(stderr: String, code: u8) -> Self {
        Outcome {
            stdout: String::new(),
            stderr,
            code,
        }
    }

    fn usage(message: &str) -> Self {
        Outcome::failure(
            format!("okkama: {message}\nTry `okkama --help` for more information.\n"),
            EXIT_USAGE,
        )
    }
}

fn main() -> ExitCode {
    #[cfg(feature = "allocation-stats")]
    let _allocation_report = allocation_stats::Report;
    #[cfg(not(feature = "allocation-stats"))]
    sparrow_core::budget::set_memory_probe(sparrow_core::budget::mimalloc_committed);
    let args = okkama_build_info::arguments::text();
    // Сервер языка владеет stdin/stdout сам.
    if args.len() == 1 && args[0] == "lsp" {
        return lsp::run();
    }
    // The debugger takes them for its client, and gives the program others (#1870).
    #[cfg(unix)]
    if args.len() == 2 && args[0] == "debug" && args[1] == "--dap" {
        return debug::run();
    }
    // In a terminal it writes as it goes.
    #[cfg(unix)]
    if args.len() > 1 && args[0] == "debug" && !["-h", "--help"].contains(&args[1].as_str()) {
        match debug::terminal::run(&args[1..]) {
            Ok(code) => return code,
            Err(why) => {
                let _ = io::stderr().write_all(Outcome::usage(&why).stderr.as_bytes());
                return ExitCode::from(EXIT_USAGE);
            }
        }
    }
    // The REPL reads stdin and writes as it goes.
    if args.first().is_some_and(|a| a == "repl")
        && let Some(limits) = repl::options(&args[1..])
    {
        return repl::run(limits);
    }
    let outcome = run(&args);
    // The program's buffered output goes before the command's own and before
    // a failure report (#132). A closed stdout (`okkama ast big.ok | head`) is
    // not an error worth a panic; anything printed so far is all the reader
    // wanted.
    let _ = okkama_runtime_core::stdout::write(outcome.stdout.as_bytes());
    let _ = okkama_runtime_core::stdout::flush_with_logs();
    let _ = io::stderr().lock().write_all(outcome.stderr.as_bytes());
    // Development instrumentation (OKKAMA_DEV): flush events, write the counters, print the summary.
    okkama_devtrace::finish();
    ExitCode::from(outcome.code)
}

fn run(args: &[String]) -> Outcome {
    let Some(command) = args.first() else {
        return Outcome::failure(HELP.to_string(), EXIT_USAGE);
    };
    let rest = &args[1..];
    match command.as_str() {
        "-h" | "--help" => Outcome::success(HELP.to_string()),
        "help" => match rest.first().map(String::as_str) {
            None => Outcome::success(HELP.to_string()),
            Some("tokens") => Outcome::success(TOKENS_HELP.to_string()),
            Some("ast") => Outcome::success(AST_HELP.to_string()),
            Some("ir") => Outcome::success(IR_HELP.to_string()),
            Some("build") => Outcome::success(BUILD_HELP.to_string()),
            Some("exec") => Outcome::success(EXEC_HELP.to_string()),
            Some("man") => Outcome::success(man::HELP.to_string()),
            Some("agents") => Outcome::success(agents::HELP.to_string()),
            // Every command `--help` lists has a page (#1017): `check` and
            // `run` are on the main one, as their own `--help` shows.
            Some("check" | "run") => Outcome::success(HELP.to_string()),
            Some("fmt") => Outcome::success(FMT_HELP.to_string()),
            Some("lint") => Outcome::success(LINT_HELP.to_string()),
            Some("ext") => Outcome::success(ext::HELP.to_string()),
            Some("env") => Outcome::success(ENV_HELP.to_string()),
            Some("lsp") => Outcome::success(LSP_HELP.to_string()),
            Some("repl") => Outcome::success(repl::help()),
            #[cfg(unix)]
            Some("debug") => Outcome::success(debug::HELP.to_string()),
            Some(other) => Outcome::usage(&format!("unknown command `{other}`")),
        },
        "lsp" | "repl" => match rest {
            [flag] if flag == "--help" => {
                Outcome::success(if command == "lsp" { LSP_HELP.to_string() } else { repl::help() })
            }
            _ => {
                let argument = rest.iter().find(|argument| argument.as_str() != "--help")
                    .or_else(|| rest.get(1)).unwrap_or(command);
                Outcome::usage(&format!("unexpected argument `{argument}` for `{command}`"))
            }
        },
        #[cfg(unix)]
        "debug" => match rest {
            [flag] if flag == "--help" || flag == "-h" => Outcome::success(debug::HELP.to_string()),
            _ => Outcome::usage("name a file to debug: see `okkama help debug`"),
        },
        "-v" => Outcome::success(okkama_build_info::short("okkama")),
        "--version" | "-V" => Outcome::success(version::full(&stdlib_dir())),
        // Endpoint conformance-адаптера (`conformance/adapters/PROTOCOL.md`).
        "--ocs-capabilities" => ocs::capabilities(),
        "--ocs-request" | "--ocs-response" => ocs::request(args),
        "tokens" => tokens_command(rest),
        "ast" => ast_command(rest),
        "check" => check_command(rest),
        "fmt" => fmt_command(rest),
        "env" => env_command(rest),
        "ext" => ext::command(rest),
        "lint" => lint_command(rest),
        "man" => man::command(rest),
        "agents" => agents::command(rest, &stdlib_dir()),
        "ir" => ir_command(rest),
        "build" => build_command(rest),
        "exec" => sparrow_exec_command(rest),
        // Child side of a process worker of the core (`core.rs`).
        "--worker" => match core::worker(rest) {
            Ok(()) => Outcome { stdout: String::new(), stderr: String::new(), code: 0 },
            Err(message) => Outcome::failure(format!("okkama worker: {message}\n"), 1),
        },
        "--doctest-exec" => doctest::child(rest),
        "run" => run_command(rest),
        // Как у Perl-CLI: `okkama [-t] program.ok args…`.
        "-t" => run_command(args),
        other if other.ends_with(".ok") => run_command(args),
        other => Outcome::usage(&format!("unknown command `{other}`")),
    }
}

/// Command families have separate flags while sharing input/help handling.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
enum CommandOptions {
    Basic,
    Ast,
    /// `check` и `ir`: программа из одного или нескольких файлов.
    Program,
    Build,
}

#[derive(Default)]
struct CommandLine {
    input: Option<String>,
    /// Остальные файлы многофайлового модуля (`check`, `ir`, `build`).
    more_inputs: Vec<String>,
    /// `--tests`: тестовый режим (§14) — тесты корня вместо `main`.
    tests: bool,
    format: Option<String>,
    spans: bool,
    mode: Option<String>,
    prune_tests: bool,
    output: Option<String>,
    help: bool,
}

fn parse_command_line(args: &[String], options: CommandOptions) -> Result<CommandLine, String> {
    let mut line = CommandLine::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let (flag, inline_value) = match arg.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let mut value_for = |name: &str| -> Result<String, String> {
            match inline_value.clone() {
                Some(value) => Ok(value),
                None => iter
                    .next()
                    .cloned()
                    .ok_or_else(|| format!("option `{name}` needs a value")),
            }
        };
        match flag {
            "-h" | "--help" => line.help = true,
            "--tests" | "-t"
                if matches!(options, CommandOptions::Program | CommandOptions::Build) =>
            {
                line.tests = true;
            }
            "--format" if options != CommandOptions::Build => {
                line.format = Some(value_for("--format")?);
            }
            "--spans" if options == CommandOptions::Ast => line.spans = true,
            "--mode" if options == CommandOptions::Ast => line.mode = Some(value_for("--mode")?),
            "--prune-tests" if options == CommandOptions::Ast => line.prune_tests = true,
            "-o" | "--output" if options == CommandOptions::Build => {
                line.output = Some(value_for(flag)?);
            }
            "-" => set_input(&mut line, arg, options)?,
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            _ => set_input(&mut line, arg, options)?,
        }
    }
    Ok(line)
}

fn set_input(line: &mut CommandLine, arg: &str, options: CommandOptions) -> Result<(), String> {
    let program = matches!(options, CommandOptions::Program | CommandOptions::Build);
    if program && line.input.is_some() && arg != "-" && line.input.as_deref() != Some("-") {
        line.more_inputs.push(arg.to_string());
        return Ok(());
    }
    if line.input.is_some() {
        return Err(format!(
            "unexpected extra argument `{arg}`; only one input is accepted"
        ));
    }
    line.input = Some(arg.to_string());
    Ok(())
}

/// Reads the input as a source file, or produces the failing outcome.
fn load(input: Option<&str>) -> Result<SourceFile, Outcome> {
    let Some(input) = input else {
        return Err(Outcome::usage("missing input file (use `-` for stdin)"));
    };
    let (name, bytes) = if input == "-" {
        let mut bytes = Vec::new();
        if let Err(error) = io::stdin().lock().read_to_end(&mut bytes) {
            return Err(Outcome::failure(
                format!("okkama: cannot read standard input: {error}\n"),
                EXIT_IO,
            ));
        }
        ("<stdin>".to_string(), bytes)
    } else {
        match std::fs::read(input) {
            Ok(bytes) => (input.to_string(), bytes),
            Err(error) => {
                return Err(Outcome::failure(
                    format!("okkama: cannot read `{input}`: {error}\n"),
                    EXIT_IO,
                ));
            }
        }
    };
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(error) => {
            let offset = error.utf8_error().valid_up_to();
            return Err(Outcome::failure(
                format!(
                    "{name}: lexical error: Source is not valid UTF-8 (invalid byte at offset {offset}).\n"
                ),
                EXIT_DIAGNOSTICS,
            ));
        }
    };
    SourceFile::new(name, text)
        .map_err(|error| Outcome::failure(format!("okkama: {error}\n"), EXIT_DIAGNOSTICS))
}

/// Все файлы программы: первый (может быть `-`), затем остальные.
fn load_all(line: &CommandLine) -> Result<Vec<SourceFile>, Outcome> {
    let mut sources = vec![load(line.input.as_deref())?];
    for input in &line.more_inputs {
        sources.push(load(Some(input))?);
    }
    // The files of one module are taken in name order, so the order of the
    // arguments changes nothing — which declaration is first, the default
    // entry file, the order of tests and of diagnostics (H-16).
    sources.sort_by(|a, b| a.name().cmp(b.name()));
    Ok(sources)
}

/// Разбор файлов программы: без тестовых объявлений или, с `--tests`, с
/// тестами и fakes (§14).
/// Программа без тестов разбирается в production-грамматике: тела `test` и
/// `fake` не разбираются (§14), как у импортов и в OCS.
fn parse_all(sources: &[SourceFile], tests: bool) -> Result<Vec<ast::Program>, Outcome> {
    let mode = if tests { ParseMode::Full } else { ParseMode::Production };
    Ok(prune_all(parse_raw_in(sources, mode)?, tests))
}

/// Разбор файлов программы как есть: тесты и fakes ещё на месте.
fn parse_raw(sources: &[SourceFile]) -> Result<Vec<ast::Program>, Outcome> {
    parse_raw_in(sources, ParseMode::Full)
}

fn parse_raw_in(sources: &[SourceFile], mode: ParseMode) -> Result<Vec<ast::Program>, Outcome> {
    commands::parse(sources, mode).map_err(report_failure)
}

/// Профиль программы: производственный (тесты и fakes убраны) или тестовый.
fn prune_all(programs: Vec<ast::Program>, tests: bool) -> Vec<ast::Program> {
    commands::profile(programs, tests)
}

fn loader(tests: bool) -> FileLoader {
    let loader = FileLoader::from_env();
    if tests { loader.for_tests() } else { loader }
}

fn root_files<'a>(sources: &'a [SourceFile], programs: &'a [ast::Program]) -> Vec<RootFile<'a>> {
    commands::roots(sources, programs)
}

/// A command's failing report: its text on standard error.
fn report_failure(report: commands::Report) -> Outcome {
    Outcome::failure(report.text, EXIT_DIAGNOSTICS)
}

fn tokens_command(args: &[String]) -> Outcome {
    let line = match parse_command_line(args, CommandOptions::Basic) {
        Ok(line) => line,
        Err(message) => return Outcome::usage(&message),
    };
    if line.help {
        return Outcome::success(TOKENS_HELP.to_string());
    }
    let json = match line.format.as_deref() {
        None | Some("text") => false,
        Some("json") => true,
        Some(other) => {
            return Outcome::usage(&format!(
                "unknown token format `{other}` (use text or json)"
            ));
        }
    };
    let source = match load(line.input.as_deref()) {
        Ok(source) => source,
        Err(outcome) => return outcome,
    };
    match commands::tokens(&source, json) {
        Ok(out) => Outcome::success(out),
        Err(report) => report_failure(report),
    }
}

fn ast_command(args: &[String]) -> Outcome {
    let line = match parse_command_line(args, CommandOptions::Ast) {
        Ok(line) => line,
        Err(message) => return Outcome::usage(&message),
    };
    if line.help {
        return Outcome::success(AST_HELP.to_string());
    }
    let format = match line.format.as_deref() {
        None | Some("tree") => Format::Tree,
        Some("json") => Format::Json,
        Some(other) => {
            return Outcome::usage(&format!("unknown AST format `{other}` (use tree or json)"));
        }
    };
    let mode = match line.mode.as_deref() {
        None | Some("full") => ParseMode::Full,
        Some("production") => ParseMode::Production,
        Some(other) => {
            return Outcome::usage(&format!("unknown mode `{other}` (use full or production)"));
        }
    };
    let source = match load(line.input.as_deref()) {
        Ok(source) => source,
        Err(outcome) => return outcome,
    };
    let options = PrintOptions { spans: line.spans };
    match commands::ast(&source, mode, line.prune_tests, format, options) {
        Ok(out) => Outcome::success(out),
        Err(report) => report_failure(report),
    }
}

fn ir_command(args: &[String]) -> Outcome {
    // `--passes LIST` / `--after PASS`: the IR after some passes (H-19).
    let mut rest = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--passes" | "--after" => {
                let Some(value) = iter.next() else {
                    return Outcome::usage(&format!("{arg} needs a value"));
                };
                let spec = if arg == "--passes" {
                    commands::passes_named(value)
                } else {
                    commands::passes_after(value)
                };
                match spec {
                    Ok(spec) => lowering::select_passes(&spec),
                    Err(message) => return Outcome::usage(&message),
                }
            }
            _ => rest.push(arg.clone()),
        }
    }
    let args = &rest[..];
    let line = match parse_command_line(args, CommandOptions::Program) {
        Ok(line) => line,
        Err(message) => return Outcome::usage(&message),
    };
    if line.help {
        return Outcome::success(IR_HELP.to_string());
    }
    match line.format.as_deref() {
        None | Some("text") => {}
        Some(other) => {
            return Outcome::usage(&format!("unknown IR format `{other}` (use text)"));
        }
    }
    let sources = match load_all(&line) {
        Ok(sources) => sources,
        Err(outcome) => return outcome,
    };
    match lower_source(&sources, line.tests) {
        Ok((module, warnings)) => Outcome {
            stdout: module.to_string(),
            stderr: warnings,
            code: 0,
        },
        Err(outcome) => outcome,
    }
}

const LSP_HELP: &str = "okkama lsp — the language server

USAGE:
    okkama lsp

Speaks the Language Server Protocol on standard input and output, for
editors: diagnostics, hover, go to definition, completion, signature help,
document symbols, references, highlights, rename and formatting. Open files
are checked from the editor's buffers; std comes from OKKAMA_STDLIB_DIR or the
`stdlibPath` initialization option. Diagnostics are those of `okkama lint`
except the missing-docs warning (an undocumented public declaration), left
out while editing; `okkama lint` still reports it, and a completed std
documentation wave's missing-docs error still shows.

A file is checked with the other files of its module, as `okkama check`
takes them: in a blade project, the entries of the program or of an app
that includes the file (a file no entry lists is checked alone); outside
a project, the files of its directory that declare the same module and a
name the module's files use,
unless two of them declare it or one brings a second `main()`. A sibling's
error is shown in the sibling.
";

const FMT_HELP: &str = "okkama fmt — format Okkama source files

USAGE:
    okkama fmt [-w | --check] <FILE|->...

Prints the formatted text of one FILE (or `-`, standard input) to standard
output. `-w` rewrites every FILE in place; `--check` changes nothing and prints
a unified diff of what it would change in each FILE that is not formatted
(`--- FILE`, `+++ FILE<TAB>(formatted)`, three lines of context; exit status 1
if any). In a changed line, trailing spaces show as `·`, trailing tabs as `→`
and a carriage return as `␍`; `\\ No newline at end of file` follows a last
line without one. The style is
perlstyle: 4-space indentation, one statement or member per line, `else` and
`catch` on their own line, spaces around binary operators and after commas.
Only whitespace changes: tokens and comments are kept and verified.
";

const LINT_HELP: &str = "okkama lint — errors, warnings and lint findings

USAGE:
    okkama lint <FILE>...

Checks each FILE like `okkama check` (imports included; files with tests in
test mode), with the other files of its module, as the editor does: the files
`[build] entry` of blade.toml lists with it, or, outside a project, the files
of its directory and the other FILEs of the same module that declare a name it
uses. Reports everything check reports, then adds the lint rules:
unused-import, unused-let, unused-hidden, unreachable, snake-case,
hidden-error, non-exhaustive-match, doc-note (a comment that documents no
declaration, or a module overview on both sides of the imports),
missing-docs, unresolved-doc-link, word-list-comma and word-list-quotes
(punctuation inside `qw/…/`), and the notes accessor (a public action without
parameters whose body only returns one of its object's fields; not one that
answers a role the object does, nor `string()`) and keyed-forwarding (every
public variant of a keyed family, three or more, only hands its parameters
unchanged to an ordinary public action of another public object, over at least three objects and three actions). A generated
file (first line `// Generated by GENERATOR from INPUT. Do not edit.`) gets
no lint finding; its errors still show. A FILE with syntax errors keeps the
findings of its declarations that parse.
Missing public docs warn for user modules. Completed std documentation waves
require full public declaration coverage; other std areas still warn. Prints
`file:line:column: severity[rule]: message` (check's findings without a
rule), severity `error`, `warning` or `note`; a rule that checks an idiom of
the catalogue (accessor, hidden-error, non-exhaustive-match,
keyed-forwarding) adds the line
`    = idiom OI-NNN (title): URL`, the page the editor links the rule to.
Exit status 1 if an error or a warning was reported, 0 if there are only
notes or nothing: a note is a question for the author and never fails the run.
accessor asks whether the caller needs the promised value or makes a decision
that belongs to the object; a query that returns a stored value can be right. A `let` whose name starts with `_` is never
reported as unused, nor an import a builtin needs (`ordering()` compares
through `Comparing`).
";

fn lint_command(args: &[String]) -> Outcome {
    let mut files = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Outcome::success(LINT_HELP.to_string()),
            other if other.starts_with('-') => {
                return Outcome::usage(&format!("unknown lint option `{other}`"));
            }
            other => files.push(other.to_string()),
        }
    }
    if files.is_empty() {
        return Outcome::usage("lint needs a FILE");
    }
    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut code = 0;
    // Each file with its module's other files, as the editor takes them (#1640).
    let given: Vec<PathBuf> = files.iter().map(|file| lsp::source_set::canonical(Path::new(file))).collect();
    let open = HashMap::new();
    let mut headers = lsp::source_set::Headers::default();
    // An error of a file that several others are analysed with is said once.
    let mut said = HashSet::new();
    for (file, path) in files.iter().zip(&given) {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(error) => {
                stderr.push_str(&format!("okkama: cannot read `{file}`: {error}\n"));
                code = EXIT_IO;
                continue;
            }
        };
        let source = match SourceFile::new(path.display().to_string(), text) {
            Ok(source) => source,
            Err(error) => {
                stderr.push_str(&format!("okkama: {error}\n"));
                code = EXIT_IO;
                continue;
            }
        };
        let set = lsp::source_set::source_set(path, &std::rc::Rc::from(source.text()), &open, &given, &mut headers);
        let sources: Vec<SourceFile> =
            set.iter().filter_map(|(path, text)| SourceFile::new(path.display().to_string(), text.to_string()).ok()).collect();
        let Some(checked) = sources.iter().position(|other| other.name() == source.name()) else {
            continue;
        };
        // #1337: the inspection with check's later stages (lowering, the literal Regex patterns), so lint
        // reports what check reports, from the same analysis.
        let inspection = commands::lint_inspect(&sources, checked, &mut loader);
        for found in &inspection.diagnostics {
            // A given file by the name it was given.
            let shown = given
                .iter()
                .position(|path| path.as_os_str() == found.path.as_str())
                .map_or_else(|| found.path.clone(), |at| files[at].clone());
            let place = (found.range.start.line, found.range.start.character);
            if !said.insert((found.path.clone(), place, found.code.clone(), found.message.clone())) {
                continue;
            }
            let severity = found.severity.as_str();
            let rule = found
                .code
                .as_ref()
                .map_or(String::new(), |code| format!("[{code}]"));
            stdout.push_str(&format!(
                "{shown}:{}:{}: {severity}{rule}: {}\n",
                found.range.start.line + 1,
                found.range.start.character + 1,
                found.message
            ));
            // The rule's idiom (#1633), the page the editor links the diagnostic's code to.
            if let Some(doc) = found.code.as_deref().and_then(okkama_compiler::ide::rule_doc) {
                stdout.push_str(&format!("    = idiom {} ({}): {}\n", doc.idiom, doc.title, doc.url()));
            }
            // A note is a review aid (#1195): shown, never a failure.
            if code == 0 && found.severity != okkama_compiler::ide::Severity::Note {
                code = 1;
            }
        }
    }
    Outcome {
        stdout,
        stderr,
        code,
    }
}


fn fmt_command(args: &[String]) -> Outcome {
    let mut write = false;
    let mut check = false;
    let mut files = Vec::new();
    for arg in args {
        match arg.as_str() {
            "-h" | "--help" => return Outcome::success(FMT_HELP.to_string()),
            "-w" | "--write" => write = true,
            "--check" => check = true,
            other if other.starts_with('-') && other != "-" => {
                return Outcome::usage(&format!("unknown fmt option `{other}`"));
            }
            other => files.push(other.to_string()),
        }
    }
    if files.is_empty() {
        return Outcome::usage("fmt needs a FILE (or `-` for standard input)");
    }
    if write && check {
        return Outcome::usage("use either -w or --check");
    }
    if !write && !check && files.len() > 1 {
        return Outcome::usage(
            "printing to standard output takes one FILE; use -w or --check for several",
        );
    }
    let mut stdout = String::new();
    let mut stderr = String::new();
    let mut failed = false;
    let mut io_failed = false;
    let mut unformatted = false;
    for file in &files {
        let text = if file == "-" {
            let mut text = String::new();
            if let Err(error) = io::stdin().read_to_string(&mut text) {
                // A read error is an input/output error, as for a file (#1017).
                stderr.push_str(&format!("okkama: cannot read standard input: {error}\n"));
                io_failed = true;
                continue;
            }
            text
        } else {
            match std::fs::read_to_string(file) {
                Ok(text) => text,
                Err(error) => {
                    stderr.push_str(&format!("okkama: cannot read `{file}`: {error}\n"));
                    io_failed = true;
                    continue;
                }
            }
        };
        let name = if file == "-" {
            "<stdin>"
        } else {
            file.as_str()
        };
        let source = match SourceFile::new(name, text.clone()) {
            Ok(source) => source,
            Err(error) => {
                stderr.push_str(&format!("okkama: {error}\n"));
                failed = true;
                continue;
            }
        };
        let formatted = match commands::format(&source) {
            Ok(formatted) => formatted,
            Err(report) => {
                stderr.push_str(&report.text);
                failed = true;
                continue;
            }
        };
        if check {
            if formatted != text {
                // What would change, as a unified diff (#1198); the status alone says whether anything would.
                stdout.push_str(&commands::format_diff(name, &text, &formatted));
                unformatted = true;
            }
        } else if write && file != "-" {
            if formatted != text
                && let Err(error) = std::fs::write(file, &formatted) {
                    stderr.push_str(&format!("okkama: cannot write `{file}`: {error}\n"));
                    io_failed = true;
                }
        } else {
            stdout.push_str(&formatted);
        }
    }
    Outcome {
        stdout,
        stderr,
        code: if io_failed {
            EXIT_IO
        } else if failed {
            EXIT_DIAGNOSTICS
        } else if unformatted {
            1
        } else {
            0
        },
    }
}

fn check_command(args: &[String]) -> Outcome {
    let line = match parse_command_line(args, CommandOptions::Program) {
        Ok(line) => line,
        Err(message) => return Outcome::usage(&message),
    };
    if line.help {
        return Outcome::success(HELP.to_string());
    }
    if line.format.is_some() {
        // `check` has one output; `--format` was accepted and ignored (#1017).
        return Outcome::usage("check has no --format option");
    }
    let sources = match load_all(&line) {
        Ok(sources) => sources,
        Err(outcome) => return outcome,
    };
    let report = commands::check(&sources, line.tests, &mut loader);
    if report.failed() {
        return report_failure(report);
    }
    Outcome {
        stdout: String::new(),
        stderr: report.text,
        code: 0,
    }
}

/// The same source-to-IR pipeline serves both inspection and artifact builds.
///
/// IR describes the production program: test and fake declarations are removed
/// by the explicit pruning pass before lowering, never skipped by it.
fn lower_source(sources: &[SourceFile], tests: bool) -> Result<(ir::Module, String), Outcome> {
    commands::lower(sources, tests, &mut loader)
        .map(|(module, warnings)| (module, warnings.text))
        .map_err(report_failure)
}

/// Импорты из файлов, как в Perl: сначала рядом с импортирующим файлом и в
/// корне его пакета (`blade.toml`), затем системные каталоги
/// `OKKAMA_IMPORT_DIRS` (через `:`), затем std (`OKKAMA_STDLIB_DIR`, по
/// умолчанию `/usr/local/lib/okkama/std`). `pkg/…` — зависимости из `pkg/`
/// корня проекта; файлы std ищут импорты только в std.
struct FileLoader {
    import_dirs: Vec<PathBuf>,
    /// Filesystem lookup caches live for one compilation/editor snapshot.
    package_roots: std::collections::HashMap<PathBuf, Option<PathBuf>>,
    generated_dirs: std::collections::HashMap<PathBuf, Option<PathBuf>>,
    canonical_paths: std::collections::HashMap<PathBuf, PathBuf>,
    importer_paths: std::collections::HashMap<String, PathBuf>,
    stdlib: PathBuf,
    /// Тестовый режим (§14): импорты разбираются с fakes и тестами.
    test_mode: bool,
    /// Failed virtual templates shadow even a stale generated file on disk.
    unavailable: std::collections::HashSet<PathBuf>,
    /// Несохранённые тексты открытых в редакторе файлов (`okkama lsp`), по
    /// каноническому пути.
    overlay: std::collections::HashMap<PathBuf, std::rc::Rc<str>>,
    /// The directory diagnostics name found files relative to (#1119): the current one, canonical. `None`
    /// names them by their canonical path: the language server, whose names are files' URIs, and
    /// `okkama man`, whose export records them.
    base: Option<String>,
    /// Where the modules read by this loader and its kin came from, by the module's declared name, for a caller that
    /// asks (the REPL, #1538).
    files: Option<std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, String>>>>,
}

impl FileLoader {
    /// Std из запроса conformance; каталоги импорта — из окружения.
    fn with_stdlib(stdlib: PathBuf) -> Self {
        let mut loader = Self::from_env();
        loader.set_stdlib(stdlib);
        loader
    }

    fn set_stdlib(&mut self, stdlib: PathBuf) {
        self.stdlib = std::fs::canonicalize(&stdlib).unwrap_or(stdlib);
    }

    fn from_env() -> Self {
        Self {
            import_dirs: import_dirs(),
            stdlib: {
                let dir = stdlib_dir();
                std::fs::canonicalize(&dir).unwrap_or(dir)
            },
            package_roots: Default::default(),
            generated_dirs: Default::default(),
            canonical_paths: Default::default(),
            importer_paths: Default::default(),
            test_mode: false,
            overlay: std::collections::HashMap::new(),
            unavailable: std::collections::HashSet::new(),
            base: current_dir(),
            files: None,
        }
    }

    fn for_tests(mut self) -> Self {
        self.test_mode = true;
        self
    }
}

impl ModuleLoader for FileLoader {
    fn load(&mut self, path: &str, importer: &str) -> Result<Option<LoadedModule>, String> {
        let (file, dirs) = self.candidates(path, importer)?;
        self.load_from(&file, &dirs)
    }

    fn resolve(&mut self, path: &str, importer: &str) -> Result<Option<String>, String> {
        let (file, dirs) = self.candidates(path, importer)?;
        Ok(self.locate_overlay(&file, &dirs).map(|found| found.display().to_string()))
    }

    fn resolve_std(&mut self, path: &str, _importer: &str) -> Result<Option<String>, String> {
        Ok(locate(&format!("{path}.ok"), std::slice::from_ref(&self.stdlib)).map(|found| found.display().to_string()))
    }

    fn folder(&mut self, folder: &str, importer: &str) -> Option<std::collections::BTreeMap<String, String>> {
        let itself = self.importer(importer);
        let itself = self.canonical_path(&itself);
        let mut files: Option<std::collections::BTreeMap<String, String>> = None;
        let std_importer = self.in_std(&itself);
        let dirs = self.search_dirs(&format!("{folder}/file"), importer).into_iter().flat_map(|dir| {
            let source = dir.join(folder);
            let generated = if std_importer || self.in_std(&source) {
                None
            } else {
                self.generated_module(&source.join("<module>"))
                    .and_then(|file| file.parent().map(Path::to_path_buf))
            };
            std::iter::once(source).chain(generated)
        });
        for dir in dirs {
            let Ok(dir) = std::fs::canonicalize(dir) else { continue };
            let Ok(entries) = std::fs::read_dir(&dir) else { continue };
            let files = files.get_or_insert_default();
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str().and_then(|name| name.strip_suffix(".ok")) else { continue };
                if name.is_empty() || name.starts_with('.') || files.contains_key(name) {
                    continue;
                }
                // `dir` is canonical: only a link names another file.
                let file = match entry.file_type() {
                    Ok(kind) if kind.is_file() => entry.path(),
                    Ok(kind) if kind.is_symlink() => match std::fs::canonicalize(entry.path()) {
                        Ok(file) if file.is_file() => file,
                        _ => continue,
                    },
                    _ => continue,
                };
                if itself != file {
                    files.insert(name.to_string(), file.display().to_string());
                }
            }
        }
        files
    }

    fn read(&mut self, id: &str) -> Option<String> {
        match self.overlay.get(Path::new(id)) {
            Some(text) => Some(text.to_string()),
            None => std::fs::read_to_string(id).ok(),
        }
    }

    /// В blade-проекте `pkg/…` — только прямые зависимости пакета, которому
    /// принадлежит импортирующий файл; вне проекта `pkg/` — обычный каталог.
    fn check_import(&mut self, path: &str, importer: &str) -> Result<(), String> {
        if !manifest::is_dependency_path(path) {
            return Ok(());
        }
        let importer = self.importer(importer);
        if self.in_std(&importer) {
            return Ok(());
        }
        let Some(package) = self.package_root(&importer) else {
            return Ok(());
        };
        let found = manifest::Manifest::read(&package)?;
        if found.dependency_of(path).is_none() {
            let name = path.split('/').nth(1).unwrap_or_default();
            return Err(not_a_dependency(name, &package));
        }
        Ok(())
    }

    /// The same rule for the file an import found, whatever its path was written as (#1951): `"../pkg/json/src/api"`
    /// is that file too. A package's own files and those outside `pkg/` are free to import.
    fn check_found(&mut self, id: &str, importer: &str) -> Result<(), String> {
        let (found, importer) = (Path::new(id), self.importer(importer));
        if self.in_std(found) || self.in_std(&importer) {
            return Ok(());
        }
        let Some(package) = self.package_root(&importer) else {
            return Ok(());
        };
        let installed = manifest::project_root(&package).join(manifest::PKG);
        let Ok(inside) = found.strip_prefix(&installed) else {
            return Ok(());
        };
        let owner = self.package_root(found);
        if owner.as_ref() == Some(&package) && package.starts_with(&installed) {
            return Ok(());
        }
        let wanted = manifest::Manifest::read(&package)?;
        let path = |path: &Path| path.iter().map(|part| part.to_string_lossy()).collect::<Vec<_>>().join("/");
        let name = match owner.as_deref().and_then(|owner| owner.strip_prefix(&installed).ok()) {
            Some(name) if wanted.dependencies.contains_key(&path(name)) => return Ok(()),
            Some(name) => path(name),
            // A package put there by hand, without a manifest of its own.
            None if wanted.dependency_of(&format!("{}/{}", manifest::PKG, path(inside))).is_some() => return Ok(()),
            None => inside.iter().next().unwrap_or_default().to_string_lossy().into_owned(),
        };
        Err(not_a_dependency(&name, &package))
    }

    fn in_project(&mut self, file: &str) -> bool {
        let file = self.importer(file);
        !self.in_std(&file) && self.package_root(&file).is_some()
    }

    /// `std.…`: модуль только из std, а не из каталога импорта или программы.
    fn load_std(&mut self, path: &str, _importer: &str) -> Result<Option<LoadedModule>, String> {
        let stdlib = self.stdlib.clone();
        self.load_from(&format!("{path}.ok"), &[stdlib])
    }

    /// A file is the file system's: `std/json.ok` typed from the repository and the found std file are one.
    fn identity(&mut self, file: &str) -> String {
        self.canonical_path(Path::new(file)).display().to_string()
    }
}

/// The package rooted at `package` imports from `name`, which its manifest does not declare.
fn not_a_dependency(name: &str, package: &Path) -> String {
    format!("\"{name}\" is not a dependency: add it to [dependencies] in {}", package.join(manifest::MANIFEST).display())
}

/// The current directory, canonical, as found files are named (#1119).
fn current_dir() -> Option<String> {
    let dir = std::env::current_dir().ok()?;
    Some(std::fs::canonicalize(&dir).unwrap_or(dir).display().to_string())
}

/// Путь импортирующего файла; у виртуальных (`<stdin>`, `<repl>`) — в текущем каталоге.
fn importer_path(importer: &str) -> PathBuf {
    let path = if importer.starts_with('<') {
        Path::new(".").join("<input>")
    } else {
        PathBuf::from(importer)
    };
    let absolute = std::path::absolute(&path).unwrap_or(path);
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => { normalized.pop(); }
            other => normalized.push(other.as_os_str()),
        }
    }
    let absolute = normalized;
    match (absolute.parent(), absolute.file_name()) {
        (Some(dir), Some(name)) => std::fs::canonicalize(dir)
            .map(|dir| dir.join(name))
            .unwrap_or(absolute),
        _ => absolute,
    }
}

/// The first file `file` of the directories `dirs`, canonical.
fn locate(file: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let candidate = dirs.iter().map(|dir| dir.join(file)).find(|candidate| candidate.is_file())?;
    Some(std::fs::canonicalize(&candidate).unwrap_or(candidate))
}

impl FileLoader {
    fn importer(&mut self, importer: &str) -> PathBuf {
        if let Some(path) = self.importer_paths.get(importer) {
            return path.clone();
        }
        let path = importer_path(importer);
        self.importer_paths.insert(importer.to_string(), path.clone());
        path
    }

    fn canonical_path(&mut self, file: &Path) -> PathBuf {
        if let Some(path) = self.canonical_paths.get(file) {
            return path.clone();
        }
        let canonical = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        self.canonical_paths.insert(file.to_path_buf(), canonical.clone());
        canonical
    }

    /// Cache every visited directory, including misses and nested package roots.
    fn package_root(&mut self, file: &Path) -> Option<PathBuf> {
        let mut visited = Vec::new();
        let mut root = None;
        for dir in file.ancestors().skip(1) {
            if let Some(cached) = self.package_roots.get(dir) {
                root = cached.clone();
                break;
            }
            visited.push(dir.to_path_buf());
            if dir.join(manifest::MANIFEST).is_file() {
                root = Some(dir.to_path_buf());
                break;
            }
        }
        for dir in visited {
            self.package_roots.insert(dir, root.clone());
        }
        root
    }

    fn generated_dir(&mut self, root: &Path) -> Option<PathBuf> {
        self.generated_dirs.entry(root.to_path_buf()).or_insert_with(|| {
            let dir = root.join("target/generated");
            // Unsaved editor templates need no on-disk generated directory.
            (dir.is_dir() || self.overlay.keys().chain(self.unavailable.iter()).any(|file| file.starts_with(&dir)))
                .then_some(dir)
        }).clone()
    }

    /// Std never participates in package generation, even inside a Blade project.
    fn generated_module(&mut self, file: &Path) -> Option<PathBuf> {
        if self.in_std(file) { return None; }
        let root = self.package_root(file)?;
        let relative = file.strip_prefix(&root).ok()?;
        if relative.starts_with("target") { return None; }
        Some(self.generated_dir(&root)?.join(relative))
    }

    /// The file name of import `path` and the directories to look in.
    fn candidates(&mut self, path: &str, importer: &str) -> Result<(String, Vec<PathBuf>), String> {
        let file = if path.ends_with(".ok") {
            path.to_string()
        } else {
            format!("{path}.ok")
        };
        // A module never imports itself: `"json"` from app/json.ok skips
        // app/json.ok and finds std/json.
        let itself = self.importer(importer);
        let itself = self.canonical_path(&itself);
        let std_importer = self.in_std(&itself);
        let mut dirs = Vec::new();
        for dir in self.search_dirs(path, importer) {
            let real = dir.join(&file);
            let candidate = self.canonical_path(&real);
            if candidate == itself { continue; }
            if std_importer || self.in_std(&real) {
                dirs.push(dir);
                continue;
            }
            let generated = self.generated_module(&candidate);
            if generated.as_ref() == Some(&itself) { continue; }
            if let Some(generated) = generated {
                let exists = |p: &Path| p.is_file() || self.overlay.contains_key(p) || self.unavailable.contains(p);
                if exists(&real) && exists(&generated) {
                    return Err(format!("both {} and its generated module {}", real.display(), generated.display()));
                }
            }
            dirs.push(dir);
        }
        Ok((file, dirs))
    }

    fn in_std(&self, file: &Path) -> bool {
        file.starts_with(&self.stdlib)
    }

    /// Каталоги поиска импорта `path` из файла `importer`, по порядку.
    fn search_dirs(&mut self, path: &str, importer: &str) -> Vec<PathBuf> {
        let importer = self.importer(importer);
        let base = importer
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        // Std imports name modules from the std root (`"template"`), so
        // the root comes first: `"json"` from std/template/filter.ok is std/json.
        if self.in_std(&importer) {
            return vec![self.stdlib.clone(), base];
        }
        let package = self.package_root(&importer);
        if let Some(package) = &package
            && manifest::is_dependency_path(path) {
                return vec![manifest::project_root(package)];
            }
        let base = package.as_ref().and_then(|root| {
            base.strip_prefix(root.join("target/generated")).ok().map(|relative| root.join(relative))
        }).unwrap_or(base);
        let mut dirs = vec![base];
        if let Some(package) = package {
            if !dirs.contains(&package) { dirs.push(package.clone()); }
            if let Some(generated) = self.generated_dir(&package) { dirs.push(generated); }
        }
        dirs.extend(self.import_dirs.iter().cloned());
        dirs.push(self.stdlib.clone());
        dirs
    }

    /// Virtual editor modules take their place in the ordinary import search order.
    fn locate_overlay(&mut self, file: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
        dirs.iter().find_map(|dir| {
            let candidate = dir.join(file);
            let generated = if self.in_std(dir) { None } else { self.generated_module(&candidate) };
            std::iter::once(candidate).chain(generated).find_map(|candidate| {
                let canonical = self.canonical_path(&candidate);
                (self.unavailable.contains(&canonical) || self.overlay.contains_key(&canonical) || canonical.is_file()).then_some(canonical)
            })
        })
    }

    /// Первый файл `file` из каталогов `dirs`, разобранный как модуль.
    fn load_from(&mut self, file: &str, dirs: &[PathBuf]) -> Result<Option<LoadedModule>, String> {
        if let Some(canonical) = self.locate_overlay(file, dirs) {
            if self.unavailable.contains(&canonical) { return Err(format!("template module {} is unavailable", canonical.display())); }
            let id = canonical.display().to_string();
            let name = self.base.as_deref().map_or_else(|| id.clone(), |base| okkama_compiler::source::display_name(&id, base));
            let text = match self.overlay.get(&canonical) {
                Some(text) => text.to_string(),
                None => std::fs::read_to_string(&canonical)
                    .map_err(|error| format!("okkama: cannot read import `{name}`: {error}\n"))?,
            };
            let module = commands::module(id, name, text, self.test_mode)?;
            if let Some(files) = &self.files {
                let path: Vec<&str> = module.program.module.path.iter().map(|part| part.text.as_str()).collect();
                files.borrow_mut().insert(path.join("/"), module.id.clone());
            }
            return Ok(Some(module));
        }
        Ok(None)
    }
}

fn build_command(args: &[String]) -> Outcome {
    let line = match parse_command_line(args, CommandOptions::Build) {
        Ok(line) => line,
        Err(message) => return Outcome::usage(&message),
    };
    if line.help {
        return Outcome::success(BUILD_HELP.to_string());
    }
    let output = match line.output.as_deref() {
        Some("") => return Outcome::usage("output file path must not be empty"),
        Some(output) => output,
        None => return Outcome::usage("missing output file (use -o FILE)"),
    };
    // #1486: an output that names a directory (an existing one, or a path ending in a separator) is refused
    // by its own path before anything is compiled or written, not through the map written beside it.
    if output.ends_with('/') || output.ends_with(std::path::MAIN_SEPARATOR) || Path::new(output).is_dir() {
        return Outcome::failure(format!("okkama: cannot write `{output}`: it is a directory\n"), EXIT_IO);
    }
    let Some(artifact_name) = Path::new(output).file_stem().and_then(|name| name.to_str()) else {
        return Outcome::usage("output path must contain a file name");
    };
    let sources = match load_all(&line) {
        Ok(sources) => sources,
        Err(outcome) => return outcome,
    };
    let (artifact, module, warnings) = match commands::compile(&sources, line.tests, &mut loader, artifact_name) {
        Ok(built) => built,
        Err(report) => return report_failure(report),
    };
    // Publish the source map first: a map failure must leave any previous SPB intact.
    // Devices and other non-regular destinations have no companion map.
    let regular = std::fs::metadata(output).map_or(true, |metadata| metadata.is_file());
    if regular {
        let base = current_dir().unwrap_or_default();
        if let Err(message) = stack_map::write(Path::new(output), &module, artifact.main(), &base, &stdlib_dir()) {
            return Outcome::failure(format!("{}okkama: {message}\n", warnings.text), EXIT_IO);
        }
    }
    // Open the destinations only after generation and the map write succeed.
    let directory = Path::new(output).parent().unwrap_or(Path::new(""));
    for (index, file) in artifact.files.iter().enumerate() {
        let path = if index == 0 {
            Path::new(output).to_path_buf()
        } else {
            directory.join(&file.name)
        };
        if let Some(parent) = path.parent().filter(|_| index > 0)
            && let Err(error) = std::fs::create_dir_all(parent) {
                return Outcome::failure(
                    format!("{}okkama: cannot create `{}`: {error}\n", warnings.text, parent.display()),
                    EXIT_IO,
                );
            }
        if let Err(error) = std::fs::write(&path, &file.bytes) {
            return Outcome::failure(
                format!("{}okkama: cannot write `{}`: {error}\n", warnings.text, path.display()),
                EXIT_IO,
            );
        }
    }
    Outcome {
        stdout: String::new(),
        stderr: warnings.text,
        code: 0,
    }
}

/// `okkama run`: Sparrow (JIT) в процессе, единственный движок (Tweed, 2026-11-20).
/// Файлы модуля — первый и следующие
/// за ним существующие `.ok`; остальное (после необязательного `--`) —
/// аргументы программы.
fn run_command(args: &[String]) -> Outcome {
    let mut rest = args;
    let mut tests = false;
    let mut filters: Vec<String> = Vec::new();
    let mut format: Option<test_report::ReportFormat> = None;
    let mut seed: Option<u64> = None;
    let mut workers: Option<usize> = None;
    let mut test_timeout: Option<std::time::Duration> = None;
    let mut worker_test: Option<String> = None;
    let mut worker_result: Option<PathBuf> = None;
    let mut limits = sparrow_core::budget::Limits::default();
    // The step, memory and output budgets as given, for test workers (#1017).
    let mut budgets: Vec<String> = Vec::new();
    while let Some(first) = rest.first() {
        match first.as_str() {
            "-t" | "--tests" => tests = true,
            "--filter" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage("--filter needs a text to look for in test names");
                };
                filters.push(value.clone());
                rest = &rest[1..];
            }
            "--report" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage("--report needs a format: human, json or junit");
                };
                match test_report::ReportFormat::named(value) {
                    Ok(named) => format = Some(named),
                    Err(message) => return Outcome::usage(&message),
                }
                rest = &rest[1..];
            }
            "--seed" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage("--seed needs a whole number");
                };
                match test_seed(value) {
                    Ok(value) => seed = Some(value),
                    Err(message) => return Outcome::usage(&message),
                }
                rest = &rest[1..];
            }
            "--workers" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage("--workers needs a whole number");
                };
                match workers::worker_count(value) {
                    Ok(count) => workers = Some(count),
                    Err(message) => return Outcome::usage(&message),
                }
                rest = &rest[1..];
            }
            "--test-timeout" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage("--test-timeout needs seconds");
                };
                match workers::test_timeout(value) {
                    Ok(limit) => test_timeout = Some(limit),
                    Err(message) => return Outcome::usage(&message),
                }
                rest = &rest[1..];
            }
            // Служебные ключи процесса-воркера тестов (#938).
            "--worker-test" | "--worker-result" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage(&format!("{first} needs a value"));
                };
                if first == "--worker-test" {
                    worker_test = Some(value.clone());
                } else {
                    worker_result = Some(PathBuf::from(value));
                }
                rest = &rest[1..];
            }
            "-h" | "--help" => return Outcome::success(HELP.to_string()),
            "--" => {
                rest = &rest[1..];
                break;
            }
            "--no-native" => {
                limits.no_native = true;
                budgets.push(first.clone());
            }
            budget if budget.starts_with("--max-") || budget == "--timeout" || budget == "--ext" => {
                let Some(value) = rest.get(1) else {
                    return Outcome::usage(&format!("{budget} needs a value"));
                };
                match limits.option(budget, value) {
                    Ok(true) => {},
                    Ok(false) => return Outcome::usage(&format!("unknown option `{budget}`")),
                    Err(message) => return Outcome::usage(&message),
                }
                if budget != "--timeout" {
                    budgets.extend([budget.to_owned(), value.clone()]);
                }
                rest = &rest[1..];
            }
            other if other.starts_with('-') && other != "-" => {
                return Outcome::usage(&format!("unknown option `{other}`"));
            }
            _ => break,
        }
        rest = &rest[1..];
    }
    if !filters.is_empty() && !tests {
        return Outcome::usage("--filter selects tests: use it with -t");
    }
    if format.is_some() && !tests {
        return Outcome::usage("--report reports tests: use it with -t");
    }
    if seed.is_some() && !tests {
        return Outcome::usage("--seed orders tests: use it with -t");
    }
    if workers.is_some() && !tests {
        return Outcome::usage("--workers runs tests: use it with -t");
    }
    if limits.interrupt.is_some() && workers.is_some() {
        // --timeout bounds a run in this process; a worker's run is bounded by
        // --test-timeout (#1017: it was accepted and did nothing).
        return Outcome::usage("--timeout bounds a run in one process: with --workers, use --test-timeout");
    }
    if test_timeout.is_some() && workers.is_none() {
        // A deadline needs a process to stop (#938): no silent isolation.
        return Outcome::usage("--test-timeout needs --workers: a test past its deadline is stopped with its process");
    }
    if (worker_test.is_some() != worker_result.is_some()) || (worker_test.is_some() && !tests) {
        return Outcome::usage("--worker-test and --worker-result are for okkama's own test workers");
    }
    let Some((input, mut program_args)) = rest.split_first() else {
        return Outcome::usage("missing input file");
    };
    let mut line = CommandLine {
        input: Some(input.clone()),
        tests,
        ..CommandLine::default()
    };
    while let Some((next, tail)) = program_args.split_first() {
        if !(next.ends_with(".ok") && Path::new(next).is_file()) {
            break;
        }
        line.more_inputs.push(next.clone());
        program_args = tail;
    }
    if program_args.first().map(String::as_str) == Some("--") {
        program_args = &program_args[1..];
    }
    // A test run has no `main` to receive arguments (#1280): what followed the
    // files was dropped, so `run -t app.ok --filter X` ran every test.
    if let (true, Some(extra)) = (tests, program_args.first()) {
        return Outcome::usage(&after_test_files(extra));
    }
    // Before the standard input is read.
    if !tests && let Err(outcome) = entered() {
        return outcome;
    }
    // A test run that reaches no verdict exits 4, failed tests 1 (#339).
    let unrun = |outcome: Outcome| if tests && outcome.code == EXIT_DIAGNOSTICS {
        Outcome { code: EXIT_TEST_RUN, ..outcome }
    } else {
        outcome
    };
    let sources = match load_all(&line) {
        Ok(sources) => sources,
        Err(outcome) => return unrun(outcome),
    };
    // A test worker runs one test; its parent checked the doctests (#938).
    let docs = if tests && worker_test.is_none() {
        doctest::check(&sources, &filters)
    } else {
        Outcome::success(String::new())
    };
    if docs.code != 0 {
        // A syntax error is a source error, which reaches no verdict (4), as
        // when lowering finds it; a failed example is a failed test (1).
        // `doctest::check` parses first, so the parse is repeated only to
        // tell the two apart (#1017).
        return if parse_raw(&sources).is_err() { unrun(docs) } else { docs };
    }
    if tests && !docs.stdout.is_empty() {
        let parsed = match parse_raw(&sources) { Ok(parsed) => parsed, Err(outcome) => return outcome };
        if !parsed.iter().any(okkama_compiler::ide::program_has_tests) { return docs; }
    }
    let (mut module, warnings) = match lower_source(&sources, line.tests) {
        Ok(lowered) => lowered,
        Err(outcome) => return unrun(outcome),
    };
    let _ = io::stderr().lock().write_all(warnings.as_bytes());
    // Without `main` nothing runs: a rejection, not a run failure (#1436).
    if !tests
        && let Err(report) = commands::require_entry(&module, &sources[0])
    {
        return report_failure(report);
    }
    let mut plan = test_report::TestPlan { seed, ..Default::default() };
    if !select_tests(&mut module, &filters, &mut plan) {
        if !docs.stdout.is_empty() { return docs; }
        let texts: Vec<String> = filters.iter().map(|text| format!("{text:?}")).collect();
        // The owner's review of #339: a filter that selects nothing keeps
        // its existing error behaviour, exit 1 with this diagnostic.
        return Outcome::failure(format!("okkama: no test name contains {}\n", texts.join(" or ")), EXIT_DIAGNOSTICS);
    }
    if let (Some(name), Some(tests)) = (&worker_test, module.tests.as_mut()) {
        tests.retain(|(test, _)| test == name);
    }
    if let (Some(count), Some(selected)) = (workers, module.tests.as_ref()) {
        let names: Vec<String> = selected.iter().map(|(name, _)| name.clone()).collect();
        if names.is_empty() {
            return unrun(Outcome::failure("okkama: Test run requires at least one test\n".to_owned(), EXIT_DIAGNOSTICS));
        }
        let exe = match std::env::current_exe() {
            Ok(exe) => exe,
            Err(error) => return Outcome::failure(format!("okkama: cannot find this executable: {error}\n"), EXIT_IO),
        };
        let mut inputs = vec![input.clone()];
        inputs.extend(line.more_inputs.iter().cloned());
        let pool = workers::Pool { exe, filters: filters.clone(), budgets, inputs, workers: count, deadline: test_timeout };
        let report = workers::run(&pool, &names, seed);
        let format = format.unwrap_or(test_report::ReportFormat::Human);
        let mut outcome = Outcome {
            stdout: match format {
                test_report::ReportFormat::Human => sparrow_core::human_report(&report),
                test_report::ReportFormat::Json => test_report::json(&report, input),
                test_report::ReportFormat::Junit => test_report::junit(&report, input),
            },
            stderr: String::new(),
            code: u8::from(!report.passed()),
        };
        if format == test_report::ReportFormat::Human {
            outcome.stdout.push_str(&docs.stdout);
        } else {
            outcome.stderr.push_str(&docs.stdout);
        }
        return outcome;
    }
    provide_icu();
    let program = match codegen::sparrow::generate(&module) {
        Ok(program) => program,
        Err(error) => return unrun(Outcome::failure(format!("okkama: {error}\n"), EXIT_DIAGNOSTICS)),
    };
    let bytes = match okkama_sparrow::encode(&program) {
        Ok(bytes) => bytes,
        Err(error) => return unrun(Outcome::failure(format!("okkama: {error}\n"), EXIT_DIAGNOSTICS)),
    };
    // Tests may start process workers (`parallel/map`, `spawn`): they need
    // the command that runs this bytecode, kept on disk while they run.
    let (workers, _worker_file) = if tests {
        match core::workers_for(&program, &bytes, &limits) {
            Ok(workers) => workers,
            Err(message) => return unrun(Outcome::failure(format!("okkama: {message}\n"), EXIT_IO)),
        }
    } else {
        (Vec::new(), None)
    };
    if let (true, Some(result)) = (tests, &worker_result) {
        // The worker side (#938): the test's output stays on this process's
        // stdout and stderr, the report goes to the parent's file. Nothing
        // waits in the stdout buffer, so a worker that `--test-timeout` kills
        // has already handed over everything the test printed (#1011).
        let _ = okkama_runtime_core::stdout::write_through();
        return match sparrow_core::run_test_report_limited(bytes, plan, Some(Box::new(io::sink())), workers, limits) {
            Ok(report) => match std::fs::write(result, workers::record(&report)) {
                Ok(()) => Outcome::success(String::new()),
                Err(error) => Outcome::failure(format!("okkama: worker report: {error}\n"), EXIT_IO),
            },
            Err(error) => Outcome::failure(format!("okkama: {}\n", error.0), EXIT_TEST_RUN),
        };
    }
    if tests {
        let format = format.unwrap_or(test_report::ReportFormat::Human);
        if let Some(flag) = &limits.interrupt {
            watchdog(flag.clone());
        }
        let mut outcome = core_tests(bytes, workers, plan, format, input, limits);
        // Doctest results (#514) follow the human stream; a json or junit
        // stdout stays the report alone (#339), so they go to stderr.
        if format == test_report::ReportFormat::Human {
            outcome.stdout.push_str(&docs.stdout);
        } else {
            outcome.stderr.push_str(&docs.stdout);
        }
        return outcome;
    }
    let (command, _file) = match core::workers_for(&program, &bytes, &limits) {
        Ok(workers) => workers,
        Err(message) => return Outcome::failure(format!("okkama: {message}\n"), EXIT_IO),
    };
    let arguments = okkama_build_info::arguments::bytes_as_given(program_args);
    if let Some(flag) = &limits.interrupt {
        watchdog(flag.clone());
    }
    let module = std::sync::Arc::new(module);
    draw_stacks(&module);
    // Номера функций и инструкций ядра совпадают с OIR: место — по исходнику.
    let (outcome, trace) = core_described(sparrow_core::run_described(bytes, arguments, false, command, limits));
    with_trace(outcome, trace, |sites| okkama_compiler::commands::trace::render_trace(&module, sites, current_dir().as_deref()))
}

/// Leave the tests `filters` select, or all without any; `false` when none is left.
fn select_tests(module: &mut ir::Module, filters: &[String], plan: &mut test_report::TestPlan) -> bool {
    let Some(tests) = module.tests.as_mut().filter(|_| !filters.is_empty()) else { return true };
    // `--filter` (#277): the tests whose names contain one of the texts,
    // whole. A text `T/S` (#809) also runs a test whose name contains T,
    // and of its sub-cases only those whose names contain S.
    tests.retain(|(name, _)| {
        if filters.iter().any(|text| name.contains(text.as_str())) {
            return true;
        }
        let parts: Vec<String> = filters
            .iter()
            .filter_map(|text| text.split_once('/'))
            .filter(|(test, _)| name.contains(test))
            .map(|(_, case)| case.to_owned())
            .collect();
        if parts.is_empty() {
            return false;
        }
        plan.only.insert(name.clone(), parts);
        true
    });
    !tests.is_empty()
}

/// The program finds the pinned ICU when nothing names another.
fn provide_icu() {
    if std::env::var_os("OKKAMA_ICU_LIBDIR").is_none()
        && let Some(icu) = pinned_icu()
    {
        sparrow_core::default_environment("OKKAMA_ICU_LIBDIR", &icu.display().to_string());
    }
}

/// The usage error of an argument after the files of `run -t` (#1280). Its
/// options are read before the first file only, and its tests take no
/// program arguments, so the argument would be ignored.
fn after_test_files(extra: &str) -> String {
    if extra.starts_with('-') && extra != "-" {
        format!("`{extra}` after the file is not read: with -t, options go before the file \
                 (okkama run -t {extra} ... FILE)")
    } else if extra.ends_with(".ok") {
        format!("`{extra}` is not a file: with -t, every argument after the first file is a module file")
    } else {
        format!("`{extra}` after the file: a test run takes no program arguments")
    }
}

/// The system import directories, in search order: `OKKAMA_IMPORT_DIRS`
/// split at `:`, empty parts skipped (`okkama env` names them, #1087).
fn import_dirs() -> Vec<PathBuf> {
    std::env::var("OKKAMA_IMPORT_DIRS")
        .map(|dirs| {
            dirs.split(':')
                .filter(|dir| !dir.is_empty())
                .map(PathBuf::from)
                .collect()
        })
        .unwrap_or_default()
}

/// `<prefix>/lib/okkama` установки, в которой лежит этот `okkama`
/// (`<prefix>/bin/okkama`); ссылки на исполняемый файл разрешаются.
fn install_root() -> Option<PathBuf> {
    let exe = std::fs::canonicalize(std::env::current_exe().ok()?).ok()?;
    let root = exe.parent()?.parent()?.join("lib").join("okkama");
    root.join("std").is_dir().then_some(root)
}

/// Каталог std: `OKKAMA_STDLIB_DIR`; std установки (`<prefix>/lib/okkama/std`);
/// `std/` репозитория, если `okkama` запущен из его сборки
/// (`okkama-rs/target/release/okkama`); иначе `/usr/local/lib/okkama/std`.
/// (The worker key `run --stdlib DIR` had no caller since #584 and is gone,
/// #1017; workers inherit the environment.)
fn stdlib_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("OKKAMA_STDLIB_DIR").filter(|dir| !dir.is_empty()) {
        return PathBuf::from(dir);
    }
    if let Some(root) = install_root() {
        return root.join("std");
    }
    let exe = std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::canonicalize(exe).ok());
    if let Some(exe) = exe {
        for ancestor in exe.ancestors().skip(1).take(5) {
            let std = ancestor.join("std");
            if std.join("io").join("stdout.ok").is_file() {
                return std;
            }
        }
    }
    PathBuf::from("/usr/local/lib/okkama/std")
}

const ENV_HELP: &str = "okkama env — where this okkama finds its parts

USAGE:
    okkama env

Prints the version, the executable, the std directory and the pinned ICU
used by locale/sorting. Host cryptography is built into Sparrow.
OKKAMA_STDLIB_DIR and
OKKAMA_ICU_LIBDIR override the installed locations.

Then what else a build depends on: an `import` line per directory of
OKKAMA_IMPORT_DIRS, in search order, and a `build NAME=\"VALUE\"` line per
variable that is set and changes what `okkama build` produces
(OKKAMA_IR_PASSES, OKKAMA_OWNERSHIP_PROTOTYPE). Blade fingerprints all of
it, so a change builds again.
";

fn env_command(args: &[String]) -> Outcome {
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        return Outcome::success(ENV_HELP.to_string());
    }
    if let Some(other) = args.first() {
        return Outcome::usage(&format!("unknown env argument `{other}`"));
    }
    let platform = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
    let found = |path: Option<PathBuf>| match path {
        Some(path) if path.exists() => path.display().to_string(),
        Some(path) => format!("{} (missing)", path.display()),
        None => "(not found)".to_string(),
    };
    let stdlib = stdlib_dir();
    let icu = std::env::var_os("OKKAMA_ICU_LIBDIR")
        .map(PathBuf::from)
        .or_else(pinned_icu);
    let exe = std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::canonicalize(exe).ok());
    let mut text = format!(
        "okkama {}\nplatform  {platform}\nbinary    {}\nstd       {}\nicu       {}\n",
        okkama_build_info::VERSION,
        found(exe),
        found(Some(stdlib)),
        found(icu),
    );
    for dir in import_dirs() {
        text.push_str(&format!("import    {}\n", found(Some(dir))));
    }
    for name in okkama_compiler::lowering::BUILD_ENVIRONMENT {
        if let Some(value) = std::env::var_os(name) {
            text.push_str(&format!("build     {name}={value:?}\n"));
        }
    }
    Outcome::success(text)
}

/// Закреплённая ICU 76.1 для `runtime/collation`: рядом с std — в
/// репозитории `.runtime/icu-76.1` (`tools/build-icu-collation.sh`), в
/// установке `<prefix>/lib/okkama/icu-76.1`.
fn pinned_icu() -> Option<PathBuf> {
    let root = std::fs::canonicalize(stdlib_dir()).ok()?;
    let parent = root.parent()?;
    [
        parent.join(".runtime/icu-76.1/lib"),
        parent.join("icu-76.1/lib"),
    ]
    .into_iter()
    .find(|dir| dir.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|arg| arg.to_string()).collect()
    }

    /// #1205: `okkama ir --help` names every pass, in the compiler's order.
    #[test]
    fn ir_help_names_every_pass_in_order() {
        let listed: String = IR_HELP.split_whitespace().collect::<Vec<_>>().join(" ");
        let expected = okkama_compiler::lowering::PASSES.join(", ");
        assert!(listed.contains(&expected), "IR_HELP lists other passes than {expected}");
    }

    /// A program run outside test mode does not parse test bodies (§14, #677).
    #[test]
    fn program_files_skip_test_bodies_outside_test_mode() {
        let text = "module app v1.0.0;\ntest \"t\" {\n    let = = ;\n}\nmain() is int { 4; }\n";
        let sources = vec![SourceFile::new("main.ok", text).unwrap()];
        let programs = parse_all(&sources, false).unwrap_or_else(|outcome| panic!("{}", outcome.stderr));
        assert_eq!(programs.len(), 1);
        let outcome = parse_all(&sources, true).expect_err("test mode parses the test body");
        assert!(outcome.stderr.contains("syntax error"), "{}", outcome.stderr);
    }

    #[test]
    fn options_accept_separate_and_inline_values() {
        let line = parse_command_line(
            &args(&["x.ok", "--format", "json", "--mode=production"]),
            CommandOptions::Ast,
        )
        .unwrap();
        assert_eq!(line.input.as_deref(), Some("x.ok"));
        assert_eq!(line.format.as_deref(), Some("json"));
        assert_eq!(line.mode.as_deref(), Some("production"));
    }

    #[test]
    fn ast_only_options_are_rejected_for_tokens() {
        assert!(parse_command_line(&args(&["x.ok", "--spans"]), CommandOptions::Basic).is_err());
        assert!(parse_command_line(&args(&["x.ok", "--spans"]), CommandOptions::Ast).is_ok());
    }

    #[test]
    fn missing_values_and_extra_inputs_are_usage_errors() {
        assert!(parse_command_line(&args(&["x.ok", "--format"]), CommandOptions::Ast).is_err());
        assert!(parse_command_line(&args(&["a.ok", "b.ok"]), CommandOptions::Ast).is_err());
        assert!(parse_command_line(&args(&["--frobnicate"]), CommandOptions::Ast).is_err());
    }

    #[test]
    fn unknown_command_is_a_usage_error() {
        let outcome = run(&args(&["frobnicate", "x.ok"]));
        assert_eq!(outcome.code, EXIT_USAGE);
        assert!(outcome.stdout.is_empty());
    }
}

#[cfg(test)]
mod generated_module_tests {
    use super::*;

    #[test]
    fn std_imports_ignore_generated_modules_inside_a_package() {
        let root = std::env::temp_dir().join(format!("okkama-std-generated-loader-{}", std::process::id()));
        for dir in ["std/nested", "target/generated/std/nested"] {
            std::fs::create_dir_all(root.join(dir)).unwrap();
        }
        std::fs::write(root.join("blade.toml"), "[module]\nname = \"sample\"\n").unwrap();
        std::fs::write(root.join("std/nested/model.ok"), "module model;").unwrap();
        std::fs::write(root.join("target/generated/std/nested/model.ok"), "module duplicate;").unwrap();
        let mut loader = FileLoader::with_stdlib(root.join("std"));
        let entry = root.join("std/nested/main.ok").display().to_string();
        let expected = root.join("std/nested/model.ok").canonicalize().unwrap().display().to_string();
        assert_eq!(loader.resolve("nested/model", &entry).unwrap(), Some(expected.clone()));
        assert!(loader.load("nested/model", &entry).unwrap().is_some());
        assert_eq!(loader.folder("nested", &entry).unwrap().get("model"), Some(&expected));
        assert!(loader.package_roots.is_empty());
        assert!(loader.generated_dirs.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn packages_without_generated_directory_skip_it_but_allow_virtual_templates() {
        let root = std::env::temp_dir().join(format!("okkama-no-generated-loader-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("blade.toml"), "[module]\nname = \"sample\"\n").unwrap();
        let root = root.canonicalize().unwrap();
        let entry = root.join("src/main.ok").display().to_string();
        let mut loader = FileLoader::from_env();
        assert_eq!(loader.resolve("views/missing", &entry).unwrap(), None);
        assert_eq!(loader.generated_dirs.get(&root), Some(&None));
        assert!(!loader.search_dirs("views/missing", &entry).contains(&root.join("target/generated")));
        assert_eq!(loader.package_roots.get(&root.join("src")), Some(&Some(root.clone())));
        // Each editor snapshot has its own caches, populated after overlays.
        let mut loader = FileLoader::from_env();
        let virtual_file = root.join("target/generated/views/unsaved.ok");
        loader.overlay.insert(virtual_file.clone(), std::rc::Rc::from("module unsaved;"));
        assert_eq!(loader.resolve("views/unsaved", &entry).unwrap(), Some(virtual_file.display().to_string()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn project_generated_imports_follow_package_roots_and_refuse_real_duplicates() {
        let root = std::env::temp_dir().join(format!("okkama-generated-loader-{}", std::process::id()));
        let write = |name: &str, text: &str| {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("blade.toml", "[module]\nname = \"sample\"\n");
        write("target/generated/views/posts.ok", "module views/posts;\n");
        write("views/model.ok", "module model;\n");
        write("pkg/util/blade.toml", "[module]\nname = \"util\"\n");
        write("pkg/util/target/generated/view.ok", "module view;\n");
        let mut loader = FileLoader::from_env();
        let entry = root.join("src/main.ok").display().to_string();
        let expected = root.join("target/generated/views/posts.ok").canonicalize().unwrap().display().to_string();
        assert_eq!(loader.resolve("views/posts", &entry).unwrap(), Some(expected.clone()));
        assert!(loader.load("views/posts", &entry).unwrap().is_some());
        assert_eq!(loader.folder("views", &entry).unwrap().get("posts"), Some(&expected));
        let virtual_file = root.join("target/generated/views/unsaved.ok");
        loader.overlay.insert(virtual_file.clone(), std::rc::Rc::from("module unsaved;"));
        assert_eq!(loader.resolve("views/unsaved", &entry).unwrap(), Some(virtual_file.display().to_string()));
        assert_eq!(loader.resolve("pkg/util/view", &entry).unwrap(), Some(root.join("pkg/util/target/generated/view.ok").canonicalize().unwrap().display().to_string()));
        assert_eq!(loader.resolve("model", &expected).unwrap(), Some(root.join("views/model.ok").canonicalize().unwrap().display().to_string()));
        assert_eq!(loader.resolve("views/posts", &expected).unwrap(), None);
        write("views/posts.ok", "module handwritten;\n");
        assert!(loader.resolve("views/posts", &entry).unwrap_err().contains("and its generated module"));
        assert!(loader.load("views/posts", &entry).unwrap_err().contains("and its generated module"));
        std::fs::remove_dir_all(root).unwrap();
    }
}
