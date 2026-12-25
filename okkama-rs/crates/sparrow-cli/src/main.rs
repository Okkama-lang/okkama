//! `sparrow`: the Sparrow runtime on the core (`sparrow-core`): loading with a
//! size limit, execution, tests, verification, assembler and disassembler.
// The one switch policy of every crate (#1095); `crate::env_switch` names it.
use okkama_devtrace::env_switch;

use std::io::{Read, Write};
use std::{fs::File, path::Path, process::ExitCode};

#[global_allocator]
#[cfg(not(feature = "allocation-stats"))]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;


#[cfg(feature = "allocation-stats")]
#[global_allocator]
static ALLOCATOR: okkama_allocation_counter::Counting = okkama_allocation_counter::Counting;

const HELP_BODY: &str = "Sparrow runtime

USAGE:
    sparrow [--stats] <FILE.spb> [ARGS...]
    sparrow run [--stats] [BUDGETS] <FILE.spb> [ARGS...]
    sparrow test <FILE.spb>
    sparrow check <FILE.spb>
    sparrow --assemble <FILE.spa> -o <FILE.spb>
    sparrow --disassemble <FILE.spb> [-o <FILE.spa>]
    sparrow --native-capabilities
    sparrow -v | --version

run          Verify and execute bytecode; ARGS are the program's arguments.
             main's integer result in 0..255 becomes the exit status; an
             uncaught failure is reported on stderr (exit 1) with the call
             stack in Sparrow terms (OKKAMA_TRACE=off: without). `--stats` prints
             counts of runtime events at exit (also SPARROW_CORE_STATS=1),
             with the compile time and machine-code size of each function.
             A run starts in Sparrow's interpreter and compiles the functions
             and loops that become hot. SPARROW_CORE_TIER=0 compiles every
             function at its first call, SPARROW_CORE_TIER=CALLS,EDGES sets
             the two counts (50,5000), and SPARROW_CORE_INTERPRET=1 never
             compiles (all three also for `test`).
             DEBUGGING the compiled code (SYMBOLS: comma-separated, or *):
               SPARROW_CORE_DUMP=SYMBOLS         CLIF and machine code to stderr
               SPARROW_CORE_UNOPTIMIZED=SYMBOLS  compile without Cranelift's passes
               SPARROW_CORE_PLAIN=SYMBOLS        compile without inline fast paths
             BUDGETS (all off by default; running out exits 1 with
             \"Execution budget exhausted: …\" or \"Execution interrupted\"):
               --max-steps N      stop after N steps (function entries, loop iterations)
               --max-memory SIZE  stop when the run holds more than SIZE bytes (K/M/G)
               --max-output SIZE  stop when stdout and stderr exceed SIZE bytes
               --timeout SECONDS  interrupt the run after SECONDS of wall-clock time
             Native extensions (run and test):
               --ext PATH         load a trusted native library (repeatable)
               --no-native        disable native extensions, including every --ext
test         Run the tests of bytecode built with `okkama build -t`
             (`sparrow --test FILE.spb` is the same).
check        Verify bytecode (types, calls, intrinsic contracts) without
             executing it.
--assemble   Assemble Sparrow assembly text into bytecode.
--disassemble  Print bytecode as Sparrow assembly (stdout without -o).
--native-capabilities  List natives (JSON) and whether this runtime has them.

";

/// The help text; the bytecode version comes from the codec, so it cannot go stale (#973).
fn help() -> String {
    format!(
        "{HELP_BODY}SPB {} is supported. Source files and the Okkama compiler are not\n\
         required. Format/runtime errors exit 1, usage errors 2, I/O errors 3.\n",
        okkama_sparrow::VERSION
    )
}

type Failure = (u8, String);

fn read(path: &Path) -> Result<Vec<u8>, Failure> {
    let _instructions = okkama_devtrace::instruction_span!("read SPB");
    let file = File::open(path).map_err(|e| (3, format!("cannot read `{}`: {e}", path.display())))?;
    let mut bytes = Vec::new();
    file.take(okkama_sparrow::MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| (3, format!("cannot read `{}`: {e}", path.display())))?;
    Ok(bytes)
}

fn load(path: &Path) -> Result<(Vec<u8>, okkama_sparrow::Program), Failure> {
    let bytes = read(path)?;
    let program = okkama_sparrow::decode(&bytes).map_err(|e| (1, e.to_string()))?;
    Ok((bytes, program))
}

fn write(path: &str, bytes: &[u8]) -> Result<u8, Failure> {
    std::fs::write(path, bytes).map_err(|e| (3, format!("cannot write `{path}`: {e}")))?;
    Ok(0)
}

/// Process workers run the same file in `sparrow --worker FILE.spb`.
fn worker_command(path: &Path, limits: &sparrow_core::budget::Limits) -> Vec<std::ffi::OsString> {
    let exe = std::env::current_exe().unwrap_or_else(|_| "sparrow".into());
    let file = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut command = vec![exe.into_os_string()];
    command.extend(limits.extension_options());
    command.push(file.into_os_string());
    command
}

/// An uncaught failure is the program's report; it ends with a newline.
fn report(error: sparrow_core::Error) -> Result<u8, Failure> {
    outcome(Err(&error.0))
}

/// main's outcome as the process ends, by the one rule of `okkama run` and the playground (#1125, #1143): a result
/// in 0..255 is the exit status; another result, or a failure, is status 1 with its report on standard error.
fn outcome(result: Result<i64, &str>) -> Result<u8, Failure> {
    let (code, stderr) = sparrow_core::main_outcome(result);
    eprint!("{stderr}");
    Ok(code)
}

/// Stop the process with the interrupt report one second after `flag` is
/// raised, if the run has not stopped by then: a native that cannot look at
/// the flag (Argon2, a blocking read) still ends (#238).
fn watchdog(flag: std::sync::Arc<std::sync::atomic::AtomicBool>) {
    let _ = std::thread::Builder::new().name("sparrow-watchdog".into()).spawn(move || {
        while !flag.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        std::thread::sleep(std::time::Duration::from_secs(1));
        sparrow_core::stdout::try_flush();
        let _ = std::io::Write::flush(&mut std::io::stdout());
        eprintln!("{}", sparrow_core::budget::Exhausted::Interrupted.message());
        std::process::exit(1);
    });
}

fn execute(path: &Path, arguments: &[String], stats: bool, limits: sparrow_core::budget::Limits) -> Result<u8, Failure> {
    // A server may run in several processes (`Prefork` of `std/web/app`), and this may be one.
    #[cfg(unix)]
    sparrow_core::prefork::enter().map_err(|error| (2, error.0))?;
    let bytes = read(path)?;
    let on_verified = limits.interrupt.as_ref().map(|flag| {
        let flag = flag.clone();
        Box::new(move || watchdog(flag)) as Box<dyn FnOnce() + Send>
    });
    let arguments = arguments.iter().map(|a| a.clone().into_bytes()).collect();
    let trace = crate::env_switch::enabled_or("OKKAMA_TRACE", true);
    let options = sparrow_core::ExecutionOptions { stats, trace, on_verified, ..Default::default() };
    let result = sparrow_core::run_executable(bytes, arguments, worker_command(path, &limits), limits, options);
    let _ = sparrow_core::stdout::flush_with_logs();
    match result {
        Ok(sparrow_core::Execution::Main(Ok(code))) => outcome(Ok(code)),
        Ok(sparrow_core::Execution::Main(Err((error, trace)))) => {
            let code = report(error);
            eprint!("{trace}");
            code
        }
        Ok(sparrow_core::Execution::Tests(_)) => unreachable!("test dispatch was not requested"),
        Err(sparrow_core::ExecutionError::Load(error)) => Err((1, error.0)),
        Err(sparrow_core::ExecutionError::Run(error)) => report(error),
    }
}

fn test(path: &Path, limits: sparrow_core::budget::Limits) -> Result<u8, Failure> {
    let bytes = read(path)?;
    match sparrow_core::run_executable(bytes, Vec::new(), worker_command(path, &limits), limits,
        sparrow_core::ExecutionOptions { tests: Some(Box::new(sparrow_core::stdout::Buffered)), ..Default::default() }) {
        Ok(sparrow_core::Execution::Tests(passed)) => Ok(u8::from(!passed)),
        Ok(_) => Err((1, "module has no tests".into())),
        Err(sparrow_core::ExecutionError::Load(error) | sparrow_core::ExecutionError::Run(error)) => Err((1, error.0)),
    }
}

/// The child side of a process worker: the request on stdin, the response
/// on stdout; it never runs main.
fn answer(path: &Path, limits: sparrow_core::budget::Limits) -> Result<u8, Failure> {
    let (bytes, _) = load(path)?;
    sparrow_core::serve_worker_limited(bytes, worker_command(path, &limits), limits).map_err(|e| (1, e.0))?;
    Ok(0)
}

fn capabilities() -> u8 {
    let entries: Vec<_> = sparrow_core::native_capabilities().collect();
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "[");
    for (index, (symbol, supported)) in entries.iter().enumerate() {
        let comma = if index + 1 == entries.len() { "" } else { "," };
        let _ = writeln!(out, "  {{\"symbol\":\"{symbol}\",\"supported\":{supported}}}{comma}");
    }
    let _ = writeln!(out, "]");
    0
}

fn runtime_options(mut args: &[String]) -> Result<(&[String], sparrow_core::budget::Limits, bool), Failure> {
    let mut limits = sparrow_core::budget::Limits::default();
    let mut stats = false;
    while let Some((flag, rest)) = args.split_first() {
        match flag.as_str() {
            "--stats" => { stats = true; args = rest; }
            // Compatibility with the previous VM; Sparrow always compiles.
            "--cold" => args = rest,
            "--no-native" => { limits.no_native = true; args = rest; }
            "--ext" | "--max-steps" | "--max-memory" | "--max-output" | "--timeout" => {
                let Some((value, rest)) = rest.split_first() else { return Err((2, format!("{flag} needs a value"))); };
                limits.option(flag, value).map_err(|e| (2, e))?;
                args = rest;
            }
            _ => break,
        }
    }
    Ok((args, limits, stats))
}

fn run() -> Result<u8, Failure> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--test") { args[0] = "test".into(); }
    if args.first().is_some_and(|a| matches!(a.as_str(), "--ext" | "--no-native" | "--stats" | "--cold") || a.starts_with("--max-") || a == "--timeout") {
        args.insert(0, "run".into());
    }
    let usage = || (2, help());
    let worker = args.first().is_some_and(|a| a == "--worker");
    if crate::env_switch::enabled("SPARROW_INTERNAL_WORKER") && !worker {
        return Err((2, "worker launch rejected: --worker must precede FILE.spb; refusing to run main".into()));
    }
    let Some((first, rest)) = args.split_first() else {
        return Err(usage());
    };
    match first.as_str() {
        "--help" | "-h" | "help" => {
            print!("{}", help());
            Ok(0)
        }
        "-v" => {
            print!("{}", okkama_build_info::short("sparrow"));
            Ok(0)
        }
        "--version" | "-V" => {
            print!("{}", okkama_build_info::full("sparrow"));
            Ok(0)
        }
        "--native-capabilities" if rest.is_empty() => Ok(capabilities()),
        "--worker" => {
            let (rest, limits, _) = runtime_options(rest)?;
            match rest {
                [path] => answer(Path::new(path), limits),
                _ => Err(usage()),
            }
        }
        "--assemble" => {
            let [input, flag, output] = rest else {
                return Err(usage());
            };
            if flag != "-o" {
                return Err(usage());
            }
            let text = String::from_utf8(read(Path::new(input))?).map_err(|_| (1, format!("`{input}` is not UTF-8 text")))?;
            let program = okkama_sparrow::assemble(&text).map_err(|e| (1, e.to_string()))?;
            let bytes = okkama_sparrow::encode(&program).map_err(|e| (1, e.to_string()))?;
            write(output, &bytes)
        }
        "--disassemble" => {
            let (input, output) = match rest {
                [input] => (input, None),
                [input, flag, output] if flag == "-o" => (input, Some(output)),
                _ => return Err(usage()),
            };
            let text = okkama_sparrow::disassemble(&load(Path::new(input))?.1);
            match output {
                Some(output) => write(output, text.as_bytes()),
                None => {
                    print!("{text}");
                    Ok(0)
                }
            }
        }
        "run" | "check" | "test" => {
            let (rest, limits, stats) = if first == "check" { (rest, Default::default(), false) }
                else { runtime_options(rest)? };
            let Some((path, arguments)) = rest.split_first() else {
                return Err(usage());
            };
            if path == "--help" || path == "-h" {
                print!("{}", help());
                return Ok(0);
            }
            match first.as_str() {
                "check" if arguments.is_empty() => {
                    let bytes = read(Path::new(path))?;
                    sparrow_core::check(&bytes).map(|()| 0).map_err(|e| (1, e.0))
                }
                "test" if arguments.is_empty() => test(Path::new(path), limits),
                "run" => execute(Path::new(path), arguments, stats, limits),
                _ => Err(usage()),
            }
        }
        option if option.starts_with('-') => Err((2, format!("unknown option `{option}`\n{}", help()))),
        path => {
            if !Path::new(path).exists() && !path.ends_with(".spb") {
                return Err((2, format!("unknown command `{path}`\n{}", help())));
            }
            execute(Path::new(path), rest, false, Default::default())
        }
    }
}

fn main() -> ExitCode {
    sparrow_core::startup::enable();
    okkama_devtrace::instructions::mark("main entry");
    #[cfg(feature = "allocation-stats")]
    let _allocation_report = okkama_allocation_counter::Report;
    #[cfg(not(feature = "allocation-stats"))]
    sparrow_core::budget::set_memory_probe(sparrow_core::budget::mimalloc_committed);
    let result = run();
    okkama_devtrace::instructions::mark("run returned");
    // The program's buffered output goes before a failure report (#132).
    let _ = sparrow_core::stdout::flush_with_logs();
    // Development instrumentation (OKKAMA_DEV): flush events, write the counters, print the summary (#976).
    okkama_devtrace::instructions::mark("before devtrace finish");
    okkama_devtrace::finish();
    match result {
        Ok(code) => ExitCode::from(code),
        Err((code, message)) => {
            eprintln!("sparrow: {message}");
            ExitCode::from(code)
        }
    }
}
