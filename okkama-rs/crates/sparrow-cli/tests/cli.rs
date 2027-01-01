use okkama_sparrow::{Constant, Dst, FuncRef, Function, Handler, Instruction, Program, Register, Target, Type, TypeRef};
use std::{
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct File(PathBuf);
impl File {
    fn new(bytes: &[u8]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "sparrow-cli-{}-{}.spb",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
    fn run(&self, command: &str) -> Output {
        self.run_with(&[command])
    }
    fn run_with(&self, options: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_sparrow"))
            .args(options)
            .arg(&self.0)
            .env("PATH", "")
            .output()
            .unwrap()
    }
}
impl Drop for File {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}
fn main(registers: usize, code: Vec<Instruction>) -> Program {
    Program {
        module: "app".into(),
        version: "1.0.0".into(),
        types: vec![Type::Int],
        functions: vec![Function {
            symbol: "main".into(),
            is_async: false,
            native: None,
            intrinsic: None,
            registers: vec![TypeRef(0); registers],
            params: Vec::new(),
            result: Some(TypeRef(0)),
            code,
            handlers: Vec::new(),
        }],
        entry: Some(FuncRef(0)),
        ..Program::default()
    }
}

fn value(text: &str) -> Vec<u8> {
    okkama_sparrow::encode(&main(
        1,
        vec![
            Instruction::Const { dst: Dst(Register(0)), value: Constant::Int(text.into()) },
            Instruction::Return { value: Some(Register(0)) },
        ],
    ))
    .unwrap()
}
#[test]
fn standalone_run_and_check_report_exit_codes() {
    for (text, expected) in [
        ("0", 0),
        ("42", 42),
        ("255", 255),
        ("256", 1),
        ("-1", 1),
        ("99999999999999999999999999", 1),
    ] {
        let file = File::new(&value(text));
        assert!(file.run("check").status.success());
        let result = file.run("run");
        let direct = Command::new(env!("CARGO_BIN_EXE_sparrow"))
            .arg(&file.0)
            .env("PATH", "")
            .output()
            .unwrap();
        assert_eq!(direct.status.code(), result.status.code());
        assert_eq!(direct.stdout, result.stdout);
        assert_eq!(direct.stderr, result.stderr);
        assert_eq!(result.status.code(), Some(expected));
        assert!(result.stdout.is_empty());
        if expected == 1 {
            assert!(String::from_utf8_lossy(&result.stderr).contains("0..255"));
        } else {
            assert!(result.stderr.is_empty());
        }
    }
}
#[test]
fn check_does_not_execute_a_valid_infinite_loop() {
    let p = main(0, vec![Instruction::Jump { target: Target { pc: 0, moves: vec![] } }]);
    assert!(
        File::new(&okkama_sparrow::encode(&p).unwrap())
            .run("check")
            .status
            .success()
    );
}
#[test]
fn malformed_large_and_missing_files_are_diagnostics() {
    let file = File::new(b"SPRW");
    for cmd in ["run", "check"] {
        let result = file.run(cmd);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
    }
    std::fs::File::create(&file.0)
        .unwrap()
        .set_len(okkama_sparrow::MAX_FILE_BYTES as u64 + 1)
        .unwrap();
    assert_eq!(file.run("run").status.code(), Some(1));
    std::fs::remove_file(&file.0).unwrap();
    assert_eq!(file.run("run").status.code(), Some(3));
}
/// #1500: `-v` is the version, `--version` (and `-V`) also what the binary was built from.
#[test]
fn the_version_is_short_or_says_what_was_built() {
    let (short, full) = (okkama_build_info::short("sparrow"), okkama_build_info::full("sparrow"));
    for (flag, expected) in [("-v", &short), ("--version", &full), ("-V", &full)] {
        let output = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg(flag).output().unwrap();
        assert!(output.status.success());
        assert_eq!(String::from_utf8(output.stdout).unwrap(), *expected, "{flag}");
    }
}
#[test]
fn help_version_and_usage_are_explicit() {
    for args in [
        vec!["--help"],
        vec!["run", "--help"],
        vec!["check", "--help"],
        vec!["--version"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_sparrow"))
            .args(args)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert!(result.stderr.is_empty());
    }
    for args in [
        vec![],
        vec!["run"],
        vec!["check", "a", "b"],
        vec!["--assemble", "a"],
        vec!["unknown", "a"],
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_sparrow"))
            .args(args)
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
    }
}

/// #1692: a file name or an option that is not UTF-8 is an ordinary error, and one after the program's file is the
/// program's argument.
#[cfg(unix)]
#[test]
fn arguments_that_are_not_utf8_do_not_stop_the_command() {
    use std::os::unix::ffi::OsStrExt;
    let raw = std::ffi::OsStr::from_bytes(b"\xff");
    let sparrow = |args: &[&std::ffi::OsStr]| Command::new(env!("CARGO_BIN_EXE_sparrow")).args(args).output().unwrap();
    assert_eq!(sparrow(&[raw]).status.code(), Some(2));
    let missing = sparrow(&["run".as_ref(), raw]);
    let program = sparrow(&["run".as_ref(), "/nonexistent.spb".as_ref(), raw]);
    for output in [missing, program] {
        assert_eq!(output.status.code(), Some(3), "{}", String::from_utf8_lossy(&output.stderr));
    }
}

/// The help names the bytecode version the codec writes and no engine that no longer exists (#973).
#[test]
fn help_names_the_current_bytecode_version() {
    let result = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("--help").output().unwrap();
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(text.contains(&format!("SPB {} is supported.", okkama_sparrow::VERSION)), "{text}");
    assert!(!text.contains("Java"), "{text}");
}

#[test]
fn assembly_round_trips_through_the_command_line() {
    let file = File::new(&value("42"));
    let text = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("--disassemble").arg(&file.0).output().unwrap();
    assert!(text.status.success());
    let listing = String::from_utf8(text.stdout).unwrap();
    assert!(listing.contains("const r0, int 42"), "{listing}");
    let source = File::new(listing.as_bytes());
    let output = File::new(b"");
    let assembled = Command::new(env!("CARGO_BIN_EXE_sparrow"))
        .arg("--assemble")
        .arg(&source.0)
        .arg("-o")
        .arg(&output.0)
        .output()
        .unwrap();
    assert!(assembled.status.success(), "{}", String::from_utf8_lossy(&assembled.stderr));
    assert_eq!(std::fs::read(&output.0).unwrap(), value("42"));
    assert_eq!(output.run("run").status.code(), Some(42));
    let broken = File::new(listing.replace("int 42", "int 042").as_bytes());
    let failed = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("--assemble").arg(&broken.0).arg("-o").arg(&output.0).output().unwrap();
    assert_eq!(failed.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&failed.stderr).contains("line"));
}

#[test]
fn uncaught_failures_are_reported_like_okkama() {
    let file = File::new(
        &okkama_sparrow::encode(&main(
            0,
            vec![Instruction::Trap { code: okkama_sparrow::TrapCode::Confirm, message: "confirm failed".into() }],
        ))
        .unwrap(),
    );
    let result = Command::new(env!("CARGO_BIN_EXE_sparrow"))
        .arg("run").arg(&file.0).env("OKKAMA_TRACE", "1").output().unwrap();
    assert_eq!(result.status.code(), Some(1));
    // The core adds the Sparrow stack (since #10); `OKKAMA_TRACE=off` — only
    // the failure.
    assert_eq!(
        String::from_utf8_lossy(&result.stderr),
        "RuntimeError: confirm failed\n\
         Stack trace (Sparrow, most recent call first):\n  at main [f0 @0: trap confirm, \"confirm failed\"]\n"
    );
    let quiet_core = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("run").arg(&file.0).env("OKKAMA_TRACE", "off").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&quiet_core.stderr), "RuntimeError: confirm failed\n");
    // The stack is on until the switch is set (9d7749f4e, one switch rule since #1095).
    let unset = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("run").arg(&file.0).env_remove("OKKAMA_TRACE").output().unwrap();
    assert_eq!(unset.stderr, result.stderr);
}

/// A malformed `SPARROW_CORE_CODE_SHIFT` is a program that does not load: `sparrow run` refuses it with the
/// `sparrow:` prefix of other load errors, naming the switch (#1097).
#[test]
fn a_malformed_code_shift_is_a_load_error_with_the_prefix() {
    let file = File::new(&value("0"));
    let refused = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("run").arg(&file.0)
        .env("SPARROW_CORE_CODE_SHIFT", "-1").output().unwrap();
    assert_eq!(refused.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&refused.stderr),
               "sparrow: SPARROW_CORE_CODE_SHIFT: expected a byte count from 0 to 65536, got \"-1\"\n");
    let shifted = Command::new(env!("CARGO_BIN_EXE_sparrow")).arg("run").arg(&file.0)
        .env("SPARROW_CORE_CODE_SHIFT", "1024").output().unwrap();
    assert_eq!(shifted.status.code(), Some(0), "{}", String::from_utf8_lossy(&shifted.stderr));
}

/// An Atomic read on an object the program builds itself: the core would
/// read the cell's closed flag past the object (#16).
#[test]
fn check_refuses_intrinsics_against_their_runtime_contract() {
    use okkama_sparrow::{Intrinsic, ObjectDecl, ObjectRef};
    let mut program = main(
        3,
        vec![
            Instruction::ObjNew { dst: Dst(Register(1)), object: ObjectRef(0), fields: vec![] },
            Instruction::Call { dst: Some(Dst(Register(2))), function: FuncRef(1), args: vec![Register(1)] },
            Instruction::Const { dst: Dst(Register(0)), value: Constant::Int("0".into()) },
            Instruction::Return { value: Some(Register(0)) },
        ],
    );
    program.types.extend([Type::Object(ObjectRef(0)), Type::Bool]);
    program.functions[0].registers = vec![TypeRef(0), TypeRef(1), TypeRef(2)];
    program.objects = vec![ObjectDecl { name: "Atomic".into(), fields: vec![], does: vec![], destroy: None, order: vec![], builtin: false }];
    program.functions.push(Function {
        symbol: "Atomic.closed".into(),
        is_async: false,
        native: None,
        intrinsic: Some(Intrinsic { name: "okkama.atomic.Atomic.closed".into(), objects: vec![], helpers: vec![] }),
        registers: vec![TypeRef(1)],
        params: vec![Register(0)],
        result: Some(TypeRef(2)),
        code: Vec::new(),
        handlers: Vec::new(),
    });
    let file = File::new(&okkama_sparrow::encode(&program).unwrap());
    for command in ["check", "run"] {
        let output = file.run(command);
        assert_eq!(output.status.code(), Some(1), "{command}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("intrinsic contract: parameter 0"), "{command}: {stderr}");
    }
    // Without the plain construction no such object can exist: accepted.
    program.functions[0].code[0] = Instruction::Undef { dst: Dst(Register(1)) };
    program.functions[0].code[1] = Instruction::Const { dst: Dst(Register(2)), value: Constant::Bool(false) };
    let file = File::new(&okkama_sparrow::encode(&program).unwrap());
    assert!(file.run("check").status.success());
}

/// An infinite loop inside a handler's range: budgets stop it, and the
/// handler does not catch exhaustion (#21).
#[test]
fn budgets_stop_a_runaway_loop_that_handlers_cannot_catch() {
    let program = Program {
        module: "app".into(),
        version: "1.0.0".into(),
        types: vec![Type::Int, Type::Failure],
        functions: vec![Function {
            symbol: "main".into(),
            is_async: false,
            native: None,
            intrinsic: None,
            registers: vec![TypeRef(0), TypeRef(1)],
            params: Vec::new(),
            result: Some(TypeRef(0)),
            code: vec![
                Instruction::Const { dst: Dst(Register(0)), value: Constant::Int("7".into()) },
                Instruction::Jump { target: Target { pc: 1, moves: vec![] } },
                Instruction::Return { value: Some(Register(0)) },
            ],
            handlers: vec![Handler { start: 1, end: 2, target: Target { pc: 2, moves: vec![] }, failure: Register(1) }],
        }],
        entry: Some(FuncRef(0)),
        ..Program::default()
    };
    let file = File::new(&okkama_sparrow::encode(&program).unwrap());
    let stopped = file.run_with(&["run", "--max-steps", "100000"]);
    assert_eq!(stopped.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&stopped.stderr), "Execution budget exhausted: steps\n");
    let interrupted = file.run_with(&["run", "--timeout", "0.2"]);
    assert_eq!(interrupted.status.code(), Some(1));
    assert_eq!(String::from_utf8_lossy(&interrupted.stderr), "Execution interrupted\n");
    let invalid = file.run_with(&["run", "--max-memory", "lots"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid value `lots` for --max-memory"));
}

/// Exceptional edges keep the old value of a register the call or
/// instruction would overwrite (audit S03, #22): the handler reads it after
/// collections, with the collector stressed (every safepoint collects and
/// reclaimed cells are poisoned).
#[test]
fn handlers_read_old_registers_across_collections() {
    let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/handlers");
    for name in ["audit", "allocating-callee", "failing-instruction", "nested-calls"] {
        let text = std::fs::read_to_string(directory.join(format!("{name}.spa"))).unwrap();
        let program = okkama_sparrow::assemble(&text).unwrap();
        let file = File::new(&okkama_sparrow::encode(&program).unwrap());
        for stress in ["0", "1"] {
            let output = Command::new(env!("CARGO_BIN_EXE_sparrow"))
                .arg("run")
                .arg(&file.0)
                .env("SPARROW_CORE_GC_STRESS", stress)
                .output()
                .unwrap();
            assert_eq!(output.status.code(), Some(5), "{name}, stress {stress}: {}", String::from_utf8_lossy(&output.stderr));
        }
    }
}
#[test]
fn chosen_functions_dump_and_compile_without_optimizations_or_fast_paths() {
    // −(−21) + −(−21): negation has an inline fast path, addition too.
    let program = main(
        4,
        vec![
            Instruction::Const { dst: Dst(Register(0)), value: Constant::Int("21".into()) },
            Instruction::IntNeg { dst: Dst(Register(1)), operand: Register(0) },
            Instruction::IntNeg { dst: Dst(Register(2)), operand: Register(1) },
            Instruction::IntAdd { dst: Dst(Register(3)), left: Register(2), right: Register(2) },
            Instruction::Return { value: Some(Register(3)) },
        ],
    );
    let file = File::new(&okkama_sparrow::encode(&program).unwrap());
    let run = |variables: &[(&str, &str)], options: &[&str]| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_sparrow"));
        command.arg("run").args(options).arg(&file.0).env("PATH", "");
        for (name, value) in variables {
            command.env(name, value);
        }
        let output = command.output().unwrap();
        assert_eq!(output.status.code(), Some(42), "{variables:?}: {}", String::from_utf8_lossy(&output.stderr));
        String::from_utf8_lossy(&output.stderr).into_owned()
    };
    assert!(run(&[], &[]).is_empty());
    let dump = run(&[("SPARROW_CORE_DUMP", "main")], &[]);
    assert!(dump.contains("; CLIF of main (f0)") && dump.contains("function "), "{dump}");
    assert!(dump.contains("; machine code of main at 0x"), "{dump}");
    assert!(run(&[("SPARROW_CORE_DUMP", "other")], &[]).is_empty());
    // The same result without Cranelift's passes and without inline fast
    // paths; the plain body calls the shared slow path for each negation.
    run(&[("SPARROW_CORE_UNOPTIMIZED", "*")], &[]);
    let plain = run(&[("SPARROW_CORE_PLAIN", "main"), ("SPARROW_CORE_STATS", "1")], &[]);
    assert!(plain.contains(" exec int.neg"), "{plain}");
    let stats = run(&[], &["--stats"]);
    assert!(stats.contains(" compile main, microseconds") && stats.contains(" machine code main, bytes"), "{stats}");
}
#[test]
fn stats_attribute_allocations_to_sites_and_kinds() {
    // main: a Point(x: 7) object, then x as the exit status.
    let program = Program {
        module: "app".into(),
        version: "1.0.0".into(),
        types: vec![Type::Int, Type::Object(okkama_sparrow::ObjectRef(0))],
        objects: vec![okkama_sparrow::ObjectDecl {
            name: "Point".into(),
            fields: vec![("x".into(), TypeRef(0))],
            does: Vec::new(),
            destroy: None,
            order: vec![],
            builtin: false,
        }],
        functions: vec![Function {
            symbol: "main".into(),
            is_async: false,
            native: None,
            intrinsic: None,
            registers: vec![TypeRef(0), TypeRef(1), TypeRef(0)],
            params: Vec::new(),
            result: Some(TypeRef(0)),
            code: vec![
                Instruction::Const { dst: Dst(Register(0)), value: Constant::Int("7".into()) },
                Instruction::ObjNew { dst: Dst(Register(1)), object: okkama_sparrow::ObjectRef(0), fields: vec![Register(0)] },
                Instruction::ObjGet { dst: Dst(Register(2)), object: Register(1), field: 0 },
                Instruction::Return { value: Some(Register(2)) },
            ],
            handlers: Vec::new(),
        }],
        entry: Some(FuncRef(0)),
        ..Program::default()
    };
    let file = File::new(&okkama_sparrow::encode(&program).unwrap());
    let output = file.run_with(&["run", "--stats"]);
    assert_eq!(output.status.code(), Some(7));
    let stats = String::from_utf8_lossy(&output.stderr);
    for line in ["1 alloc site main:1 obj.new Point, count", "16 alloc site main:1 obj.new Point, bytes", " run, microseconds", " collection, microseconds"] {
        assert!(stats.contains(line), "{line:?} in\n{stats}");
    }
}


#[test]
fn entry_result_report_is_independent_of_integer_magnitude() {
    for text in ["0", "42", "255", "256", "300", "-1", "9223372036854775807", "-9223372036854775808", "1180591620717411303424", "-1180591620717411303424"] {
        let file = File::new(&value(text));
        for interpret in ["0", "1"] {
            for options in [vec!["run"], vec![]] {
                let output = Command::new(env!("CARGO_BIN_EXE_sparrow"))
                    .args(&options).arg(&file.0).env("SPARROW_CORE_INTERPRET", interpret).env("PATH", "").output().unwrap();
                let (code, report) = match text.parse::<u8>() {
                    Ok(code) => (code, String::new()),
                    Err(_) => (1, format!("RuntimeError: main() must return an int in 0..255, got {text}\n")),
                };
                assert_eq!(output.status.code(), Some(code.into()), "{text}");
                assert!(output.stdout.is_empty());
                assert_eq!(String::from_utf8_lossy(&output.stderr), report);
            }
        }
    }
}

// #1404: phase attribution must cover native codegen, not just CLIF emission. Entry counting is opt-in and
// uses a separate run because the counting calls change machine code.
#[test]
fn startup_devtrace_separates_compilation_from_execution() {
    let file = File::new(&value("0"));
    for interpret in [false, true] {
        let directory = file.0.with_extension(if interpret { "interp-trace" } else { "jit-trace" });
        let result = Command::new(env!("CARGO_BIN_EXE_sparrow"))
            .arg(&file.0)
            .env("OKKAMA_DEV", "jit,jit-calls")
            .env("OKKAMA_DEV_OUT", &directory)
            .env("SPARROW_CORE_INTERPRET", if interpret { "1" } else { "0" })
            .env("SPARROW_CORE_COMPILE_THREADS", "0")
            .output().unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        assert!(result.stdout.is_empty());
        let events = std::fs::read_to_string(directory.join("events.jsonl")).unwrap();
        let counts = std::fs::read_to_string(directory.join("counters.json")).unwrap();
        for phase in ["main entry", "run returned", "before devtrace finish"] {
            assert!(events.contains(phase), "missing {phase}: {events}");
        }
        for phase in ["read SPB", "decode and verify SPB", "runtime construction", "execute inclusive", "runtime drop"] {
            assert!(events.contains(phase), "missing {phase}: {events}");
        }
        if interpret {
            assert!(!events.contains("unit emitted"));
            assert!(!counts.contains("jit-calls.entry"));
        } else {
            assert!(events.contains("unit emitted"));
            assert!(events.contains("block_parameters"));
            assert!(counts.contains("\"jit-calls.entry 0\":1"), "{counts}");
            assert!(counts.contains("jit.codegen"), "missing codegen timer: {counts}");
            // Unsupported counters are explicitly marked, rather than invented as zero work.
            if !events.contains("instruction counter unavailable") {
                for phase in ["emit main", "codegen main", "install main", "first-call compilation inclusive"] {
                    assert!(counts.contains(phase), "missing {phase}: {counts}");
                }
            }
        }
        std::fs::remove_dir_all(directory).unwrap();
    }
}

#[test]
fn startup_calls_do_not_count_a_small_int_restart_twice() {
    let mut program = main(3, vec![
        Instruction::Const { dst: Dst(Register(0)), value: Constant::Int("4611686018427387903".into()) },
        Instruction::Const { dst: Dst(Register(1)), value: Constant::Int("1".into()) },
        Instruction::Call { dst: Some(Dst(Register(2))), function: FuncRef(1), args: vec![Register(0), Register(1)] },
        Instruction::Const { dst: Dst(Register(0)), value: Constant::Int("0".into()) },
        Instruction::Return { value: Some(Register(0)) },
    ]);
    program.functions.push(Function {
        symbol: "sum".into(), is_async: false, native: None, intrinsic: None,
        registers: vec![TypeRef(0); 3], params: vec![Register(0), Register(1)], result: Some(TypeRef(0)),
        code: vec![Instruction::IntAdd { dst: Dst(Register(2)), left: Register(0), right: Register(1) },
                   Instruction::Return { value: Some(Register(2)) }], handlers: Vec::new(),
    });
    let file = File::new(&okkama_sparrow::encode(&program).unwrap());
    for no_inline in [true, false] {
        let directory = file.0.with_extension(if no_inline { "restart-trace" } else { "inline-trace" });
        let mut command = Command::new(env!("CARGO_BIN_EXE_sparrow"));
        command.arg(&file.0).env("OKKAMA_DEV", "jit,jit-calls").env("OKKAMA_DEV_OUT", &directory)
            .env("SPARROW_CORE_COMPILE_THREADS", "0").env("SPARROW_CORE_INTERPRET", "0");
        if no_inline { command.env("SPARROW_CORE_NO_INLINE", "*"); }
        else { command.env_remove("SPARROW_CORE_NO_INLINE"); }
        let result = command.output().unwrap();
        assert!(result.status.success(), "{:?}", result.stderr);
        let counts = std::fs::read_to_string(directory.join("counters.json")).unwrap();
        let events = std::fs::read_to_string(directory.join("events.jsonl")).unwrap();
        if no_inline {
            assert!(events.contains("\"version\":\"general\""), "the call must restart: {events}");
        } else {
            assert!(counts.contains("\"jit.calls inlined\":1"), "the call must inline: {counts}");
            assert!(counts.contains("\"jit.functions placed\":1"), "only main is placed: {counts}");
        }
        assert!(counts.contains("\"jit-calls.entry 1\":1"), "{counts}");
        std::fs::remove_dir_all(directory).unwrap();
    }
}
